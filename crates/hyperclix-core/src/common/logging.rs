//! HyperClix structured file, console, and live-sink tracing logs with runtime level reload.
use std::{
    fmt::Write as _,
    fs::{self, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, bail};
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{
    EnvFilter, Layer, Registry, fmt,
    layer::{Context as LayerContext, SubscriberExt},
    reload,
    util::SubscriberInitExt,
};

#[derive(Clone, Debug)]
pub struct LogRecord {
    pub ts_ms: u64,
    pub level: String,
    pub target: String,
    pub message: String,
}

type ReloadHandle = reload::Handle<EnvFilter, Registry>;
type LogSink = Arc<dyn Fn(LogRecord) + Send + Sync>;

static PATH: OnceLock<PathBuf> = OnceLock::new();
static RELOAD: OnceLock<ReloadHandle> = OnceLock::new();
static LEVEL: OnceLock<Mutex<String>> = OnceLock::new();

const APP_KEEP: usize = 10;

fn normalize_level(raw: &str) -> anyhow::Result<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "error" => Ok("error"),
        "warn" | "warning" => Ok("warn"),
        "info" => Ok("info"),
        "debug" => Ok("debug"),
        "trace" => Ok("trace"),
        other => bail!("unsupported log level: {other}"),
    }
}

fn build_filter(level: &str) -> EnvFilter {
    let spec = format!("{level},zbus=warn,h2=warn,hyper_util=warn");
    EnvFilter::try_new(&spec).unwrap_or_else(|_| EnvFilter::new(level))
}

fn initial_level_from_env() -> (EnvFilter, String) {
    if let Ok(raw) = std::env::var("HYPERCLIX_LOG").or_else(|_| std::env::var("RUST_LOG"))
        && let Ok(filter) = EnvFilter::try_new(&raw)
    {
        let lower = raw.to_ascii_lowercase();
        let label = if lower.contains("trace") {
            "trace"
        } else if lower.contains("debug") {
            "debug"
        } else if lower.contains("warn") {
            "warn"
        } else if lower.contains("error") {
            "error"
        } else {
            "info"
        };
        return (filter, label.to_owned());
    }
    (build_filter("info"), "info".to_owned())
}

#[derive(Default)]
struct MessageVisitor {
    message: String,
    fields: String,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(&mut self.message, "{value:?}");
        } else {
            if !self.fields.is_empty() {
                self.fields.push(' ');
            }
            let _ = write!(&mut self.fields, "{}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            if !self.fields.is_empty() {
                self.fields.push(' ');
            }
            let _ = write!(&mut self.fields, "{}={value}", field.name());
        }
    }
}

struct LiveLogLayer {
    sink: LogSink,
}

impl<S: Subscriber> Layer<S> for LiveLogLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: LayerContext<'_, S>) {
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let message = match (visitor.message.is_empty(), visitor.fields.is_empty()) {
            (false, true) => visitor.message,
            (true, false) => visitor.fields,
            (false, false) => format!("{} ({})", visitor.message, visitor.fields),
            (true, true) => String::new(),
        };
        let ts_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let meta = event.metadata();
        (self.sink)(LogRecord {
            ts_ms,
            level: meta.level().as_str().to_owned(),
            target: meta.target().to_owned(),
            message,
        });
    }
}

/// Initialize structured app logging with an optional live log callback.
pub fn init_with_sink(
    directory: impl AsRef<Path>,
    application: &str,
    sink: Option<LogSink>,
) -> anyhow::Result<PathBuf> {
    if let Some(path) = PATH.get() {
        return Ok(path.clone());
    }
    let directory = directory.as_ref();
    fs::create_dir_all(directory)
        .with_context(|| format!("create log directory {}", directory.display()))?;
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
        .with_context(|| format!("create app log {}", app_path.display()))?;
    let writer = tracing_appender::rolling::never(directory, app_path.file_name().unwrap());
    let (filter, level_label) = initial_level_from_env();
    let (filter_layer, reload_handle) = reload::Layer::new(filter);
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
    let live = sink.map(|sink| LiveLogLayer { sink });

    tracing_subscriber::registry()
        .with(filter_layer)
        .with(file_layer)
        .with(console)
        .with(live)
        .try_init()
        .context("initialize tracing logger")?;

    let _ = RELOAD.set(reload_handle);
    let _ = LEVEL.set(Mutex::new(level_label));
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

pub fn current_level() -> String {
    LEVEL
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.clone()))
        .unwrap_or_else(|| "info".to_owned())
}

pub fn set_level(level: &str) -> anyhow::Result<String> {
    let normalized = normalize_level(level)?;
    let handle = RELOAD.get().context("logging system is not initialized")?;
    handle
        .reload(build_filter(normalized))
        .context("failed to switch log level")?;
    if let Some(slot) = LEVEL.get()
        && let Ok(mut guard) = slot.lock()
    {
        *guard = normalized.to_owned();
    }
    tracing::info!(target: "app", level = normalized, "Log level updated");
    Ok(normalized.to_owned())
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
