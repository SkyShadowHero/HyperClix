//! Typed Tauri 2 commands bridging the React frontend to `hyperclixd` and `VideoServer`.

mod config;
mod connection;
mod features;
mod viewer;

pub(crate) use config::*;
pub(crate) use connection::*;
pub(crate) use features::*;
pub(crate) use viewer::*;

use crate::{config::AppConfig, daemon, video_server::VideoServer};
use hyperclix_ipc::{DaemonClient, EnvCheckDto};
use serde::Serialize;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::AppHandle;
use tokio::sync::Mutex;

pub(crate) struct UiState {
    pub app: AppHandle,
    pub daemon: Arc<Mutex<Option<DaemonClient>>>,
    pub daemon_init: Mutex<()>,
    pub forwarder_started: AtomicBool,
    pub video: Arc<VideoServer>,
    pub config: Mutex<AppConfig>,
    pub pending_ui_action: Mutex<Option<String>>,
}

impl UiState {
    /// Fast-path cached D-Bus client (zero round-trip on hot input paths); serializes initial
    /// daemon startup and guarantees the D-Bus signal forwarder is spawned once.
    pub(crate) async fn require_daemon(&self) -> Result<DaemonClient, String> {
        if let Some(client) = self.daemon.lock().await.clone() {
            return Ok(client);
        }
        let _init = self.daemon_init.lock().await;
        if let Some(client) = self.daemon.lock().await.clone() {
            return Ok(client);
        }
        let client = daemon::ensure_daemon().await.map_err(err_str)?;
        *self.daemon.lock().await = Some(client.clone());
        if !self.forwarder_started.swap(true, Ordering::AcqRel) {
            daemon::spawn_signal_forwarder(
                self.app.clone(),
                client.clone(),
                self.daemon.clone(),
                self.video.clone(),
            );
        }
        Ok(client)
    }
}

fn err_str(err: impl std::fmt::Display) -> String {
    format!("{err:#}")
}

macro_rules! daemon_cmd {
    (
        $($fn_name:ident ( $($arg:ident : $ty:ty),* $(,)? ) -> $ret:ty => $method:ident ( $($call_arg:expr),* $(,)? ) ;)*
    ) => {
        $(
            #[tauri::command]
            pub(crate) async fn $fn_name(
                state: tauri::State<'_, super::UiState>,
                $($arg: $ty),*
            ) -> Result<$ret, String> {
                state
                    .require_daemon()
                    .await?
                    .$method($($call_arg),*)
                    .await
                    .map_err(super::err_str)
            }
        )*
    };
}
use daemon_cmd;

const MIN_APP_SIDE: u32 = 320;
const MAX_APP_SIDE: u32 = 4096;

fn normalize_app_size(width: u32, height: u32) -> (u32, u32) {
    let w = (width.clamp(MIN_APP_SIDE, MAX_APP_SIDE) / 2) * 2;
    let h = (height.clamp(MIN_APP_SIDE, MAX_APP_SIDE) / 2) * 2;
    (w, h)
}

#[derive(Serialize)]
pub(crate) struct FullEnvCheck {
    pub daemon: EnvCheckDto,
    pub vaapi_ok: bool,
    pub vaapi_detail: String,
}

#[derive(Serialize)]
pub(crate) struct QrLoginUiInfo {
    pub image_data_url: String,
    pub expires_in_secs: u64,
}

#[derive(Serialize)]
pub(crate) struct PhoneAppUiDto {
    pub package: String,
    pub name: String,
    pub icon_data_url: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct AppVersionInfo {
    pub ui_version: String,
    pub daemon_version: Option<String>,
    pub version_mismatch: bool,
}

#[derive(Serialize)]
pub(crate) struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub has_update: bool,
    pub release_url: String,
    pub notes: String,
}
