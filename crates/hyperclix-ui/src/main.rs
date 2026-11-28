//! HyperClix Tauri 2 thin-client desktop application.
//!
//! Communicates exclusively with `hyperclixd` over Session D-Bus (`hyperclix-ipc`)
//! and plays live video/audio streams from `OwnedFd` via `hyperclix-media` + WebGL2.
mod commands;
mod config;
mod daemon;
mod keymap;
mod systemd;
mod video_server;
mod viewer;

use commands::UiState;
use hyperclix_ipc::DaemonClient;
use std::{
    fs::{self, File, OpenOptions},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::PathBuf,
    sync::{Arc, Mutex as StdMutex, atomic::AtomicBool},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;
use tracing_subscriber::{EnvFilter, Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt};

const UI_LOG_KEEP: usize = 10;

fn init_ui_logging() {
    let filter = EnvFilter::try_from_env("HYPERCLIX_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .unwrap_or_else(|_| EnvFilter::new("info"));
    let log_dir = config::logs_dir();
    let file_writer = (|| -> Option<StdMutex<File>> {
        fs::create_dir_all(&log_dir).ok()?;
        if let Ok(entries) = fs::read_dir(&log_dir) {
            let mut logs: Vec<_> = entries
                .filter_map(Result::ok)
                .filter_map(|e| {
                    let name = e.file_name();
                    let s = name.to_string_lossy();
                    if !s.starts_with("ui-") || !s.ends_with(".log") {
                        return None;
                    }
                    Some((e.metadata().ok()?.modified().ok()?, e.path()))
                })
                .collect();
            logs.sort_by_key(|(m, _)| *m);
            for (_, path) in logs.into_iter().rev().skip(UI_LOG_KEEP) {
                let _ = fs::remove_file(path);
            }
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|t| t.as_secs())
            .unwrap_or(0);
        let path = log_dir.join(format!("ui-{stamp}-{}.log", std::process::id()));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .mode(0o600)
            .open(path)
            .ok()?;
        Some(StdMutex::new(file))
    })();
    if let Some(writer) = file_writer {
        let file_layer = fmt::layer()
            .with_writer(writer)
            .with_ansi(false)
            .with_target(true);
        let console_layer = fmt::layer()
            .with_writer(std::io::stdout)
            .with_target(false)
            .with_filter(EnvFilter::new("warn"));
        let _ = tracing_subscriber::registry()
            .with(filter)
            .with(file_layer)
            .with(console_layer)
            .try_init();
    } else {
        let _ = fmt().with_env_filter(filter).try_init();
    }
}

fn parse_action_arg() -> Option<String> {
    std::env::args()
        .skip(1)
        .find_map(|arg| arg.strip_prefix("--action=").map(str::to_owned))
}

/// Hold an exclusive non-blocking flock on `$XDG_RUNTIME_DIR/hyperclix-ui.lock`
/// (or a UID-scoped `0o600` lock file when `XDG_RUNTIME_DIR` is unset).
/// Returns `None` if another UI instance is already running.
fn acquire_instance_lock() -> Option<File> {
    let lock_path = if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        PathBuf::from(runtime_dir).join("hyperclix-ui.lock")
    } else {
        let uid = unsafe { libc::geteuid() };
        std::env::temp_dir().join(format!("hyperclix-ui-{uid}.lock"))
    };
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(lock_path)
        .ok()?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 { Some(file) } else { None }
}

fn main() {
    let requested_action = parse_action_arg();
    let Some(_instance_lock) = acquire_instance_lock() else {
        // Another HyperClix UI window is already open: signal it via hyperclixd and exit fast.
        let action = requested_action.unwrap_or_else(|| "show".into());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if let Ok(rt) = rt {
            rt.block_on(async {
                if let Ok(client) = DaemonClient::connect().await {
                    let _ = client.trigger_ui_action(&action).await;
                }
            });
        }
        return;
    };

    init_ui_logging();
    let initial_config = config::load_config();
    let daemon_slot: Arc<Mutex<Option<DaemonClient>>> = Arc::new(Mutex::new(None));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            let daemon_cell = daemon_slot.clone();
            let startup_cfg = initial_config.clone();
            let startup_action = requested_action.filter(|a| a != "show");

            let video = tauri::async_runtime::block_on(video_server::VideoServer::start(
                daemon_cell.clone(),
            ))?;

            app.manage(UiState {
                app: handle.clone(),
                daemon: daemon_cell,
                daemon_init: Mutex::new(()),
                forwarder_started: AtomicBool::new(false),
                video,
                config: Mutex::new(initial_config),
                pending_ui_action: Mutex::new(startup_action),
            });

            // Connect/spawn hyperclixd once via UiState (serialized with frontend commands).
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<UiState>();
                match state.require_daemon().await {
                    Ok(client) => {
                        if !startup_cfg.received_dir.trim().is_empty() {
                            let _ = client
                                .set_received_dir(startup_cfg.received_dir.trim())
                                .await;
                        }
                    }
                    Err(err) => {
                        tracing::error!("[ui] failed to connect hyperclixd: {err}");
                        let _ = handle.emit("daemon://error", err);
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::is_debug_mode,
            commands::take_pending_ui_action,
            commands::get_config,
            commands::save_config,
            commands::reset_app_window_sizes,
            commands::get_autostart_status,
            commands::set_autostart_enabled,
            commands::app_version_info,
            commands::restart_user_daemon,
            commands::check_app_update,
            commands::check_environment,
            commands::get_logs_dir,
            commands::open_path_in_shell,
            commands::list_accounts,
            commands::account_info,
            commands::load_account,
            commands::register_account,
            commands::remove_account,
            commands::begin_qr_login,
            commands::cancel_qr_login,
            commands::list_interfaces,
            commands::list_wifi_interfaces,
            commands::scan_ble,
            commands::discover_lan,
            commands::session_info,
            commands::connect_lan,
            commands::connect_ble_to_lan,
            commands::connect_ble_to_p2p,
            commands::connect_ble_smart,
            commands::cancel_connect,
            commands::upgrade_to_p2p,
            commands::disconnect,
            commands::set_clipboard_enabled,
            commands::send_clipboard_text,
            commands::get_clipboard_history,
            commands::get_received_dir,
            commands::set_received_dir,
            commands::list_apps,
            commands::send_files,
            commands::cancel_transfer,
            commands::get_relay_state,
            commands::open_relay,
            commands::open_desktop_viewer,
            commands::attach_screen_viewer,
            commands::open_app_viewer,
            commands::open_camera_viewer,
            commands::get_viewer_bootstrap,
            commands::send_screen_mouse,
            commands::send_screen_key,
            commands::send_screen_text,
            commands::send_screen_nav,
            commands::set_screen_audio_active,
            commands::set_viewer_volume,
            commands::resize_app_screen,
            commands::fit_viewer_aspect,
            commands::drop_files_to_screen,
            commands::close_viewer,
        ])
        .run(tauri::generate_context!())
        .expect("运行 HyperClix Tauri 窗口失败");
}
