// Adapted from ccsk (MIT), src/logging.rs.
//! An append-only log in the data folder (the app has no console). English only, never
//! translated, size-capped with one rotated older part.
//!
//! Line format: `2026-12-03 20:18:02 [24092] INFO message`.

use crate::paths;
use std::io::Write;

const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn tag(self) -> &'static str {
        match self {
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

pub fn log(msg: impl AsRef<str>) {
    write(Level::Info, msg.as_ref());
}

pub fn warn(msg: impl AsRef<str>) {
    write(Level::Warn, msg.as_ref());
}

pub fn error(msg: impl AsRef<str>) {
    write(Level::Error, msg.as_ref());
}

fn write(level: Level, msg: &str) {
    if cfg!(test) {
        return;
    }
    // Outside a sandbox in a test build there is no log file, and that is not an error.
    let Some(path) = paths::log_file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        // One write per line: threads appending at once must not split each other's lines.
        let line = format!(
            "{} [{}] {} {}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            std::process::id(),
            level.tag(),
            one_line(msg)
        );
        let _ = f.write_all(line.as_bytes());
    }
}

/// The log is read line by line: a message that spans lines is folded onto one.
pub fn one_line(msg: &str) -> String {
    if !msg.contains(['\n', '\r']) {
        return msg.to_string();
    }
    msg.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// One parsed log line.
#[derive(Debug, Clone)]
pub struct Entry {
    pub time: String,
    pub pid: String,
    pub level: Level,
    pub message: String,
}

fn starts_entry(line: &str) -> bool {
    let b = line.as_bytes();
    b.len() >= 19
        && b.get(4) == Some(&b'-')
        && b.get(7) == Some(&b'-')
        && b.get(10) == Some(&b' ')
        && b.get(13) == Some(&b':')
        && b.get(16) == Some(&b':')
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .iter()
            .all(|&i| b.get(i).is_some_and(u8::is_ascii_digit))
}

pub fn parse_line(line: &str) -> Option<Entry> {
    let time = line.get(..19)?;
    let rest = line.get(19..)?.trim_start();
    let (pid, rest) = match rest.strip_prefix('[').and_then(|r| r.split_once("] ")) {
        Some((p, r)) => (p, r),
        None => ("", rest),
    };
    let (level, message) = match rest.split_once(' ') {
        Some(("INFO", m)) => (Level::Info, m),
        Some(("WARN", m)) => (Level::Warn, m),
        Some(("ERROR", m)) => (Level::Error, m),
        _ => (Level::Info, rest),
    };
    Some(Entry { time: time.into(), pid: pid.into(), level, message: message.into() })
}

/// The last `max` entries of the log (and of the rotated one when the log is short), oldest first.
pub fn read_tail(max: usize) -> Vec<Entry> {
    let Some(path) = paths::log_file() else { return Vec::new() };
    let mut lines: Vec<String> = Vec::new();
    for p in [path.with_extension("log.1"), path] {
        if let Ok(s) = std::fs::read_to_string(&p) {
            lines.extend(s.lines().map(str::to_string));
        }
    }
    let start = lines.len().saturating_sub(max);
    lines.get(start..).unwrap_or_default().iter().filter(|l| starts_entry(l)).filter_map(|l| parse_line(l)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_line_and_folds_messages() {
        let e = parse_line("2026-12-03 20:18:02 [24092] ERROR save failed: disk").unwrap();
        assert_eq!(e.level, Level::Error);
        assert_eq!(e.pid, "24092");
        assert_eq!(e.message, "save failed: disk");
        assert!(starts_entry("2026-12-03 20:18:02 [1] INFO x"));
        assert!(!starts_entry("   continued"));
        assert_eq!(one_line("a {\n  b\r\n}"), "a { b }");
    }
}
