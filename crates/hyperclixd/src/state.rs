//! Daemon state and session lifecycle management.
use crate::{
    clipboard_bridge::ClipboardBridge, i18n, notify::Notifier, tray::HyperClixTray,
};
use hyperclix_core::{
    Account, Session, SessionEvent,
    camera::CameraPreview,
    clipboard::Clipboard,
    desktop::Screen,
    mishare::{MiShare, TransferEvent, TransferTask},
    paths,
    proximity::{BleDevice, NearbyOptions, NearbyScanner},
    relay::{RelayEvent, RelayMonitor},
};
use hyperclix_ipc::{
    ClipboardHistoryEntry, DAEMON_OBJECT_PATH, LogEntryDto, RelayEventDto, SessionSummary,
};
use hyperclix_media::WfdBridge;
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};
use tokio::{
    sync::{Mutex, watch},
    task::AbortHandle,
};
use zbus::{Connection, object_server::SignalEmitter};

const MAX_CLIPBOARD_HISTORY: usize = 30;

pub(crate) struct ActiveScreen {
    pub screen: Screen,
    pub bridge: Option<WfdBridge>,
    pub audio_task: AbortHandle,
    pub watcher_task: AbortHandle,
}

pub(crate) struct ActiveCamera {
    pub preview: Arc<CameraPreview>,
    pub bridge: Option<WfdBridge>,
    pub watcher_task: AbortHandle,
}

pub(crate) struct DaemonState {
    pub account: Option<Account>,
    pub ble_cache: BTreeMap<String, BleDevice>,
    pub session: Option<Session>,
    pub session_id: u64,
    pub connect_cancel: Option<watch::Sender<bool>>,
    pub connect_seq: u64,
    pub device_name: String,
    pub receive: watch::Sender<ReceiveSettings>,
    pub notify_on_receive: bool,
    pub language: String,
    pub shutdown_tx: watch::Sender<bool>,
    pub tray: Option<ksni::Handle<HyperClixTray>>,
    pub notifier: Option<Notifier>,
    pub clipboard: Option<Clipboard>,
    pub clipboard_bridge: Option<ClipboardBridge>,
    pub clipboard_history: VecDeque<ClipboardHistoryEntry>,
    pub relay: Option<RelayMonitor>,
    pub relay_task: Option<(AbortHandle, Arc<()>)>,
    pub receiver_stop: Option<watch::Sender<bool>>,
    pub session_watcher: Option<AbortHandle>,
    pub login_gen: u64,
    pub login_task: Option<AbortHandle>,
    pub login_staging: Option<PathBuf>,
    pub transfers: BTreeMap<String, TransferTask>,
    pub screens: BTreeMap<String, ActiveScreen>,
    pub closing_screens: BTreeMap<String, watch::Receiver<bool>>,
    pub cameras: BTreeMap<String, ActiveCamera>,
    pub log_buffer: Arc<StdMutex<VecDeque<LogEntryDto>>>,
}

pub(crate) struct SessionResources {
    pub session: Option<Session>,
    pub clipboard: Option<Clipboard>,
    pub clipboard_bridge: Option<ClipboardBridge>,
    pub relay: Option<RelayMonitor>,
    pub screens: BTreeMap<String, ActiveScreen>,
    pub cameras: BTreeMap<String, ActiveCamera>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReceiveSettings {
    pub dir: PathBuf,
    pub flat: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiConfigSnapshot {
    pub received_dir: Option<PathBuf>,
    pub received_flat: bool,
    pub notify_on_receive: bool,
    pub language: String,
}

impl Default for UiConfigSnapshot {
    fn default() -> Self {
        Self {
            received_dir: None,
            received_flat: true,
            notify_on_receive: true,
            language: "auto".to_owned(),
        }
    }
}

pub(crate) fn ui_config_path() -> Option<PathBuf> {
    if let Some(dirs) = directories::ProjectDirs::from("xyz", "zeroform", "hyperclix") {
        return Some(dirs.config_dir().join("config.json"));
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".config/hyperclix/config.json"))
}

pub(crate) fn load_ui_config_from(path: &std::path::Path) -> UiConfigSnapshot {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return UiConfigSnapshot::default();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return UiConfigSnapshot::default();
    };
    let received_dir = value
        .get("received_dir")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|dir| match paths::expand_user_path(dir) {
            Ok(expanded) => Some(expanded),
            Err(err) => {
                tracing::warn!(
                    "[hyperclixd] ignoring invalid received_dir `{dir}` in config: {err:#}"
                );
                None
            }
        });
    let received_flat = value
        .get("received_flat")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let notify_on_receive = value
        .get("notify_on_receive")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let language = value
        .get("language")
        .and_then(|v| v.as_str())
        .unwrap_or("auto")
        .to_owned();
    UiConfigSnapshot {
        received_dir,
        received_flat,
        notify_on_receive,
        language,
    }
}

