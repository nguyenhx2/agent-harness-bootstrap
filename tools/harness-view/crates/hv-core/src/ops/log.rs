//! The operations log: one JSON line per run in `<data dir>/ops-log/<root id>.jsonl`, with the
//! id, the arguments, the outcome, the exit code, the duration and when it ended (ADR 0006, point 8). Outside the
//! repository, so running an operation never dirties its working tree by itself. A log that
//! cannot be written never stops a run.

use super::{Event, Plan, RunState};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn file(root: &Path) -> PathBuf {
    crate::paths::data_dir().join("ops-log").join(format!("{}.jsonl", crate::paths::root_id(root)))
}

pub fn state_name(s: RunState) -> &'static str {
    match s {
        RunState::Running => "running",
        RunState::Succeeded => "succeeded",
        RunState::Failed => "failed",
        RunState::Cancelled => "cancelled",
        RunState::TimedOut => "timed-out",
        RunState::Refused => "refused",
    }
}

/// Seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn append(root: &Path, plan: &Plan, ev: &Event) {
    let line = json!({
        "id": plan.id,
        "args": plan.args,
        "state": state_name(ev.state),
        "exit": ev.code,
        "duration_ms": ev.elapsed_ms,
        "at": now(),
    });
    let line = serde_json::to_string(&crate::scan::sort_keys_deep(&line)).unwrap_or_default();
    let path = file(root);
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{line}");
    }
}

/// The newest `n` runs on `root`, newest first.
pub fn recent(root: &Path, n: usize) -> Vec<Value> {
    let text = std::fs::read_to_string(file(root)).unwrap_or_default();
    text.lines().rev().filter_map(|l| serde_json::from_str(l).ok()).take(n).collect()
}
