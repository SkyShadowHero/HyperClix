//! Unified UI tracing logger: writes `ui-*.log`, retains an in-memory ring buffer,
//! supports runtime level reloads, and streams batched `LogEntryDto` events to the WebView.
use crate::config;
use hyperclix_ipc::LogEntryDto;
use std::{
    collections::VecDeque,
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    sync::{Mutex as StdMutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;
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

const UI_LOG_KEEP: usize = 10;
const MAX_UI_BUFFER: usize = 500;

type ReloadHandle = reload::Handle<EnvFilter, Registry>;

static RELOAD: OnceLock<ReloadHandle> = OnceLock::new();
static LEVEL: OnceLock<StdMutex<String>> = OnceLock::new();
static BUFFER: OnceLock<StdMutex<VecDeque<LogEntryDto>>> = OnceLock::new();
static LIVE_TX: OnceLock<StdMutex<Option<mpsc::UnboundedSender<LogEntryDto>>>> = OnceLock::new();

fn build_filter(level: &str) -> EnvFilter {
    let spec = format!("{level},zbus=warn,h2=warn,hyper_util=warn,tao=warn,wry=warn");
    EnvFilter::try_new(&spec).unwrap_or_else(|_| EnvFilter::new(level))
}

fn normalize_level(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "error" => Ok("error"),
        "warn" | "warning" => Ok("warn"),
        "info" => Ok("info"),
        "debug" => Ok("debug"),
        "trace" => Ok("trace"),
        other => Err(format!("unsupported log level: {other}")),
    }
}

fn initial_filter_from_env() -> (EnvFilter, String) {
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

struct UiLogLayer;

impl<S: Subscriber> Layer<S> for UiLogLayer {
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
        let entry = LogEntryDto {
            ts_ms,
            level: meta.level().as_str().to_owned(),
            source: "ui".into(),
            target: meta.target().to_owned(),
            message,
        };
        if let Some(buf) = BUFFER.get()
            && let Ok(mut guard) = buf.lock()
        {
            if guard.len() >= MAX_UI_BUFFER {
                guard.pop_front();
            }
            guard.push_back(entry.clone());
        }
        if let Some(slot) = LIVE_TX.get()
            && let Ok(guard) = slot.lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(entry);
        }
    }
}

pub(crate) fn init() {
    let _ = BUFFER.set(StdMutex::new(VecDeque::with_capacity(MAX_UI_BUFFER)));
    let _ = LIVE_TX.set(StdMutex::new(None));
    let (filter, level_label) = initial_filter_from_env();
    let (filter_layer, reload_handle) = reload::Layer::new(filter);
    let _ = RELOAD.set(reload_handle);
    let _ = LEVEL.set(StdMutex::new(level_label));

    let log_dir = config::logs_dir();
    let file_writer = (|| -> Option<StdMutex<File>> {
        fs::create_dir_all(&log_dir).ok()?;
        if let Ok(entries) = fs::read_dir(&log_dir) {
            let mut logs: Vec<_> = entries
                .filter_map(Result::ok)
                .filter_map(|e| {
                    let name = e.file_name();
                    let s = name.to_string_lossy();
                    if !s.starts_with("ui-") || !s.ends_with(".log") {
                        return None;
                    }
                    Some((e.metadata().ok()?.modified().ok()?, e.path()))
                })
                .collect();
            logs.sort_by_key(|(m, _)| *m);
            for (_, path) in logs.into_iter().rev().skip(UI_LOG_KEEP) {
                let _ = fs::remove_file(path);
            }
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|t| t.as_secs())
            .unwrap_or(0);
        let path = log_dir.join(format!("ui-{stamp}-{}.log", std::process::id()));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .mode(0o600)
            .open(path)
            .ok()?;
        Some(StdMutex::new(file))
    })();

    let file_layer = file_writer.map(|writer| {
        fmt::layer()
            .with_writer(writer)
            .with_ansi(false)
            .with_target(true)
    });
    let console_layer = fmt::layer()
        .with_writer(std::io::stdout)
        .with_target(false)
        .with_filter(EnvFilter::new("warn"));

    let _ = tracing_subscriber::registry()
        .with(filter_layer)
        .with(file_layer)
        .with(console_layer)
        .with(UiLogLayer)
        .try_init();
}

pub(crate) fn attach_app(app: AppHandle) {
    let (tx, mut rx) = mpsc::unbounded_channel::<LogEntryDto>();
    if let Some(slot) = LIVE_TX.get()
        && let Ok(mut guard) = slot.lock()
    {
        *guard = Some(tx);
    }
    tauri::async_runtime::spawn(async move {
        let mut batch = Vec::with_capacity(64);
        while let Some(first) = rx.recv().await {
            batch.push(first);
            tokio::time::sleep(Duration::from_millis(100)).await;
            while batch.len() < 64
                && let Ok(more) = rx.try_recv()
            {
                batch.push(more);
            }
            let _ = app.emit("log://entries", &batch);
            batch.clear();
        }
    });
}

pub(crate) fn recent_entries() -> Vec<LogEntryDto> {
    BUFFER
        .get()
        .and_then(|b| b.lock().ok().map(|g| g.iter().cloned().collect()))
        .unwrap_or_default()
}

pub(crate) fn current_level() -> String {
    LEVEL
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.clone()))
        .unwrap_or_else(|| "info".to_owned())
}

pub(crate) fn set_level(level: &str) -> Result<String, String> {
    let normalized = normalize_level(level)?;
    let handle = RELOAD.get().ok_or_else(|| "UI logging not initialized".to_owned())?;
    handle
        .reload(build_filter(normalized))
        .map_err(|e| format!("failed to switch UI log level: {e}"))?;
    if let Some(slot) = LEVEL.get()
        && let Ok(mut guard) = slot.lock()
    {
        *guard = normalized.to_owned();
    }
    Ok(normalized.to_owned())
}
