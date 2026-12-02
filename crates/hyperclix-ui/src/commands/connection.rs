//! Account management, device discovery, and session connection commands.

use super::{QrLoginUiInfo, UiState, err_str};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use hyperclix_ipc::{
    AccountSummary, BleDeviceDto, DaemonClient, DeviceEndpointDto, InterfaceDto, SessionSummary,
};
use tauri::State;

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

async fn finish_connect<F, Fut>(state: &UiState, connect: F) -> Result<SessionSummary, String>
where
    F: FnOnce(DaemonClient) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<SessionSummary>>,
{
    let client = state.require_daemon().await?;
    let summary = connect(client.clone()).await.map_err(err_str)?;
    apply_post_connect_defaults(state, &client).await;
    client.session_info().await.map_err(err_str).or(Ok(summary))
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
    finish_connect(&state, |client| async move {
        client
            .connect_lan(&local_ip, &peer_ip, port, &device_name, &wifi_iface)
            .await
    })
    .await
}

#[tauri::command]
pub(crate) async fn connect_ble_to_lan(
    state: State<'_, UiState>,
    ble_address: String,
    local_ip: String,
    device_name: String,
    wifi_iface: String,
) -> Result<SessionSummary, String> {
    finish_connect(&state, |client| async move {
        client
            .connect_ble_to_lan(&ble_address, &local_ip, &device_name, &wifi_iface)
            .await
    })
    .await
}

#[tauri::command]
pub(crate) async fn connect_ble_to_p2p(
    state: State<'_, UiState>,
    ble_address: String,
    wifi_iface: String,
    device_name: String,
) -> Result<SessionSummary, String> {
    finish_connect(&state, |client| async move {
        client
            .connect_ble_to_p2p(&ble_address, &wifi_iface, &device_name)
            .await
    })
    .await
}

#[tauri::command]
pub(crate) async fn connect_ble_smart(
    state: State<'_, UiState>,
    ble_address: String,
    local_ip: String,
    wifi_iface: String,
    device_name: String,
) -> Result<SessionSummary, String> {
    finish_connect(&state, |client| async move {
        client
            .connect_ble_smart(&ble_address, &local_ip, &wifi_iface, &device_name)
            .await
    })
    .await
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
