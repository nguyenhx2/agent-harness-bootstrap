//! Serialised, recoverable mutations of a harness: the hook/rule/command/agent
//! toggle and the agent and reference editors.
//!
//! A toggle is several filesystem steps - rewrite settings.json, move one or two
//! files into quarantine, rewrite disabled.json - and each step on its own is
//! atomic, but the sequence is not. A process killed between "registration
//! removed from settings.json" and "registration saved in disabled.json" used to
//! lose the registration for good. Two toggles at once could each read
//! disabled.json, add their own entry and write it back, and one entry would be
//! gone.
//!
//! So every mutation:
//!   1. takes an exclusive OS lock on `.claude/state/toggle.lock` (released by
//!      the OS if the process dies, so a crash never leaves the harness locked);
//!   2. recovers any journal a previous, interrupted mutation left behind;
//!   3. writes `.claude/state/toggle-journal.json` - every file it is about to
//!      rewrite, with its ORIGINAL contents, and every move it is about to make -
//!      before it changes anything;
//!   4. makes its changes;
//!   5. deletes the journal.
//!
//! Recovery always rolls BACK, to the state before the interrupted mutation:
//! the moves are undone in reverse order, then every recorded file gets its
//! original contents back (or is removed, if it did not exist). Rolling back is
//! always possible from the journal alone, whereas rolling forward would need the
//! intent re-derived. The result is the old valid state, and the user can simply
//! repeat the toggle. `harness-view serve` recovers on start, and every mutation
//! recovers before it begins.
//!
//! The journal is a shared contract with harness-toggle.py, which must read and
//! write the same file the same way:
//!
//! ```json
//! {
//!   "version": 1,
//!   "op": "disable",
//!   "item": "hook/graph-stale",
//!   "originals": {
//!     ".claude/disabled.json": "{\n  \"disabled\": [],\n  \"version\": 1\n}\n",
//!     ".claude/settings.json": "{ ... the whole original file ... }",
//!     ".claude/state/references.json": null
//!   },
//!   "moves": [
//!     { "from": ".claude/hooks/graph-stale.sh", "to": ".claude/disabled/hooks/graph-stale.sh" }
//!   ]
//! }
//! ```
//!
//! - `op` is `disable`, `enable`, `agent` or `reference`; `item` is free text for
//!   a human reading the file. Recovery uses only `originals` and `moves`.
//! - Paths are repository-relative, `/`-separated, and must sit under `.claude/`.
//!   `null` in `originals` means "did not exist: remove it on recovery".
//! - Keys are sorted, indent 2, trailing newline, no timestamp.
//! - A journal that does not parse, or names a path outside `.claude/`, is left
//!   in place and reported, never guessed at.

use crate::scan::sort_keys_deep;
use serde_json::{json, Map, Value};
use std::cell::Cell;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const JOURNAL: &str = ".claude/state/toggle-journal.json";
pub const LOCK: &str = ".claude/state/toggle.lock";

/// How long a mutation waits for another one to finish before giving up. A
/// toggle takes milliseconds; anything waiting this long is stuck, and saying so
/// beats hanging the request.
const LOCK_WAIT: Duration = Duration::from_secs(5);

thread_local! {
    /// Test hook: fail with an "interrupted" error after this many steps, leaving
    /// the journal behind exactly as a killed process would.
    static FAIL_AFTER: Cell<Option<usize>> = const { Cell::new(None) };
}

/// For tests: make the next mutations on THIS thread stop after `steps`
/// filesystem changes, as if the process had been killed there. `None` clears it.
#[doc(hidden)]
pub fn inject_interruption_after(steps: Option<usize>) {
    FAIL_AFTER.with(|c| c.set(steps));
}

/// An exclusive hold on a repository's mutations. Dropping it releases the lock.
pub struct Held {
    _file: File,
    steps: usize,
}

impl Held {
    /// Mark one filesystem change done. Returns the injected interruption, if a
    /// test asked for one at this point.
    pub fn step(&mut self) -> Result<(), String> {
        self.steps += 1;
        if FAIL_AFTER.with(|c| c.get()) == Some(self.steps) {
            return Err(format!("interrupted after step {} (injected)", self.steps));
        }
        Ok(())
    }
}

/// Take the lock for `root`, then recover whatever an interrupted mutation left.
pub fn lock(root: &Path) -> Result<Held, String> {
    let path = crate::contain::within_root(root, &root.join(LOCK))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("could not create .claude/state: {e}"))?;
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("could not open {LOCK}: {e}"))?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) if start.elapsed() < LOCK_WAIT => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(fs::TryLockError::WouldBlock) => {
                return Err(format!(
                    "another change to this harness is still running (it holds {LOCK}); try again"
                ))
            }
            Err(fs::TryLockError::Error(e)) => return Err(format!("could not lock {LOCK}: {e}")),
        }
    }
    let held = Held { _file: file, steps: 0 };
    recover_locked(root)?;
    Ok(held)
}

/// Recover on start: take the lock, roll back a leftover journal, let go.
/// Returns what was done, for the log.
pub fn recover(root: &Path) -> Result<Option<String>, String> {
    if !root.join(JOURNAL).exists() {
        return Ok(None);
    }
    let _held = lock(root)?;
    Ok(Some(format!("rolled back an interrupted change recorded in {JOURNAL}")))
}

/// A repository-relative path a journal may name: under `.claude/`, plain
/// components only, and resolving inside the root.
fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let ok = rel.starts_with(".claude/")
        && !rel.contains('\\')
        && rel.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains(':'));
    if !ok {
        return Err(format!("{JOURNAL} names `{rel}`, which is not a path under .claude/"));
    }
    let mut p = root.to_path_buf();
    for part in rel.split('/') {
        p.push(part);
    }
    crate::contain::within_root(root, &p)
}

