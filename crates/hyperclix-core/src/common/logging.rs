//! HyperClix structured file + console run logs.
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::Context;
use tracing_subscriber::{EnvFilter, Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt};

static PATH: OnceLock<PathBuf> = OnceLock::new();

const APP_KEEP: usize = 10;

/// Initialize structured app logging. Safe to call once per process; later calls return the same path.
pub fn init(directory: impl AsRef<Path>, application: &str) -> anyhow::Result<PathBuf> {
    if let Some(path) = PATH.get() {
        return Ok(path.clone());
    }
    let directory = directory.as_ref();
    fs::create_dir_all(directory)
        .with_context(|| format!("创建日志目录 {}", directory.display()))?;
    prune(directory, "app-", APP_KEEP);

    let pid = std::process::id();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .unwrap_or(0);
    let app_path = directory.join(format!("app-{stamp}-{pid}.log"));

    OpenOptions::new()
        .create_new(true)
        .append(true)
        .mode(0o600)
        .open(&app_path)
        .with_context(|| format!("创建应用日志 {}", app_path.display()))?;
    let writer = tracing_appender::rolling::never(directory, app_path.file_name().unwrap());
    let filter = EnvFilter::try_from_env("HYPERCLIX_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .unwrap_or_else(|_| EnvFilter::new("info"));
    let file_layer = fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_level(true)
        .with_thread_ids(false)
        .with_thread_names(false);
    let console = fmt::layer()
        .with_writer(std::io::stdout)
        .with_ansi(true)
        .with_target(false)
        .with_filter(EnvFilter::new("warn"));
    tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(console)
        .try_init()
        .context("初始化 tracing 日志")?;

    let _ = PATH.set(app_path.clone());
    tracing::info!(
        target: "app",
        application,
        version = env!("CARGO_PKG_VERSION"),
        pid,
        "HyperClix started"
    );
    Ok(app_path)
}

fn prune(directory: &Path, prefix: &str, keep: usize) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut logs = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with(prefix) || !name.ends_with(".log") {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect::<Vec<_>>();
    logs.sort_by_key(|(modified, _)| *modified);
    for (_, path) in logs.into_iter().rev().skip(keep) {
        let _ = fs::remove_file(path);
    }
}
