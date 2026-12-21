//! Claude Code's live-session registry, `$CLAUDE_CONFIG_DIR/sessions/<pid>.json` (ADR 0005 point
//! 9). Adapted from ccsk (MIT), src/scan.rs (`SessionFile`, `read_session_files_in`), without the
//! process scanner: a session is live while its file exists and its transcript is recent.

use super::fs;
use serde_json::Value;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct SessionFile {
    pub session_id: String,
    pub cwd: Option<String>,
}

/// The registry files below `dir`. A file that does not parse is skipped.
pub fn read_session_files_in(dir: &Path) -> Vec<SessionFile> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Ok(f) = fs::open(&p) else { continue };
        let mut text = String::new();
        if f.take(64 * 1024).read_to_string(&mut text).is_err() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let Some(id) = v.get("sessionId").and_then(Value::as_str) else { continue };
        out.push(SessionFile { session_id: id.to_string(), cwd: v.get("cwd").and_then(Value::as_str).map(str::to_string) });
    }
    out
}