/// The repository-relative form of `path`, for the journal.
pub fn rel(root: &Path, path: &Path) -> Result<String, String> {
    let root_c = root.canonicalize().map_err(|e| format!("root: {e}"))?;
    let path_c = crate::contain::within_root(root, path)?;
    let r = path_c
        .strip_prefix(&root_c)
        .map_err(|_| format!("{} is outside the repository", path.display()))?;
    let parts: Vec<String> = r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Ok(parts.join("/"))
}

/// What a mutation is about to do, written before it does any of it.
pub struct Plan {
    pub op: &'static str,
    pub item: String,
    /// (repo-relative path, original contents or None when absent)
    pub originals: Vec<(String, Option<String>)>,
    /// (repo-relative from, repo-relative to)
    pub moves: Vec<(String, String)>,
}

impl Plan {
    pub fn new(op: &'static str, item: impl Into<String>) -> Self {
        Plan { op, item: item.into(), originals: Vec::new(), moves: Vec::new() }
    }

    /// Record a file's current contents (or its absence) before it is changed.
    pub fn keep(&mut self, root: &Path, path: &Path) -> Result<(), String> {
        let r = rel(root, path)?;
        let original = match fs::read_to_string(path) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("could not read {r} to journal it: {e}")),
        };
        if !self.originals.iter().any(|(p, _)| *p == r) {
            self.originals.push((r, original));
        }
        Ok(())
    }

    pub fn moving(&mut self, root: &Path, from: &Path, to: &Path) -> Result<(), String> {
        self.moves.push((rel(root, from)?, rel(root, to)?));
        Ok(())
    }

    /// Persist the plan. Nothing may change on disk before this returns Ok.
    pub fn write(&self, root: &Path) -> Result<(), String> {
        let mut originals = Map::new();
        for (p, c) in &self.originals {
            originals.insert(p.clone(), c.clone().map(Value::String).unwrap_or(Value::Null));
        }
        let moves: Vec<Value> =
            self.moves.iter().map(|(f, t)| json!({ "from": f, "to": t })).collect();
        let doc = json!({
            "version": 1,
            "op": self.op,
            "item": self.item,
            "originals": originals,
            "moves": moves,
        });
        let mut text = serde_json::to_string_pretty(&sort_keys_deep(&doc))
            .map_err(|e| format!("could not serialise the journal: {e}"))?;
        text.push('\n');
        let path = crate::contain::within_root(root, &root.join(JOURNAL))?;
        crate::toggle::atomic_write(&path, &text).map_err(|e| format!("could not write {JOURNAL}: {e}"))
    }
}

/// A mutation failed for a real reason (a locked file, a full disk) part way
/// through: put everything back now rather than at the next start. An injected
/// interruption is left alone - it stands for a process that is already dead.
pub fn roll_back(root: &Path, _held: &Held, why: &str) -> String {
    if why.ends_with("(injected)") {
        return why.to_string();
    }
    match recover_locked(root) {
        Ok(()) => format!("{why} - every change was rolled back"),
        Err(e) => format!("{why} - and rolling back failed too ({e}); {JOURNAL} is kept for the next start"),
    }
}

/// The mutation finished: the journal has nothing left to protect.
pub fn commit(root: &Path) -> Result<(), String> {
    match fs::remove_file(root.join(JOURNAL)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("could not remove {JOURNAL}: {e}")),
    }
}

/// Roll a leftover journal back. Caller holds the lock.
fn recover_locked(root: &Path) -> Result<(), String> {
    let jpath = root.join(JOURNAL);
    let text = match fs::read_to_string(&jpath) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("could not read {JOURNAL}: {e}")),
    };
    let doc: Value = serde_json::from_str(&text).map_err(|e| {
        format!("{JOURNAL} is left from an interrupted change but does not parse ({e}); fix or remove it by hand")
    })?;
    if doc.get("version").and_then(|v| v.as_u64()) != Some(1) {
        return Err(format!("{JOURNAL} has an unknown version; fix or remove it by hand"));
    }
    // Validate every path before touching anything, so a bad entry cannot leave
    // recovery half done.
    let mut moves = Vec::new();
    for m in doc.get("moves").and_then(|m| m.as_array()).cloned().unwrap_or_default() {
        let from = m.get("from").and_then(|x| x.as_str()).unwrap_or("");
        let to = m.get("to").and_then(|x| x.as_str()).unwrap_or("");
        moves.push((resolve(root, from)?, resolve(root, to)?));
    }
    let mut originals = Vec::new();
    for (k, v) in doc.get("originals").and_then(|o| o.as_object()).cloned().unwrap_or_default() {
        originals.push((resolve(root, &k)?, v));
    }
    for (from, to) in moves.iter().rev() {
        if to.exists() && !from.exists() {
            if let Some(dir) = from.parent() {
                fs::create_dir_all(dir).map_err(|e| format!("recovery: mkdir: {e}"))?;
            }
            fs::rename(to, from).map_err(|e| format!("recovery: move back failed: {e}"))?;
        }
    }
    for (path, original) in &originals {
        match original {
            Value::String(t) => {
                if fs::read_to_string(path).ok().as_deref() != Some(t.as_str()) {
                    crate::toggle::atomic_write(path, t)
                        .map_err(|e| format!("recovery: restore failed: {e}"))?;
                }
            }
            _ => {
                if path.exists() {
                    fs::remove_file(path).map_err(|e| format!("recovery: remove failed: {e}"))?;
                }
            }
        }
    }
    commit(root)
}
