//! Session D-Bus interface (`xyz.zeroform.HyperClix.Daemon`) for `hyperclixd`.
use crate::{
    account::{
        account_summary, dbus_err, parse_profile, prepare_optional_upgrader, record_summary,
        resolve_account_id, resolve_device_name,
    },
    clipboard_bridge::now_epoch_ms,
    native_clipboard::NativeMonitor,
    state::{HyperClixDaemon, wait_cancelled},
};
use hyperclix_core::{
    AccountStore, ConnectOptions, DeviceProfile, LinkKind, QrLogin, Session,
    desktop::AppOptions,
    discovery::{self, DeviceEndpoint},
    mishare::{MiShare, TransferEvent},
    proximity::{NearbyOptions, NearbyScanner, UpgradeClient, UpgradeTarget},
    relay::RelayOpened,
};
use hyperclix_ipc::{
    AccountSummary, BleDeviceDto, ClipboardContentDto, ClipboardHistoryEntry, EnvCheckDto,
    InterfaceDto, QrLoginInfo, RelayOpenResult, RelayStateDto, ScreenInputDto,
};
use std::{net::Ipv4Addr, path::PathBuf, time::Duration};
use zbus::{fdo, object_server::SignalEmitter, zvariant::OwnedFd};

#[zbus::interface(name = "xyz.zeroform.HyperClix.Daemon")]
impl HyperClixDaemon {
    async fn daemon_version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }

    async fn get_recent_logs(&self) -> fdo::Result<String> {
        let buf = self.state.lock().await.log_buffer.clone();
        let entries: Vec<hyperclix_ipc::LogEntryDto> = buf
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default();
        serde_json::to_string(&entries).map_err(dbus_err)
    }

    async fn get_log_level(&self) -> String {
        hyperclix_core::logging::current_level()
    }

    async fn set_log_level(&self, level: &str) -> fdo::Result<String> {
        hyperclix_core::logging::set_level(level).map_err(dbus_err)
    }

    async fn set_language(&self, language: &str) {
        let resolved = crate::i18n::resolve_locale(language);
        let tray = {
            let mut st = self.state.lock().await;
            st.language = resolved;
            st.tray.clone()
        };
        if let Some(tray) = tray {
            let lang = language.to_owned();
            tray.update(move |t| t.set_language(&lang)).await;
        }
    }

    async fn shutdown(&self) {
        self.request_shutdown().await;
    }

    async fn list_accounts(&self) -> fdo::Result<String> {
        let store = AccountStore::default_store();
        let active_id = store.active_id().map_err(dbus_err)?;
        let records = store.list().map_err(dbus_err)?;
        let summaries: Vec<AccountSummary> = records
            .iter()
            .map(|r| record_summary(&store, r, active_id.as_deref()))
            .collect();
        serde_json::to_string(&summaries).map_err(dbus_err)
    }

    async fn account_info(&self) -> fdo::Result<String> {
        let st = self.state.lock().await;
        let summary = st.account.as_ref().map(|a| account_summary(a, true));
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn load_account(&self, selector: &str) -> fdo::Result<String> {
        let store = AccountStore::default_store();
        let id = resolve_account_id(&store, selector)?;
        let (_record, account) = store.load(&id).await.map_err(dbus_err)?;
        let summary = account_summary(&account, true);
        self.state.lock().await.account = Some(account);
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn register_account(&self, selector: &str) -> fdo::Result<String> {
        let store = AccountStore::default_store();
        let id = resolve_account_id(&store, selector)?;
        let (_record, account) = store.register_existing(&id).await.map_err(dbus_err)?;
        let summary = account_summary(&account, true);
        self.state.lock().await.account = Some(account);
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn remove_account(&self, id: &str) -> fdo::Result<()> {
        {
            let st = self.state.lock().await;
            if st.session.is_some() {
                return Err(fdo::Error::Failed("disconnect from phone before removing account".into()));
            }
        }
        let store = AccountStore::default_store();
        store.remove(id).map_err(dbus_err)?;
        let mut st = self.state.lock().await;
        if st.account.as_ref().is_some_and(|a| a.account_key() == id) {
            st.account = None;
        }
        Ok(())
    }

    async fn begin_qr_login(
        &self,
        profile: &str,
        region: &str,
        locale: &str,
    ) -> fdo::Result<String> {
        let profile = parse_profile(profile)?;
        let region = crate::account::parse_region(region)?;
        let store = AccountStore::default_store();
        let staging = store.new_staging_dir().map_err(dbus_err)?;
        let (my_gen, prev_staging) = {
            let mut st = self.state.lock().await;
            st.login_gen = st.login_gen.wrapping_add(1);
            let my_gen = st.login_gen;
            if let Some(prev) = st.login_task.take() {
                prev.abort();
            }
            (my_gen, st.login_staging.take())
        };
        if let Some(dir) = prev_staging {
            let _ = tokio::fs::remove_dir_all(dir).await;
        }
        let login = match QrLogin::begin_with_options(&staging, "miconnect", region, locale).await {
            Ok(login) => login,
            Err(err) => {
                let _ = tokio::fs::remove_dir_all(&staging).await;
                return Err(dbus_err(err));
            }
        };
        let info = QrLoginInfo {
            image_path: login.image_path.display().to_string(),
            expires_in_secs: login.expires_in.as_secs(),
        };
        let info_json = match serde_json::to_string(&info) {
            Ok(json) => json,
            Err(err) => {
                let _ = tokio::fs::remove_dir_all(&staging).await;
                return Err(dbus_err(err));
            }
        };
        let superseded_staging = {
            let mut st = self.state.lock().await;
            if st.login_gen != my_gen {
                Some(staging)
            } else {
                let daemon = self.clone();
                let staging_for_task = staging.clone();
                let task = tokio::spawn(async move {
                    let (ok, message) = match login.wait().await {
                        Ok(creds) => match store
                            .complete_login(&staging_for_task, &creds, profile)
                            .await
                        {
                            Ok((record, account)) => {
                                let mut st = daemon.state.lock().await;
                                if st.login_gen == my_gen {
                                    st.account = Some(account);
                                }
                                (true, record.display_name())
                            }
                            Err(err) => (false, format!("authorization saved, but certificate issuance failed: {err:#}")),
                        },
                        Err(err) => {
                            let _ = tokio::fs::remove_dir_all(&staging_for_task).await;
                            (false, format!("{err:#}"))
                        }
                    };
                    let is_current = {
                        let mut st = daemon.state.lock().await;
                        if st.login_gen == my_gen {
                            st.login_task = None;
                            st.login_staging = None;
                            true
                        } else {
                            false
                        }
                    };
                    if is_current && let Some(em) = daemon.emitter() {
                        let _ = HyperClixDaemon::login_finished(&em, ok, &message).await;
                    }
                });
                st.login_task = Some(task.abort_handle());
                st.login_staging = Some(staging);
                None
            }
        };
        if let Some(dir) = superseded_staging {
            let _ = tokio::fs::remove_dir_all(dir).await;
            return Err(fdo::Error::Failed("login request superseded or cancelled".into()));
        }
        Ok(info_json)
    }

    async fn cancel_qr_login(&self) -> fdo::Result<()> {
        self.cleanup_login().await;
        Ok(())
    }

    async fn list_interfaces(&self) -> fdo::Result<String> {
        let ifaces: Vec<InterfaceDto> = discovery::interfaces()
            .map_err(dbus_err)?
            .into_iter()
            .map(|i| InterfaceDto {
                name: i.name,
                address: i.address,
            })
            .collect();
        serde_json::to_string(&ifaces).map_err(dbus_err)
    }

    async fn list_wifi_interfaces(&self) -> fdo::Result<Vec<String>> {
        Ok(discovery::wireless_interfaces())
    }

    async fn scan_ble(&self, timeout_secs: u64) -> fdo::Result<String> {
        let account = self
            .state
            .lock()
            .await
            .account
            .clone()
            .ok_or_else(|| fdo::Error::Failed("local account identity not loaded".into()))?;
        let mut opts = NearbyOptions::default();
        if timeout_secs > 0 {
            opts.duration = Duration::from_secs(timeout_secs.clamp(2, 30));
        }
        let mut scanner = NearbyScanner::start(&account, opts)
            .await
            .map_err(dbus_err)?;
        let result = scanner.wait().await;
        let cached = scanner.cached_devices();
        let closed = scanner.close().await;
        let mut devices = result.map_err(dbus_err)?;
        closed.map_err(dbus_err)?;
        if !devices
            .iter()
            .any(|d| d.advertisement.same_account == Some(true))
        {
            for d in cached
                .into_iter()
                .filter(|d| d.advertisement.same_account == Some(true))
            {
                if !devices.iter().any(|e| e.path == d.path) {
                    devices.push(d);
                }
            }
        }
        let mut cache = self.state.lock().await;
        cache.ble_cache.clear();
        let mut dtos = Vec::with_capacity(devices.len());
        for d in devices {
            dtos.push(BleDeviceDto {
                address: d.address.clone(),
                address_type: d.address_type.clone(),
                name: d.name.clone(),
                rssi: d.rssi,
                paired: d.paired,
                same_account: d.advertisement.same_account,
                device_type: d.advertisement.device_type,
                advertising_id: (d.advertisement.advertising_id != 0)
                    .then(|| format!("{:08x}", d.advertisement.advertising_id)),
            });
            cache.ble_cache.insert(d.address.clone(), d);
        }
        serde_json::to_string(&dtos).map_err(dbus_err)
    }

    async fn discover_lan(&self, local_ip: &str, timeout_secs: u64) -> fdo::Result<String> {
        let dur = Duration::from_secs(timeout_secs.clamp(1, 15));
        let trimmed = local_ip.trim();
        let devices = if trimmed.is_empty() {
            discovery::discover_all(dur).await.map_err(dbus_err)?
        } else {
            let ip: Ipv4Addr = trimmed
                .parse()
                .map_err(|e| fdo::Error::InvalidArgs(format!("invalid local_ip: {e}")))?;
            let usable = discovery::interfaces()
                .map(|list| list.iter().any(|iface| iface.address == ip))
                .unwrap_or(true);
            if usable {
                discovery::discover(ip, dur).await.map_err(dbus_err)?
            } else {
                tracing::warn!(
                    "[hyperclixd] discover_lan ignoring stale/unusable local_ip={ip}; scanning all usable LAN interfaces"
                );
                discovery::discover_all(dur).await.map_err(dbus_err)?
            }
        };
        serde_json::to_string(&devices).map_err(dbus_err)
    }

    async fn session_info(&self) -> fdo::Result<String> {
        let summary = self.build_session_summary().await;
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn connect_lan(
        &self,
        local_ip: &str,
        peer_ip: &str,
        port: u16,
        device_name: &str,
        wifi_iface: &str,
    ) -> fdo::Result<String> {
        let account = self
            .state
            .lock()
            .await
            .account
            .clone()
            .ok_or_else(|| fdo::Error::Failed("local account identity not loaded".into()))?;
        let peer_ip: Ipv4Addr = peer_ip
            .trim()
            .parse()
            .map_err(|e| fdo::Error::InvalidArgs(format!("invalid peer_ip: {e}")))?;
        let requested_local = if local_ip.trim().is_empty() {
            None
        } else {
            Some(
                local_ip
                    .trim()
                    .parse::<Ipv4Addr>()
                    .map_err(|e| fdo::Error::InvalidArgs(format!("invalid local_ip: {e}")))?,
            )
        };
        let local_ip =
            match discovery::find_local_ip_in_subnet(peer_ip, requested_local).map_err(dbus_err)? {
                Some(matched) => matched,
                None => match requested_local {
                    Some(req) => {
                        let is_usable = discovery::interfaces()
                            .map_err(dbus_err)?
                            .iter()
                            .any(|iface| iface.address == req);
                        if is_usable {
                            req
                        } else {
                            return Err(fdo::Error::Failed(format!(
                                "host and phone {peer_ip} are not on the same LAN"
                            )));
                        }
                    }
                    None => {
                        return Err(fdo::Error::Failed(format!(
                            "host and phone {peer_ip} are not on the same LAN"
                        )));
                    }
                },
            };
        let name = resolve_device_name(device_name);
        let (guard, mut cancelled) = self.begin_connect().await;
        let upgrader = tokio::select! {
            biased;
            _ = wait_cancelled(&mut cancelled) => return Err(fdo::Error::Failed("connection cancelled".into())),
            res = prepare_optional_upgrader(&account, wifi_iface) => res,
        };
        let options = ConnectOptions {
            device_name: name.clone(),
            wifi_capabilities: upgrader.as_ref().map(|u| u.capabilities()),
            p2p_device_address: upgrader.as_ref().map(|u| u.address().to_owned()),
            ..Default::default()
        };
        let endpoint = DeviceEndpoint::new(local_ip, peer_ip, port);
        let session = Session::connect_cancellable(&account, &endpoint, options, cancelled.clone())
            .await
            .map_err(dbus_err)?;
        if *cancelled.borrow() {
            let _ = session.close().await;
            return Err(fdo::Error::Failed("connection cancelled".into()));
        }
        if let Some(u) = upgrader {
            u.spawn_inbound_handler(session.clone(), Duration::from_secs(30));
        }
        let summary = self
            .attach_session(session, name, Some(&cancelled), Some(guard.seq()))
            .await
            .map_err(dbus_err)?;
        guard.finish().await;
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn connect_ble_to_lan(
        &self,
        ble_address: &str,
        local_ip: &str,
        device_name: &str,
        wifi_iface: &str,
    ) -> fdo::Result<String> {
        let account = self
            .state
            .lock()
            .await
            .account
            .clone()
            .ok_or_else(|| fdo::Error::Failed("local account identity not loaded".into()))?;
        let local_ip: Ipv4Addr = if local_ip.trim().is_empty() {
            Ipv4Addr::UNSPECIFIED
        } else {
            local_ip
                .trim()
                .parse()
                .map_err(|e| fdo::Error::InvalidArgs(format!("invalid local_ip: {e}")))?
        };
        let name = resolve_device_name(device_name);
        let (guard, mut cancelled) = self.begin_connect().await;
        let device = self
            .resolve_ble_device(&account, ble_address, &mut cancelled)
            .await?;
        let upgrader = tokio::select! {
            biased;
            _ = wait_cancelled(&mut cancelled) => return Err(fdo::Error::Failed("connection cancelled".into())),
            res = prepare_optional_upgrader(&account, wifi_iface) => res,
        };
        let options = ConnectOptions {
            device_name: name.clone(),
            wifi_capabilities: upgrader.as_ref().map(|u| u.capabilities()),
            p2p_device_address: upgrader.as_ref().map(|u| u.address().to_owned()),
            ..Default::default()
        };
        let session =
            Session::connect_ble_to_lan(&account, &device, local_ip, options, cancelled.clone())
                .await
                .map_err(dbus_err)?;
        if *cancelled.borrow() {
            let _ = session.close().await;
            return Err(fdo::Error::Failed("connection cancelled".into()));
        }
        if let Some(u) = upgrader {
            u.spawn_inbound_handler(session.clone(), Duration::from_secs(30));
        }
        let summary = self
            .attach_session(session, name, Some(&cancelled), Some(guard.seq()))
            .await
            .map_err(dbus_err)?;
        guard.finish().await;
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn connect_ble_to_p2p(
        &self,
        ble_address: &str,
        wifi_iface: &str,
        device_name: &str,
    ) -> fdo::Result<String> {
        let account = self
            .state
            .lock()
            .await
            .account
            .clone()
            .ok_or_else(|| fdo::Error::Failed("local account identity not loaded".into()))?;
        if account.profile() != DeviceProfile::Pc {
            return Err(fdo::Error::Failed(
                "OTHER_PC profile does not support Wi-Fi Direct; switch to a PC (4) account".into(),
            ));
        }
        let name = resolve_device_name(device_name);
        let (guard, mut cancelled) = self.begin_connect().await;
        let device = self
            .resolve_ble_device(&account, ble_address, &mut cancelled)
            .await?;
        let upgrader = tokio::select! {
            biased;
            _ = wait_cancelled(&mut cancelled) => return Err(fdo::Error::Failed("connection cancelled".into())),
            res = UpgradeClient::new(wifi_iface) => res.map_err(dbus_err)?,
        };
        let options = ConnectOptions {
            device_name: name.clone(),
            wifi_capabilities: Some(upgrader.capabilities()),
            p2p_device_address: Some(upgrader.address().to_owned()),
            ..Default::default()
        };
        let session =
            Session::connect_ble_cancellable(&account, &device, options, cancelled.clone())
                .await
                .map_err(dbus_err)?;
        if let Err(err) = upgrader
            .upgrade_to_cancellable(
                &session,
                UpgradeTarget::P2p,
                Duration::from_secs(30),
                cancelled.clone(),
            )
            .await
        {
            let _ = session.close().await;
            return Err(dbus_err(err));
        }
        if *cancelled.borrow() {
            let _ = session.close().await;
            return Err(fdo::Error::Failed("connection cancelled".into()));
        }
        let summary = self
            .attach_session(session, name, Some(&cancelled), Some(guard.seq()))
            .await
            .map_err(dbus_err)?;
        guard.finish().await;
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn connect_ble_smart(
        &self,
        ble_address: &str,
        local_ip: &str,
        wifi_iface: &str,
        device_name: &str,
    ) -> fdo::Result<String> {
        let account = self
            .state
            .lock()
            .await
            .account
            .clone()
            .ok_or_else(|| fdo::Error::Failed("local account identity not loaded".into()))?;
        let preferred_local_ip = if local_ip.trim().is_empty() {
            None
        } else {
            Some(
                local_ip
                    .trim()
                    .parse::<Ipv4Addr>()
                    .map_err(|e| fdo::Error::InvalidArgs(format!("invalid local_ip: {e}")))?,
            )
        };
        let name = resolve_device_name(device_name);
        let (guard, mut cancelled) = self.begin_connect().await;
        let device = self
            .resolve_ble_device(&account, ble_address, &mut cancelled)
            .await?;
        let effective_wifi_iface = if wifi_iface.trim().is_empty() {
            if account.profile() == DeviceProfile::Pc {
                discovery::wireless_interfaces()
                    .into_iter()
                    .next()
                    .unwrap_or_default()
            } else {
                String::new()
            }
        } else {
            wifi_iface.trim().to_owned()
        };
        let upgrader = tokio::select! {
            biased;
            _ = wait_cancelled(&mut cancelled) => return Err(fdo::Error::Failed("connection cancelled".into())),
            res = prepare_optional_upgrader(&account, &effective_wifi_iface) => res,
        };
        let options = ConnectOptions {
            device_name: name.clone(),
            ..Default::default()
        };
        let session = Session::connect_ble_smart(
            &account,
            &device,
            preferred_local_ip,
            upgrader.as_deref().cloned(),
            options,
            cancelled.clone(),
        )
        .await
        .map_err(dbus_err)?;
        if *cancelled.borrow() {
            let _ = session.close().await;
            return Err(fdo::Error::Failed("connection cancelled".into()));
        }
        if session.link_kind() == Some(LinkKind::Lan)
            && let Some(u) = upgrader
        {
            u.spawn_inbound_handler(session.clone(), Duration::from_secs(30));
        }
        let summary = self
            .attach_session(session, name, Some(&cancelled), Some(guard.seq()))
            .await
            .map_err(dbus_err)?;
        guard.finish().await;
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn cancel_connect(&self) -> fdo::Result<()> {
        self.cancel_connect_attempt().await;
        Ok(())
    }

    async fn upgrade_to_p2p(&self, wifi_iface: &str) -> fdo::Result<String> {
        let (session, expected_session_id) = self.require_session_with_id().await?;
        if session.account().profile() != DeviceProfile::Pc {
            return Err(fdo::Error::Failed(
                "OTHER_PC profile does not support Wi-Fi Direct; switch to a PC (4) account".into(),
            ));
        }
        if session.link_kind() != Some(LinkKind::Lan) {
            return Err(fdo::Error::Failed("not currently on a LAN link".into()));
        }
        let (guard, mut cancelled) = self.begin_connect().await;
        let upgrader = tokio::select! {
            biased;
            _ = wait_cancelled(&mut cancelled) => return Err(fdo::Error::Failed("connection cancelled".into())),
            res = UpgradeClient::new(wifi_iface) => res.map_err(dbus_err)?,
        };
        upgrader
            .upgrade_to_cancellable(
                &session,
                UpgradeTarget::P2p,
                Duration::from_secs(30),
                cancelled,
            )
            .await
            .map_err(dbus_err)?;
        guard.finish().await;
        let should_restart_relay = {
            let st = self.state.lock().await;
            st.session_id == expected_session_id && st.relay.is_some() && st.screens.is_empty()
        };
        if should_restart_relay {
            tracing::info!(
                "[hyperclixd] restarting RelayMonitor after P2P upgrade to migrate CAST channel"
            );
            if let Err(err) = self.apply_relay_enabled(false).await {
                tracing::warn!(
                    "[hyperclixd] failed to stop RelayMonitor during P2P migration: {err:#}"
                );
            }
            if let Err(err) = self.apply_relay_enabled(true).await {
                tracing::warn!(
                    "[hyperclixd] failed to restart RelayMonitor after P2P upgrade: {err:#}"
                );
            }
        }
        let summary = self.build_session_summary().await;
        self.emit_session_state().await;
        serde_json::to_string(&summary).map_err(dbus_err)
    }

    async fn disconnect(&self) -> fdo::Result<()> {
        self.cancel_connect_attempt().await;
        self.teardown_session_if(None).await;
        Ok(())
    }

    async fn set_clipboard_enabled(&self, enabled: bool) -> fdo::Result<()> {
        self.apply_clipboard_enabled(enabled)
            .await
            .map_err(dbus_err)
    }

    async fn send_clipboard_text(&self, text: &str) -> fdo::Result<()> {
        let clip = self
            .state
            .lock()
            .await
            .clipboard
            .clone()
            .ok_or_else(|| fdo::Error::Failed("clipboard sync is not enabled".into()))?;
        clip.send_text(text).await.map_err(dbus_err)?;
        self.record_clipboard_entry(ClipboardHistoryEntry {
            direction: "outgoing".into(),
            timestamp_ms: now_epoch_ms(),
            content: ClipboardContentDto {
                text: Some(text.to_owned()),
                ..Default::default()
            },
        })
        .await;
        Ok(())
    }

    async fn get_clipboard_history(&self) -> fdo::Result<String> {
        let entries: Vec<ClipboardHistoryEntry> = self
            .state
            .lock()
            .await
            .clipboard_history
            .iter()
            .cloned()
            .collect();
        serde_json::to_string(&entries).map_err(dbus_err)
    }

    async fn check_environment(&self) -> fdo::Result<String> {
        let wifi_interfaces = discovery::wireless_interfaces();
        let probe_ifaces = wifi_interfaces.clone();
        let wifi_conc = tokio::task::spawn_blocking(move || {
            hyperclix_core::probe_wifi_concurrency(&probe_ifaces)
        })
        .await
        .unwrap_or_else(|_| hyperclix_core::WifiConcurrencyInfo {
            max_managed_concurrent: 1,
            max_channels: 1,
            supports_concurrent_p2p: false,
            detail: "unable to probe Wi-Fi concurrency; OTHER_PC (21) recommended".into(),
        });
        let p2p_available = wifi_conc.supports_concurrent_p2p;

        let (bluetooth_ok, bluetooth_detail) = match zbus::Connection::system().await {
            Ok(sys) => {
                match zbus::Proxy::new(&sys, "org.bluez", "/", "org.freedesktop.DBus.ObjectManager")
                    .await
                {
                    Ok(proxy) => match proxy.call_method("GetManagedObjects", &()).await {
                        Ok(_) => (true, String::new()),
                        Err(err) => (false, format!("BlueZ not responding: {err}")),
                    },
                    Err(err) => (false, format!("unable to reach BlueZ: {err}")),
                }
            }
            Err(err) => (false, format!("unable to connect to System D-Bus: {err}")),
        };

        let (wayland_clipboard_ok, wayland_clipboard_detail) =
            tokio::task::spawn_blocking(NativeMonitor::probe_available)
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
                .map_or_else(
                    |err| (false, format!("{err:#}")),
                    |detail| (true, detail),
                );

        let dto = EnvCheckDto {
            daemon_ok: true,
            bluetooth_ok,
            bluetooth_detail,
            wifi_interfaces,
            max_managed_concurrent: wifi_conc.max_managed_concurrent,
            wifi_concurrent_p2p_ok: wifi_conc.supports_concurrent_p2p,
            wifi_concurrency_detail: wifi_conc.detail,
            p2p_available,
            wayland_clipboard_ok,
            wayland_clipboard_detail,
        };
        serde_json::to_string(&dto).map_err(dbus_err)
    }

    async fn trigger_ui_action(&self, action: &str) -> fdo::Result<()> {
        self.emit_ui_action(action).await;
        Ok(())
    }

    async fn get_received_dir(&self) -> fdo::Result<String> {
        let dir = self.state.lock().await.receive.borrow().dir.clone();
        Ok(dir.display().to_string())
    }

    async fn set_received_dir(&self, path: &str) -> fdo::Result<()> {
        let dir = if path.trim().is_empty() {
            hyperclix_core::paths::received_dir()
        } else {
            hyperclix_core::paths::expand_user_path(path)
                .map_err(|err| fdo::Error::InvalidArgs(format!("{err:#}")))?
        };
        tokio::fs::create_dir_all(&dir).await.map_err(dbus_err)?;
        let meta = tokio::fs::metadata(&dir).await.map_err(dbus_err)?;
        if !meta.is_dir() {
            return Err(fdo::Error::InvalidArgs(
                "specified path is not a directory".into(),
            ));
        }
        self.state
            .lock()
            .await
            .receive
            .send_modify(|s| s.dir = dir);
        Ok(())
    }

    async fn set_received_flat(&self, flat: bool) -> fdo::Result<()> {
        self.state
            .lock()
            .await
            .receive
            .send_modify(|s| s.flat = flat);
        Ok(())
    }

    async fn set_notify_on_receive(&self, enabled: bool) -> fdo::Result<()> {
        self.state.lock().await.notify_on_receive = enabled;
        Ok(())
    }

    async fn list_apps(&self) -> fdo::Result<String> {
        let session = self.require_session().await?;
        let apps = session.recent_apps().await.map_err(dbus_err)?;
        serde_json::to_string(&apps).map_err(dbus_err)
    }

    async fn send_files(&self, paths: Vec<String>) -> fdo::Result<String> {
        let (session, name) = {
            let st = self.state.lock().await;
            let session = st
                .session
                .clone()
                .ok_or_else(|| fdo::Error::Failed("not connected to phone".into()))?;
            (session, st.device_name.clone())
        };
        let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let share = MiShare::new(session, name);
        let task = share.send_files(path_bufs);
        let transfer_id = uuid::Uuid::new_v4().simple().to_string();
        let mut rx = task.subscribe();
        let task_for_state = task.clone();
        self.state
            .lock()
            .await
            .transfers
            .insert(transfer_id.clone(), task);
        let daemon = self.clone();
        let tid = transfer_id.clone();
        tokio::spawn(async move {
            let mut wait_done = Box::pin(async move {
                let _ = task_for_state.wait().await;
                task_for_state.state()
            });
            loop {
                tokio::select! {
                    biased;
                    ev = rx.recv() => match ev {
                        Ok(ev) => {
                            let done = matches!(
                                ev,
                                TransferEvent::Complete(_)
                                    | TransferEvent::Cancelled
                                    | TransferEvent::Failed(_)
                            );
                            if let Ok(json) = serde_json::to_string(&ev)
                                && let Some(em) = daemon.emitter()
                            {
                                let _ = HyperClixDaemon::transfer_event(&em, &json).await;
                            }
                            if done {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    },
                    final_ev = &mut wait_done => {
                        let mut emitted_terminal = false;
                        let deadline = tokio::time::Instant::now() + Duration::from_millis(200);
                        loop {
                            match tokio::time::timeout_at(deadline, rx.recv()).await {
                                Ok(Ok(ev)) => {
                                    let done = matches!(
                                        ev,
                                        TransferEvent::Complete(_)
                                            | TransferEvent::Cancelled
                                            | TransferEvent::Failed(_)
                                    );
                                    if let Ok(json) = serde_json::to_string(&ev)
                                        && let Some(em) = daemon.emitter()
                                    {
                                        let _ = HyperClixDaemon::transfer_event(&em, &json).await;
                                    }
                                    if done {
                                        emitted_terminal = true;
                                        break;
                                    }
                                }
                                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {
                                    continue;
                                }
                                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed))
                                | Err(_) => break,
                            }
                        }
                        if !emitted_terminal
                            && let Ok(json) = serde_json::to_string(&final_ev)
                            && let Some(em) = daemon.emitter()
                        {
                            let _ = HyperClixDaemon::transfer_event(&em, &json).await;
                        }
                        break;
                    }
                }
            }
            daemon.state.lock().await.transfers.remove(&tid);
        });
        Ok(transfer_id)
    }

    async fn cancel_transfer(&self, transfer_id: &str) -> fdo::Result<()> {
        if let Some(task) = self.state.lock().await.transfers.remove(transfer_id) {
            task.cancel();
        }
        Ok(())
    }

    async fn set_relay_enabled(&self, enabled: bool) -> fdo::Result<()> {
        self.apply_relay_enabled(enabled).await.map_err(dbus_err)
    }

    async fn get_relay_state(&self) -> fdo::Result<String> {
        let monitor = self.state.lock().await.relay.clone();
        let dto = match monitor {
            Some(monitor) => {
                let state = monitor.state();
                RelayStateDto {
                    enabled: true,
                    app: state.app,
                    content: state.content,
                    channel_id: state.channel_id,
                    link_kind: state.link_kind.map(|k| format!("{k:?}")),
                }
            }
            None => RelayStateDto::default(),
        };
        serde_json::to_string(&dto).map_err(dbus_err)
    }

    async fn open_relay(&self) -> fdo::Result<String> {
        let monitor = self
            .state
            .lock()
            .await
            .relay
            .clone()
            .ok_or_else(|| fdo::Error::Failed("app relay is not enabled".into()))?;
        let result = match monitor.open_external_content().await.map_err(dbus_err)? {
            Some(RelayOpened::External(target)) => RelayOpenResult::External { target },
            Some(RelayOpened::File(path)) => RelayOpenResult::File {
                path: path.display().to_string(),
            },
            Some(RelayOpened::App(_)) | None => {
                let app = monitor
                    .state()
                    .app
                    .ok_or_else(|| fdo::Error::Failed("no active app or content to relay from phone".into()))?;
                if app.package.is_empty() {
                    return Err(fdo::Error::Failed(
                        "relay app package name is empty; cannot open app".into(),
                    ));
                }
                RelayOpenResult::App {
                    package: app.package,
                    name: app.name,
                }
            }
        };
        serde_json::to_string(&result).map_err(dbus_err)
    }

    async fn open_desktop(&self) -> fdo::Result<(String, OwnedFd)> {
        let (session, expected_session_id) = self.require_session_with_id().await?;
        let screen = session.open_desktop().await.map_err(dbus_err)?;
        self.open_screen_stream(screen, None, expected_session_id)
            .await
            .map_err(dbus_err)
    }

    async fn attach_screen(&self) -> fdo::Result<(String, OwnedFd)> {
        let (session, expected_session_id) = self.require_session_with_id().await?;
        let screen = session.attach_screen().await.map_err(dbus_err)?;
        self.open_screen_stream(screen, None, expected_session_id)
            .await
            .map_err(dbus_err)
    }

    async fn open_app(
        &self,
        package: &str,
        width: u32,
        height: u32,
        density: u32,
    ) -> fdo::Result<(String, OwnedFd)> {
        let (session, expected_session_id) = self.require_session_with_id().await?;
        let opts = AppOptions {
            width: (width != 0).then_some(width),
            height: (height != 0).then_some(height),
            density: (density != 0).then_some(density),
            prefer_phone_ime: false,
        };
        let screen = session.open_app(package, opts).await.map_err(dbus_err)?;
        self.open_screen_stream(screen, Some(package), expected_session_id)
            .await
            .map_err(dbus_err)
    }

    async fn send_screen_input(&self, stream_id: &str, input_json: &str) -> fdo::Result<()> {
        let input: ScreenInputDto = serde_json::from_str(input_json)
            .map_err(|e| fdo::Error::InvalidArgs(format!("invalid input_json: {e}")))?;
        self.dispatch_screen_input(stream_id, input).await
    }

    async fn resize_app_screen(
        &self,
        stream_id: &str,
        width: u32,
        height: u32,
    ) -> fdo::Result<()> {
        let screen = self
            .state
            .lock()
            .await
            .screens
            .get(stream_id)
            .map(|a| a.screen.clone())
            .ok_or_else(|| fdo::Error::InvalidArgs("unknown screen stream".into()))?;
        screen.resize_app(width, height).await.map_err(dbus_err)
    }

    async fn drop_files_to_screen(
        &self,
        stream_id: &str,
        paths: Vec<String>,
        x: i32,
        y: i32,
    ) -> fdo::Result<()> {
        let screen = self
            .state
            .lock()
            .await
            .screens
            .get(stream_id)
            .map(|a| a.screen.clone())
            .ok_or_else(|| fdo::Error::InvalidArgs("unknown screen stream".into()))?;
        let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        screen.drop_files(path_bufs, x, y).await.map_err(dbus_err)?;
        Ok(())
    }

    async fn request_screen_keyframe(&self, stream_id: &str) -> fdo::Result<()> {
        let st = self.state.lock().await;
        let active = st
            .screens
            .get(stream_id)
            .ok_or_else(|| fdo::Error::InvalidArgs("unknown screen stream".into()))?;
        if let Some(bridge) = &active.bridge {
            bridge.request_keyframe();
        }
        Ok(())
    }

    async fn close_screen(&self, stream_id: &str) -> fdo::Result<()> {
        self.release_screen(stream_id, false).await;
        Ok(())
    }

    async fn open_camera(
        &self,
        camera_id: u32,
        width: u32,
        height: u32,
    ) -> fdo::Result<(String, OwnedFd)> {
        self.open_camera_stream(camera_id, width, height).await
    }

    async fn close_camera(&self, stream_id: &str) -> fdo::Result<()> {
        self.release_camera(stream_id, false).await;
        Ok(())
    }

    #[zbus(signal)]
    pub(crate) async fn session_state_changed(
        em: &SignalEmitter<'_>,
        state_json: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn logs_emitted(
        em: &SignalEmitter<'_>,
        entries_json: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn login_finished(
        em: &SignalEmitter<'_>,
        ok: bool,
        message: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn clipboard_content_received(
        em: &SignalEmitter<'_>,
        content_json: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn clipboard_history_updated(
        em: &SignalEmitter<'_>,
        entry_json: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn ui_action_requested(
        em: &SignalEmitter<'_>,
        action: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn transfer_event(
        em: &SignalEmitter<'_>,
        event_json: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn relay_event(em: &SignalEmitter<'_>, event_json: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn screen_audio_changed(
        em: &SignalEmitter<'_>,
        stream_id: &str,
        focus_muted: bool,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn screen_config_changed(
        em: &SignalEmitter<'_>,
        stream_id: &str,
        config_json: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn error_occurred(em: &SignalEmitter<'_>, message: &str) -> zbus::Result<()>;
}
