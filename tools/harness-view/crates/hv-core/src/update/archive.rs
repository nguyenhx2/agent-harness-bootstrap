//! Check 8 of ADR 0004: unpack a downloaded archive into an empty staging folder, refusing any
//! entry that is not one of the expected files.
//!
//! An entry is accepted only when its name is `NAME` or `TOP/NAME`, where `NAME` is in
//! `allowed_names()` and `TOP` is the archive's own name without its extension
//! (`harness-view-<version>-<target>`, the folder the 1.x release step packs). Everything else is
//! refused before a byte of it is written: another folder, `..`, an absolute or drive path, a
//! backslash, a link, a device, a duplicate, an entry over `MAX_ENTRY_BYTES` or an archive over
//! `MAX_TOTAL_BYTES` unpacked. Files are created with `create_new`, so nothing is written through
//! a link that was already there. Both executables must be present.

use super::Refusal;
use std::io::{Read, Write};
use std::path::Path;

pub const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

/// The two executables, with this system's suffix.
pub fn exe_names() -> [String; 2] {
    let x = std::env::consts::EXE_SUFFIX;
    [format!("harness-view{x}"), format!("harness-view-app{x}")]
}

/// Every file an app archive may hold (ADR 0010 point 2, plus 1.x's `SCHEMA.md` and `VERSION`).
pub fn allowed_names() -> Vec<String> {
    let mut v: Vec<String> = exe_names().into();
    v.extend(["README.md", "SCHEMA.md", "LICENSE", "THIRD-PARTY.md", "VERSION"].map(String::from));
    v
}

/// The folder name an archive may wrap its files in: its own name without `.zip` or `.tar.gz`.
fn top_of(asset: &str) -> &str {
    asset.strip_suffix(".zip").or_else(|| asset.strip_suffix(".tar.gz")).unwrap_or(asset)
}

/// What an entry name is: the top folder, an allowed file, or a refusal.
enum Entry {
    Top,
    File(String),
}

fn classify(name: &str, top: &str, allowed: &[String]) -> Result<Entry, Refusal> {
    let refuse = || Refusal::UnexpectedEntry(name.chars().take(200).collect());
    if name == top || name == format!("{top}/") {
        return Ok(Entry::Top);
    }
    let file = name.strip_prefix(top).and_then(|r| r.strip_prefix('/')).unwrap_or(name);
    if allowed.iter().any(|a| a == file) {
        return Ok(Entry::File(file.to_string()));
    }
    Err(refuse())
}

/// Copy one entry into `dir/name`, a file that must not exist yet.
fn write_entry(dir: &Path, name: &str, r: &mut dyn Read, total: &mut u64) -> Result<(), Refusal> {
    let io = |e: std::io::Error| Refusal::Io(e.to_string());
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(name))
        .map_err(|_| Refusal::UnexpectedEntry(format!("{name} (twice)")))?;
    let mut limited = r.take(MAX_ENTRY_BYTES + 1);
    let mut buf = vec![0u8; 64 * 1024];
    let mut n_entry = 0u64;
    loop {
        let n = limited.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        n_entry += n as u64;
        *total += n as u64;
        if n_entry > MAX_ENTRY_BYTES || *total > MAX_TOTAL_BYTES {
            return Err(Refusal::TooLarge);
        }
        out.write_all(&buf[..n]).map_err(io)?;
    }
    out.sync_all().map_err(io)
}

/// Unpack `archive` (named `asset` in the manifest) into `dir`, which must be empty. Returns the
/// names written. On a refusal `dir` may hold part of the archive; the caller deletes it.
pub fn unpack(archive: &Path, asset: &str, dir: &Path) -> Result<Vec<String>, Refusal> {
    let io = |e: std::io::Error| Refusal::Io(e.to_string());
    let allowed = allowed_names();
    let top = top_of(asset);
    let mut names = Vec::new();
    let mut total = 0u64;
    let file = std::fs::File::open(archive).map_err(io)?;
    if asset.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file).map_err(|e| Refusal::Io(e.to_string()))?;
        for i in 0..zip.len() {
            let mut e = zip.by_index(i).map_err(|e| Refusal::Io(e.to_string()))?;
            let name = String::from_utf8_lossy(e.name_raw()).into_owned();
            let kind = classify(&name, top, &allowed)?;
            match kind {
                Entry::Top if e.is_dir() => {}
                Entry::File(n) if e.is_file() && !e.is_symlink() => {
                    write_entry(dir, &n, &mut e, &mut total)?;
                    names.push(n);
                }
                _ => return Err(Refusal::UnexpectedEntry(name)),
            }
        }
    } else if asset.ends_with(".tar.gz") {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
        for e in tar.entries().map_err(io)? {
            let mut e = e.map_err(io)?;
            let name = String::from_utf8_lossy(&e.path_bytes()).into_owned();
            let kind = classify(&name, top, &allowed)?;
            let t = e.header().entry_type();
            match kind {
                Entry::Top if t.is_dir() => {}
                Entry::File(n) if t.is_file() => {
                    write_entry(dir, &n, &mut e, &mut total)?;
                    names.push(n);
                }
                _ => return Err(Refusal::UnexpectedEntry(name)),
            }
        }
    } else {
        return Err(Refusal::UnexpectedEntry(asset.to_string()));
    }
    for exe in exe_names() {
        if !names.contains(&exe) {
            return Err(Refusal::MissingFile(exe));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.join(&exe), std::fs::Permissions::from_mode(0o755)).map_err(io)?;
        }
    }
    Ok(names)
}
