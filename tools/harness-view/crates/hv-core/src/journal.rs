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
//! repeat the toggle. Every mutation recovers before it begins (`lock`), so a
//! leftover journal is rolled back by the next toggle or edit in that
//! repository; `recover` does the same on its own.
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
//! - Paths are repository-relative and `/`-separated, and name only the files a
//!   mutation changes: `.claude/settings.json`, `.claude/disabled.json`,
//!   `.claude/state/references.json`, or an item file (`.md`, `.sh`, `.ps1`)
//!   directly in `.claude/{rules,commands,hooks,agents}/` or in the same
//!   directories under `.claude/disabled/`. Each must still be inside `.claude/`
//!   once symlinks are followed.
//! - Every field is required. A value in `originals` is a string (the original
//!   contents) or `null` ("did not exist: remove it on recovery"), nothing else.
//! - Keys are sorted, indent 2, trailing newline, no timestamp.
//! - A journal that does not parse, breaks this schema anywhere, or names any
//!   other path is left in place and reported, never guessed at: it is checked
//!   in full before recovery touches the disk.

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
    let path = crate::contain::writable_file(root, &root.join(LOCK))?;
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

/// The only files a mutation ever changes, as repository-relative paths. A
/// journal naming anything else did not come from a mutation and is refused.
const FIXED_TARGETS: &[&str] =
    &[".claude/settings.json", ".claude/disabled.json", ".claude/state/references.json"];
/// The item directories a toggle moves between, active and quarantined.
const ITEM_DIRS: &[&str] = &["rules", "commands", "hooks", "agents"];
/// The extensions an item file carries.
const ITEM_EXTS: &[&str] = &[".md", ".sh", ".ps1"];

/// Is `rel` one of the files a mutation touches: a fixed file, or an item file
/// directly in `.claude/<kind>s/` or `.claude/disabled/<kind>s/`?
fn is_target(rel: &str) -> bool {
    if FIXED_TARGETS.contains(&rel) {
        return true;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    let (dir, file) = match parts.as_slice() {
        [".claude", dir, file] => (*dir, *file),
        [".claude", "disabled", dir, file] => (*dir, *file),
        _ => return false,
    };
    ITEM_DIRS.contains(&dir)
        && ITEM_EXTS.iter().any(|ext| file.len() > ext.len() && file.ends_with(ext))
        && !file.starts_with('.')
}

/// A repository-relative path a journal may name: plain `/`-separated
/// components, one of the files a mutation touches (`is_target`), and - after
/// every symlink is followed - still inside the repository's own `.claude/`.
/// Checking against the root alone is not enough: a `.claude/agents` that is a
/// link to `docs/` passes that check and would let a journal rewrite or delete
/// `docs/<anything>.md`.
fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let plain = !rel.contains('\\')
        && rel.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains(':'));
    if !plain || !rel.starts_with(".claude/") {
        return Err(format!("refused: {JOURNAL} names `{rel}`, which is not a path under .claude/"));
    }
    if !is_target(rel) {
        return Err(format!(
            "refused: {JOURNAL} names `{rel}`, which no toggle or editor ever changes"
        ));
    }
    let claude = crate::contain::within_root(root, &root.join(".claude"))?;
    let mut p = root.to_path_buf();
    for part in rel.split('/') {
        p.push(part);
    }
    // The entry itself, not what a link at the end points to: a move renames
    // the link, and an original is never restored through one (see parse).
    crate::contain::entry_within_root(&claude, &p).map_err(|_| {
        format!("refused: {JOURNAL} names `{rel}`, which a symlink carries out of .claude/")
    })
}

fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// The repository-relative form of `path`, for the journal.
pub fn rel(root: &Path, path: &Path) -> Result<String, String> {
    let root_c = root.canonicalize().map_err(|e| format!("root: {e}"))?;
    let path_c = crate::contain::entry_within_root(root, path)?;
    let r = path_c
        .strip_prefix(&root_c)
        .map_err(|_| format!("{} is outside the repository", crate::paths::shown(path)))?;
    let parts: Vec<String> = r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let joined = parts.join("/");
    // A mutation never journals a path its own recovery would refuse.
    resolve(root, &joined)?;
    Ok(joined)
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
        if is_link(path) {
            return Err(format!("refused: {r} is a symbolic link; harness-view does not write through a link"));
        }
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
        let path = crate::contain::writable_file(root, &root.join(JOURNAL))?;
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

/// A journal, checked in full: every field present with the right type, every
/// path a legitimate target. Nothing on disk is touched until this returns Ok,
/// so a malformed journal changes nothing and stays where it is.
struct Parsed {
    moves: Vec<(PathBuf, PathBuf)>,
    /// None: the file did not exist before the mutation, so recovery removes it.
    originals: Vec<(PathBuf, Option<String>)>,
}

const OPS: &[&str] = &["disable", "enable", "agent", "reference"];

fn parse(root: &Path, text: &str) -> Result<Parsed, String> {
    let bad = |why: &str| {
        format!(
            "{JOURNAL} is left from an interrupted change but {why}; nothing was changed - \
             fix or remove it by hand"
        )
    };
    let doc: Value = serde_json::from_str(text).map_err(|e| bad(&format!("does not parse ({e})")))?;
    let obj = doc.as_object().ok_or_else(|| bad("is not a JSON object"))?;
    if let Some(k) = obj.keys().find(|k| !["version", "op", "item", "originals", "moves"].contains(&k.as_str())) {
        return Err(bad(&format!("has an unknown field `{k}`")));
    }
    if obj.get("version").and_then(|v| v.as_u64()) != Some(1) {
        return Err(bad("has a missing or unknown version"));
    }
    if !obj.get("op").and_then(|v| v.as_str()).is_some_and(|op| OPS.contains(&op)) {
        return Err(bad("has a missing or unknown `op`"));
    }
    if !obj.get("item").is_some_and(|v| v.is_string()) {
        return Err(bad("has no string `item`"));
    }
    let Some(moves_in) = obj.get("moves").and_then(|m| m.as_array()) else {
        return Err(bad("has no `moves` array"));
    };
    let mut moves = Vec::new();
    for (i, m) in moves_in.iter().enumerate() {
        let pair = m.as_object().filter(|o| o.len() == 2).and_then(|o| {
            Some((o.get("from")?.as_str()?, o.get("to")?.as_str()?))
        });
        let Some((from, to)) = pair else {
            return Err(bad(&format!("move {i} is not {{\"from\": string, \"to\": string}}")));
        };
        moves.push((resolve(root, from)?, resolve(root, to)?));
    }
    let Some(originals_in) = obj.get("originals").and_then(|o| o.as_object()) else {
        return Err(bad("has no `originals` object"));
    };
    let mut originals = Vec::new();
    for (k, v) in originals_in {
        let original = match v {
            Value::String(t) => Some(t.clone()),
            Value::Null => None,
            _ => return Err(bad(&format!("records `{k}` as neither a string nor null"))),
        };
        let path = resolve(root, k)?;
        // Restoring an original rewrites the file, so it must not be a link -
        // the same rule every writer follows (contain::writable_file).
        if is_link(&path) {
            return Err(format!(
                "refused: {JOURNAL} names `{k}`, which is a symbolic link; nothing was changed - \
                 fix or remove it by hand"
            ));
        }
        originals.push((path, original));
    }
    Ok(Parsed { moves, originals })
}

/// Roll a leftover journal back. Caller holds the lock.
fn recover_locked(root: &Path) -> Result<(), String> {
    let jpath = root.join(JOURNAL);
    let text = match fs::read_to_string(&jpath) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("could not read {JOURNAL}: {e}")),
    };
    let Parsed { moves, originals } = parse(root, &text)?;
    for (from, to) in moves.iter().rev() {
        // Existence of the directory entry, not of what it points to: a moved relative
        // symlink can dangle in quarantine and must still be moved back.
        if to.symlink_metadata().is_ok() && from.symlink_metadata().is_err() {
            if let Some(dir) = from.parent() {
                fs::create_dir_all(dir).map_err(|e| format!("recovery: mkdir: {e}"))?;
            }
            fs::rename(to, from).map_err(|e| format!("recovery: move back failed: {e}"))?;
        }
    }
    for (path, original) in &originals {
        match original {
            Some(t) => {
                if fs::read_to_string(path).ok().as_deref() != Some(t.as_str()) {
                    crate::toggle::atomic_write(path, t)
                        .map_err(|e| format!("recovery: restore failed: {e}"))?;
                }
            }
            None => {
                if path.exists() {
                    fs::remove_file(path).map_err(|e| format!("recovery: remove failed: {e}"))?;
                }
            }
        }
    }
    commit(root)
}
