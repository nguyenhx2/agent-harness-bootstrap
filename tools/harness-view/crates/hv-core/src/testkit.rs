//! Test helpers (ADR 0009). Compiled only for tests and with the `testkit` feature.
//!
//! `Sandbox` is the only way a test gets a data folder and a Claude Code folder: it creates both
//! in a fresh temp folder and points `HV_HOME` and `CLAUDE_CONFIG_DIR` at them for as long as it
//! lives. Sandboxes are serialised by a lock, because the environment is process-wide; outside a
//! sandbox `paths::data_dir()` and `paths::claude_dir()` panic in a test build.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

pub struct Sandbox {
    pub dir: PathBuf,
    pub home: PathBuf,
    pub claude: PathBuf,
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    _guard: MutexGuard<'static, ()>,
}

const VARS: [&str; 3] = ["HV_HOME", "CLAUDE_CONFIG_DIR", "HARNESS_VIEW_NO_UPDATE"];

impl Sandbox {
    pub fn new() -> Sandbox {
        let guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("hv-sandbox-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("hv-home");
        let claude = dir.join("claude");
        std::fs::create_dir_all(&home).expect("create sandbox data folder");
        std::fs::create_dir_all(&claude).expect("create sandbox Claude folder");
        let saved = VARS.iter().map(|v| (*v, std::env::var_os(v))).collect();
        // SAFETY: every write to these variables happens under LOCK, and only sandboxes write
        // them. A test that reads them outside a sandbox is the bug this module exists to stop.
        unsafe {
            std::env::set_var("HV_HOME", &home);
            std::env::set_var("CLAUDE_CONFIG_DIR", &claude);
            std::env::set_var("HARNESS_VIEW_NO_UPDATE", "1");
        }
        Sandbox { dir, home, claude, saved, _guard: guard }
    }

    /// Copy a fixture (`tests/<name>`) into the sandbox as its committed bytes (CRLF from a
    /// Windows checkout turned back into LF) and return the copy's root.
    pub fn repo(&self, fixture_name: &str) -> PathBuf {
        let dst = self.dir.join("repos").join(fixture_name);
        copy_as_committed(&fixture(fixture_name), &dst);
        dst
    }
}

impl Default for Sandbox {
    fn default() -> Self {
        Sandbox::new()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // SAFETY: still under LOCK (the guard is dropped after this body).
        unsafe {
            for (k, v) in &self.saved {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `tools/harness-view/tests/<name>`.
pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests").join(name)
}

/// Compare `bytes` with `tests/golden/<name>`; with `HV_GOLDEN_BLESS` set, write them instead.
/// Returns a description of the difference, or `None` when they match.
pub fn golden(name: &str, bytes: &[u8]) -> Option<String> {
    let path = fixture("golden").join(name);
    if std::env::var_os("HV_GOLDEN_BLESS").is_some() {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).expect("create golden folder");
        }
        std::fs::write(&path, bytes).expect("write golden file");
        return None;
    }
    match std::fs::read(&path) {
        Ok(want) if want == bytes => None,
        Ok(want) => Some(format!("{name}: {} bytes recorded, {} bytes now", want.len(), bytes.len())),
        Err(e) => Some(format!("{name}: no golden file ({e})")),
    }
}

/// Copy a tree, turning CRLF into LF in every file (every fixture blob is LF).
pub fn copy_as_committed(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("mkdir");
    for entry in std::fs::read_dir(src).expect("read fixture") {
        let entry = entry.expect("dir entry");
        let to = dst.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_as_committed(&entry.path(), &to);
        } else {
            let bytes = std::fs::read(entry.path()).expect("read fixture file");
            let mut out = Vec::with_capacity(bytes.len());
            let mut it = bytes.iter().peekable();
            while let Some(&b) = it.next() {
                if b == b'\r' && it.peek() == Some(&&b'\n') {
                    continue;
                }
                out.push(b);
            }
            std::fs::write(&to, out).expect("write fixture copy");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_panic_outside_a_sandbox_and_point_into_it_inside() {
        // Take the lock so no sandbox is alive in another test thread while we look.
        {
            let _g = LOCK.lock().unwrap_or_else(|p| p.into_inner());
            assert!(std::env::var_os("HV_HOME").is_none(), "HV_HOME is set outside a sandbox");
            assert!(std::panic::catch_unwind(crate::paths::data_dir).is_err(), "data_dir did not panic");
            assert!(std::panic::catch_unwind(crate::paths::claude_dir).is_err(), "claude_dir did not panic");
        }
        let s = Sandbox::new();
        assert_eq!(crate::paths::data_dir(), s.home);
        assert_eq!(crate::paths::claude_dir(), s.claude);
        let dir = s.dir.clone();
        drop(s);
        assert!(!dir.exists(), "the sandbox was not removed");
        assert!(std::env::var_os("HV_HOME").is_none(), "HV_HOME leaked out of the sandbox");
    }
}
