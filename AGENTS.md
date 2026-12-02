# HyperClix Engineering Rules (Permanent)

## 1. Use Mature Crates — Never Reinvent Wheels
- Prefer well-maintained Rust crates over hand-written parsers, protocol boilerplate, or state machines:
  - Path/env expansion: `shellexpand`
  - XDG base/user directories: `directories` (centralized in `hyperclix_ipc::paths`)
  - Opening files, directories, and URLs: `open` (or `tauri-plugin-opener` in UI commands)
  - `file://` URI encoding: `url`
  - Desktop notifications: `notify-rust` (`zbus` backend)
  - Systemd user unit control: pure `zbus` (`org.freedesktop.systemd1`)
- Before adding custom code for standard OS/desktop functionality, check `Cargo.toml` / `Cargo.lock` and crates.io first.

## 2. Never Shell Out with `Command::new(...)` for Desktop/System Utilities
- **Forbidden**: spawning external utilities via `std::process::Command` or `tokio::process::Command` such as `xdg-open`, `notify-send`, `systemctl`, `wl-copy`, `xclip`, `ip`, `nmcli`, etc. Always use the corresponding Rust crate or native D-Bus/netlink API.
- **Only exceptions**: launching HyperClix's own companion binaries (`hyperclixd`, `hyperclix-ui`, `hyperclix-p2pd`) or low-level Wi-Fi/driver daemons that have no pure-Rust replacement (`wpa_supplicant`, `iw` inside the isolated `hyperclix-p2pd` helper).

## 3. Single Source of Truth & Anti-Bloat
- Shared XDG paths (`hyperclix_ipc::paths`), daemon-facing settings (`hyperclix_ipc::DaemonSettings`), and tracing initialization (`hyperclix_ipc::logging`) live **once** in `hyperclix-ipc` and are reused by `hyperclix-core`, `hyperclixd`, and `hyperclix-ui`. Never copy-paste infrastructure across crates.
- Sync daemon settings atomically via a single typed DTO (`ApplySettings`), not per-field D-Bus setters or ad-hoc `serde_json::Value` parsing.
- Keep functions flat and concise (avoid deeply nested monolithic functions, dead wrappers, and `#[allow(...)]` lint suppressions).
- Keep all Rust backend logs/errors in English; put all user-facing strings in `ui/src/locales/*.json` with full key parity.
