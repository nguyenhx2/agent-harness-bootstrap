//! The harness's hook verdict log, `.claude/state/hook-log.jsonl` (ADR 0005 point 2.1): one line
//! per hook decision.
//!
//! ```json
//! {"ts": "2026-12-22T04:33:00Z", "hook": "guard-destructive", "event": "PreToolUse", "decision": "block"}
//! ```
//!
//! `decision` is `block`, `ask` or `allow`. Only the hook, the event, the decision and the time
//! are read; any other field (a reason, a command) is ignored and never kept.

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

/// One log line, or `None` when it is not a verdict.
pub fn parse(line: &[u8]) -> Option<Verdict> {
    let v: Value = serde_json::from_slice(line).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).filter(|x| !x.is_empty() && x.len() <= 80);
    let decision = s("decision")?;
    if !matches!(decision, "block" | "ask" | "allow") {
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
}
