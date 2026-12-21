//! Activity, opt-in per repository (slice C3, ADR 0005). Adapted from ccsk (MIT),
//! src/activity.rs, cut down to what this app shows.
//!
//! | Source | Module | Read when |
//! |---|---|---|
//! | `.claude/state/hook-log.jsonl` | `hooklog` | activity is on for the repository |
//! | `.claude/state/verify-ledger.jsonl` | `state` | the same |
//! | `$CLAUDE_CONFIG_DIR/projects/**.jsonl` and each session's `subagents/` | `transcript` | the same |
//! | `$CLAUDE_CONFIG_DIR/sessions/<pid>.json` | `registry` | the same |
//!
//! Nothing here opens a file of `$CLAUDE_CONFIG_DIR` unless the config says activity is on for
//! the repository: `Tracker::start` returns `None` otherwise, and every tick checks again. Every
//! open goes through `fs::open` and `fs::read_dir`, which a test build records, so the test of
//! that promise sees every path.
//!
//! **Never kept:** prompts, replies, tool input or output. A transcript line that holds a task's
//! words is remembered only as where it sits (`TextRef`); `lines::read_text` reads it on request,
//! when the per-repository text switch allows it, and nothing caches the result.

pub mod cursor;
pub mod hooklog;
pub mod lines;
pub mod registry;
pub mod state;
pub mod store;
pub mod tracker;
pub mod transcript;

#[cfg(test)]
mod tests;

use crate::usage::Usage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use tracker::{Tracker, TrackerOptions};

/// Unix milliseconds.
pub type Millis = u64;

/// A session counts as live while its registry file exists and its transcript changed this
/// recently (ADR 0005 point 9).
pub const LIVE_WINDOW: Millis = 10 * 60 * 1000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunStatus {
    Running,
    Done,
    Failed,
    /// Neither an end was seen nor is its session live.
    #[default]
    Unknown,
}

/// Where a piece of text sits in a transcript: the text itself is never kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRef {
    pub file: PathBuf,
    pub offset: u64,
    pub len: u64,
}

/// One agent the session started.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentRun {
    /// The agent id once known, else the id of the tool call that started it.
    pub id: String,
    pub tool_use_id: Option<String>,
    pub agent_type: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub background: bool,
    pub started: Option<Millis>,
    pub ended: Option<Millis>,
    pub last_seen: Option<Millis>,
    pub status: RunStatus,
    pub usage: Usage,
    /// Tool calls by tool name, with counts. Names only, never an argument.
    pub tools: BTreeMap<String, u32>,
    /// Tokens in its context at its latest reply.
    pub context: Option<u64>,
    /// The line of the call that started it, for its task on request.
    pub task: Option<TextRef>,
}

/// One Claude Code session of the repository.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionActivity {
    pub session_id: String,
    pub transcript: PathBuf,
    /// The working folder the transcript records.
    pub cwd: Option<String>,
    /// The main conversation's latest model and effort.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub started: Option<Millis>,
    pub last_seen: Option<Millis>,
    #[serde(skip)]
    pub live: bool,
    pub agents: Vec<AgentRun>,
    /// The main conversation's tokens per model.
    pub usage: Usage,
    pub tools: BTreeMap<String, u32>,
    pub context: Option<u64>,
    pub compactions: u32,
    /// Lines that were not JSON.
    pub bad_lines: u64,
    /// JSON lines of a kind this reader does not know.
    pub unknown_lines: u64,
}

impl SessionActivity {
    /// The session's tokens, agents included.
    pub fn all_usage(&self) -> Usage {
        let mut u = self.usage.clone();
        for a in &self.agents {
            for (m, t) in &a.usage {
                u.entry(m.clone()).or_default().add(t);
            }
        }
        u
    }

    pub fn running_agents(&self) -> usize {
        self.agents.iter().filter(|a| a.status == RunStatus::Running).count()
    }
}

