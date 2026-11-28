//! Standard XDG base directories resolved via `directories`.
use directories::{BaseDirs, ProjectDirs};
use std::path::PathBuf;

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("xyz", "zeroform", "hyperclix")
}

pub fn data_dir() -> PathBuf {
    project_dirs()
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".local/share/hyperclix"))
}

pub fn cache_dir() -> PathBuf {
    project_dirs()
        .map(|d| d.cache_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".cache/hyperclix"))
}

pub fn state_dir() -> PathBuf {
    project_dirs()
        .and_then(|d| d.state_dir().map(PathBuf::from))
        .unwrap_or_else(|| {
            BaseDirs::new()
                .map(|b| b.home_dir().join(".local/state/hyperclix"))
                .unwrap_or_else(|| PathBuf::from(".local/state/hyperclix"))
        })
}

pub fn accounts_dir() -> PathBuf {
    data_dir().join("accounts")
}

pub fn received_dir() -> PathBuf {
    data_dir().join("received")
}

pub fn clipboard_cache_dir() -> PathBuf {
    cache_dir().join("clipboard")
}

pub fn logs_dir() -> PathBuf {
    state_dir().join("logs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_dirs_end_with_hyperclix() {
        assert_eq!(data_dir().file_name().unwrap(), "hyperclix");
        assert_eq!(cache_dir().file_name().unwrap(), "hyperclix");
        assert_eq!(state_dir().file_name().unwrap(), "hyperclix");
        assert_eq!(accounts_dir().file_name().unwrap(), "accounts");
    }
}
