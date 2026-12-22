//! The harness's hook verdict log, `.claude/state/hook-log.jsonl` (ADR 0005 point 2.1): one line
//! per hook decision, appended by the hooks' shared prelude (`.claude/hooks/lib/hook-log.sh` and
//! `.ps1`) while `.claude/state/hook-log.on` exists. `tracker::set_enabled` creates and removes
//! that switch with the repository's activity setting.
//!
//! ```json
//! {"ts":"2026-12-22T04:33:00.123Z","hook":"guard-destructive","event":"PreToolUse","decision":"block","reason":"exit-2","ms":12}
//! ```
//!
//! `decision` is `block`, `ask`, `warn`, `allow` or `error` (the hook itself failed). Only the
//! hook, the event, the decision and the time are read; any other field (the reason code, the
//! duration, anything a later prelude adds) is ignored and never kept. Past its size cap the log
//! moves to `hook-log.jsonl.1`; the cursor sees a new file and reads it from the start.

use super::{parse_time, Millis};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// At most this many verdicts are kept, newest last.
pub const KEEP: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub hook: String,
    pub event: String,
    pub decision: String,
    pub at: Option<Millis>,
}

pub fn path(root: &std::path::Path) -> std::path::PathBuf {
    root.join(".claude").join("state").join("hook-log.jsonl")
}

/// The file whose presence turns the hooks' log on. It sits in `.claude/state/`, which the harness
/// keeps out of git, so one person's choice stays on their machine (ADR 0005 point 1).
pub fn switch_path(root: &std::path::Path) -> std::path::PathBuf {
    root.join(".claude").join("state").join("hook-log.on")
}

/// Turn the hooks' log on or off for `root`. On only where hooks are installed: a folder with no
/// `.claude/hooks/` gets no file. The log already written is left where it is.
pub fn set_switch(root: &std::path::Path, on: bool) -> std::io::Result<()> {
    let switch = switch_path(root);
    if !on {
        return match std::fs::remove_file(&switch) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if !root.join(".claude").join("hooks").is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(switch.parent().unwrap_or(root))?;
    std::fs::write(&switch, b"")
}

/// One log line, or `None` when it is not a verdict.
pub fn parse(line: &[u8]) -> Option<Verdict> {
    let v: Value = serde_json::from_slice(line).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).filter(|x| !x.is_empty() && x.len() <= 80);
    let decision = s("decision")?;
    if !matches!(decision, "block" | "ask" | "warn" | "allow" | "error") {
        return None;
    }
    Some(Verdict {
        hook: s("hook")?.to_string(),
        event: s("event").unwrap_or_default().to_string(),
        decision: decision.to_string(),
        at: s("ts").and_then(parse_time),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_four_fields_are_read() {
        let v = parse(br#"{"ts":"1970-01-01T00:00:01Z","hook":"guard-destructive","event":"PreToolUse","decision":"block","reason":"rm -rf /"}"#).unwrap();
        assert_eq!(v, Verdict { hook: "guard-destructive".into(), event: "PreToolUse".into(), decision: "block".into(), at: Some(1000) });
        assert_eq!(parse(br#"{"hook":"x","decision":"maybe"}"#), None);
        assert_eq!(parse(b"not json"), None);
    }

    /// Lines the shipped hooks wrote (`eval/guardrail_eval.py` regenerates the file with
    /// `--write-hook-log-fixture`, and fails when the hooks' output no longer matches it), with
    /// their time fixed. Every one is a verdict, and every decision the cases drive is there.
    #[test]
    fn the_lines_the_real_hooks_write_are_verdicts() {
        const FIXTURE: &str = include_str!("../../../../tests/hook-log/hook-log.jsonl");
        let lines: Vec<&str> = FIXTURE.lines().collect();
        assert!(lines.len() >= 8, "the fixture lost its cases");
        let verdicts: Vec<Verdict> = lines.iter().map(|l| parse(l.as_bytes()).unwrap_or_else(|| panic!("not a verdict: {l}"))).collect();
        for v in &verdicts {
            assert!(!v.hook.is_empty() && !v.event.is_empty(), "{v:?}");
            assert_eq!(v.at, Some(1_797_897_600_000), "{v:?}");
        }
        for d in ["block", "ask", "warn", "allow"] {
            assert!(verdicts.iter().any(|v| v.decision == d), "no {d} line in the fixture");
        }
        assert!(verdicts.iter().any(|v| v.hook == "guard-destructive" && v.event == "PreToolUse" && v.decision == "block"));
        assert!(verdicts.iter().any(|v| v.hook == "session-context" && v.event == "SessionStart" && v.decision == "allow"));
        assert!(!FIXTURE.contains("HOOKLOG-MARKER"), "a hook logged its payload");
    }
}
