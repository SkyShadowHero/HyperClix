//! Thin wrapper delegating structured tracing initialization to `hyperclix_ipc::logging`.
pub use hyperclix_ipc::logging::{LogRecord, LogSink, current_level, set_level};
use std::path::{Path, PathBuf};

const APP_KEEP: usize = 10;

/// Initialize structured app logging with an optional live log callback.
pub fn init_with_sink(
    directory: impl AsRef<Path>,
    application: &str,
    sink: Option<LogSink>,
) -> anyhow::Result<PathBuf> {
    let path = hyperclix_ipc::logging::init(hyperclix_ipc::logging::LogInitOptions {
        directory: directory.as_ref().to_path_buf(),
        file_prefix: "app-",
        keep_files: APP_KEEP,
        extra_silence: "",
        sink,
    })?;
    tracing::info!(
        target: "app",
        application,
        version = env!("CARGO_PKG_VERSION"),
        pid = std::process::id(),
        "HyperClix started"
    );
    Ok(path)
}
