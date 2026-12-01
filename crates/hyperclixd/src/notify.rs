//! Freedesktop desktop notifications (`org.freedesktop.Notifications`) for `hyperclixd`.
use crate::{i18n, tray};
use hyperclix_core::mishare::TransferSummary;
use hyperclix_ipc::APP_ID;
use std::{
    collections::{BTreeMap, HashMap},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex as StdMutex},
};
use zbus::{
    Connection, MatchRule, MessageStream,
    export::ordered_stream::OrderedStreamExt,
    message::Type as MessageType,
    zvariant::Value,
};

const MAX_TRACKED_NOTIFICATIONS: usize = 32;

#[derive(Clone, Debug)]
enum NotificationTarget {
    SingleFile { file: PathBuf, dir: PathBuf },
    Directory(PathBuf),
}

#[derive(Clone)]
pub(crate) struct Notifier {
    bus: Connection,
    targets: Arc<StdMutex<BTreeMap<u32, NotificationTarget>>>,
}

impl Notifier {
    pub(crate) fn start(bus: Connection) -> Self {
        let targets = Arc::new(StdMutex::new(BTreeMap::new()));
        let listener_bus = bus.clone();
        let listener_targets = targets.clone();
        tokio::spawn(async move {
            if let Err(err) = run_action_listener(listener_bus, listener_targets).await {
                tracing::debug!("[hyperclixd] notification action listener ended: {err:#}");
            }
        });
        Self { bus, targets }
    }

    pub(crate) async fn notify_files_received(
        &self,
        locale: &str,
        summary: &TransferSummary,
        fallback_dir: &Path,
    ) {
        if summary.files.is_empty() {
            return;
        }
        let size = format_bytes(summary.bytes);
        let open_dir_label = i18n::translate(locale, "notify.openDir");
        let open_file_label = i18n::translate(locale, "notify.openFile");

        let (title, body, actions, target) = if summary.files.len() == 1 {
            let item = &summary.files[0];
            let name = item
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&item.info.name);
            let dir = item
                .path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| fallback_dir.to_path_buf());
            (
                i18n::translate(locale, "notify.fileReceivedTitle").to_owned(),
                i18n::format(
                    locale,
                    "notify.fileReceivedSingle",
                    &[("name", name), ("size", &size)],
                ),
                vec![
                    "default",
                    open_dir_label,
                    "open-dir",
                    open_dir_label,
                    "open-file",
                    open_file_label,
                ],
                NotificationTarget::SingleFile {
                    file: item.path.clone(),
                    dir,
                },
            )
        } else {
            let count = summary.files.len().to_string();
            let first = &summary.files[0];
            let first_name = first
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&first.info.name);
            let dir = first
                .path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| fallback_dir.to_path_buf());
            (
                i18n::format(locale, "notify.filesReceivedTitle", &[("count", &count)]),
                i18n::format(
                    locale,
                    "notify.filesReceivedMulti",
                    &[("name", first_name), ("count", &count), ("size", &size)],
                ),
                vec!["default", open_dir_label, "open-dir", open_dir_label],
                NotificationTarget::Directory(dir),
            )
        };

        let proxy = match zbus::Proxy::new(
            &self.bus,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
        .await
        {
            Ok(p) => p,
            Err(err) => {
                tracing::debug!("[hyperclixd] notification proxy unavailable: {err}");
                return;
            }
        };

        let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
        hints.insert("desktop-entry", Value::from(APP_ID));
        hints.insert("category", Value::from("transfer.complete"));

        match proxy
            .call::<_, _, u32>(
                "Notify",
                &(
                    "HyperClix",
                    0u32,
                    APP_ID,
                    title.as_str(),
                    body.as_str(),
                    actions,
                    hints,
                    -1i32,
                ),
            )
            .await
        {
            Ok(id) => {
                if let Ok(mut map) = self.targets.lock() {
                    while map.len() >= MAX_TRACKED_NOTIFICATIONS {
                        if let Some((&oldest, _)) = map.iter().next() {
                            map.remove(&oldest);
                        } else {
                            break;
                        }
                    }
                    map.insert(id, target);
                }
            }
            Err(err) => {
                tracing::debug!("[hyperclixd] desktop notification skipped: {err}");
            }
        }
    }
}

