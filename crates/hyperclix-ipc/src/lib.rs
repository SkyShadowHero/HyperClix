//! Frozen `xyz.zeroform.HyperClix` D-Bus / App ID identifiers, IPC DTOs and Session D-Bus client.
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

mod client;
pub mod logging;
pub mod mac;
pub mod paths;
pub mod process;
pub use client::{DAEMON_RPC_CONTRACT, DaemonClient};

/// UI activation actions sent between tray / secondary UI instances / daemon.
pub mod actions {
    pub const SHOW: &str = "show";
    pub const OPEN_DESKTOP: &str = "open_desktop";
}

/// Media stream format hints passed from `hyperclixd` to `hyperclix-ui` / `hyperclix-media`.
pub mod stream_hints {
    pub const DESKTOP_TS: &str = "desktop.ts";
    pub const CAMERA_H264: &str = "camera.h264";
    pub const CAMERA_HEVC: &str = "camera.hevc";
}

/// Session D-Bus signal names emitted by `hyperclixd` on `DAEMON_INTERFACE`.
pub mod signals {
    pub const SESSION_STATE_CHANGED: &str = "SessionStateChanged";
    pub const LOGS_EMITTED: &str = "LogsEmitted";
    pub const LOGIN_FINISHED: &str = "LoginFinished";
    pub const CLIPBOARD_CONTENT_RECEIVED: &str = "ClipboardContentReceived";
    pub const CLIPBOARD_HISTORY_UPDATED: &str = "ClipboardHistoryUpdated";
    pub const UI_ACTION_REQUESTED: &str = "UiActionRequested";
    pub const TRANSFER_EVENT: &str = "TransferEvent";
    pub const RELAY_EVENT: &str = "RelayEvent";
    pub const SCREEN_AUDIO_CHANGED: &str = "ScreenAudioChanged";
    pub const SCREEN_CONFIG_CHANGED: &str = "ScreenConfigChanged";
    pub const ERROR_OCCURRED: &str = "ErrorOccurred";

    pub const ALL: &[&str] = &[
        SESSION_STATE_CHANGED,
        LOGS_EMITTED,
        LOGIN_FINISHED,
        CLIPBOARD_CONTENT_RECEIVED,
        CLIPBOARD_HISTORY_UPDATED,
        UI_ACTION_REQUESTED,
        TRANSFER_EVENT,
        RELAY_EVENT,
        SCREEN_AUDIO_CHANGED,
        SCREEN_CONFIG_CHANGED,
        ERROR_OCCURRED,
    ];
}

/// Tauri frontend event channel names emitted by `hyperclix-ui`.
pub mod events {
    pub const SESSION_STATE: &str = "daemon://session-state";
    pub const CLIPBOARD_CONTENT: &str = "daemon://clipboard-content";
    pub const CLIPBOARD_HISTORY: &str = "daemon://clipboard-history";
    pub const TRANSFER: &str = "daemon://transfer";
    pub const RELAY: &str = "daemon://relay";
    pub const ERROR: &str = "daemon://error";
    pub const LOGIN_FINISHED: &str = "daemon://login-finished";
    pub const SCREEN_CONFIG: &str = "daemon://screen-config";
    pub const UI_ACTION: &str = "daemon://ui-action";
    pub const CONFIG_UPDATED: &str = "config://updated";
    pub const LOG_ENTRIES: &str = "log://entries";
}

/// Freedesktop / GTK4 Application ID.
pub const APP_ID: &str = "xyz.zeroform.HyperClix";

/// Unprivileged `systemd --user` daemon (`hyperclixd`) Session D-Bus name.
pub const DAEMON_BUS_NAME: &str = "xyz.zeroform.HyperClix.Daemon";
/// Session D-Bus object path for `hyperclixd`.
pub const DAEMON_OBJECT_PATH: &str = "/xyz/zeroform/HyperClix/Daemon";
/// Session D-Bus interface name for `hyperclixd`.
pub const DAEMON_INTERFACE: &str = "xyz.zeroform.HyperClix.Daemon";

/// Sandboxed non-root P2P daemon (`hyperclix-p2pd`) System D-Bus name.
pub const P2P_BUS_NAME: &str = "xyz.zeroform.HyperClix.P2P";
/// System D-Bus object path for `hyperclix-p2pd`.
pub const P2P_OBJECT_PATH: &str = "/xyz/zeroform/HyperClix/P2P";
/// System D-Bus interface name for `hyperclix-p2pd`.
pub const P2P_INTERFACE: &str = "xyz.zeroform.HyperClix.P2P";
/// Polkit action checked by `hyperclix-p2pd` before creating an isolated `hcp2pN` interface.
pub const P2P_POLKIT_ACTION: &str = "xyz.zeroform.hyperclix.p2p.join";

/// Daemon-relevant subset of `~/.config/hyperclix/config.json`, shared across
/// `hyperclixd` and `hyperclix-ui` as a single source of truth.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonSettings {
    pub received_dir: String,
    pub received_flat: bool,
    pub notify_on_receive: bool,
    pub language: String,
}

