//! Text on request (ADR 0005 point 4). Adapted from ccsk (MIT), src/prompts.rs (`read_lines`).
//!
//! The only place a task's words are read, and only when the repository's text switch is on: the
//! line a `TextRef` points at is read at that moment, its task description and prompt are
//! returned, and nothing keeps them.

use super::{fs, TextRef};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};

const MAX_LINE: u64 = 4 << 20;
const MAX_CHARS: usize = 4000;

/// The words of the call a `TextRef` points at: its description, then its prompt. `None` when the
/// switch is off, the line moved, or it holds no such text.
pub fn read_text(r: &TextRef, show_text: bool) -> Option<String> {
    if !show_text || r.len > MAX_LINE {
        return None;
    }
    let mut f = fs::open(&r.file).ok()?;
    f.seek(SeekFrom::Start(r.offset)).ok()?;
    let mut buf = vec![0; r.len as usize];
    f.read_exact(&mut buf).ok()?;
    let v: Value = serde_json::from_slice(&buf).ok()?;
    let blocks = v.get("message")?.get("content")?.as_array()?;
    let input = blocks.iter().find(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))?.get("input")?;
    let field = |k: &str| input.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    let text = match (field("description"), field("prompt")) {
        (Some(d), Some(p)) => format!("{d}\n\n{p}"),
        (Some(t), None) | (None, Some(t)) => t.to_string(),
        (None, None) => return None,
    };
    Some(if text.chars().count() > MAX_CHARS { text.chars().take(MAX_CHARS).chain("...".chars()).collect() } else { text })
}