/// What the tracker saw last.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub root: PathBuf,
    /// Newest first.
    pub sessions: Vec<SessionActivity>,
    /// Newest last.
    pub verdicts: Vec<hooklog::Verdict>,
    /// The hook log exists.
    pub has_hook_log: bool,
    pub ledger: state::Ledger,
    pub now: Millis,
    /// Transcript lines no reader recognised, over every session: the format is undocumented.
    pub unknown_lines: u64,
}

/// The seat of the harness graph an agent ran as: the agent node whose name is its type.
pub fn seat_of<'g>(run: &AgentRun, graph: &'g crate::model::Graph) -> Option<&'g str> {
    let t = run.agent_type.as_deref()?;
    graph
        .nodes
        .iter()
        .find(|n| n.kind == crate::model::NodeKind::Agent && (n.label == t || n.id.rsplit(':').next() == Some(t)))
        .map(|n| n.id.as_str())
}

pub fn now_ms() -> Millis {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as Millis).unwrap_or(0)
}

/// `2026-12-22T04:33:00.123Z` (or with an offset) as Unix milliseconds. No date crate: the civil
/// calendar arithmetic is Howard Hinnant's `days_from_civil`.
pub fn parse_time(s: &str) -> Option<Millis> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = &s[19..];
    let mut ms = 0i64;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits: String = frac.chars().take_while(char::is_ascii_digit).collect();
        rest = &frac[digits.len()..];
        let three: String = digits.chars().chain("000".chars()).take(3).collect();
        ms = three.parse().ok()?;
    }
    let offset_min = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let hm = rest[1..].replace(':', "");
            let oh: i64 = hm.get(0..2)?.parse().ok()?;
            let om: i64 = hm.get(2..4).unwrap_or("00").parse().ok()?;
            sign * (oh * 60 + om)
        }
    };
    let (yy, mm) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * mm + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + se - offset_min * 60;
    u64::try_from(secs * 1000 + ms).ok()
}

/// The file access of this module. A test build records every path it touches.
pub mod fs {
    use std::path::Path;

    #[cfg(any(test, feature = "testkit"))]
    pub static TOUCHED: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());

    fn note(_p: &Path) {
        #[cfg(any(test, feature = "testkit"))]
        TOUCHED.lock().unwrap_or_else(|e| e.into_inner()).push(_p.to_path_buf());
    }

    pub fn open(p: &Path) -> std::io::Result<std::fs::File> {
        note(p);
        std::fs::File::open(p)
    }

    pub fn read_dir(p: &Path) -> std::io::Result<std::fs::ReadDir> {
        note(p);
        std::fs::read_dir(p)
    }

    pub fn metadata(p: &Path) -> std::io::Result<std::fs::Metadata> {
        note(p);
        std::fs::metadata(p)
    }

    /// Every path touched so far, and forget them.
    #[cfg(any(test, feature = "testkit"))]
    pub fn take_touched() -> Vec<std::path::PathBuf> {
        std::mem::take(&mut *TOUCHED.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn mtime_ms(m: &std::fs::Metadata) -> super::Millis {
        m.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as super::Millis)
            .unwrap_or(0)
    }
}

/// A path as text for comparing: `/` separators, no `\\?\` prefix, lower case on Windows.
pub fn norm(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s).trim_end_matches('/').to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// True when `cwd` is `root` or a folder below it.
pub fn inside(cwd: &str, root: &Path) -> bool {
    let (c, r) = (norm(Path::new(cwd)), norm(root));
    !r.is_empty() && (c == r || c.starts_with(&format!("{r}/")))
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn times_parse_without_a_date_crate() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2000-03-01T00:00:00.5Z"), Some(951_868_800_500));
        assert_eq!(parse_time("2026-12-22T04:33:00.123Z"), Some(1_797_913_980_123));
        assert_eq!(parse_time("2026-12-22T13:33:00.123+09:00"), Some(1_797_913_980_123));
        assert_eq!(parse_time("yesterday"), None);
    }

    #[test]
    fn a_cwd_belongs_to_the_root_or_below_only() {
        let root = Path::new("/home/u/repo");
        assert!(inside("/home/u/repo", root));
        assert!(inside("/home/u/repo/sub", root));
        assert!(!inside("/home/u/repo2", root));
        assert!(!inside("/home/u", root));
    }
}
