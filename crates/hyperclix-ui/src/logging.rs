//! UI tracing logger delegating core setup/reload to `hyperclix_ipc::logging`,
//! while buffering recent entries and streaming batched `LogEntryDto` events to the WebView.
use hyperclix_ipc::{
    LogEntryDto, events,
    logging::{self as ipc_logging, LogInitOptions},
    paths,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex as StdMutex, OnceLock},
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;

const UI_LOG_KEEP: usize = 10;
const MAX_UI_BUFFER: usize = 500;

static BUFFER: OnceLock<StdMutex<VecDeque<LogEntryDto>>> = OnceLock::new();
static LIVE_TX: OnceLock<StdMutex<Option<mpsc::UnboundedSender<LogEntryDto>>>> = OnceLock::new();

pub(crate) fn init() {
    let _ = BUFFER.set(StdMutex::new(VecDeque::with_capacity(MAX_UI_BUFFER)));
    let _ = LIVE_TX.set(StdMutex::new(None));
    let _ = ipc_logging::init(LogInitOptions {
        directory: paths::logs_dir(),
        file_prefix: "ui-",
        keep_files: UI_LOG_KEEP,
        extra_silence: "tao=warn,wry=warn",
        sink: Some(Arc::new(|record| {
            let entry = LogEntryDto {
                ts_ms: record.ts_ms,
                level: record.level,
                source: "ui".into(),
                target: record.target,
                message: record.message,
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
        })),
    });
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
            let _ = app.emit(events::LOG_ENTRIES, &batch);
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
    ipc_logging::current_level()
}

pub(crate) fn set_level(level: &str) -> Result<String, String> {
    ipc_logging::set_level(level).map_err(|e| format!("{e:#}"))
}
