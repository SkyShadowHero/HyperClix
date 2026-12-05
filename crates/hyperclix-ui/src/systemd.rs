//! Pure Session D-Bus `org.freedesktop.systemd1` autostart manager for `hyperclixd.service`.
//! Replaces shelling out to `systemctl --user`.
use serde::Serialize;
use zbus::Proxy;

const SYSTEMD_BUS: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const SYSTEMD_IFACE: &str = "org.freedesktop.systemd1.Manager";
const DAEMON_UNIT: &str = "hyperclixd.service";

#[derive(Clone, Copy, Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub(crate) struct AutostartStatus {
    pub installed: bool,
    pub enabled: bool,
}

async fn manager_proxy() -> Result<Proxy<'static>, zbus::Error> {
    let conn = zbus::Connection::session().await?;
    Proxy::new(&conn, SYSTEMD_BUS, SYSTEMD_PATH, SYSTEMD_IFACE).await
}

pub(crate) async fn get_autostart_status() -> AutostartStatus {
    let Ok(proxy) = manager_proxy().await else {
        return AutostartStatus {
            installed: false,
            enabled: false,
        };
    };
    let state: Result<String, _> = proxy.call("GetUnitFileState", &(DAEMON_UNIT,)).await;
    match state {
        Ok(s) => AutostartStatus {
            installed: true,
            enabled: matches!(
                s.as_str(),
                "enabled" | "enabled-runtime" | "static" | "alias"
            ),
        },
        Err(_) => AutostartStatus {
            installed: false,
            enabled: false,
        },
    }
}

pub(crate) async fn set_autostart_enabled(enabled: bool) -> Result<AutostartStatus, String> {
    let proxy = manager_proxy()
        .await
        .map_err(|e| format!("failed to connect to systemd user D-Bus: {e}"))?;
    if enabled {
        let _: (bool, Vec<(String, String, String)>) = proxy
            .call("EnableUnitFiles", &(vec![DAEMON_UNIT], false, true))
            .await
            .map_err(|e| format!("failed to enable {DAEMON_UNIT} autostart: {e}"))?;
    } else {
        let _: Vec<(String, String, String)> = proxy
            .call("DisableUnitFiles", &(vec![DAEMON_UNIT], false))
            .await
            .map_err(|e| format!("failed to disable {DAEMON_UNIT} autostart: {e}"))?;
    }
    let _: () = proxy
        .call("Reload", &())
        .await
        .map_err(|e| format!("failed to reload systemd user daemon: {e}"))?;
    Ok(get_autostart_status().await)
}

pub(crate) async fn restart_user_daemon() -> Result<(), String> {
    let proxy = manager_proxy()
        .await
        .map_err(|e| format!("failed to connect to systemd user D-Bus: {e}"))?;
    let _: () = proxy
        .call("Reload", &())
        .await
        .map_err(|e| format!("failed to reload systemd user daemon: {e}"))?;
    let _: zbus::zvariant::OwnedObjectPath = proxy
        .call("RestartUnit", &(DAEMON_UNIT, "replace"))
        .await
        .map_err(|e| format!("failed to restart {DAEMON_UNIT}: {e}"))?;
    Ok(())
}
