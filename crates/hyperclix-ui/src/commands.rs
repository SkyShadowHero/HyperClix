//! Typed Tauri 2 commands bridging the React frontend to `hyperclixd` and `VideoServer`.
use crate::{
    config::{self, AppConfig},
    daemon, keymap, logging,
    systemd::{self, AutostartStatus},
    video_server::{VideoServer, ViewerBootstrap},
    viewer,
};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use hyperclix_ipc::{
    AccountSummary, BleDeviceDto, ClipboardHistoryEntry, DaemonClient, DeviceEndpointDto,
    EnvCheckDto, InterfaceDto, LogEntryDto, RelayOpenResult, RelayStateDto, ScreenInputDto,
    ScreenStreamMeta, SessionSummary,
};
use hyperclix_media::{MediaPlayer, PlaybackOptions};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Emitter, State};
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

const RELEASES_API_URL: &str = "https://api.github.com/repos/ZeroFormStudio/HyperClix/releases/latest";
const RELEASES_PAGE_URL: &str = "https://github.com/ZeroFormStudio/HyperClix/releases";

fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let clean = version.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

#[tauri::command]
pub(crate) fn is_debug_mode() -> bool {
    std::env::var("HYPERCLIX_LOG").ok().is_some_and(|v| {
        let lower = v.to_ascii_lowercase();
        lower.contains("debug") || lower.contains("trace")
    })
}

#[tauri::command]
pub(crate) async fn take_pending_ui_action(
    state: State<'_, UiState>,
) -> Result<Option<String>, String> {
    Ok(state.pending_ui_action.lock().await.take())
}

const MIN_APP_SIDE: u32 = 320;
const MAX_APP_SIDE: u32 = 4096;

fn normalize_app_size(width: u32, height: u32) -> (u32, u32) {
    let w = (width.clamp(MIN_APP_SIDE, MAX_APP_SIDE) / 2) * 2;
    let h = (height.clamp(MIN_APP_SIDE, MAX_APP_SIDE) / 2) * 2;
    (w, h)
}

#[tauri::command]
pub(crate) async fn reset_app_window_sizes(
    app: AppHandle,
    state: State<'_, UiState>,
) -> Result<AppConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.app_window_sizes.clear();
    config::save_config(&cfg).map_err(err_str)?;
    let updated = cfg.clone();
    drop(cfg);
    let _ = app.emit("config://updated", &updated);
    Ok(updated)
}

