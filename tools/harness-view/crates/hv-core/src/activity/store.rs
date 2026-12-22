//! What the tracker learned, per repository, and its cache file (ADR 0005 points 3 and 7).
//! Adapted from ccsk (MIT), src/activity.rs (`ActivityStore`).
//!
//! The cache is `<data dir>/activity/<root id>.json`, written with `write_cache` at most every
//! three minutes and when the tracker stops, and deleted when activity is turned off for the
//! repository. It holds counts, ids, times and cursors; text only ever as a `TextRef`.

use super::cursor::{self, Cursor, Poll};
use super::hooklog::{self, Verdict};
use super::state::{self, Ledger};
use super::transcript::{self, SessionState};
use super::{fs, inside, registry, Millis, RunStatus, Snapshot, LIVE_WINDOW};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
/// Sessions shown, newest first.
const SHOW: usize = 50;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActivityStore {
    version: u32,
    pub sessions: BTreeMap<String, SessionState>,
    hook_cursor: Cursor,
    pub verdicts: Vec<Verdict>,
    has_hook_log: bool,
    ledger_cursor: Cursor,
    pub ledger: Ledger,
    #[serde(skip)]
    dirty: bool,
}

pub fn cache_file(root: &Path) -> PathBuf {
    crate::paths::data_dir().join("activity").join(format!("{}.json", crate::paths::root_id(root)))
}

/// Forget a repository's activity: its cache file goes.
pub fn delete_cache(root: &Path) {
    let p = cache_file(root);
    if let Err(e) = std::fs::remove_file(&p) {
        if e.kind() != std::io::ErrorKind::NotFound {
            crate::log::warn(format!("activity: could not delete {}: {e}", p.display()));
        }
    }
}

/// The transcripts that may belong to `root`: Claude Code names a project folder after its cwd, so
/// the root's folder and those of folders below it. Whether a transcript belongs is decided by the
/// cwd recorded inside it, never by the folder name.
fn transcripts_of(root: &Path) -> Vec<(String, PathBuf, (u64, Millis))> {
    let shown = root.to_string_lossy();
    let slug = crate::paths::encode_project_dir(shown.trim_start_matches(r"\\?\").trim_end_matches(['/', '\\']));
    let projects = crate::paths::claude_projects_dir();
    let Ok(rd) = fs::read_dir(&projects) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // Windows paths compare without case.
        let (n, sl) = if cfg!(windows) { (name.to_lowercase(), slug.to_lowercase()) } else { (name.clone(), slug.clone()) };
        let ours = n == sl || n.starts_with(&format!("{sl}-"));
        if !ours || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(files) = fs::read_dir(&e.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(id) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            let stamp = f.metadata().map(|m| (m.len(), fs::mtime_ms(&m))).unwrap_or_default();
            out.push((id, p, stamp));
        }
    }
    // Newest first, so a tight budget goes to what is happening now.
    out.sort_by_key(|e| std::cmp::Reverse(e.2 .1));
    out
}

fn tail(path: &Path, cur: &mut Cursor, budget: &mut u64, mut each: impl FnMut(&[u8]), reset: impl FnOnce()) -> bool {
    match cursor::poll(path, cur, None, budget) {
        Ok(Poll::Lines(lines)) => {
            for (_, l) in &lines {
                each(l);
            }
            !lines.is_empty()
        }
        Ok(Poll::Reset) => {
            reset();
            true
        }
        Ok(Poll::Unchanged) => false,
        Err(_) => false,
    }
}

impl ActivityStore {
    pub fn load(root: &Path) -> ActivityStore {
        match crate::store::read_json::<ActivityStore>(&cache_file(root)) {
            Some(s) if s.version == VERSION => s,
            _ => ActivityStore { version: VERSION, ..ActivityStore::default() },
        }
    }

    pub fn save(&mut self, root: &Path) {
        self.version = VERSION;
        match serde_json::to_vec(self) {
            Ok(bytes) => {
                if let Err(e) = crate::store::write_cache(&cache_file(root), &bytes) {
                    crate::log::warn(format!("activity cache: {e:#}"));
                }
            }
            Err(e) => crate::log::warn(format!("activity cache: {e}")),
        }
        self.dirty = false;
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Read what is new in every source of `root`, within about `budget` bytes, and say what it
    /// all amounts to now.
    pub fn poll(&mut self, root: &Path, budget: &mut u64, now: Millis) -> Snapshot {
        let hook = hooklog::path(root);
        self.has_hook_log = hook.is_file();
        let mut verdicts = std::mem::take(&mut self.verdicts);
        let mut reset = false;
        self.dirty |= tail(&hook, &mut self.hook_cursor, budget, |l| verdicts.extend(hooklog::parse(l)), || reset = true);
        if reset {
            verdicts.clear();
        }
        let over = verdicts.len().saturating_sub(hooklog::KEEP);
        verdicts.drain(..over);
        self.verdicts = verdicts;

        let mut ledger = std::mem::take(&mut self.ledger);
        let mut reset = false;
        self.dirty |= tail(&state::ledger_path(root), &mut self.ledger_cursor, budget, |l| ledger.add(l), || reset = true);
        self.ledger = if reset { Ledger::default() } else { ledger };

        for (id, path, stamp) in transcripts_of(root) {
            let st = self.sessions.entry(id.clone()).or_insert_with(|| SessionState::new(&id, &path));
            let before = st.cursors.clone();
            transcript::poll_session(st, Some(stamp), budget);
            self.dirty |= st.cursors != before;
        }

        let live: HashSet<String> = registry::read_session_files_in(&crate::paths::claude_sessions_dir())
            .into_iter()
            .filter(|f| f.cwd.as_deref().is_none_or(|c| inside(c, root)))
            .map(|f| f.session_id)
            .collect();
        let mut sessions: Vec<_> = self
            .sessions
            .values()
            .filter(|s| s.act.cwd.as_deref().is_some_and(|c| inside(c, root)))
            .map(|s| {
                let mut a = s.act.clone();
                a.live = live.contains(&a.session_id) && a.last_seen.is_some_and(|t| now.saturating_sub(t) < LIVE_WINDOW);
                if !a.live {
                    for r in a.agents.iter_mut().filter(|r| r.status == RunStatus::Running) {
                        r.status = RunStatus::Unknown;
                    }
                }
                a
            })
            .collect();
        sessions.sort_by_key(|s| std::cmp::Reverse(s.last_seen));
        sessions.truncate(SHOW);
        let unknown_lines = sessions.iter().map(|s| s.unknown_lines).sum();
        Snapshot {
            root: root.to_path_buf(),
            sessions,
            verdicts: self.verdicts.clone(),
            has_hook_log: self.has_hook_log,
            ledger: self.ledger.clone(),
            now,
            unknown_lines,
        }
    }
}
