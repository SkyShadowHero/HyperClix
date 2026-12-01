//! Typed async Session D-Bus client for `hyperclixd` (`xyz.zeroform.HyperClix.Daemon`).
use crate::{
    AccountSummary, BleDeviceDto, CameraStreamMeta, ClipboardHistoryEntry, DAEMON_BUS_NAME,
    DAEMON_INTERFACE, DAEMON_OBJECT_PATH, DeviceEndpointDto, EnvCheckDto, InterfaceDto,
    LogEntryDto, PhoneAppDto, QrLoginInfo, RelayOpenResult, RelayStateDto, ScreenInputDto,
    ScreenStreamMeta, SessionSummary,
};
use anyhow::{Context, Result};
use std::os::unix::net::UnixStream;
use zbus::{Connection, Proxy, zvariant::OwnedFd};

/// Client handle connected to the user's `hyperclixd` daemon over Session D-Bus.
#[derive(Clone)]
pub struct DaemonClient {
    connection: Connection,
}

impl DaemonClient {
    pub async fn connect() -> Result<Self> {
        let connection = Connection::session()
            .await
            .context("failed to connect to Session D-Bus")?;
        Ok(Self { connection })
    }

    async fn proxy(&self) -> Result<Proxy<'_>> {
        Proxy::new(
            &self.connection,
            DAEMON_BUS_NAME,
            DAEMON_OBJECT_PATH,
            DAEMON_INTERFACE,
        )
        .await
        .context("failed to create hyperclixd D-Bus proxy")
    }

    async fn call_unit<B: serde::Serialize + zbus::zvariant::DynamicType>(
        &self,
        method: &str,
        body: &B,
    ) -> Result<()> {
        let (): () = self.proxy().await?.call(method, body).await?;
        Ok(())
    }

    pub async fn daemon_version(&self) -> Result<String> {
        Ok(self.proxy().await?.call("DaemonVersion", &()).await?)
    }

    pub async fn shutdown(&self) -> Result<()> {
        self.call_unit("Shutdown", &()).await
    }

    pub async fn get_recent_logs(&self) -> Result<Vec<LogEntryDto>> {
        let raw: String = self.proxy().await?.call("GetRecentLogs", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn get_log_level(&self) -> Result<String> {
        Ok(self.proxy().await?.call("GetLogLevel", &()).await?)
    }

    pub async fn set_log_level(&self, level: &str) -> Result<String> {
        Ok(self.proxy().await?.call("SetLogLevel", &(level,)).await?)
    }

    pub async fn list_accounts(&self) -> Result<Vec<AccountSummary>> {
        let raw: String = self.proxy().await?.call("ListAccounts", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn account_info(&self) -> Result<Option<AccountSummary>> {
        let raw: String = self.proxy().await?.call("AccountInfo", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn load_account(&self, id: &str) -> Result<AccountSummary> {
        let raw: String = self.proxy().await?.call("LoadAccount", &(id,)).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn register_account(&self, id: &str) -> Result<AccountSummary> {
        let raw: String = self.proxy().await?.call("RegisterAccount", &(id,)).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn remove_account(&self, id: &str) -> Result<()> {
        self.call_unit("RemoveAccount", &(id,)).await
    }

    pub async fn begin_qr_login(
        &self,
        profile: &str,
        region: &str,
        locale: &str,
    ) -> Result<QrLoginInfo> {
        let raw: String = self
            .proxy()
            .await?
            .call("BeginQrLogin", &(profile, region, locale))
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn cancel_qr_login(&self) -> Result<()> {
        self.call_unit("CancelQrLogin", &()).await
    }

    pub async fn list_interfaces(&self) -> Result<Vec<InterfaceDto>> {
        let raw: String = self.proxy().await?.call("ListInterfaces", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn list_wifi_interfaces(&self) -> Result<Vec<String>> {
        Ok(self.proxy().await?.call("ListWifiInterfaces", &()).await?)
    }

    pub async fn scan_ble(&self, timeout_secs: u64) -> Result<Vec<BleDeviceDto>> {
        let raw: String = self
            .proxy()
            .await?
            .call("ScanBle", &(timeout_secs,))
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn discover_lan(
        &self,
        local_ip: &str,
        timeout_secs: u64,
    ) -> Result<Vec<DeviceEndpointDto>> {
        let raw: String = self
            .proxy()
            .await?
            .call("DiscoverLan", &(local_ip, timeout_secs))
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn session_info(&self) -> Result<SessionSummary> {
        let raw: String = self.proxy().await?.call("SessionInfo", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn connect_lan(
        &self,
        local_ip: &str,
        peer_ip: &str,
        port: u16,
        device_name: &str,
        wifi_iface: &str,
    ) -> Result<SessionSummary> {
        let raw: String = self
            .proxy()
            .await?
            .call(
                "ConnectLan",
                &(local_ip, peer_ip, port, device_name, wifi_iface),
            )
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn connect_ble_to_lan(
        &self,
        ble_address: &str,
        local_ip: &str,
        device_name: &str,
        wifi_iface: &str,
    ) -> Result<SessionSummary> {
        let raw: String = self
            .proxy()
            .await?
            .call(
                "ConnectBleToLan",
                &(ble_address, local_ip, device_name, wifi_iface),
            )
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn connect_ble_to_p2p(
        &self,
        ble_address: &str,
        wifi_iface: &str,
        device_name: &str,
    ) -> Result<SessionSummary> {
        let raw: String = self
            .proxy()
            .await?
            .call("ConnectBleToP2p", &(ble_address, wifi_iface, device_name))
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn connect_ble_smart(
        &self,
        ble_address: &str,
        local_ip: &str,
        wifi_iface: &str,
        device_name: &str,
    ) -> Result<SessionSummary> {
        let raw: String = self
            .proxy()
            .await?
            .call(
                "ConnectBleSmart",
                &(ble_address, local_ip, wifi_iface, device_name),
            )
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn cancel_connect(&self) -> Result<()> {
        self.call_unit("CancelConnect", &()).await
    }

    pub async fn upgrade_to_p2p(&self, wifi_iface: &str) -> Result<SessionSummary> {
        let raw: String = self
            .proxy()
            .await?
            .call("UpgradeToP2p", &(wifi_iface,))
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn disconnect(&self) -> Result<()> {
        self.call_unit("Disconnect", &()).await
    }

    pub async fn set_clipboard_enabled(&self, enabled: bool) -> Result<()> {
        self.call_unit("SetClipboardEnabled", &(enabled,)).await
    }

    pub async fn send_clipboard_text(&self, text: &str) -> Result<()> {
        self.call_unit("SendClipboardText", &(text,)).await
    }

    pub async fn clipboard_history(&self) -> Result<Vec<ClipboardHistoryEntry>> {
        let raw: String = self.proxy().await?.call("GetClipboardHistory", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn check_environment(&self) -> Result<EnvCheckDto> {
        let raw: String = self.proxy().await?.call("CheckEnvironment", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn trigger_ui_action(&self, action: &str) -> Result<()> {
        self.call_unit("TriggerUiAction", &(action,)).await
    }

    pub async fn get_received_dir(&self) -> Result<String> {
        Ok(self.proxy().await?.call("GetReceivedDir", &()).await?)
    }

    pub async fn set_received_dir(&self, path: &str) -> Result<()> {
        self.call_unit("SetReceivedDir", &(path,)).await
    }

    pub async fn set_received_flat(&self, flat: bool) -> Result<()> {
        self.call_unit("SetReceivedFlat", &(flat,)).await
    }

    pub async fn set_notify_on_receive(&self, enabled: bool) -> Result<()> {
        self.call_unit("SetNotifyOnReceive", &(enabled,)).await
    }

    pub async fn list_apps(&self) -> Result<Vec<PhoneAppDto>> {
        let raw: String = self.proxy().await?.call("ListApps", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn send_files(&self, paths: Vec<String>) -> Result<String> {
        Ok(self.proxy().await?.call("SendFiles", &(paths,)).await?)
    }

    pub async fn cancel_transfer(&self, transfer_id: &str) -> Result<()> {
        self.call_unit("CancelTransfer", &(transfer_id,)).await
    }

    pub async fn set_relay_enabled(&self, enabled: bool) -> Result<()> {
        self.call_unit("SetRelayEnabled", &(enabled,)).await
    }

    pub async fn get_relay_state(&self) -> Result<RelayStateDto> {
        let raw: String = self.proxy().await?.call("GetRelayState", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn open_relay(&self) -> Result<RelayOpenResult> {
        let raw: String = self.proxy().await?.call("OpenRelay", &()).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Open phone desktop mirroring via `hyperclixd`, returning metadata and the
    /// raw MPEG-TS Unix stream fd transferred over SCM_RIGHTS.
    pub async fn open_desktop(&self) -> Result<(ScreenStreamMeta, UnixStream)> {
        let (meta_json, fd): (String, OwnedFd) =
            self.proxy().await?.call("OpenDesktop", &()).await?;
        let meta: ScreenStreamMeta = serde_json::from_str(&meta_json)?;
        let stream: UnixStream = std::os::fd::OwnedFd::from(fd).into();
        Ok((meta, stream))
    }

    /// Attach to a screen the phone opened (e.g. after `RelayEventDto::AttachRequested`).
    pub async fn attach_screen(&self) -> Result<(ScreenStreamMeta, UnixStream)> {
        let (meta_json, fd): (String, OwnedFd) =
            self.proxy().await?.call("AttachScreen", &()).await?;
        let meta: ScreenStreamMeta = serde_json::from_str(&meta_json)?;
        let stream: UnixStream = std::os::fd::OwnedFd::from(fd).into();
        Ok((meta, stream))
    }

    /// Open an independent phone app window (`width`/`height`/`density` = `None` uses phone native).
    pub async fn open_app(
        &self,
        package: &str,
        width: Option<u32>,
        height: Option<u32>,
        density: Option<u32>,
    ) -> Result<(ScreenStreamMeta, UnixStream)> {
        let (meta_json, fd): (String, OwnedFd) = self
            .proxy()
            .await?
            .call(
                "OpenApp",
                &(
                    package,
                    width.unwrap_or(0),
                    height.unwrap_or(0),
                    density.unwrap_or(0),
                ),
            )
            .await?;
        let meta: ScreenStreamMeta = serde_json::from_str(&meta_json)?;
        let stream: UnixStream = std::os::fd::OwnedFd::from(fd).into();
        Ok((meta, stream))
    }

    pub async fn send_screen_input(&self, stream_id: &str, input: &ScreenInputDto) -> Result<()> {
        let json = serde_json::to_string(input)?;
        self.call_unit("SendScreenInput", &(stream_id, json.as_str()))
            .await
    }

    pub async fn resize_app_screen(
        &self,
        stream_id: &str,
        width: u32,
        height: u32,
    ) -> Result<()> {
        self.call_unit("ResizeAppScreen", &(stream_id, width, height))
            .await
    }

    pub async fn drop_files_to_screen(
        &self,
        stream_id: &str,
        paths: Vec<String>,
        x: i32,
        y: i32,
    ) -> Result<()> {
        self.call_unit("DropFilesToScreen", &(stream_id, paths, x, y))
            .await
    }

    pub async fn request_screen_keyframe(&self, stream_id: &str) -> Result<()> {
        self.call_unit("RequestScreenKeyframe", &(stream_id,)).await
    }

    pub async fn close_screen(&self, stream_id: &str) -> Result<()> {
        self.call_unit("CloseScreen", &(stream_id,)).await
    }

    pub async fn open_camera(
        &self,
        camera_id: u32,
        width: u32,
        height: u32,
    ) -> Result<(CameraStreamMeta, UnixStream)> {
        let (meta_json, fd): (String, OwnedFd) = self
            .proxy()
            .await?
            .call("OpenCamera", &(camera_id, width, height))
            .await?;
        let meta: CameraStreamMeta = serde_json::from_str(&meta_json)?;
        let stream: UnixStream = std::os::fd::OwnedFd::from(fd).into();
        Ok((meta, stream))
    }

    pub async fn close_camera(&self, stream_id: &str) -> Result<()> {
        self.call_unit("CloseCamera", &(stream_id,)).await
    }

    pub async fn set_language(&self, language: &str) -> Result<()> {
        self.call_unit("SetLanguage", &(language,)).await
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }
}
