// Adapted from ccsk (MIT), src/store.rs.
//! The two ways the app writes a file of its own (IMPLEMENTATION.md section 8):
//! `write_atomic` for what cannot be rebuilt, `write_cache` for what can.

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use std::path::Path;

/// Synced before the rename: file systems journal the rename, not the data, so a power cut
/// could otherwise leave a zero-filled file. For config and update state.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    replace(path, bytes, true)
}

/// For a cache that is built again from its sources: replaced in one step but not synced, as a
/// power cut that leaves it empty or unreadable only costs a rebuild.
pub fn write_cache(path: &Path, bytes: &[u8]) -> Result<()> {
    replace(path, bytes, false)
}

/// The JSON at `path`, or `None` when it is missing or does not parse. Every reader of an app
/// file treats a broken one as absent: the file is the app's own, and a default is safe.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn replace(path: &Path, bytes: &[u8], sync: bool) -> Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", crate::paths::shown(dir)))?;
    }
    // Unique per call: two threads may save the same file at once.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp{}-{n}", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        if sync { f.sync_all() } else { Ok(()) }
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        return Err(anyhow::Error::new(e).context(format!("write {}", crate::paths::shown(&tmp))));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(anyhow::Error::new(e).context(format!("replace {}", crate::paths::shown(path))));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_replace_and_read_back() {
        let d = std::env::temp_dir().join(format!("hv-store-{}", std::process::id()));
        let p = d.join("sub").join("x.json");
        write_atomic(&p, b"{\"a\": 1}").unwrap();
        write_cache(&p, b"{\"a\": 2}").unwrap();
        let v: serde_json::Value = read_json(&p).unwrap();
        assert_eq!(v["a"], 2);
        std::fs::write(&p, b"not json").unwrap();
        assert!(read_json::<serde_json::Value>(&p).is_none());
        let left: Vec<_> = std::fs::read_dir(p.parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 1, "a temp file was left behind");
        let _ = std::fs::remove_dir_all(&d);
    }
}
