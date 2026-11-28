//! Pure Session D-Bus `org.freedesktop.systemd1` autostart manager for `hyperclixd.service`.
//! Replaces shelling out to `systemctl --user`.
use serde::Serialize;
use zbus::Proxy;

const SYSTEMD_BUS: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const SYSTEMD_IFACE: &str = "org.freedesktop.systemd1.Manager";
const DAEMON_UNIT: &str = "hyperclixd.service";

#[derive(Clone, Copy, Debug, Serialize)]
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
        .map_err(|e| format!("连接 systemd 用户会话 D-Bus 失败：{e}"))?;
    if enabled {
        let _: (bool, Vec<(String, String, String)>) = proxy
            .call("EnableUnitFiles", &(vec![DAEMON_UNIT], false, true))
            .await
            .map_err(|e| format!("启用 {DAEMON_UNIT} 开机自启失败：{e}"))?;
    } else {
        let _: Vec<(String, String, String)> = proxy
            .call("DisableUnitFiles", &(vec![DAEMON_UNIT], false))
            .await
            .map_err(|e| format!("关闭 {DAEMON_UNIT} 开机自启失败：{e}"))?;
    }
    let _: () = proxy
        .call("Reload", &())
        .await
        .map_err(|e| format!("重载 systemd 用户配置失败：{e}"))?;
    Ok(get_autostart_status().await)
}

pub(crate) async fn restart_user_daemon() -> Result<(), String> {
    let proxy = manager_proxy()
        .await
        .map_err(|e| format!("连接 systemd 用户会话 D-Bus 失败：{e}"))?;
    let _: () = proxy
        .call("Reload", &())
        .await
        .map_err(|e| format!("重载 systemd 用户配置失败：{e}"))?;
    let _: zbus::zvariant::OwnedObjectPath = proxy
        .call("RestartUnit", &(DAEMON_UNIT, "replace"))
        .await
        .map_err(|e| format!("重启 {DAEMON_UNIT} 失败：{e}"))?;
    Ok(())
}