#[tauri::command]
pub(crate) async fn set_app_window_size(
    app: AppHandle,
    state: State<'_, UiState>,
    package: String,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<AppConfig, String> {
    let pkg = package.trim().to_owned();
    if pkg.is_empty() {
        return Err("package name is empty".into());
    }
    let mut cfg = state.config.lock().await;
    match (width, height) {
        (Some(w), Some(h)) => {
            cfg.app_window_sizes.insert(pkg, normalize_app_size(w, h));
        }
        _ => {
            cfg.app_window_sizes.remove(&pkg);
        }
    }
    config::save_config(&cfg).map_err(err_str)?;
    let updated = cfg.clone();
    drop(cfg);
    let _ = app.emit("config://updated", &updated);
    Ok(updated)
}

#[tauri::command]
pub(crate) async fn get_autostart_status() -> AutostartStatus {
    systemd::get_autostart_status().await
}

#[tauri::command]
pub(crate) async fn set_autostart_enabled(enabled: bool) -> Result<AutostartStatus, String> {
    systemd::set_autostart_enabled(enabled).await
}

#[tauri::command]
pub(crate) async fn app_version_info(state: State<'_, UiState>) -> Result<AppVersionInfo, String> {
    let ui_version = env!("CARGO_PKG_VERSION").to_owned();
    let daemon_version = match state.require_daemon().await {
        Ok(client) => client.daemon_version().await.ok(),
        Err(_) => None,
    };
    let version_mismatch = daemon_version.as_deref() != Some(ui_version.as_str());
    Ok(AppVersionInfo {
        ui_version,
        daemon_version,
        version_mismatch,
    })
}

#[tauri::command]
pub(crate) async fn restart_user_daemon(
    state: State<'_, UiState>,
) -> Result<AppVersionInfo, String> {
    if systemd::get_autostart_status().await.installed {
        systemd::restart_user_daemon().await?;
    } else if let Some(client) = state.daemon.lock().await.clone() {
        let _ = client.shutdown().await;
    }
    *state.daemon.lock().await = None;
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    app_version_info(state).await
}

#[tauri::command]
pub(crate) async fn check_app_update() -> Result<UpdateCheckResult, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_owned();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent(format!("HyperClix/{current_version}"))
        .build()
        .map_err(err_str)?;
    let resp = client
        .get(RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(err_str)?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(UpdateCheckResult {
            current_version,
            latest_version: None,
            has_update: false,
            release_url: RELEASES_PAGE_URL.to_owned(),
            notes: String::new(),
        });
    }
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let body: serde_json::Value = resp.json().await.map_err(err_str)?;
    let tag = body["tag_name"].as_str().unwrap_or_default().trim();
    let latest_version = (!tag.is_empty()).then(|| tag.trim_start_matches(['v', 'V']).to_owned());
    let has_update = latest_version
        .as_deref()
        .is_some_and(|latest| is_newer_version(&current_version, latest));
    let release_url = body["html_url"]
        .as_str()
        .filter(|u| u.starts_with("https://"))
        .unwrap_or(RELEASES_PAGE_URL)
        .to_owned();
    let notes = body["body"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(600)
        .collect();
    Ok(UpdateCheckResult {
        current_version,
        latest_version,
        has_update,
        release_url,
        notes,
    })
}

#[tauri::command]
pub(crate) async fn get_config(state: State<'_, UiState>) -> Result<AppConfig, String> {
    Ok(state.config.lock().await.clone())
}

#[tauri::command]
pub(crate) async fn save_config(
    app: AppHandle,
    state: State<'_, UiState>,
    mut cfg: AppConfig,
) -> Result<AppConfig, String> {
    let (prev_dir, prev_flat, prev_notify, prev_lang) = {
        let guard = state.config.lock().await;
        (
            guard.received_dir.clone(),
            guard.received_flat,
            guard.notify_on_receive,
            guard.language.clone(),
        )
    };
    let next_dir = cfg.received_dir.trim().to_owned();
    if next_dir != prev_dir.trim() {
        // Validate and apply received_dir with hyperclixd BEFORE committing to disk
        // (empty string resets hyperclixd back to its default XDG received directory).
        let client = state.require_daemon().await?;
        client.set_received_dir(&next_dir).await.map_err(err_str)?;
        cfg.received_dir = next_dir;
    }
    if cfg.received_flat != prev_flat {
        let client = state.require_daemon().await?;
        client
            .set_received_flat(cfg.received_flat)
            .await
            .map_err(err_str)?;
    }
    if cfg.notify_on_receive != prev_notify {
        let client = state.require_daemon().await?;
        client
            .set_notify_on_receive(cfg.notify_on_receive)
            .await
            .map_err(err_str)?;
    }
    let next_lang = cfg.language.trim().to_owned();
    {
        let mut guard = state.config.lock().await;
        // Preserve app window dimensions recorded by viewer windows unless reset explicitly.
        if cfg.app_window_sizes.is_empty() && !guard.app_window_sizes.is_empty() {
            cfg.app_window_sizes = guard.app_window_sizes.clone();
        } else {
            for (k, v) in &guard.app_window_sizes {
                cfg.app_window_sizes.entry(k.clone()).or_insert(*v);
            }
        }
        cfg.eula_accepted = cfg.eula_accepted || guard.eula_accepted;
        cfg.viewer_volume_bp = if cfg.viewer_volume_bp == 0 {
            guard.viewer_volume_bp
        } else {
            cfg.viewer_volume_bp.clamp(1000, 10000)
        };
        config::save_config(&cfg).map_err(err_str)?;
        *guard = cfg.clone();
    }
    if next_lang != prev_lang.trim()
        && let Ok(client) = state.require_daemon().await
    {
        let _ = client.set_language(&next_lang).await;
    }
    let _ = app.emit("config://updated", &cfg);
    Ok(cfg)
}

#[tauri::command]
pub(crate) async fn check_environment(state: State<'_, UiState>) -> Result<FullEnvCheck, String> {
    let client = state.require_daemon().await?;
    let daemon = client.check_environment().await.map_err(err_str)?;
    let vaapi = tokio::task::spawn_blocking(hyperclix_media::probe_vaapi)
        .await
        .ok()
        .flatten();
    Ok(FullEnvCheck {
        daemon,
        vaapi_ok: vaapi.is_some(),
        vaapi_detail: vaapi.unwrap_or_default(),
    })
}

#[tauri::command]
pub(crate) async fn get_logs_dir() -> String {
    config::logs_dir().display().to_string()
}

#[tauri::command]
pub(crate) async fn get_recent_logs(state: State<'_, UiState>) -> Result<Vec<LogEntryDto>, String> {
    let mut entries = logging::recent_entries();
    if let Ok(client) = state.require_daemon().await
        && let Ok(daemon_logs) = client.get_recent_logs().await
    {
        entries.extend(daemon_logs);
    }
    entries.sort_by_key(|e| e.ts_ms);
    Ok(entries)
}

#[tauri::command]
pub(crate) async fn get_log_level(state: State<'_, UiState>) -> Result<String, String> {
    if let Ok(client) = state.require_daemon().await
        && let Ok(level) = client.get_log_level().await
    {
        return Ok(level);
    }
    Ok(logging::current_level())
}

#[tauri::command]
pub(crate) async fn set_log_level(
    state: State<'_, UiState>,
    level: String,
) -> Result<String, String> {
    let applied = logging::set_level(&level)?;
    if let Ok(client) = state.require_daemon().await {
        client.set_log_level(&applied).await.map_err(err_str)?;
    }
    Ok(applied)
}

#[tauri::command]
pub(crate) async fn open_path_in_shell(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("path is empty".into());
    }
    let _ = tokio::fs::create_dir_all(trimmed).await;
    tauri_plugin_opener::open_path(trimmed, None::<&str>).map_err(err_str)
}

