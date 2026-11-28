//! Unprivileged `systemd --user` HyperClix daemon (`hyperclixd`, D1 architecture).
//!
//! Owns account identity, active Lyra session & link upgrades, clipboard sync,
//! MiShare send/receive, relay monitor, apps list, and screen/camera protocol
//! handles. Streams raw MPEG-TS / H.264 / HEVC video to frontends over Unix
//! `socketpair` `OwnedFd` passed via Session D-Bus (`xyz.zeroform.HyperClix.Daemon`).

mod account;
mod clipboard_bridge;
mod dbus;
mod media;
mod native_clipboard;
mod state;
mod tray;
mod x11_clipboard;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use hyperclix_core::{AccountStore, logging, paths};
use hyperclix_ipc::{DAEMON_BUS_NAME, DAEMON_OBJECT_PATH};
use state::{DaemonState, HyperClixDaemon};
use std::{path::PathBuf, sync::Arc};
use tokio::sync::Mutex;
use zbus::Connection;

#[derive(Debug, Parser)]
#[command(
    name = "hyperclixd",
    version,
    about = "HyperClix unprivileged user session daemon (xyz.zeroform.HyperClix.Daemon)"
)]
struct Cli {
    /// Override log directory (defaults to XDG state dir `logs/`).
    #[arg(long)]
    log_dir: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    ensure!(
        unsafe { libc::geteuid() } != 0,
        "hyperclixd 禁止以 root 运行；请作为普通用户或 systemd --user 服务运行"
    );

    let log_dir = cli.log_dir.unwrap_or_else(paths::logs_dir);
    let _log_path = logging::init(&log_dir, "hyperclixd")?;

    let bus = Connection::session()
        .await
        .context("连接 Session D-Bus 失败")?;
    let initial_account = match AccountStore::default_store().load_active().await {
        Ok(Some((record, account))) => {
            tracing::info!(
                "[hyperclixd] auto-loaded active account {} (short_id={})",
                record.id,
                account.short_id()
            );
            Some(account)
        }
        Ok(None) => None,
        Err(err) => {
            tracing::warn!("[hyperclixd] active account auto-load skipped: {err:#}");
            None
        }
    };
    let (daemon_state, mut shutdown_rx) = DaemonState::new(initial_account);
    let daemon = HyperClixDaemon {
        state: Arc::new(Mutex::new(daemon_state)),
        bus: bus.clone(),
    };
    bus.object_server()
        .at(DAEMON_OBJECT_PATH, daemon.clone())
        .await
        .context("注册 hyperclixd D-Bus 对象失败")?;
    bus.request_name(DAEMON_BUS_NAME)
        .await
        .with_context(|| format!("申请 Session D-Bus 名称 {DAEMON_BUS_NAME} 失败"))?;

    if let Some(handle) = tray::HyperClixTray::spawn(daemon.clone()).await {
        daemon.state.lock().await.tray = Some(handle);
    }

    tracing::info!(
        "[hyperclixd] online on Session D-Bus name={DAEMON_BUS_NAME} path={DAEMON_OBJECT_PATH}"
    );

    let mut sigterm =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = async {
            match &mut sigterm {
                Some(sig) => { sig.recv().await; }
                None => std::future::pending::<()>().await,
            }
        } => {}
        _ = shutdown_rx.wait_for(|stop| *stop) => {}
    }

    tracing::info!("[hyperclixd] shutting down gracefully");
    let tray = daemon.state.lock().await.tray.take();
    if let Some(tray) = tray {
        tray.shutdown().await;
    }
    daemon.cleanup_login().await;
    daemon.teardown_session_if(None).await;
    Ok(())
}
