//! Pure-Rust D-Bus `StatusNotifierItem` system tray hosted inside `hyperclixd`.
//! Keeps quick status & controls available even when `hyperclix-ui` is closed.
use crate::state::{HyperClixDaemon, ui_config_path};
use hyperclix_ipc::SessionSummary;
use ksni::{
    Category, Icon, MenuItem, Status, ToolTip, Tray, TrayMethods,
    menu::{CheckmarkItem, StandardItem},
};
use std::{
    collections::BTreeMap,
    process::{Command, Stdio},
    sync::OnceLock,
};

mod embedded_locales {
    include!(concat!(env!("OUT_DIR"), "/tray_locales.rs"));
}

type LocaleTable = BTreeMap<String, BTreeMap<String, String>>;

fn tray_locales() -> &'static LocaleTable {
    static TABLE: OnceLock<LocaleTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = LocaleTable::new();
        for &(code, raw) in embedded_locales::LOCALE_FILES {
            let Ok(serde_json::Value::Object(map)) = serde_json::from_str(raw) else {
                continue;
            };
            let mut tray_map = BTreeMap::new();
            for (k, v) in map {
                if k.starts_with("tray.")
                    && let serde_json::Value::String(s) = v
                {
                    tray_map.insert(k, s);
                }
            }
            if !tray_map.is_empty() {
                table.insert(code.to_owned(), tray_map);
            }
        }
        table
    })
}

fn system_locale_tag() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("C") && !trimmed.eq_ignore_ascii_case("POSIX") {
                let base = trimmed.split(['.', '@']).next().unwrap_or(trimmed);
                return base.replace('_', "-");
            }
        }
    }
    "en-US".to_owned()
}

fn resolve_locale(pref: &str) -> String {
    let table = tray_locales();
    let trimmed = pref.trim();
    let raw = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        system_locale_tag()
    } else {
        trimmed.replace('_', "-")
    };
    let lower = raw.to_ascii_lowercase();
    if let Some(exact) = table.keys().find(|k| k.to_ascii_lowercase() == lower) {
        return exact.clone();
    }
    let primary = lower.split('-').next().unwrap_or(&lower);
    if let Some(prefix) = table
        .keys()
        .find(|k| k.to_ascii_lowercase().split('-').next() == Some(primary))
    {
        return prefix.clone();
    }
    if table.contains_key("en-US") {
        "en-US".to_owned()
    } else {
        table.keys().next().cloned().unwrap_or_else(|| "en-US".to_owned())
    }
}

fn load_language_from_config() -> String {
    let Some(path) = ui_config_path() else {
        return "auto".to_owned();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return "auto".to_owned();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return "auto".to_owned();
    };
    json.get("language")
        .and_then(|v| v.as_str())
        .unwrap_or("auto")
        .to_owned()
}

fn lookup_tray<'a>(locale: &str, key: &'a str) -> &'a str {
    let table = tray_locales();
    if let Some(val) = table.get(locale).and_then(|m| m.get(key)) {
        return val.as_str();
    }
    if let Some(val) = table.get("en-US").and_then(|m| m.get(key)) {
        return val.as_str();
    }
    key
}

pub(crate) struct HyperClixTray {
    daemon: HyperClixDaemon,
    summary: SessionSummary,
    locale: String,
    runtime: tokio::runtime::Handle,
}

impl HyperClixTray {
    pub(crate) async fn spawn(daemon: HyperClixDaemon) -> Option<ksni::Handle<Self>> {
        let summary = daemon.build_session_summary().await;
        let locale = resolve_locale(&load_language_from_config());
        let tray = Self {
            daemon,
            summary,
            locale,
            runtime: tokio::runtime::Handle::current(),
        };
        match tray.assume_sni_available(true).spawn().await {
            Ok(handle) => {
                tracing::info!("[hyperclixd] StatusNotifierItem tray online");
                Some(handle)
            }
            Err(err) => {
                tracing::info!("[hyperclixd] system tray skipped: {err}");
                None
            }
        }
    }

    pub(crate) fn update_summary(&mut self, summary: SessionSummary) {
        self.summary = summary;
    }

    pub(crate) fn set_language(&mut self, pref: &str) {
        self.locale = resolve_locale(pref);
    }

    fn t<'a>(&self, key: &'a str) -> &'a str {
        lookup_tray(&self.locale, key)
    }

    fn spawn_ui(&self, action: &'static str) {
        let daemon = self.daemon.clone();
        self.runtime.spawn(async move {
            launch_or_activate_ui(&daemon, action).await;
        });
    }
}

impl Tray for HyperClixTray {
    fn id(&self) -> String {
        hyperclix_ipc::APP_ID.into()
    }

    fn category(&self) -> Category {
        Category::Hardware
    }

    fn title(&self) -> String {
        "HyperClix".into()
    }

    fn status(&self) -> Status {
        Status::Active
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![render_tray_icon(self.summary.connected)]
    }

