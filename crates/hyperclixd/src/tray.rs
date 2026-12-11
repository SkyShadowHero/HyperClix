//! Pure-Rust D-Bus `StatusNotifierItem` system tray hosted inside `hyperclixd`.
//! Keeps quick status & controls available even when `hyperclix-ui` is closed.
use crate::{i18n, state::HyperClixDaemon};
use hyperclix_ipc::{SessionSummary, actions, process};
use ksni::{
    Category, Icon, MenuItem, Status, ToolTip, Tray, TrayMethods,
    menu::{CheckmarkItem, StandardItem},
};
use std::sync::OnceLock;

pub(crate) struct HyperClixTray {
    daemon: HyperClixDaemon,
    summary: SessionSummary,
    locale: String,
    runtime: tokio::runtime::Handle,
}

impl HyperClixTray {
    pub(crate) async fn spawn(daemon: HyperClixDaemon) -> Option<ksni::Handle<Self>> {
        let summary = daemon.build_session_summary().await;
        let locale = daemon.state.lock().await.language.clone();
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
        self.locale = i18n::resolve_locale(pref);
    }

    fn t<'a>(&self, key: &'a str) -> &'a str {
        i18n::translate(&self.locale, key)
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
        tray_icons().to_vec()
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
        self.spawn_ui(actions::SHOW);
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
                activate: Box::new(|this: &mut Self| this.spawn_ui(actions::SHOW)),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: self.t("tray.mirrorScreen").into(),
                enabled: connected,
                activate: Box::new(|this: &mut Self| this.spawn_ui(actions::OPEN_DESKTOP)),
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
                        let dir = daemon.state.lock().await.receive.borrow().dir.clone();
                        let _ = tokio::fs::create_dir_all(&dir).await;
                        if let Err(err) = open::that_detached(&dir) {
                            tracing::warn!(
                                "[hyperclixd] failed to open directory {}: {err}",
                                dir.display()
                            );
                        }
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

async fn launch_or_activate_ui(daemon: &HyperClixDaemon, action: &str) {
    if process::is_ui_running() {
        daemon.emit_ui_action(action).await;
        return;
    }
    let arg = format!("--action={action}");
    if let Err(err) = process::spawn_sibling("hyperclix-ui", &[&arg]) {
        tracing::warn!(
            "[hyperclixd] failed to launch hyperclix-ui: {err:#}; falling back to D-Bus signal"
        );
        daemon.emit_ui_action(action).await;
    }
}

/// Miuix `PhoneBackupRestore` symbol (Apache-2.0). The SVG source is rendered
/// at each exact tray size because StatusNotifierItem only carries ARGB32 pixmaps.
const TRAY_SIZES: [i32; 6] = [22, 24, 32, 48, 64, 128];
const TRAY_PNGS: [&[u8]; 6] = [
    include_bytes!("../assets/tray-22.png"),
    include_bytes!("../assets/tray-24.png"),
    include_bytes!("../assets/tray-32.png"),
    include_bytes!("../assets/tray-48.png"),
    include_bytes!("../assets/tray-64.png"),
    include_bytes!("../assets/tray-128.png"),
];

static TRAY_ICONS: OnceLock<Vec<Icon>> = OnceLock::new();

fn tray_icons() -> &'static [Icon] {
    TRAY_ICONS.get_or_init(|| {
        TRAY_SIZES
            .iter()
            .zip(TRAY_PNGS)
            .map(|(&size, png)| {
                let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
                    .expect("embedded tray icon must be a valid PNG")
                    .to_rgba8();
                assert_eq!(
                    image.dimensions(),
                    (size as u32, size as u32),
                    "embedded tray icon must be {size}x{size}"
                );
                let mut data = Vec::with_capacity((size * size * 4) as usize);
                for pixel in image.pixels() {
                    let [r, g, b, a] = pixel.0;
                    data.extend_from_slice(&[a, r, g, b]);
                }
                Icon {
                    width: size,
                    height: size,
                    data,
                }
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(icon: &Icon, x: i32, y: i32) -> [u8; 4] {
        let index = ((y * icon.width + x) * 4) as usize;
        [
            icon.data[index],
            icon.data[index + 1],
            icon.data[index + 2],
            icon.data[index + 3],
        ]
    }

    #[test]
    fn tray_icons_cover_panel_sizes_as_argb() {
        for (icon, &size) in tray_icons().iter().zip(&TRAY_SIZES) {
            assert_eq!((icon.width, icon.height), (size, size));
            assert_eq!(icon.data.len(), (size * size * 4) as usize);
            assert_eq!(pixel(icon, 0, 0)[0], 0, "canvas corner must stay transparent");
        }
    }
}