impl Default for DaemonSettings {
    fn default() -> Self {
        Self {
            received_dir: String::new(),
            received_flat: true,
            notify_on_receive: true,
            language: "auto".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccountSummary {
    pub id: String,
    pub user_id: String,
    pub device_type: u32,
    pub profile: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub active: bool,
    pub directory: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionSummary {
    pub connected: bool,
    pub state: String,
    pub link_kind: Option<String>,
    pub local_ip: Option<Ipv4Addr>,
    pub peer_ip: Option<Ipv4Addr>,
    #[serde(default)]
    pub peer_port: Option<u16>,
    pub peer_name: String,
    pub clipboard_enabled: bool,
    pub relay_enabled: bool,
}

impl SessionSummary {
    pub fn disconnected() -> Self {
        Self {
            connected: false,
            state: "disconnected".into(),
            link_kind: None,
            local_ip: None,
            peer_ip: None,
            peer_port: None,
            peer_name: String::new(),
            clipboard_enabled: false,
            relay_enabled: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InterfaceDto {
    pub name: String,
    pub address: Ipv4Addr,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceEndpointDto {
    pub local_ip: Ipv4Addr,
    pub ip: Ipv4Addr,
    pub port: u16,
    pub name: String,
    pub device_type: Option<u32>,
    #[serde(default)]
    pub instance: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhoneAppDto {
    pub package: String,
    pub name: String,
    pub icon: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BleDeviceDto {
    pub address: String,
    pub address_type: String,
    pub name: String,
    pub rssi: Option<i16>,
    pub paired: bool,
    pub same_account: Option<bool>,
    pub device_type: u8,
    #[serde(default)]
    pub advertising_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScreenStreamMeta {
    pub stream_id: String,
    pub session_id: u64,
    pub screen_id: u32,
    pub width: u32,
    pub height: u32,
    pub real_width: u32,
    pub real_height: u32,
    pub landscape: bool,
    pub package: String,
    pub app_name: String,
    pub hint: String,
    pub focus_muted: bool,
    #[serde(default)]
    pub link_kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenConfigDto {
    pub session_id: u64,
    pub screen_id: u32,
    pub width: u32,
    pub height: u32,
    pub real_width: u32,
    pub real_height: u32,
    pub landscape: bool,
    pub app_name: String,
    pub configuration: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CameraStreamMeta {
    pub stream_id: String,
    pub camera_id: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub hint: String,
    #[serde(default)]
    pub link_kind: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScreenInputDto {
    Mouse {
        action: u32,
        state: u32,
        x: i32,
        y: i32,
        scroll: i32,
    },
    Key {
        code: u32,
        meta: u32,
        down: bool,
    },
    Text {
        text: String,
    },
    Back,
    Home,
    Recents,
    AudioActive {
        active: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QrLoginInfo {
    pub image_path: String,
    pub expires_in_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardFileDto {
    pub path: String,
    pub mime_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardContentDto {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub files: Vec<ClipboardFileDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardHistoryEntry {
    pub direction: String,
    pub timestamp_ms: u64,
    pub content: ClipboardContentDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvCheckDto {
    pub daemon_ok: bool,
    pub bluetooth_ok: bool,
    pub bluetooth_detail: String,
    pub wifi_interfaces: Vec<String>,
    pub max_managed_concurrent: u32,
    pub wifi_concurrent_p2p_ok: bool,
    pub wifi_concurrency_detail: String,
    pub p2p_available: bool,
    pub wayland_clipboard_ok: bool,
    pub wayland_clipboard_detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayKind {
    /// A normal Android application that can be opened as a Mirror app screen.
    Mirror,
    Browser,
    Office,
    Intent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayApp {
    pub package: String,
    pub name: String,
    pub description: String,
    pub icon: Vec<u8>,
    pub kind: RelayKind,
    pub is_relay: bool,
    pub hide_icon: bool,
    pub support_sub_screen: bool,
    pub support_handoff: bool,
    pub support_pin: bool,
    pub unregister: bool,
    pub start_time: i64,
    pub send_time: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayContent {
    Browser {
        url: String,
        url_type: u32,
        cookie_len: usize,
        targets: Vec<String>,
        package: String,
        session_id: u64,
    },
    Office {
        office_type: u32,
        url: String,
        path: String,
        size: u64,
        progress_page: u32,
        progress_range: u32,
        progress_string: String,
        package: String,
        session_id: u64,
    },
    Intent {
        uri: String,
        signature_len: usize,
        targets: Vec<String>,
        package: String,
        session_id: u64,
    },
}

impl RelayContent {
    pub fn package(&self) -> &str {
        match self {
            Self::Browser { package, .. }
            | Self::Office { package, .. }
            | Self::Intent { package, .. } => package,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayStateDto {
    pub enabled: bool,
    pub app: Option<RelayApp>,
    pub content: Option<RelayContent>,
    pub channel_id: Option<u32>,
    pub link_kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RelayEventDto {
    AppChanged { app: Option<RelayApp> },
    Content { content: RelayContent },
    MirrorRequested { session_id: u64 },
    AttachRequested { session_id: u64 },
    Closed { reason: String },
    Error { error: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RelayOpenResult {
    External { target: String },
    File { path: String },
    App { package: String, name: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntryDto {
    pub ts_ms: u64,
    pub level: String,
    pub source: String,
    pub target: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_dtos_round_trip_json() {
        let clip = ClipboardContentDto {
            text: Some("hello".into()),
            html: Some("<b>hello</b>".into()),
            files: vec![ClipboardFileDto {
                path: "/tmp/a.png".into(),
                mime_type: "image/png".into(),
            }],
        };
        let encoded = serde_json::to_string(&clip).unwrap();
        assert_eq!(
            serde_json::from_str::<ClipboardContentDto>(&encoded).unwrap(),
            clip
        );

        let relay_open = RelayOpenResult::App {
            package: "com.example.app".into(),
            name: "Example".into(),
        };
        let encoded = serde_json::to_string(&relay_open).unwrap();
        assert_eq!(
            serde_json::from_str::<RelayOpenResult>(&encoded).unwrap(),
            relay_open
        );

        let relay_event = RelayEventDto::AttachRequested { session_id: 42 };
        let encoded = serde_json::to_string(&relay_event).unwrap();
        assert_eq!(
            serde_json::from_str::<RelayEventDto>(&encoded).unwrap(),
            relay_event
        );
    }
}