impl DaemonState {
    pub(crate) fn new(account: Option<Account>) -> (Self, watch::Receiver<bool>) {
        let cfg = ui_config_path()
            .as_deref()
            .map(load_ui_config_from)
            .unwrap_or_default();
        let (receive, _) = watch::channel(ReceiveSettings {
            dir: cfg.received_dir.unwrap_or_else(paths::received_dir),
            flat: cfg.received_flat,
        });
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        (
            Self {
                account,
                ble_cache: BTreeMap::new(),
                session: None,
                session_id: 0,
                connect_cancel: None,
                connect_seq: 0,
                device_name: String::new(),
                receive,
                notify_on_receive: cfg.notify_on_receive,
                language: i18n::resolve_locale(&cfg.language),
                shutdown_tx,
                tray: None,
                notifier: None,
                clipboard: None,
                clipboard_bridge: None,
                clipboard_history: VecDeque::new(),
                relay: None,
                relay_task: None,
                receiver_stop: None,
                session_watcher: None,
                login_gen: 0,
                login_task: None,
                login_staging: None,
                transfers: BTreeMap::new(),
                screens: BTreeMap::new(),
                closing_screens: BTreeMap::new(),
                cameras: BTreeMap::new(),
                log_buffer: Arc::new(StdMutex::new(VecDeque::new())),
            },
            shutdown_rx,
        )
    }

    /// Atomically detach all active session resources if `expected_id` is `None`
    /// or matches `self.session_id`. Returns `None` without mutating state when a
    /// stale `expected_id` does not match the current session generation.
    pub(crate) fn take_session_if(&mut self, expected_id: Option<u64>) -> Option<SessionResources> {
        if let Some(id) = expected_id
            && self.session_id != id
        {
            return None;
        }
        self.session_id = self.session_id.wrapping_add(1);
        if let Some(stop) = self.receiver_stop.take() {
            stop.send_replace(true);
        }
        if let Some(task) = self.session_watcher.take() {
            task.abort();
        }
        if let Some((task, _)) = self.relay_task.take() {
            task.abort();
        }
        for task in self.transfers.values() {
            task.cancel();
        }
        self.transfers.clear();
        Some(SessionResources {
            session: self.session.take(),
            clipboard: self.clipboard.take(),
            clipboard_bridge: self.clipboard_bridge.take(),
            relay: self.relay.take(),
            screens: std::mem::take(&mut self.screens),
            cameras: std::mem::take(&mut self.cameras),
        })
    }
}

/// RAII guard for an in-flight connection/upgrade attempt so `connect_cancel` is
/// cleared on completion, early return, or cancellation without clobbering newer attempts.
pub(crate) struct ConnectGuard {
    state: Arc<Mutex<DaemonState>>,
    seq: u64,
    cleared: bool,
}

impl ConnectGuard {
    pub(crate) fn seq(&self) -> u64 {
        self.seq
    }

    pub(crate) async fn finish(mut self) {
        self.cleared = true;
        let mut st = self.state.lock().await;
        if st.connect_seq == self.seq {
            st.connect_cancel = None;
        }
    }
}

impl Drop for ConnectGuard {
    fn drop(&mut self) {
        if self.cleared {
            return;
        }
        if let Ok(mut st) = self.state.try_lock() {
            if st.connect_seq == self.seq {
                st.connect_cancel = None;
            }
        } else if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let state = self.state.clone();
            let seq = self.seq;
            handle.spawn(async move {
                let mut st = state.lock().await;
                if st.connect_seq == seq {
                    st.connect_cancel = None;
                }
            });
        }
    }
}

/// Resolves once `cancelled` observes `true`.
pub(crate) async fn wait_cancelled(cancelled: &mut watch::Receiver<bool>) {
    if *cancelled.borrow_and_update() {
        return;
    }
    loop {
        if cancelled.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
        if *cancelled.borrow_and_update() {
            return;
        }
    }
}

pub(crate) fn is_valid_mac_address(addr: &str) -> bool {
    let mut parts = 0usize;
    for octet in addr.split(':') {
        if octet.len() != 2 || !octet.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        parts += 1;
    }
    parts == 6
}

#[derive(Clone)]
pub(crate) struct HyperClixDaemon {
    pub state: Arc<Mutex<DaemonState>>,
    pub bus: Connection,
}

