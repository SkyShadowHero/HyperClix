//! Session D-Bus connection, auto-launch of `hyperclixd`, and live signal forwarding.
use crate::video_server::VideoServer;
use anyhow::{Context, Result};
use futures_util::StreamExt;
use hyperclix_ipc::{
    DAEMON_BUS_NAME, DAEMON_INTERFACE, DAEMON_OBJECT_PATH, DaemonClient, SessionSummary, process,
};
use serde::Serialize;
use std::{sync::Arc, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use zbus::Proxy;

#[derive(Clone, Serialize)]
struct LoginFinishedPayload {
    ok: bool,
    message: String,
}

#[derive(Clone, Serialize)]
struct ScreenConfigEventPayload {
    stream_id: String,
    config_json: String,
}

/// Connect to `hyperclixd`, auto-spawning the user daemon if not yet online.
pub(crate) async fn ensure_daemon() -> Result<DaemonClient> {
    let client = DaemonClient::connect().await?;
    if client.session_info().await.is_ok() {
        return Ok(client);
    }

    let bin = process::spawn_sibling("hyperclixd", &[])
        .context("failed to spawn hyperclixd daemon")?;
    tracing::info!("[ui] hyperclixd not online; spawned {}", bin.display());

    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(120)).await;
        if client.session_info().await.is_ok() {
            tracing::info!("[ui] hyperclixd is online");
            return Ok(client);
        }
    }
    anyhow::bail!("timed out waiting for hyperclixd to come online; check logs")
}

const STRING_SIGNAL_EVENTS: &[(&str, &str)] = &[
    ("SessionStateChanged", "daemon://session-state"),
    ("ClipboardContentReceived", "daemon://clipboard-content"),
    ("ClipboardHistoryUpdated", "daemon://clipboard-history"),
    ("TransferEvent", "daemon://transfer"),
    ("RelayEvent", "daemon://relay"),
    ("ErrorOccurred", "daemon://error"),
];

/// Forward every Session D-Bus signal from `hyperclixd` to the Tauri frontend,
/// invalidate cached `DaemonClient` + close streams if `hyperclixd` leaves the bus,
/// and apply real-time screen audio gain/mute updates directly in Rust.
pub(crate) fn spawn_signal_forwarder(
    app: AppHandle,
    client: DaemonClient,
    daemon_slot: Arc<tokio::sync::Mutex<Option<DaemonClient>>>,
    video: Arc<VideoServer>,
) {
    tauri::async_runtime::spawn(async move {
        loop {
            let proxy = match Proxy::new(
                client.connection(),
                DAEMON_BUS_NAME,
                DAEMON_OBJECT_PATH,
                DAEMON_INTERFACE,
            )
            .await
            {
                Ok(p) => p,
                Err(err) => {
                    tracing::warn!("[ui] D-Bus signal proxy error: {err:#}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            };

            let mut stream = match proxy.receive_all_signals().await {
                Ok(s) => s,
                Err(err) => {
                    tracing::warn!("[ui] receive_all_signals failed: {err:#}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            };
            let mut owner_stream = proxy.receive_owner_changed().await.ok();

            loop {
                tokio::select! {
                    owner = async {
                        match owner_stream.as_mut() {
                            Some(s) => s.next().await,
                            None => std::future::pending().await,
                        }
                    } => match owner {
                        Some(None) => {
                            tracing::warn!("[ui] hyperclixd left Session D-Bus; invalidating cached client");
                            *daemon_slot.lock().await = None;
                            video.close_all().await;
                            if let Ok(json) = serde_json::to_string(&SessionSummary::disconnected()) {
                                let _ = app.emit("daemon://session-state", json);
                            }
                        }
                        Some(Some(_)) => {}
                        None => break,
                    },
                    maybe_signal = stream.next() => {
                        let Some(signal) = maybe_signal else {
                            break;
                        };
                        dispatch_daemon_signal(&app, &video, &signal).await;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    });
}

async fn dispatch_daemon_signal(app: &AppHandle, video: &VideoServer, signal: &zbus::Message) {
    let header = signal.header();
    let Some(member) = header.member().map(|m| m.as_str()) else {
        return;
    };
    if let Some((_, event)) = STRING_SIGNAL_EVENTS.iter().find(|(name, _)| *name == member) {
        if let Ok(payload) = signal.body().deserialize::<String>() {
            let _ = app.emit(event, payload);
        }
        return;
    }
    match member {
        "LogsEmitted" => {
            if let Ok(json) = signal.body().deserialize::<String>()
                && let Ok(entries) = serde_json::from_str::<Vec<hyperclix_ipc::LogEntryDto>>(&json)
            {
                let _ = app.emit("log://entries", entries);
            }
        }
        "LoginFinished" => {
            if let Ok((ok, message)) = signal.body().deserialize::<(bool, String)>() {
                let _ = app.emit(
                    "daemon://login-finished",
                    LoginFinishedPayload { ok, message },
                );
            }
        }
        "ScreenAudioChanged" => {
            if let Ok((stream_id, focus_muted)) = signal.body().deserialize::<(String, bool)>() {
                video.set_focus_muted(&stream_id, focus_muted).await;
            }
        }
        "ScreenConfigChanged" => {
            if let Ok((stream_id, config_json)) = signal.body().deserialize::<(String, String)>() {
                let _ = app.emit(
                    "daemon://screen-config",
                    ScreenConfigEventPayload {
                        stream_id,
                        config_json,
                    },
                );
            }
        }
        "UiActionRequested" => {
            if let Ok(action) = signal.body().deserialize::<String>() {
                handle_ui_action(app, action).await;
            }
        }
        _ => {}
    }
}

async fn handle_ui_action(app: &AppHandle, action: String) {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
        let _ = app.emit("daemon://ui-action", action);
        return;
    }
    if let Some(win_cfg) = app.config().app.windows.first() {
        if action != "show"
            && let Some(state) = app.try_state::<crate::commands::UiState>()
        {
            *state.pending_ui_action.lock().await = Some(action);
        }
        if let Ok(win) =
            tauri::WebviewWindowBuilder::from_config(app, win_cfg).and_then(|b| b.build())
        {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
}
