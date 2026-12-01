//! Standard XDG base directories resolved via `directories`.
use crate::Result;
use anyhow::{bail, ensure};
use directories::{BaseDirs, ProjectDirs, UserDirs};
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

fn lookup_path_var(name: &str) -> Option<String> {
    if let Ok(val) = std::env::var(name)
        && !val.is_empty()
    {
        return Some(val);
    }
    match name {
        "HOME" => BaseDirs::new().map(|b| b.home_dir().to_string_lossy().into_owned()),
        "XDG_DOWNLOAD_DIR" => {
            UserDirs::new().and_then(|u| u.download_dir().map(|p| p.to_string_lossy().into_owned()))
        }
        "XDG_DESKTOP_DIR" => {
            UserDirs::new().and_then(|u| u.desktop_dir().map(|p| p.to_string_lossy().into_owned()))
        }
        "XDG_DOCUMENTS_DIR" => {
            UserDirs::new().and_then(|u| u.document_dir().map(|p| p.to_string_lossy().into_owned()))
        }
        "XDG_PICTURES_DIR" => {
            UserDirs::new().and_then(|u| u.picture_dir().map(|p| p.to_string_lossy().into_owned()))
        }
        "XDG_VIDEOS_DIR" => {
            UserDirs::new().and_then(|u| u.video_dir().map(|p| p.to_string_lossy().into_owned()))
        }
        "XDG_MUSIC_DIR" => {
            UserDirs::new().and_then(|u| u.audio_dir().map(|p| p.to_string_lossy().into_owned()))
        }
        _ => None,
    }
}

fn expand_vars_with<F>(input: &str, lookup: &F) -> Result<String>
where
    F: Fn(&str) -> Option<String>,
{
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'$' {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if i + 1 >= bytes.len() {
            out.push('$');
            break;
        }
        match bytes[i + 1] {
            b'$' => {
                out.push('$');
                i += 2;
            }
            b'{' => {
                let start = i + 2;
                let mut depth = 1usize;
                let mut j = start;
                while j < bytes.len() && depth > 0 {
                    if bytes[j] == b'$' && j + 1 < bytes.len() && bytes[j + 1] == b'{' {
                        depth += 1;
                        j += 2;
                        continue;
                    }
                    if bytes[j] == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    j += 1;
                }
                ensure!(
                    depth == 0,
                    "unclosed environment variable reference in path"
                );
                let expr = &input[start..j];
                let (name, fallback) = match expr.split_once(":-") {
                    Some((n, fb)) => (n, Some(fb)),
                    None => (expr, None),
                };
                ensure!(
                    !name.is_empty()
                        && name
                            .bytes()
                            .enumerate()
                            .all(|(idx, b)| {
                                if idx == 0 {
                                    b.is_ascii_alphabetic() || b == b'_'
                                } else {
                                    b.is_ascii_alphanumeric() || b == b'_'
                                }
                            }),
                    "invalid environment variable name `{name}`"
                );
                if let Some(val) = lookup(name) {
                    out.push_str(&val);
                } else if let Some(fb) = fallback {
                    out.push_str(&expand_vars_with(fb, lookup)?);
                } else {
                    bail!("environment variable `{name}` is not set");
                }
                i = j + 1;
            }
            b if b.is_ascii_alphabetic() || b == b'_' => {
                let start = i + 1;
                let mut j = start + 1;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                let name = &input[start..j];
                let Some(val) = lookup(name) else {
                    bail!("environment variable `{name}` is not set");
                };
                out.push_str(&val);
                i = j;
            }
            _ => {
                out.push('$');
                i += 1;
            }
        }
    }
    Ok(out)
}

fn expand_user_path_with<F>(raw: &str, lookup: &F) -> Result<PathBuf>
where
    F: Fn(&str) -> Option<String>,
{
    let trimmed = raw.trim();
    ensure!(!trimmed.is_empty(), "directory path cannot be empty");
    let expanded_tilde = if trimmed == "~" {
        lookup("HOME").ok_or_else(|| anyhow::anyhow!("cannot resolve `~`: HOME is not set"))?
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        let home =
            lookup("HOME").ok_or_else(|| anyhow::anyhow!("cannot resolve `~`: HOME is not set"))?;
        format!("{}/{}", home.trim_end_matches('/'), rest)
    } else {
        trimmed.to_owned()
    };
    let expanded = expand_vars_with(&expanded_tilde, lookup)?;
    let path = PathBuf::from(expanded.trim());
    ensure!(
        path.is_absolute(),
        "directory path must be absolute after expanding environment variables: `{}`",
        path.display()
    );
    Ok(path)
}

/// Expand leading `~` and `$VAR` / `${VAR}` / `${VAR:-default}` references in a
/// user-configured directory path, requiring an absolute resulting path.
pub fn expand_user_path(raw: &str) -> Result<PathBuf> {
    expand_user_path_with(raw, &lookup_path_var)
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

    #[test]
    fn expand_user_path_handles_tilde_env_fallback_and_errors() {
        let lookup = |name: &str| -> Option<String> {
            match name {
                "HOME" => Some("/home/tester".into()),
                "XDG_DOWNLOAD_DIR" => Some("/home/tester/Downloads".into()),
                "CUSTOM_SUB" => Some("HyperClix".into()),
                _ => None,
            }
        };

        assert_eq!(
            expand_user_path_with("~/Downloads", &lookup).unwrap(),
            PathBuf::from("/home/tester/Downloads")
        );
        assert_eq!(
            expand_user_path_with("~", &lookup).unwrap(),
            PathBuf::from("/home/tester")
        );
        assert_eq!(
            expand_user_path_with("$HOME/Inbox/$CUSTOM_SUB", &lookup).unwrap(),
            PathBuf::from("/home/tester/Inbox/HyperClix")
        );
        assert_eq!(
            expand_user_path_with("${XDG_DOWNLOAD_DIR}/${CUSTOM_SUB}", &lookup).unwrap(),
            PathBuf::from("/home/tester/Downloads/HyperClix")
        );
        assert_eq!(
            expand_user_path_with("${MISSING_DIR:-$HOME/Fallback}", &lookup).unwrap(),
            PathBuf::from("/home/tester/Fallback")
        );
        assert_eq!(
            expand_user_path_with("/tmp/cost_$$_dir", &lookup).unwrap(),
            PathBuf::from("/tmp/cost_$_dir")
        );

        assert!(expand_user_path_with("$UNSET_VAR/files", &lookup).is_err());
        assert!(expand_user_path_with("${HOME/unclosed", &lookup).is_err());
        assert!(expand_user_path_with("relative/path", &lookup).is_err());
        assert!(expand_user_path_with("   ", &lookup).is_err());
    }
}