impl HyperClixDaemon {
    /// Register a new active connection attempt, cancelling any stale in-flight attempt.
    pub(crate) async fn begin_connect(&self) -> (ConnectGuard, watch::Receiver<bool>) {
        let (tx, rx) = watch::channel(false);
        let seq = {
            let mut st = self.state.lock().await;
            if let Some(prev) = st.connect_cancel.replace(tx) {
                prev.send_replace(true);
            }
            st.connect_seq = st.connect_seq.wrapping_add(1);
            st.connect_seq
        };
        (
            ConnectGuard {
                state: self.state.clone(),
                seq,
                cleared: false,
            },
            rx,
        )
    }

    /// Cancel any currently active connection or link-upgrade attempt.
    pub(crate) async fn cancel_connect_attempt(&self) {
        let mut st = self.state.lock().await;
        if let Some(tx) = st.connect_cancel.take() {
            tx.send_replace(true);
        }
    }

    /// Resolve a `BleDevice` by MAC address for one-click reconnect:
    /// 1. Check in-memory `ble_cache` (case-insensitive).
    /// 2. Query BlueZ `GetManagedObjects` without scanning (fast, preserves `AddressType`).
    /// 3. Short cancellable BLE scan (up to 4s, exiting early as soon as the MAC appears).
    /// 4. Fall back to a minimal `BleDevice::from_address` constructed from the MAC.
    pub(crate) async fn resolve_ble_device(
        &self,
        account: &Account,
        ble_address: &str,
        cancelled: &mut watch::Receiver<bool>,
    ) -> zbus::fdo::Result<BleDevice> {
        let target = ble_address.trim();
        if !is_valid_mac_address(target) {
            return Err(zbus::fdo::Error::InvalidArgs(format!(
                "invalid Bluetooth MAC address: {ble_address}"
            )));
        }
        {
            let st = self.state.lock().await;
            if let Some(device) = st.ble_cache.get(target).cloned().or_else(|| {
                st.ble_cache
                    .values()
                    .find(|d| d.address.eq_ignore_ascii_case(target))
                    .cloned()
            }) {
                return Ok(device);
            }
        }
        if *cancelled.borrow() {
            return Err(zbus::fdo::Error::Failed("connection cancelled".into()));
        }

        let lookup = tokio::select! {
            biased;
            _ = wait_cancelled(cancelled) => {
                return Err(zbus::fdo::Error::Failed("connection cancelled".into()));
            }
            res = NearbyScanner::lookup_bluez_device(account, target) => res,
        };
        match lookup {
            Ok(Some(device)) => {
                self.state
                    .lock()
                    .await
                    .ble_cache
                    .insert(device.address.clone(), device.clone());
                return Ok(device);
            }
            Ok(None) => {}
            Err(err) => {
                tracing::debug!("[hyperclixd] BlueZ cache lookup for {target} failed: {err:#}");
            }
        }
        if *cancelled.borrow() {
            return Err(zbus::fdo::Error::Failed("connection cancelled".into()));
        }

        // Short cancellable scan fallback so BlueZ discovers `AddressType` if the phone
        // is currently advertising (e.g. after reboot or BlueZ restart).
        let opts = NearbyOptions {
            adapter: None,
            duration: Duration::from_secs(4),
        };
        let started = tokio::select! {
            biased;
            _ = wait_cancelled(cancelled) => {
                return Err(zbus::fdo::Error::Failed("connection cancelled".into()));
            }
            res = NearbyScanner::start(account, opts) => res,
        };
        if let Ok(scanner) = started {
            let mut rx = scanner.subscribe();
            let mut matched = rx
                .borrow()
                .iter()
                .find(|d| d.address.eq_ignore_ascii_case(target))
                .cloned();
            let wait = tokio::time::sleep(Duration::from_secs(4));
            tokio::pin!(wait);
            let mut was_cancelled = false;
            while matched.is_none() {
                tokio::select! {
                    biased;
                    _ = wait_cancelled(cancelled) => {
                        was_cancelled = true;
                        break;
                    }
                    _ = &mut wait => break,
                    changed = rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        matched = rx
                            .borrow()
                            .iter()
                            .find(|d| d.address.eq_ignore_ascii_case(target))
                            .cloned();
                    }
                }
            }
            let live_devices = scanner.devices();
            let _ = scanner.close().await;
            if was_cancelled || *cancelled.borrow() {
                return Err(zbus::fdo::Error::Failed("connection cancelled".into()));
            }
            if !live_devices.is_empty() {
                let mut st = self.state.lock().await;
                for d in live_devices {
                    st.ble_cache.insert(d.address.clone(), d);
                }
            }
            if let Some(device) = matched {
                return Ok(device);
            }
            // Check BlueZ cache once more right after stopping discovery.
            if let Ok(Some(device)) = NearbyScanner::lookup_bluez_device(account, target).await {
                self.state
                    .lock()
                    .await
                    .ble_cache
                    .insert(device.address.clone(), device.clone());
                return Ok(device);
            }
        }