    fn tool_tip(&self) -> ToolTip {
        let description = if self.summary.connected {
            let link = match self.summary.link_kind.as_deref() {
                Some("Direct") => "Wi-Fi Direct",
                Some("Lan") => self.t("tray.lan"),
                Some("Ble") => self.t("tray.bluetooth"),
                _ => self.t("tray.connected"),
            };
            let peer = if self.summary.peer_name.is_empty() {
                self.t("tray.phone")
            } else {
                &self.summary.peer_name
            };
            format!("{} · {peer} ({link})", self.t("tray.connected"))
        } else {
            self.t("tray.notConnected").into()
        };
        ToolTip {
            title: "HyperClix".into(),
            description,
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.spawn_ui("show");
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let connected = self.summary.connected;
        let status_label = if connected {
            let link = match self.summary.link_kind.as_deref() {
                Some("Direct") => "Wi-Fi Direct",
                Some("Lan") => self.t("tray.lan"),
                Some("Ble") => self.t("tray.bluetooth"),
                _ => self.t("tray.connected"),
            };
            let peer = if self.summary.peer_name.is_empty() {
                self.t("tray.phone")
            } else {
                &self.summary.peer_name
            };
            format!("● {peer} · {link}")
        } else {
            format!("○ {}", self.t("tray.notConnected"))
        };

        let clip_checked = self.summary.clipboard_enabled;
        let relay_checked = self.summary.relay_enabled;

        vec![
            MenuItem::Standard(StandardItem {
                label: status_label,
                enabled: false,
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: self.t("tray.openApp").into(),
                activate: Box::new(|this: &mut Self| this.spawn_ui("show")),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: self.t("tray.mirrorScreen").into(),
                enabled: connected,
                activate: Box::new(|this: &mut Self| this.spawn_ui("open_desktop")),
                ..Default::default()
            }),
            MenuItem::Checkmark(CheckmarkItem {
                label: self.t("tray.clipboardSync").into(),
                enabled: connected,
                checked: clip_checked,
                activate: Box::new(|this: &mut Self| {
                    let target = !this.summary.clipboard_enabled;
                    let daemon = this.daemon.clone();
                    this.runtime.spawn(async move {
                        if let Err(err) = daemon.apply_clipboard_enabled(target).await {
                            daemon
                                .emit_error(&format!("failed to toggle clipboard: {err:#}"))
                                .await;
                        }
                    });
                }),
                ..Default::default()
            }),
            MenuItem::Checkmark(CheckmarkItem {
                label: self.t("tray.appRelay").into(),
                enabled: connected,
                checked: relay_checked,
                activate: Box::new(|this: &mut Self| {
                    let target = !this.summary.relay_enabled;
                    let daemon = this.daemon.clone();
                    this.runtime.spawn(async move {
                        if let Err(err) = daemon.apply_relay_enabled(target).await {
                            daemon
                                .emit_error(&format!("failed to toggle app relay: {err:#}"))
                                .await;
                        }
                    });
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: self.t("tray.openReceived").into(),
                activate: Box::new(|this: &mut Self| {
                    let daemon = this.daemon.clone();
                    this.runtime.spawn(async move {
                        let dir = daemon.state.lock().await.received_dir.borrow().clone();
                        let _ = tokio::fs::create_dir_all(&dir).await;
                        open_directory(&daemon, &dir).await;
                    });
                }),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: self.t("tray.disconnect").into(),
                enabled: connected,
                activate: Box::new(|this: &mut Self| {
                    let daemon = this.daemon.clone();
                    this.runtime.spawn(async move {
                        daemon.cancel_connect_attempt().await;
                        daemon.teardown_session_if(None).await;
                    });
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: self.t("tray.quitDaemon").into(),
                activate: Box::new(|this: &mut Self| {
                    let daemon = this.daemon.clone();
                    this.runtime.spawn(async move {
                        daemon.request_shutdown().await;
                    });
                }),
                ..Default::default()
            }),
        ]
    }
}

async fn open_directory_via_portal(
    bus: &zbus::Connection,
    dir: &std::path::Path,
) -> anyhow::Result<()> {
    use std::collections::HashMap;
    use std::os::unix::fs::OpenOptionsExt;

    let dir_path = dir.to_path_buf();
    let file = tokio::task::spawn_blocking(move || {
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
            .open(&dir_path)
    })
    .await??;
    let owned: std::os::fd::OwnedFd = file.into();
    let dbus_fd = zbus::zvariant::OwnedFd::from(owned);
    let proxy = zbus::Proxy::new(
        bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.OpenURI",
    )
    .await?;
    let options: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
    let _: zbus::zvariant::OwnedObjectPath =
        proxy.call("OpenDirectory", &("", dbus_fd, options)).await?;
    Ok(())
}

async fn open_directory(daemon: &HyperClixDaemon, dir: &std::path::Path) {
    if let Err(err) = open_directory_via_portal(&daemon.bus, dir).await {
        tracing::debug!(
            "[hyperclixd] portal OpenDirectory failed ({err:#}); falling back to xdg-open"
        );
        match Command::new("xdg-open")
            .arg(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(spawn_err) => {
                tracing::warn!(
                    "[hyperclixd] failed to open directory {} via xdg-open: {spawn_err}",
                    dir.display()
                );
            }
        }
    }
}

fn ui_is_running() -> bool {
    let lock_path = if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        std::path::PathBuf::from(runtime_dir).join("hyperclix-ui.lock")
    } else {
        let uid = unsafe { libc::geteuid() };
        std::env::temp_dir().join(format!("hyperclix-ui-{uid}.lock"))
    };
    let Ok(file) = std::fs::OpenOptions::new().read(true).open(&lock_path) else {
        return false;
    };
    use std::os::fd::AsRawFd;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        // Lock was free: no UI process holds it; dropping `file` releases immediately.
        false
    } else {
        std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock
    }
}

async fn launch_or_activate_ui(daemon: &HyperClixDaemon, action: &str) {
    if ui_is_running() {
        daemon.emit_ui_action(action).await;
        return;
    }
    // Prefer sibling binary next to `hyperclixd` (dev/release builds), fallback to PATH.
    let bin = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("hyperclix-ui")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| std::path::PathBuf::from("hyperclix-ui"));
    let arg = format!("--action={action}");
    match Command::new(&bin)
        .arg(&arg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(err) => {
            tracing::warn!(
                "[hyperclixd] failed to launch {}: {err}; falling back to D-Bus signal",
                bin.display()
            );
            daemon.emit_ui_action(action).await;
        }
    }
}

/// Render a high-contrast 32x32 ARGB32 smartphone + status dot icon visible on both
/// light (e.g. KDE Breeze Light) and dark panels without external assets.
fn render_tray_icon(connected: bool) -> Icon {
    const SIZE: i32 = 32;
    let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
    let set_px = |buf: &mut [u8], x: i32, y: i32, a: u8, r: u8, g: u8, b: u8| {
        if (0..SIZE).contains(&x) && (0..SIZE).contains(&y) {
            let idx = ((y * SIZE + x) * 4) as usize;
            buf[idx] = a;
            buf[idx + 1] = r;
            buf[idx + 2] = g;
            buf[idx + 3] = b;
        }
    };

    // Solid dark-slate smartphone chassis (#1E232B) with crisp light rim (#E8EAED)
    // and inner screen (#313A49) so it pops cleanly on both white and black panels.
    for y in 2..=29 {
        for x in 7..=24 {
            let corner = (x == 7 || x == 24) && (y == 2 || y == 29);
            if corner {
                continue;
            }
            let on_rim = x == 7 || x == 24 || y == 2 || y == 29;
            let on_bezel = x == 8 || x == 23 || y == 3 || y == 4 || y == 27 || y == 28;
            if on_rim {
                set_px(&mut data, x, y, 225, 232, 234, 237);
            } else if on_bezel {
                set_px(&mut data, x, y, 255, 30, 35, 43);
            } else {
                set_px(&mut data, x, y, 255, 49, 58, 73);
            }
        }
    }
    // Top speaker notch & bottom home gesture bar
    for x in 13..=18 {
        set_px(&mut data, x, 6, 200, 175, 184, 198);
        set_px(&mut data, x, 24, 245, 240, 242, 245);
    }

    // Status indicator dot in bottom-right corner (center 24, 24, radius 4.5)
    let (dr, dg, db) = if connected {
        (46u8, 204u8, 113u8) // Vivid emerald #2ECC71
    } else {
        (156u8, 163u8, 175u8) // Medium slate #9CA3AF
    };
    for y in 18..=30 {
        for x in 18..=30 {
            let dx = x - 24;
            let dy = y - 24;
            let d2 = dx * dx + dy * dy;
            if d2 <= 16 {
                set_px(&mut data, x, y, 255, dr, dg, db);
            } else if d2 <= 28 {
                set_px(&mut data, x, y, 255, 24, 28, 35);
            }
        }
    }

    Icon {
        width: SIZE,
        height: SIZE,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tray_locales_resolve_and_lookup_all_keys() {
        assert_eq!(resolve_locale("en-US"), "en-US");
        assert_eq!(resolve_locale("zh-CN"), "zh-CN");
        assert_eq!(resolve_locale("zh_TW"), "zh-CN");
        assert_eq!(resolve_locale("xx-YY"), "en-US");

        for key in [
            "tray.lan",
            "tray.bluetooth",
            "tray.connected",
            "tray.phone",
            "tray.notConnected",
            "tray.openApp",
            "tray.mirrorScreen",
            "tray.clipboardSync",
            "tray.appRelay",
            "tray.openReceived",
            "tray.disconnect",
            "tray.quitDaemon",
        ] {
            assert_ne!(lookup_tray("en-US", key), key);
            assert_ne!(lookup_tray("zh-CN", key), key);
        }
        assert_eq!(lookup_tray("en-US", "tray.openApp"), "Open HyperClix");
    }
}