async fn run_action_listener(
    bus: Connection,
    targets: Arc<StdMutex<BTreeMap<u32, NotificationTarget>>>,
) -> anyhow::Result<()> {
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface("org.freedesktop.Notifications")?
        .path("/org/freedesktop/Notifications")?
        .build();
    let mut stream = MessageStream::for_match_rule(rule, &bus, Some(32)).await?;
    while let Some(msg) = stream.next().await {
        let Ok(msg) = msg else { continue };
        let header = msg.header();
        match header.member().map(|m| m.as_str()) {
            Some("NotificationClosed") => {
                if let Ok((id, _reason)) = msg.body().deserialize::<(u32, u32)>()
                    && let Ok(mut map) = targets.lock()
                {
                    map.remove(&id);
                }
            }
            Some("ActionInvoked") => {
                let Ok((id, action)) = msg.body().deserialize::<(u32, String)>() else {
                    continue;
                };
                let target = targets.lock().ok().and_then(|map| map.get(&id).cloned());
                let Some(target) = target else { continue };
                let action_bus = bus.clone();
                tokio::spawn(async move {
                    handle_notification_action(&action_bus, target, &action).await;
                });
            }
            _ => {}
        }
    }
    Ok(())
}

async fn handle_notification_action(bus: &Connection, target: NotificationTarget, action: &str) {
    match (target, action) {
        (NotificationTarget::SingleFile { file, .. }, "open-file") => {
            open_file(bus, &file).await;
        }
        (NotificationTarget::SingleFile { file, dir }, _) => {
            reveal_in_file_manager(bus, &file, &dir).await;
        }
        (NotificationTarget::Directory(dir), _) => {
            tray::open_directory(bus, &dir).await;
        }
    }
}

async fn reveal_in_file_manager(bus: &Connection, file: &Path, dir: &Path) {
    if show_item_via_file_manager(bus, file).await.is_ok() {
        return;
    }
    tray::open_directory(bus, dir).await;
}

async fn show_item_via_file_manager(bus: &Connection, file: &Path) -> anyhow::Result<()> {
    let proxy = zbus::Proxy::new(
        bus,
        "org.freedesktop.FileManager1",
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1",
    )
    .await?;
    let uri = file_uri(file);
    let uris = [uri.as_str()];
    proxy.call::<_, _, ()>("ShowItems", &(&uris[..], "")).await?;
    Ok(())
}

async fn open_file_via_portal(bus: &Connection, file: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    let path = file.to_path_buf();
    let handle = tokio::task::spawn_blocking(move || {
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_CLOEXEC)
            .open(&path)
    })
    .await??;
    let owned: std::os::fd::OwnedFd = handle.into();
    let dbus_fd = zbus::zvariant::OwnedFd::from(owned);
    let proxy = zbus::Proxy::new(
        bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.OpenURI",
    )
    .await?;
    let options: HashMap<&str, Value<'_>> = HashMap::new();
    let _: zbus::zvariant::OwnedObjectPath =
        proxy.call("OpenFile", &("", dbus_fd, options)).await?;
    Ok(())
}

async fn open_file(bus: &Connection, file: &Path) {
    if open_file_via_portal(bus, file).await.is_ok() {
        return;
    }
    match Command::new("xdg-open")
        .arg(file)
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
                "[hyperclixd] failed to open file {} via xdg-open: {err}",
                file.display()
            );
        }
    }
}

fn file_uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx + 1 < UNITS.len() {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else if val >= 10.0 {
        format!("{val:.1} {}", UNITS[idx])
    } else {
        format!("{val:.2} {}", UNITS[idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_percent_encodes_spaces_and_unicode() {
        assert_eq!(
            file_uri(Path::new("/home/u/Downloads/my photo #1.jpg")),
            "file:///home/u/Downloads/my%20photo%20%231.jpg"
        );
        assert_eq!(
            file_uri(Path::new("/tmp/测试.txt")),
            "file:///tmp/%E6%B5%8B%E8%AF%95.txt"
        );
    }

    #[test]
    fn format_bytes_produces_readable_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(15 * 1024 * 1024), "15.0 MB");
    }
}