        if *cancelled.borrow() {
            return Err(zbus::fdo::Error::Failed("connection cancelled".into()));
        }
        tracing::info!(
            "[hyperclixd] BLE device {target} not in cache/BlueZ; using minimal MAC record for direct L2CAP connect"
        );
        Ok(BleDevice::from_address(target, ""))
    }

    pub(crate) async fn cleanup_login(&self) {
        let staging = {
            let mut st = self.state.lock().await;
            st.login_gen = st.login_gen.wrapping_add(1);
            if let Some(task) = st.login_task.take() {
                task.abort();
            }
            st.login_staging.take()
        };
        if let Some(dir) = staging {
            let _ = tokio::fs::remove_dir_all(dir).await;
        }
    }

    pub(crate) async fn require_session(&self) -> zbus::fdo::Result<Session> {
        self.state
            .lock()
            .await
            .session
            .clone()
            .ok_or_else(|| zbus::fdo::Error::Failed("not connected to phone".into()))
    }

    pub(crate) async fn require_session_with_id(&self) -> zbus::fdo::Result<(Session, u64)> {
        let st = self.state.lock().await;
        let session = st
            .session
            .clone()
            .ok_or_else(|| zbus::fdo::Error::Failed("not connected to phone".into()))?;
        Ok((session, st.session_id))
    }

    pub(crate) fn emitter(&self) -> Option<SignalEmitter<'_>> {
        SignalEmitter::new(&self.bus, DAEMON_OBJECT_PATH).ok()
    }

    pub(crate) async fn emit_phase(&self, msg: &str) {
        tracing::info!(target: "phase", "{msg}");
    }

    pub(crate) async fn emit_error(&self, msg: &str) {
        tracing::error!(target: "daemon", "{msg}");
        if let Some(em) = self.emitter() {
            let _ = Self::error_occurred(&em, msg).await;
        }
    }

    pub(crate) async fn request_shutdown(&self) {
        self.state.lock().await.shutdown_tx.send_replace(true);
    }

    pub(crate) async fn emit_ui_action(&self, action: &str) {
        if let Some(em) = self.emitter() {
            let _ = Self::ui_action_requested(&em, action).await;
        }
    }

    pub(crate) async fn record_clipboard_entry(&self, entry: ClipboardHistoryEntry) {
        {
            let mut st = self.state.lock().await;
            st.clipboard_history.push_front(entry.clone());
            while st.clipboard_history.len() > MAX_CLIPBOARD_HISTORY {
                st.clipboard_history.pop_back();
            }
        }
        if let Ok(json) = serde_json::to_string(&entry)
            && let Some(em) = self.emitter()
        {
            let _ = Self::clipboard_history_updated(&em, &json).await;
        }
    }

    pub(crate) async fn apply_clipboard_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        if !enabled {
            let (clip, bridge) = {
                let mut st = self.state.lock().await;
                (st.clipboard.take(), st.clipboard_bridge.take())
            };
            if let Some(bridge) = bridge {
                bridge.stop().await;
            }
            if let Some(clip) = clip {
                let _ = clip.close().await;
            }
            self.emit_session_state().await;
            return Ok(());
        }
        let (session, expected_session_id) = {
            let st = self.state.lock().await;
            if st.clipboard.is_some() {
                return Ok(());
            }
            let session = st
                .session
                .clone()
                .ok_or_else(|| anyhow::anyhow!("not connected to phone"))?;
            (session, st.session_id)
        };
        let cache = paths::clipboard_cache_dir();
        let clip = Clipboard::open_with_cache(&session, &cache).await?;
        let native = ClipboardBridge::prepare_native(self).await;
        let stale = {
            let mut st = self.state.lock().await;
            if st.session.is_none()
                || st.session_id != expected_session_id
                || st.clipboard.is_some()
            {
                Some((clip, native))
            } else {
                let bridge = ClipboardBridge::spawn(clip.clone(), native, self.clone(), cache);
                st.clipboard = Some(clip);
                st.clipboard_bridge = Some(bridge);
                None
            }
        };
        if let Some((clip, native)) = stale {
            if let Some(mon) = native {
                let _ = mon.stop().await;
            }
            let _ = clip.close().await;
            return Ok(());
        }
        self.emit_session_state().await;
        Ok(())
    }

    pub(crate) async fn apply_relay_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        if !enabled {
            let (relay, task) = {
                let mut st = self.state.lock().await;
                (st.relay.take(), st.relay_task.take())
            };
            if let Some((t, _)) = task {
                t.abort();
            }
            if let Some(relay) = relay {
                relay.close().await;
            }
            self.emit_session_state().await;
            return Ok(());
        }
        let (session, expected_session_id) = {
            let st = self.state.lock().await;
            if st.relay.is_some() {
                return Ok(());
            }
            let session = st
                .session
                .clone()
                .ok_or_else(|| anyhow::anyhow!("not connected to phone"))?;
            (session, st.session_id)
        };
        let monitor = session.relay_monitor().await?;
        let mut rx = monitor.subscribe();
        let daemon = self.clone();
        let stale = {
            let mut st = self.state.lock().await;
            if st.session.is_none() || st.session_id != expected_session_id || st.relay.is_some() {
                Some(monitor)
            } else {
                let relay_tag = Arc::new(());
                let task_tag = relay_tag.clone();
                let task = tokio::spawn(async move {
                    loop {
                        let ev = match rx.recv().await {
                            Ok(ev) => ev,
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        };
                        let closed = matches!(ev, RelayEvent::Closed(_));
                        let dto = match ev {
                            RelayEvent::AppChanged(app) => RelayEventDto::AppChanged { app },
                            RelayEvent::Content(content) => RelayEventDto::Content { content },
                            RelayEvent::MirrorRequested { session_id } => {
                                RelayEventDto::MirrorRequested { session_id }
                            }
                            RelayEvent::AttachRequested { session_id } => {
                                RelayEventDto::AttachRequested { session_id }
                            }
                            RelayEvent::Closed(reason) => RelayEventDto::Closed { reason },
                            RelayEvent::Error(error) => RelayEventDto::Error { error },
                        };
                        if let Ok(json) = serde_json::to_string(&dto)
                            && let Some(em) = daemon.emitter()
                        {
                            let _ = HyperClixDaemon::relay_event(&em, &json).await;
                        }
                        if closed {
                            break;
                        }
                    }
                    let cleared = {
                        let mut st = daemon.state.lock().await;
                        if st
                            .relay_task
                            .as_ref()
                            .is_some_and(|(_, tag)| Arc::ptr_eq(tag, &task_tag))
                        {
                            st.relay_task = None;
                            Some(st.relay.take())
                        } else {
                            None
                        }
                    };
                    if let Some(relay) = cleared {
                        if let Some(relay) = relay {
                            relay.close().await;
                        }
                        daemon.emit_session_state().await;
                    }
                });
                st.relay = Some(monitor);
                st.relay_task = Some((task.abort_handle(), relay_tag));
                None
            }
        };
        if let Some(monitor) = stale {
            monitor.close().await;
            return Ok(());
        }
        self.emit_session_state().await;
        Ok(())
    }

    pub(crate) async fn emit_session_state(&self) {
        let summary = self.build_session_summary().await;
        let tray = self.state.lock().await.tray.clone();
        if let Some(tray) = tray {
            let tray_summary = summary.clone();
            tray.update(move |t| t.update_summary(tray_summary)).await;
        }
        if let Ok(json) = serde_json::to_string(&summary)
            && let Some(em) = self.emitter()
        {
            let _ = Self::session_state_changed(&em, &json).await;
        }
    }

    pub(crate) async fn build_session_summary(&self) -> SessionSummary {
        let st = self.state.lock().await;
        match &st.session {
            Some(session) => SessionSummary {
                connected: true,
                state: session.state().to_string(),
                link_kind: session.link_kind().map(|k| format!("{k:?}")),
                local_ip: (!session.local_ip().is_unspecified()).then(|| session.local_ip()),
                peer_ip: (!session.peer_ip().is_unspecified()).then(|| session.peer_ip()),
                peer_port: session.peer_port(),
                peer_name: session.peer_short_id(),
                clipboard_enabled: st.clipboard.is_some(),
                relay_enabled: st.relay.is_some(),
            },
            None => SessionSummary {
                connected: false,
                state: "disconnected".into(),
                link_kind: None,
                local_ip: None,
                peer_ip: None,
                peer_port: None,
                peer_name: String::new(),
                clipboard_enabled: false,
                relay_enabled: false,
            },
        }
    }

    pub(crate) async fn attach_session(
        &self,
        session: Session,
        device_name: String,
        cancelled: Option<&watch::Receiver<bool>>,
        connect_seq: Option<u64>,
    ) -> anyhow::Result<SessionSummary> {
        let prev_resources = {
            let mut st = self.state.lock().await;
            if cancelled.is_some_and(|c| *c.borrow())
                || connect_seq.is_some_and(|seq| st.connect_seq != seq)
            {
                drop(st);
                let _ = session.close().await;
                return Err(anyhow::anyhow!("connection cancelled"));
            }
            st.take_session_if(None)
        };
        if let Some(resources) = prev_resources {
            Self::close_session_resources(resources).await;
        }

        let rejected = {
            let mut st = self.state.lock().await;
            if cancelled.is_some_and(|c| *c.borrow())
                || connect_seq.is_some_and(|seq| st.connect_seq != seq)
            {
                Some(session)
            } else {
                st.session_id = st.session_id.wrapping_add(1);
                let my_session_id = st.session_id;

                let daemon_events = self.clone();
                let mut events = session.events();
                let session_watcher = tokio::spawn(async move {
                    loop {
                        match events.recv().await {
                            Ok(SessionEvent::State(_)) => {
                                daemon_events.emit_session_state().await;
                            }
                            Ok(SessionEvent::Phase(phase)) => {
                                daemon_events.emit_phase(&phase).await;
                            }
                            Ok(SessionEvent::Disconnected(reason)) => {
                                let is_current =
                                    daemon_events.state.lock().await.session_id == my_session_id;
                                if is_current {
                                    daemon_events
                                        .emit_error(&format!("session disconnected: {reason}"))
                                        .await;
                                    tokio::spawn(async move {
                                        daemon_events
                                            .teardown_session_if(Some(my_session_id))
                                            .await;
                                    });
                                }
                                break;
                            }
                            Ok(_) => {}
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                });

                let (recv_stop, mut recv_stopped) = watch::channel(false);
                let mut receive_rx = st.receive.subscribe();
                let recv_session = session.clone();
                let recv_daemon = self.clone();
                let recv_name = device_name.clone();
                tokio::spawn(async move {
                    let mut events = recv_session.events();
                    'outer: loop {
                        if *recv_stopped.borrow() {
                            break;
                        }
                        let settings = receive_rx.borrow_and_update().clone();
                        let received_base_dir = settings.dir.clone();
                        let _ = tokio::fs::create_dir_all(&settings.dir).await;
                        let share = MiShare::new(recv_session.clone(), recv_name.clone());
                        let transfer = share.receive_files_with_mode(settings.dir, settings.flat);
                        let mut t_events = transfer.subscribe();
                        let d = recv_daemon.clone();
                        let mut fwd = tokio::spawn(async move {
                            let mut emitted_terminal = false;
                            loop {
                                match t_events.recv().await {
                                    Ok(ev) => {
                                        let terminal = matches!(
                                            ev,
                                            TransferEvent::Complete(_)
                                                | TransferEvent::Cancelled
                                                | TransferEvent::Failed(_)
                                        );
                                        if let Ok(json) = serde_json::to_string(&ev)
                                            && let Some(em) = d.emitter()
                                        {
                                            let _ =
                                                HyperClixDaemon::transfer_event(&em, &json).await;
                                        }
                                        if terminal {
                                            emitted_terminal = true;
                                            break;
                                        }
                                    }
                                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                        continue;
                                    }
                                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                                }
                            }
                            emitted_terminal
                        });
                        let final_state = loop {
                            tokio::select! {
                                _ = recv_stopped.changed() => {
                                    transfer.cancel();
                                    let _ = transfer.wait().await;
                                    fwd.abort();
                                    break 'outer;
                                }
                                Ok(()) = receive_rx.changed() => {
                                    if matches!(
                                        transfer.state(),
                                        TransferEvent::WaitingForIncoming | TransferEvent::Preparing
                                    ) {
                                        transfer.cancel();
                                        let _ = transfer.wait().await;
                                        fwd.abort();
                                        continue 'outer;
                                    }
                                }
                                ev = events.recv() => match ev {
                                    Ok(SessionEvent::Disconnected(_))
                                    | Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                        transfer.cancel();
                                        let _ = transfer.wait().await;
                                        fwd.abort();
                                        break 'outer;
                                    }
                                    _ => {}
                                },
                                _ = transfer.wait() => {
                                    break transfer.state();
                                }
                            }
                        };
                        drop(transfer);
                        let emitted_terminal = match tokio::time::timeout(
                            Duration::from_millis(500),
                            &mut fwd,
                        )
                        .await
                        {
                            Ok(Ok(emitted)) => emitted,
                            Ok(Err(_)) => false,
                            Err(_) => {
                                fwd.abort();
                                false
                            }
                        };
                        if !emitted_terminal
                            && matches!(
                                final_state,
                                TransferEvent::Complete(_)
                                    | TransferEvent::Cancelled
                                    | TransferEvent::Failed(_)
                            )
                            && let Ok(json) = serde_json::to_string(&final_state)
                            && let Some(em) = recv_daemon.emitter()
                        {
                            let _ = HyperClixDaemon::transfer_event(&em, &json).await;
                        }
                        if let TransferEvent::Complete(ref summary) = final_state {
                            let (enabled, locale, notifier) = {
                                let st = recv_daemon.state.lock().await;
                                (
                                    st.notify_on_receive,
                                    st.language.clone(),
                                    st.notifier.clone(),
                                )
                            };
                            if enabled && let Some(notifier) = notifier {
                                notifier
                                    .notify_files_received(&locale, summary, &received_base_dir)
                                    .await;
                            }
                        }
                        if matches!(final_state, TransferEvent::Failed(_)) {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                    }
                });

                st.session = Some(session);
                st.device_name = device_name;
                st.receiver_stop = Some(recv_stop);
                st.session_watcher = Some(session_watcher.abort_handle());
                None
            }
        };
        if let Some(session) = rejected {
            let _ = session.close().await;
            return Err(anyhow::anyhow!("connection cancelled"));
        }
        let summary = self.build_session_summary().await;
        self.emit_session_state().await;
        Ok(summary)
    }

    pub(crate) async fn teardown_state_if(
        state: &Mutex<DaemonState>,
        expected_id: Option<u64>,
    ) -> bool {
        let Some(resources) = state.lock().await.take_session_if(expected_id) else {
            return false;
        };
        Self::close_session_resources(resources).await;
        true
    }

    async fn close_session_resources(resources: SessionResources) {
        let SessionResources {
            session,
            clipboard,
            clipboard_bridge,
            relay,
            screens,
            cameras,
        } = resources;
        if let Some(bridge) = clipboard_bridge {
            bridge.stop().await;
        }
        for (_, mut active) in screens {
            active.audio_task.abort();
            active.watcher_task.abort();
            if let Some(bridge) = active.bridge.take() {
                let _ = bridge.close().await;
            }
            let _ = active.screen.close().await;
        }
        for (_, mut active) in cameras {
            active.watcher_task.abort();
            if let Some(bridge) = active.bridge.take() {
                let _ = bridge.close().await;
            }
            let _ = active.preview.close().await;
        }
        if let Some(clip) = clipboard {
            let _ = clip.close().await;
        }
        if let Some(relay) = relay {
            relay.close().await;
        }
        if let Some(session) = session {
            let _ = session.close().await;
        }
    }

    pub(crate) async fn teardown_session_if(&self, expected_id: Option<u64>) {
        if Self::teardown_state_if(&self.state, expected_id).await {
            self.emit_session_state().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_address_validation_accepts_hex_and_rejects_invalid() {
        assert!(is_valid_mac_address("AA:BB:CC:DD:EE:FF"));
        assert!(is_valid_mac_address("01:23:45:67:89:ab"));
        assert!(!is_valid_mac_address("AA:BB:CC:DD:EE"));
        assert!(!is_valid_mac_address("AA:BB:CC:DD:EE:GG"));
        assert!(!is_valid_mac_address("AABBCCDDEEFF"));
        assert!(!is_valid_mac_address(""));
    }

    #[tokio::test]
    async fn connect_guard_cancels_stale_without_clobbering_new_attempt() {
        let (state, _shutdown) = DaemonState::new(None);
        let state = Arc::new(Mutex::new(state));

        // Simulate attempt 1
        let (tx1, rx1) = watch::channel(false);
        let seq1 = {
            let mut st = state.lock().await;
            st.connect_cancel = Some(tx1);
            st.connect_seq = 1;
            1
        };
        let guard1 = ConnectGuard {
            state: state.clone(),
            seq: seq1,
            cleared: false,
        };

        // Attempt 2 replaces attempt 1 and cancels attempt 1
        let (tx2, rx2) = watch::channel(false);
        let seq2 = {
            let mut st = state.lock().await;
            if let Some(prev) = st.connect_cancel.replace(tx2) {
                prev.send_replace(true);
            }
            st.connect_seq = 2;
            2
        };
        let guard2 = ConnectGuard {
            state: state.clone(),
            seq: seq2,
            cleared: false,
        };

        assert!(*rx1.borrow(), "attempt 1 must be cancelled by attempt 2");
        assert!(!*rx2.borrow(), "attempt 2 must still be active");

        // Dropping guard1 must NOT clear attempt 2's cancel handle
        drop(guard1);
        assert!(
            state.lock().await.connect_cancel.is_some(),
            "stale guard1 drop must not clobber attempt 2"
        );

        // Finishing guard2 clears connect_cancel cleanly
        guard2.finish().await;
        assert!(state.lock().await.connect_cancel.is_none());
    }

    #[tokio::test]
    async fn wait_cancelled_unblocks_when_sender_fires() {
        let (tx, mut rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            wait_cancelled(&mut rx).await;
        });
        tx.send_replace(true);
        tokio::time::timeout(Duration::from_millis(100), task)
            .await
            .expect("wait_cancelled should resolve promptly")
            .expect("task should succeed");
    }

    #[tokio::test]
    async fn stale_teardown_session_if_does_not_clobber_newer_session() {
        let (state, _shutdown) = DaemonState::new(None);
        let state = Mutex::new(state);

        let (stop_tx, stop_rx) = watch::channel(false);
        let watcher = tokio::spawn(std::future::pending::<()>());
        {
            let mut st = state.lock().await;
            st.session_id = 2;
            st.receiver_stop = Some(stop_tx);
            st.session_watcher = Some(watcher.abort_handle());
        }

        // Stale disconnect from session 1 must NOT touch session 2's resources.
        assert!(
            !HyperClixDaemon::teardown_state_if(&state, Some(1)).await,
            "stale session_id must be ignored"
        );
        {
            let st = state.lock().await;
            assert_eq!(st.session_id, 2);
            assert!(
                st.receiver_stop.is_some(),
                "stale teardown must preserve receiver_stop"
            );
            assert!(
                !*stop_rx.borrow(),
                "stale teardown must not signal receiver_stop"
            );
            assert!(
                st.session_watcher.is_some(),
                "stale teardown must preserve session_watcher"
            );
        }
        assert!(!watcher.is_finished());

        // Matching teardown for session 2 cleanly stops and detaches resources.
        assert!(
            HyperClixDaemon::teardown_state_if(&state, Some(2)).await,
            "matching session_id must tear down"
        );
        {
            let st = state.lock().await;
            assert_eq!(st.session_id, 3);
            assert!(st.receiver_stop.is_none());
            assert!(*stop_rx.borrow());
            assert!(st.session_watcher.is_none());
        }
        let _ = watcher.await;

        // Duplicate late teardown for session 2 is now ignored too.
        assert!(!HyperClixDaemon::teardown_state_if(&state, Some(2)).await);
    }

    #[test]
    fn load_ui_config_from_parses_temp_json() {
        let dir = std::env::temp_dir().join(format!("hyperclixd-cfg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");

        // Missing file -> defaults
        let def = load_ui_config_from(&path);
        assert_eq!(def.received_dir, None);
        assert!(def.received_flat);
        assert!(def.notify_on_receive);
        assert_eq!(def.language, "auto");

        // Valid custom received_dir -> Some(PathBuf)
        std::fs::write(
            &path,
            r#"{"theme":"dark","received_dir":"/tmp/my-mishare-inbox","language":"zh-CN"}"#,
        )
        .unwrap();
        let loaded = load_ui_config_from(&path);
        assert_eq!(loaded.received_dir, Some(PathBuf::from("/tmp/my-mishare-inbox")));
        assert!(loaded.received_flat);
        assert!(loaded.notify_on_receive);
        assert_eq!(loaded.language, "zh-CN");

        // Whitespace-padded path -> trimmed Some(PathBuf)
        std::fs::write(&path, r#"{"received_dir":"  /tmp/trimmed-inbox  "}"#).unwrap();
        assert_eq!(
            load_ui_config_from(&path).received_dir,
            Some(PathBuf::from("/tmp/trimmed-inbox"))
        );

        // Empty or whitespace-only -> None (falls back to default)
        std::fs::write(&path, r#"{"received_dir":"   "}"#).unwrap();
        assert_eq!(load_ui_config_from(&path).received_dir, None);

        // Malformed JSON -> defaults
        std::fs::write(&path, "{not valid json").unwrap();
        let bad = load_ui_config_from(&path);
        assert_eq!(bad.received_dir, None);
        assert!(bad.received_flat);
        assert!(bad.notify_on_receive);

        // Tilde expansion and explicit flags
        std::fs::write(
            &path,
            r#"{"received_dir":"~/Downloads/HyperClix","received_flat":false,"notify_on_receive":false}"#,
        )
        .unwrap();
        let custom = load_ui_config_from(&path);
        let expanded = custom.received_dir.unwrap();
        assert!(expanded.is_absolute());
        assert!(expanded.ends_with("Downloads/HyperClix"));
        assert!(!custom.received_flat);
        assert!(!custom.notify_on_receive);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
