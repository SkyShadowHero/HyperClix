//! Clipboard, file transfer, phone apps, and app relay commands.

use super::{PhoneAppUiDto, UiState, daemon_cmd, err_str};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use hyperclix_ipc::{ClipboardHistoryEntry, RelayOpenResult, RelayStateDto};
use tauri::State;

daemon_cmd! {
    set_clipboard_enabled(enabled: bool) -> () => set_clipboard_enabled(enabled);
    send_clipboard_text(text: String) -> () => send_clipboard_text(&text);
    get_clipboard_history() -> Vec<ClipboardHistoryEntry> => clipboard_history();
    get_received_dir() -> String => get_received_dir();
    send_files(paths: Vec<String>) -> String => send_files(paths);
    cancel_transfer(transfer_id: String) -> () => cancel_transfer(&transfer_id);
    get_relay_state() -> RelayStateDto => get_relay_state();
    open_relay() -> RelayOpenResult => open_relay();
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
