//! Harness state under `.claude/state/` (ADR 0005 point 2.2): the verification ledger. Only its
//! size and newest time are read; the entries themselves stay where they are.

use super::{parse_time, Millis};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub entries: u64,
    pub last: Option<Millis>,
}

pub fn ledger_path(root: &std::path::Path) -> std::path::PathBuf {
    root.join(".claude").join("state").join("verify-ledger.jsonl")
}

impl Ledger {
    pub fn add(&mut self, line: &[u8]) {
        let Ok(v) = serde_json::from_slice::<Value>(line) else { return };
        self.entries += 1;
        let t = ["ts", "at", "time", "timestamp"].iter().find_map(|k| v.get(*k).and_then(Value::as_str)).and_then(parse_time);
        if t.is_some() {
            self.last = self.last.max(t);
        }
    }
}
