//! Clipboard, file transfer, phone apps, and app relay commands.

use super::{PhoneAppUiDto, UiState, err_str};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use hyperclix_ipc::{ClipboardHistoryEntry, RelayOpenResult, RelayStateDto};
use tauri::State;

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