#[tauri::command]
pub(crate) async fn list_accounts(
    state: State<'_, UiState>,
) -> Result<Vec<AccountSummary>, String> {
    state
        .require_daemon()
        .await?
        .list_accounts()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn account_info(
    state: State<'_, UiState>,
) -> Result<Option<AccountSummary>, String> {
    state
        .require_daemon()
        .await?
        .account_info()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn load_account(
    state: State<'_, UiState>,
    id: String,
) -> Result<AccountSummary, String> {
    state
        .require_daemon()
        .await?
        .load_account(&id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn register_account(
    state: State<'_, UiState>,
    id: String,
) -> Result<AccountSummary, String> {
    state
        .require_daemon()
        .await?
        .register_account(&id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn remove_account(state: State<'_, UiState>, id: String) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .remove_account(&id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn begin_qr_login(
    state: State<'_, UiState>,
    profile: String,
    region: Option<String>,
    locale: Option<String>,
) -> Result<QrLoginUiInfo, String> {
    let region = region.as_deref().unwrap_or("cn");
    let locale = locale.as_deref().unwrap_or("en_US");
    let info = state
        .require_daemon()
        .await?
        .begin_qr_login(&profile, region, locale)
        .await
        .map_err(err_str)?;
    let bytes = tokio::fs::read(&info.image_path)
        .await
        .map_err(|e| format!("failed to read QR image: {e}"))?;
    let image_data_url = format!("data:image/png;base64,{}", BASE64.encode(bytes));
    Ok(QrLoginUiInfo {
        image_data_url,
        expires_in_secs: info.expires_in_secs,
    })
}

#[tauri::command]
pub(crate) async fn cancel_qr_login(state: State<'_, UiState>) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .cancel_qr_login()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn list_interfaces(
    state: State<'_, UiState>,
) -> Result<Vec<InterfaceDto>, String> {
    state
        .require_daemon()
        .await?
        .list_interfaces()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn list_wifi_interfaces(state: State<'_, UiState>) -> Result<Vec<String>, String> {
    state
        .require_daemon()
        .await?
        .list_wifi_interfaces()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn scan_ble(
    state: State<'_, UiState>,
    timeout_secs: u64,
) -> Result<Vec<BleDeviceDto>, String> {
    state
        .require_daemon()
        .await?
        .scan_ble(timeout_secs)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn discover_lan(
    state: State<'_, UiState>,
    local_ip: String,
    timeout_secs: u64,
) -> Result<Vec<DeviceEndpointDto>, String> {
    state
        .require_daemon()
        .await?
        .discover_lan(&local_ip, timeout_secs)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn session_info(state: State<'_, UiState>) -> Result<SessionSummary, String> {
    state
        .require_daemon()
        .await?
        .session_info()
        .await
        .map_err(err_str)
}

async fn apply_post_connect_defaults(state: &UiState, client: &DaemonClient) {
    let cfg = state.config.lock().await.clone();
    if cfg.auto_enable_relay {
        let _ = client.set_relay_enabled(true).await;
    }
    if cfg.auto_enable_clipboard {
        let _ = client.set_clipboard_enabled(true).await;
    }
}

#[tauri::command]
pub(crate) async fn connect_lan(
    state: State<'_, UiState>,
    local_ip: String,
    peer_ip: String,
    port: u16,
    device_name: String,
    wifi_iface: String,
) -> Result<SessionSummary, String> {
    let client = state.require_daemon().await?;
    let summary = client
        .connect_lan(&local_ip, &peer_ip, port, &device_name, &wifi_iface)
        .await
        .map_err(err_str)?;
    apply_post_connect_defaults(&state, &client).await;
    client.session_info().await.map_err(err_str).or(Ok(summary))
}

#[tauri::command]
pub(crate) async fn connect_ble_to_lan(
    state: State<'_, UiState>,
    ble_address: String,
    local_ip: String,
    device_name: String,
    wifi_iface: String,
) -> Result<SessionSummary, String> {
    let client = state.require_daemon().await?;
    let summary = client
        .connect_ble_to_lan(&ble_address, &local_ip, &device_name, &wifi_iface)
        .await
        .map_err(err_str)?;
    apply_post_connect_defaults(&state, &client).await;
    client.session_info().await.map_err(err_str).or(Ok(summary))
}

#[tauri::command]
pub(crate) async fn connect_ble_to_p2p(
    state: State<'_, UiState>,
    ble_address: String,
    wifi_iface: String,
    device_name: String,
) -> Result<SessionSummary, String> {
    let client = state.require_daemon().await?;
    let summary = client
        .connect_ble_to_p2p(&ble_address, &wifi_iface, &device_name)
        .await
        .map_err(err_str)?;
    apply_post_connect_defaults(&state, &client).await;
    client.session_info().await.map_err(err_str).or(Ok(summary))
}

#[tauri::command]
pub(crate) async fn connect_ble_smart(
    state: State<'_, UiState>,
    ble_address: String,
    local_ip: String,
    wifi_iface: String,
    device_name: String,
) -> Result<SessionSummary, String> {
    let client = state.require_daemon().await?;
    let summary = client
        .connect_ble_smart(&ble_address, &local_ip, &wifi_iface, &device_name)
        .await
        .map_err(err_str)?;
    apply_post_connect_defaults(&state, &client).await;
    client.session_info().await.map_err(err_str).or(Ok(summary))
}

#[tauri::command]
pub(crate) async fn cancel_connect(state: State<'_, UiState>) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .cancel_connect()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn upgrade_to_p2p(
    state: State<'_, UiState>,
    wifi_iface: String,
) -> Result<SessionSummary, String> {
    state
        .require_daemon()
        .await?
        .upgrade_to_p2p(&wifi_iface)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn disconnect(state: State<'_, UiState>) -> Result<(), String> {
    state.video.close_all().await;
    state
        .require_daemon()
        .await?
        .disconnect()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn set_clipboard_enabled(
    state: State<'_, UiState>,
    enabled: bool,
) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .set_clipboard_enabled(enabled)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn send_clipboard_text(
    state: State<'_, UiState>,
    text: String,
) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .send_clipboard_text(&text)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn get_clipboard_history(
    state: State<'_, UiState>,
) -> Result<Vec<ClipboardHistoryEntry>, String> {
    state
        .require_daemon()
        .await?
        .clipboard_history()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn get_received_dir(state: State<'_, UiState>) -> Result<String, String> {
    state
        .require_daemon()
        .await?
        .get_received_dir()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn set_received_dir(
    state: State<'_, UiState>,
    path: String,
) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .set_received_dir(&path)
        .await
        .map_err(err_str)?;
    let mut cfg = state.config.lock().await;
    cfg.received_dir = path;
    let _ = config::save_config(&cfg);
    Ok(())
}

#[tauri::command]
pub(crate) async fn list_apps(state: State<'_, UiState>) -> Result<Vec<PhoneAppUiDto>, String> {
    let apps = state
        .require_daemon()
        .await?
        .list_apps()
        .await
        .map_err(err_str)?;
    Ok(apps
        .into_iter()
        .map(|a| PhoneAppUiDto {
            package: a.package,
            name: a.name,
            icon_data_url: (!a.icon.is_empty())
                .then(|| format!("data:image/png;base64,{}", BASE64.encode(a.icon))),
        })
        .collect())
}

#[tauri::command]
pub(crate) async fn send_files(
    state: State<'_, UiState>,
    paths: Vec<String>,
) -> Result<String, String> {
    state
        .require_daemon()
        .await?
        .send_files(paths)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn cancel_transfer(
    state: State<'_, UiState>,
    transfer_id: String,
) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .cancel_transfer(&transfer_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn get_relay_state(state: State<'_, UiState>) -> Result<RelayStateDto, String> {
    state
        .require_daemon()
        .await?
        .get_relay_state()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn open_relay(state: State<'_, UiState>) -> Result<RelayOpenResult, String> {
    state
        .require_daemon()
        .await?
        .open_relay()
        .await
        .map_err(err_str)
}

async fn launch_screen_viewer(
    app: &AppHandle,
    state: &UiState,
    meta: ScreenStreamMeta,
    stream: std::os::unix::net::UnixStream,
    fallback_title: &str,
) -> Result<ViewerBootstrap, String> {
    let cfg = state.config.lock().await.clone();
    let player = MediaPlayer::play_fd(
        stream,
        "desktop.ts",
        PlaybackOptions {
            audio: cfg.audio_enabled,
            audio_device: cfg.audio_device,
            v4l2_device: None,
            hw_decode: cfg.hw_decode_enabled,
        },
    );
    let title = if meta.app_name.is_empty() {
        fallback_title.to_owned()
    } else {
        meta.app_name.clone()
    };
    let (w, h) =
        viewer::preferred_screen_dims(meta.width, meta.height, meta.real_width, meta.real_height);
    let bootstrap = state.video.register_screen(meta, player).await;
    viewer::launch_viewer_window(app, state.video.clone(), bootstrap, &title, w, h).await
}

#[tauri::command]
pub(crate) async fn open_desktop_viewer(
    app: AppHandle,
    state: State<'_, UiState>,
) -> Result<ViewerBootstrap, String> {
    let (meta, stream) = state
        .require_daemon()
        .await?
        .open_desktop()
        .await
        .map_err(err_str)?;
    launch_screen_viewer(&app, &state, meta, stream, "Phone Desktop").await
}

#[tauri::command]
pub(crate) async fn attach_screen_viewer(
    app: AppHandle,
    state: State<'_, UiState>,
) -> Result<ViewerBootstrap, String> {
    let (meta, stream) = state
        .require_daemon()
        .await?
        .attach_screen()
        .await
        .map_err(err_str)?;
    launch_screen_viewer(&app, &state, meta, stream, "Phone App").await
}

#[tauri::command]
pub(crate) async fn open_app_viewer(
    app: AppHandle,
    state: State<'_, UiState>,
    package: String,
) -> Result<ViewerBootstrap, String> {
    let saved_size = state
        .config
        .lock()
        .await
        .app_window_sizes
        .get(&package)
        .copied();
    let (w, h) = saved_size.map_or((None, None), |(w, h)| (Some(w), Some(h)));
    let (meta, stream) = state
        .require_daemon()
        .await?
        .open_app(&package, w, h, None)
        .await
        .map_err(err_str)?;
    launch_screen_viewer(&app, &state, meta, stream, &package).await
}

#[tauri::command]
pub(crate) async fn open_camera_viewer(
    app: AppHandle,
    state: State<'_, UiState>,
    camera_id: u32,
    width: u32,
    height: u32,
    use_v4l2: bool,
    v4l2_path: String,
) -> Result<ViewerBootstrap, String> {
    let client = state.require_daemon().await?;
    let (meta, stream) = client
        .open_camera(camera_id, width, height)
        .await
        .map_err(err_str)?;
    let hint: &'static str = if meta.hint == "camera.hevc" {
        "camera.hevc"
    } else {
        "camera.h264"
    };
    let v4l2_device =
        (use_v4l2 && !v4l2_path.trim().is_empty()).then(|| PathBuf::from(v4l2_path.trim()));
    let hw_decode = state.config.lock().await.hw_decode_enabled;
    let player = MediaPlayer::play_fd(
        stream,
        hint,
        PlaybackOptions {
            audio: false,
            audio_device: "auto".into(),
            v4l2_device,
            hw_decode,
        },
    );
    let (w, h) = (meta.width, meta.height);
    let bootstrap = state.video.register_camera(meta, player).await;
    viewer::launch_viewer_window(&app, state.video.clone(), bootstrap, "Phone Camera", w, h).await
}

#[tauri::command]
pub(crate) async fn get_viewer_bootstrap(
    state: State<'_, UiState>,
    stream_id: String,
) -> Result<ViewerBootstrap, String> {
    state
        .video
        .get_bootstrap(&stream_id)
        .await
        .ok_or_else(|| "screen stream closed".into())
}

#[tauri::command]
pub(crate) async fn send_screen_mouse(
    state: State<'_, UiState>,
    stream_id: String,
    action: u32,
    button_state: u32,
    x: i32,
    y: i32,
    scroll: i32,
) -> Result<(), String> {
    let client = state.require_daemon().await?;
    client
        .send_screen_input(
            &stream_id,
            &ScreenInputDto::Mouse {
                action,
                state: button_state,
                x,
                y,
                scroll,
            },
        )
        .await
        .map_err(err_str)
}

#[derive(serde::Deserialize)]
pub(crate) struct ScreenKeyInput {
    pub stream_id: String,
    pub code: String,
    pub down: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

#[tauri::command]
pub(crate) async fn send_screen_key(
    state: State<'_, UiState>,
    input: ScreenKeyInput,
) -> Result<(), String> {
    let Some(android_code) = keymap::dom_code_to_android_key(&input.code) else {
        return Ok(());
    };
    let meta_flags = keymap::android_meta(input.shift, input.ctrl, input.alt, input.meta);
    let client = state.require_daemon().await?;
    client
        .send_screen_input(
            &input.stream_id,
            &ScreenInputDto::Key {
                code: android_code,
                meta: meta_flags,
                down: input.down,
            },
        )
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn send_screen_text(
    state: State<'_, UiState>,
    stream_id: String,
    text: String,
) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    let client = state.require_daemon().await?;
    client
        .send_screen_input(&stream_id, &ScreenInputDto::Text { text })
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn send_screen_nav(
    state: State<'_, UiState>,
    stream_id: String,
    action: String,
) -> Result<(), String> {
    let dto = match action.as_str() {
        "back" => ScreenInputDto::Back,
        "home" => ScreenInputDto::Home,
        "recents" => ScreenInputDto::Recents,
        _ => return Err("unknown navigation action".into()),
    };
    state
        .require_daemon()
        .await?
        .send_screen_input(&stream_id, &dto)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn set_screen_audio_active(
    state: State<'_, UiState>,
    stream_id: String,
    active: bool,
) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .send_screen_input(&stream_id, &ScreenInputDto::AudioActive { active })
        .await
        .map_err(err_str)
}

/// Adjust software playback gain locally (`0..=10000`, `0` = muted); never syncs to phone.
#[tauri::command]
pub(crate) async fn set_viewer_volume(
    state: State<'_, UiState>,
    stream_id: String,
    basis_points: u32,
) -> Result<u32, String> {
    let clamped = state.video.set_volume(&stream_id, basis_points).await;
    if clamped > 0 {
        let mut cfg = state.config.lock().await;
        if cfg.viewer_volume_bp != clamped {
            cfg.viewer_volume_bp = clamped;
            let _ = config::save_config(&cfg);
        }
    }
    Ok(clamped)
}

/// Resize a standalone app virtual display without changing phone-native DPI.
#[tauri::command]
pub(crate) async fn resize_app_screen(
    app: AppHandle,
    state: State<'_, UiState>,
    stream_id: String,
    package: String,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let (w, h) = normalize_app_size(width, height);
    state
        .require_daemon()
        .await?
        .resize_app_screen(&stream_id, w, h)
        .await
        .map_err(err_str)?;
    if !package.is_empty() {
        let updated = {
            let mut cfg = state.config.lock().await;
            if cfg.app_window_sizes.get(&package) != Some(&(w, h)) {
                cfg.app_window_sizes.insert(package, (w, h));
                let _ = config::save_config(&cfg);
                Some(cfg.clone())
            } else {
                None
            }
        };
        if let Some(cfg) = updated {
            let _ = app.emit("config://updated", &cfg);
        }
    }
    Ok(())
}

/// Adjust viewer window logical size smoothly to match actual video aspect ratio.
#[tauri::command]
pub(crate) async fn fit_viewer_aspect(
    app: AppHandle,
    stream_id: String,
    width: u32,
    height: u32,
    anchor: Option<String>,
) -> Result<(), String> {
    viewer::fit_window_aspect(&app, &stream_id, width, height, anchor.as_deref());
    Ok(())
}

#[tauri::command]
pub(crate) async fn drop_files_to_screen(
    state: State<'_, UiState>,
    stream_id: String,
    paths: Vec<String>,
    x: i32,
    y: i32,
) -> Result<(), String> {
    state
        .require_daemon()
        .await?
        .drop_files_to_screen(&stream_id, paths, x, y)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn close_viewer(
    state: State<'_, UiState>,
    stream_id: String,
) -> Result<(), String> {
    state.video.close_stream(&stream_id).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_newer_version;

    #[test]
    fn compares_semver_versions_accurately() {
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.2.0", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
        assert!(!is_newer_version("0.1.0", "invalid"));
    }
}
