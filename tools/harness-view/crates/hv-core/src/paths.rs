// Adapted from ccsk (MIT), src/paths.rs.
//! Where the app keeps its own files, and where Claude Code keeps its. Every path the app writes
//! or the activity reader opens comes from here, so one place decides what a sandbox replaces
//! (ADR 0009):
//!
//! | Variable | Replaces |
//! |---|---|
//! | `HV_HOME` | the app's data folder |
//! | `CLAUDE_CONFIG_DIR` | Claude Code's folder (`~/.claude`) |
//!
//! Under `cfg(test)` and the `testkit` feature both functions panic when their variable is unset:
//! a test that would otherwise read or write the developer's real folders stops instead.
//! `testkit::Sandbox` is the way a test gets both.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const APP_DIR: &str = "harness-view";

/// True in a test build: the real folders are off limits.
const SANDBOXED: bool = cfg!(any(test, feature = "testkit"));

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn home() -> PathBuf {
    let h = if cfg!(windows) { var("USERPROFILE") } else { var("HOME") };
    h.unwrap_or_else(|| PathBuf::from("."))
}

/// The app's data folder: `HV_HOME`, else the per-user application data folder of the system
/// (`%LOCALAPPDATA%\harness-view`, `~/Library/Application Support/harness-view`,
/// `$XDG_DATA_HOME/harness-view` or `~/.local/share/harness-view`).
pub fn data_dir() -> PathBuf {
    match try_data_dir() {
        Some(p) => p,
        None => panic!("HV_HOME is not set: a test must run inside hv_core::testkit::Sandbox"),
    }
}

/// `data_dir`, or `None` in a test build outside a sandbox. For the log, which must never be the
/// reason a test panics.
pub(crate) fn try_data_dir() -> Option<PathBuf> {
    if let Some(p) = var("HV_HOME") {
        return Some(p);
    }
    if SANDBOXED {
        return None;
    }
    let base = if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData").join("Local"))
    } else if cfg!(target_os = "macos") {
        home().join("Library").join("Application Support")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local").join("share"))
    };
    Some(base.join(APP_DIR))
}

/// Claude Code's folder: `CLAUDE_CONFIG_DIR`, else `~/.claude`.
pub fn claude_dir() -> PathBuf {
    if let Some(p) = var("CLAUDE_CONFIG_DIR") {
        return p;
    }
    if SANDBOXED {
        panic!("CLAUDE_CONFIG_DIR is not set: a test must run inside hv_core::testkit::Sandbox");
    }
    home().join(".claude")
}

pub fn claude_sessions_dir() -> PathBuf {
    claude_dir().join("sessions")
}

pub fn claude_projects_dir() -> PathBuf {
    claude_dir().join("projects")
}

/// Claude Code's folder name for a project: every character that is not ASCII alphanumeric
/// becomes `-` (`C:\Users\me` -> `C--Users-me`).
pub fn encode_project_dir(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// A stable id for a repository root, used to key its caches and preferences: the first 16 hex
/// characters of the SHA-256 of the canonical path. The same folder reached by two spellings gets
/// one id; a path that cannot be canonicalised is hashed as given.
pub fn root_id(root: &Path) -> String {
    let canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let text = canon.to_string_lossy().replace('\\', "/");
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The folder of the running executable (for the update and the bundled scripts).
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

pub fn config_file() -> PathBuf {
    data_dir().join("config.json")
}

pub fn log_file() -> Option<PathBuf> {
    try_data_dir().map(|d| d.join("harness-view.log"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_like_claude_code() {
        assert_eq!(encode_project_dir("C:\\Users\\me"), "C--Users-me");
        assert_eq!(encode_project_dir("/home/a.b/x_y"), "-home-a-b-x-y");
    }

    #[test]
    fn root_id_is_sixteen_hex_and_stable() {
        let d = std::env::temp_dir();
        let a = root_id(&d);
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(a, root_id(&d.join(".")));
    }
}
