//! Incremental reading of an append-only JSONL file (ADR 0005 point 6). Adapted from ccsk (MIT),
//! src/activity.rs (`Cursor`, `poll_file`).
//!
//! A cursor remembers how far a file was read, its size and time, and a hash of its first bytes.
//! A file whose listing shows the same size and time is not opened. A file that shrank, or whose
//! head changed (it was replaced), is read again from the start. Only complete lines are handed
//! on; a partial last line waits for its newline.

use super::{fs, Millis};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const HEAD_BYTES: u64 = 512;
const CHUNK: usize = 1 << 20;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub offset: u64,
    pub size: u64,
    pub mtime: Millis,
    pub head_len: u64,
    pub head_hash: u64,
    /// The last read reached the end of the file as it was then.
    pub at_end: bool,
}

#[derive(Debug, PartialEq)]
pub enum Poll {
    Unchanged,
    /// Read again from the start: what was learned from this file is stale.
    Reset,
    /// Complete lines, each with the offset it starts at.
    Lines(Vec<(u64, Vec<u8>)>),
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

fn head_hash(f: &mut std::fs::File, len: u64) -> std::io::Result<u64> {
    f.seek(SeekFrom::Start(0))?;
    let mut buf = vec![0; len as usize];
    f.read_exact(&mut buf)?;
    Ok(fnv(&buf))
}

/// Read what was appended to `path` since `cur`, at most about `budget` bytes. `listed` is the
/// size and time from the folder listing, which spares opening an unchanged file.
pub fn poll(path: &Path, cur: &mut Cursor, listed: Option<(u64, Millis)>, budget: &mut u64) -> std::io::Result<Poll> {
    let unchanged = |cur: &Cursor, (size, mtime): (u64, Millis)| cur.at_end && cur.size == size && cur.mtime == mtime;
    if listed.is_some_and(|l| unchanged(cur, l)) {
        return Ok(Poll::Unchanged);
    }
    let meta = fs::metadata(path)?;
    let (size, mtime) = (meta.len(), fs::mtime_ms(&meta));
    if unchanged(cur, (size, mtime)) {
        return Ok(Poll::Unchanged);
    }
    let mut f = fs::open(path)?;
    if size < cur.offset || (cur.head_len > 0 && (size < cur.head_len || head_hash(&mut f, cur.head_len)? != cur.head_hash)) {
        *cur = Cursor::default();
        return Ok(Poll::Reset);
    }
    if cur.head_len < HEAD_BYTES.min(size) {
        cur.head_len = HEAD_BYTES.min(size);
        cur.head_hash = head_hash(&mut f, cur.head_len)?;
    }
    cur.size = size;
    cur.mtime = mtime;
    f.seek(SeekFrom::Start(cur.offset))?;
    let mut out = Vec::new();
    let mut buf: Vec<u8> = Vec::new();
    let mut pos = cur.offset;
    let mut chunk = vec![0u8; CHUNK.min((size - pos) as usize).max(1)];
    let start = cur.offset;
    // Past the budget only while no line is complete yet: a long line must still get read.
    while pos < size && (*budget > 0 || cur.offset == start) {
        let want = ((size - pos) as usize).min(chunk.len());
        let n = f.read(&mut chunk[..want])?;
        if n == 0 {
            break;
        }
        pos += n as u64;
        *budget = budget.saturating_sub(n as u64);
        let from = buf.len();
        buf.extend_from_slice(&chunk[..n]);
        if let Some(nl) = buf[from..].iter().rposition(|b| *b == b'\n').map(|i| i + from) {
            let mut at = cur.offset;
            for raw in buf[..nl].split(|b| *b == b'\n') {
                let line = raw.strip_suffix(b"\r").unwrap_or(raw);
                if !line.is_empty() {
                    out.push((at, line.to_vec()));
                }
                at += raw.len() as u64 + 1;
            }
            cur.offset += (nl + 1) as u64;
            buf.drain(..=nl);
        }
    }
    cur.at_end = cur.offset >= size;
    Ok(Poll::Lines(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(p: Poll) -> Vec<String> {
        match p {
            Poll::Lines(v) => v.into_iter().map(|(_, l)| String::from_utf8(l).unwrap()).collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn appends_partial_lines_truncation_and_replacement() {
        let dir = std::env::temp_dir().join(format!("hv-cursor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.jsonl");
        let mut cur = Cursor::default();
        let mut budget = u64::MAX;
        std::fs::write(&p, "a\nb\npart").unwrap();
        assert_eq!(lines(poll(&p, &mut cur, None, &mut budget).unwrap()), ["a", "b"]);
        assert!(!cur.at_end, "the partial line is not consumed");
        std::fs::write(&p, "a\nb\npartial\nc\n").unwrap();
        assert_eq!(lines(poll(&p, &mut cur, None, &mut budget).unwrap()), ["partial", "c"]);
        let listed = (cur.size, cur.mtime);
        assert_eq!(poll(&p, &mut cur, Some(listed), &mut budget).unwrap(), Poll::Unchanged);
        // Truncated: start again.
        std::fs::write(&p, "a\n").unwrap();
        assert_eq!(poll(&p, &mut cur, None, &mut budget).unwrap(), Poll::Reset);
        assert_eq!(lines(poll(&p, &mut cur, None, &mut budget).unwrap()), ["a"]);
        // Replaced by a longer file with another head: start again.
        std::fs::write(&p, "x\ny\nz\n").unwrap();
        assert_eq!(poll(&p, &mut cur, None, &mut budget).unwrap(), Poll::Reset);
        assert_eq!(lines(poll(&p, &mut cur, None, &mut budget).unwrap()), ["x", "y", "z"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
