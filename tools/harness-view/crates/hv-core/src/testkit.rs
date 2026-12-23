//! Test helpers (ADR 0009). Compiled only for tests and with the `testkit` feature.
//!
//! `Sandbox` is the only way a test gets a data folder and a Claude Code folder: it creates both
//! in a fresh temp folder and points `HV_HOME` and `CLAUDE_CONFIG_DIR` at them for as long as it
//! lives. Sandboxes are serialised by a lock, because the environment is process-wide; outside a
//! sandbox `paths::data_dir()` and `paths::claude_dir()` panic in a test build.

pub mod large;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    /// This thread has a sandbox. A second one would wait for the first without an end, and every
    /// other test behind it.
    static HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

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
        assert!(!HERE.get(), "this test has a sandbox already: drop it before the next one");
        let guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
        HERE.set(true);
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
        HERE.set(false);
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

/// Copy a tree as committed: CRLF turns into LF in every file (every fixture blob is LF), and a
/// file that `tools/harness-view/.gitignore` lists under `tests/` is left out. Those are outputs
/// older tools wrote into the fixtures (a 1.x `harness-view scan` put `harness-graph.json` in
/// `tests/fixture/.claude/state/`); git never shows them, so a checkout that has one would
/// otherwise hand every test a file the repository does not contain.
pub fn copy_as_committed(src: &Path, dst: &Path) {
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let skip: Vec<PathBuf> = ignored_under_tests().iter().filter_map(|rel| tool.join(rel).canonicalize().ok()).collect();
    copy_tree(src, dst, &skip);
}

/// The `tests/` entries of `tools/harness-view/.gitignore`, relative to `tools/harness-view`.
fn ignored_under_tests() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.gitignore");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| l.starts_with("tests/")).map(str::to_string).collect()
}

fn copy_tree(src: &Path, dst: &Path, skip: &[PathBuf]) {
    std::fs::create_dir_all(dst).expect("mkdir");
    for entry in std::fs::read_dir(src).expect("read fixture") {
        let entry = entry.expect("dir entry");
        let to = dst.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_tree(&entry.path(), &to, skip);
            continue;
        }
        if !skip.is_empty() && entry.path().canonicalize().is_ok_and(|p| skip.contains(&p)) {
            continue;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// It waited for itself before, and a whole run hung without a word.
    #[test]
    fn a_second_sandbox_on_one_thread_fails_at_once() {
        let first = Sandbox::new();
        assert!(std::panic::catch_unwind(Sandbox::new).is_err());
        drop(first);
        Sandbox::new();
    }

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

    /// A file git ignores in a fixture never reaches a test's copy (#86: a stale
    /// `harness-graph.json` left by a 1.x scan in one checkout broke the Maps test there only).
    #[test]
    fn a_copy_leaves_out_what_git_ignores_in_the_fixtures() {
        let ignored = ignored_under_tests();
        assert!(ignored.iter().any(|l| l == "tests/fixture/.claude/state/harness-graph.json"), "{ignored:?}");
        let sb = Sandbox::new();
        let src = sb.dir.join("src");
        std::fs::create_dir_all(src.join("state")).unwrap();
        std::fs::write(src.join("state/kept.json"), "a\r\nb\n").unwrap();
        std::fs::write(src.join("state/generated.json"), "{}").unwrap();
        let dst = sb.dir.join("dst");
        copy_tree(&src, &dst, &[src.join("state/generated.json").canonicalize().unwrap()]);
        assert_eq!(std::fs::read(dst.join("state/kept.json")).unwrap(), b"a\nb\n");
        assert!(!dst.join("state/generated.json").exists(), "an ignored file was copied");
        // And a real fixture copy carries none of the ignored paths.
        let repo = sb.repo("fixture");
        for rel in ignored.iter().filter_map(|l| l.strip_prefix("tests/fixture/")) {
            assert!(!repo.join(rel).exists(), "{rel} reached the fixture copy");
        }
    }
}
