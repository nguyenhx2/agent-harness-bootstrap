//! Check 8 of ADR 0004: unpack a downloaded archive into an empty staging folder, writing only the
//! files this version knows.
//!
//! An entry is accepted only when its name is `NAME` or `TOP/NAME`, where `NAME` is in
//! `allowed_names()` and `TOP` is the archive's own name without its extension
//! (such as `harness-view-windows-x64-portable`). Everything else is
//! refused before a byte of it is written: another folder, `..`, an absolute or drive path, a
//! backslash, a link, a device, a duplicate, an entry over `MAX_ENTRY_BYTES`
//! or an archive over `MAX_TOTAL_BYTES` unpacked. Files are created with `create_new`, so nothing
//! is written through a link that was already there. Both executables must be present.
//!
//! One exception, so that a later release can add a file without stranding this version: an
//! unknown plain file in the same place is skipped - read against the limits, never written, and
//! named in the log. If it is a program or a library (`is_program`) the archive is refused with
//! the advice to download by hand, because installing the rest would leave a broken copy.
//!
//! The portable marker is skipped the same way: the archive is also the portable download (ADR
//! 0010 point 11), and an update must not change the mode of the copy it updates.
//!
//! These rules are frozen as of 2.0.0 for every later release: `scripts/client_2_0.py` holds a
//! copy that release.yml runs on each app archive, and `tests/update-client-2.0.json` is the
//! table both copies are tested with.

use super::Refusal;
use std::io::{Read, Seek, Write};
use std::path::Path;

pub const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

/// The executable suffix of a target triple: `.exe` for Windows, nothing elsewhere.
pub fn exe_suffix_for(target: &str) -> &'static str {
    if target.contains("windows") {
        ".exe"
    } else {
        ""
    }
}

/// The two executables, with this system's suffix.
pub fn exe_names() -> [String; 2] {
    exe_names_with(std::env::consts::EXE_SUFFIX)
}

fn exe_names_with(x: &str) -> [String; 2] {
    [format!("harness-view{x}"), format!("harness-view-app{x}")]
}

/// Every file an app archive may hold (ADR 0010 point 2, plus 1.x's `SCHEMA.md` and `VERSION`).
pub fn allowed_names() -> Vec<String> {
    allowed_names_with(std::env::consts::EXE_SUFFIX)
}

fn allowed_names_with(x: &str) -> Vec<String> {
    let mut v: Vec<String> = exe_names_with(x).into();
    v.extend(["README.md", "SCHEMA.md", "LICENSE", "THIRD-PARTY.md", "VERSION"].map(String::from));
    v
}

/// The folder name an archive may wrap its files in: its own name without `.zip` or `.tar.gz`.
fn top_of(asset: &str) -> &str {
    asset.strip_suffix(".zip").or_else(|| asset.strip_suffix(".tar.gz")).unwrap_or(asset)
}

/// What an entry name is: the top folder, an allowed file, a plain file this version does not
/// know, or a refusal.
enum Entry {
    Top,
    File(String),
    Unknown(String),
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
    // Another spelling of a known name, or of the marker, is never "a new file".
    let marker = crate::paths::PORTABLE_MARKER;
    let known = file != marker && allowed.iter().map(String::as_str).chain([marker]).any(|k| k.eq_ignore_ascii_case(file));
    if super::manifest::is_plain_name(file) && !known {
        return Ok(Entry::Unknown(file.to_string()));
    }
    Err(refuse())
}

/// A file the new version may need in order to run: a program, script or library by its name, or
/// anything with a Unix execute bit.
fn is_program(name: &str, mode: Option<u32>) -> bool {
    let n = name.to_ascii_lowercase();
    [".exe", ".dll", ".so", ".dylib", ".sys", ".bat", ".cmd", ".ps1", ".sh"].iter().any(|x| n.ends_with(x))
        || n.contains(".so.")
        || mode.is_some_and(|m| m & 0o111 != 0)
}

/// An unknown plain file: read to its end against the limits and dropped, or refused when it is a
/// program.
fn skip(name: &str, mode: Option<u32>, r: &mut dyn Read, total: &mut u64) -> Result<(), Refusal> {
    if is_program(name, mode) {
        return Err(Refusal::UnknownProgram(name.to_string()));
    }
    copy_entry(r, &mut std::io::sink(), total)
}

/// Copy one entry into `out`, counting it against both limits.
fn copy_entry(r: &mut dyn Read, out: &mut dyn Write, total: &mut u64) -> Result<(), Refusal> {
    let io = |e: std::io::Error| Refusal::Io(e.to_string());
    let mut limited = r.take(MAX_ENTRY_BYTES + 1);
    let mut buf = vec![0u8; 64 * 1024];
    let mut n_entry = 0u64;
    loop {
        let n = limited.read(&mut buf).map_err(io)?;
        if n == 0 {
            return Ok(());
        }
        n_entry += n as u64;
        *total += n as u64;
        if n_entry > MAX_ENTRY_BYTES || *total > MAX_TOTAL_BYTES {
            return Err(Refusal::TooLarge);
        }
        out.write_all(&buf[..n]).map_err(io)?;
    }
}

/// What `walk` hands each accepted file to: its name, its bytes, the running total.
type Sink<'a> = dyn FnMut(&str, &mut dyn Read, &mut u64) -> Result<(), Refusal> + 'a;

/// Walk every entry of `file` (named `asset`), applying the entry rules, and hand each accepted
/// file to `sink`. `marker`: the portable marker is allowed and required. Returns the names, after
/// requiring both executables, and the names of the unknown files that were skipped.
fn walk(mut file: std::fs::File, asset: &str, suffix: &str, marker: bool, sink: &mut Sink) -> Result<(Vec<String>, Vec<String>), Refusal> {
    let io = |e: std::io::Error| Refusal::Io(e.to_string());
    let mut allowed = allowed_names_with(suffix);
    if marker {
        allowed.push(crate::paths::PORTABLE_MARKER.into());
    }
    let top = top_of(asset);
    let mut names: Vec<String> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut total = 0u64;
    // A name seen twice, or two names one case-insensitive file system would make one file.
    let mut take = |n: String, raw: &str| -> Result<String, Refusal> {
        if seen.iter().any(|seen| seen.eq_ignore_ascii_case(&n)) {
            return Err(Refusal::UnexpectedEntry(format!("{} (twice)", raw.chars().take(200).collect::<String>())));
        }
        seen.push(n.clone());
        Ok(n)
    };
    file.rewind().map_err(io)?;
    if asset.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file).map_err(|e| Refusal::Io(e.to_string()))?;
        for i in 0..zip.len() {
            let mut e = zip.by_index(i).map_err(|e| Refusal::Io(e.to_string()))?;
            let name = String::from_utf8_lossy(e.name_raw()).into_owned();
            match classify(&name, top, &allowed)? {
                Entry::Top if e.is_dir() => {}
                Entry::File(n) if e.is_file() && !e.is_symlink() => {
                    let n = take(n, &name)?;
                    sink(&n, &mut e, &mut total)?;
                    names.push(n);
                }
                Entry::Unknown(n) if e.is_file() && !e.is_symlink() => {
                    let n = take(n, &name)?;
                    skip(&n, e.unix_mode(), &mut e, &mut total)?;
                    skipped.push(n);
                }
                _ => return Err(Refusal::UnexpectedEntry(name)),
            }
        }
    } else if asset.ends_with(".tar.gz") {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
        for e in tar.entries().map_err(io)? {
            let mut e = e.map_err(io)?;
            let name = String::from_utf8_lossy(&e.path_bytes()).into_owned();
            let t = e.header().entry_type();
            match classify(&name, top, &allowed)? {
                Entry::Top if t.is_dir() => {}
                Entry::File(n) if t.is_file() => {
                    let n = take(n, &name)?;
                    sink(&n, &mut e, &mut total)?;
                    names.push(n);
                }
                Entry::Unknown(n) if t.is_file() => {
                    let n = take(n, &name)?;
                    let mode = e.header().mode().map_err(io)?;
                    skip(&n, Some(mode), &mut e, &mut total)?;
                    skipped.push(n);
                }
                _ => return Err(Refusal::UnexpectedEntry(name)),
            }
        }
    } else {
        return Err(Refusal::UnexpectedEntry(asset.to_string()));
    }
    for exe in exe_names_with(suffix) {
        if !names.contains(&exe) {
            return Err(Refusal::MissingFile(exe));
        }
    }
    if marker && !names.iter().any(|n| n == crate::paths::PORTABLE_MARKER) {
        return Err(Refusal::MissingFile(crate::paths::PORTABLE_MARKER.into()));
    }
    Ok((names, skipped))
}

/// Unpack the archive behind the open handle `file` (named `asset` in the manifest) into `dir`,
/// which must be empty. The handle is the one the download was verified through: the archive is
/// never opened again by its path, so nothing can swap it between the check and the unpack.
/// Returns the names written; a skipped file is named in the log. On a refusal `dir` may hold part of the archive; the caller
/// deletes it.
pub fn unpack(file: std::fs::File, asset: &str, dir: &Path) -> Result<Vec<String>, Refusal> {
    let io = |e: std::io::Error| Refusal::Io(e.to_string());
    let (names, skipped) = walk(file, asset, std::env::consts::EXE_SUFFIX, false, &mut |name, r, total| {
        // `create_new`: nothing is written through a link that was already there.
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(name))
            .map_err(|_| Refusal::UnexpectedEntry(format!("{name} (twice)")))?;
        copy_entry(r, &mut out, total)?;
        out.sync_all().map_err(io)
    })?;
    for n in skipped.into_iter().filter(|n| n != crate::paths::PORTABLE_MARKER) {
        crate::log::log(format!("update: {asset} holds {n}, a file this version does not know; it was not unpacked"));
    }
    #[cfg(unix)]
    for exe in exe_names() {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join(&exe), std::fs::Permissions::from_mode(0o755)).map_err(io)?;
    }
    Ok(names)
}

/// The same entry rules as `unpack`, writing nothing, for an archive of `target` (whose
/// executables carry that target's suffix). What `hv-release verify --dir` runs on every app
/// archive, so a release the client would refuse is never published.
pub fn inspect(file: std::fs::File, asset: &str, target: &str) -> Result<Vec<String>, Refusal> {
    walk(file, asset, exe_suffix_for(target), false, &mut |_, r, total| copy_entry(r, &mut std::io::sink(), total)).map(|(names, _)| names)
}

/// The rules of `inspect`, and the marker must be in it: what a release publishes. The client asks
/// for no marker, so a later release may leave it out.
pub fn inspect_portable(file: std::fs::File, asset: &str, target: &str) -> Result<Vec<String>, Refusal> {
    walk(file, asset, exe_suffix_for(target), true, &mut |_, r, total| copy_entry(r, &mut std::io::sink(), total)).map(|(names, _)| names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Sandbox;

    const ASSET_ZIP: &str = "harness-view-2.0.0-t.zip";
    const ASSET_TGZ: &str = "harness-view-2.0.0-t.tar.gz";
    const TOP: &str = "harness-view-2.0.0-t";

    fn exes() -> [String; 2] {
        exe_names()
    }

    /// A tar.gz of `entries`: (name, type, body, link target).
    fn tgz(entries: &[(&str, tar::EntryType, &[u8], Option<&str>)]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::none());
        let mut t = tar::Builder::new(gz);
        for (name, kind, body, link) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o755);
            h.set_entry_type(*kind);
            let field = &mut h.as_old_mut().name;
            field[..name.len()].copy_from_slice(name.as_bytes());
            if let Some(l) = link {
                h.set_link_name(l).unwrap();
            }
            h.set_cksum();
            t.append(&h, *body).unwrap();
        }
        t.into_inner().unwrap().finish().unwrap()
    }

    fn zip_of(entries: &[(&str, &[u8])], symlink: Option<(&str, &str)>) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (n, b) in entries {
            w.start_file(*n, opt).unwrap();
            w.write_all(b).unwrap();
        }
        if let Some((name, target)) = symlink {
            w.add_symlink(name, target, opt).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    /// Unpack `bytes` as `asset` into a fresh folder; also run `inspect` and require the same answer.
    fn try_unpack(sb: &Sandbox, asset: &str, bytes: &[u8]) -> Result<Vec<String>, Refusal> {
        let path = sb.dir.join(asset);
        std::fs::write(&path, bytes).unwrap();
        let dir = sb.dir.join("out");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let got = unpack(std::fs::File::open(&path).unwrap(), asset, &dir);
        let target = if cfg!(windows) { "x86_64-pc-windows-msvc" } else { "x86_64-unknown-linux-gnu" };
        let seen = inspect(std::fs::File::open(&path).unwrap(), asset, target);
        assert_eq!(got.is_ok(), seen.is_ok(), "unpack and inspect disagree: {got:?} vs {seen:?}");
        got
    }

    fn refused(r: Result<Vec<String>, Refusal>) -> bool {
        matches!(r, Err(Refusal::UnexpectedEntry(_) | Refusal::UnknownProgram(_)))
    }

    fn good_tar_entries() -> Vec<(String, tar::EntryType, &'static [u8], Option<&'static str>)> {
        exes().into_iter().map(|e| (format!("{TOP}/{e}"), tar::EntryType::Regular, &b"x"[..], None)).collect()
    }

    fn tgz_with(extra: (&str, tar::EntryType, &'static [u8], Option<&str>)) -> Vec<u8> {
        let mut owned = good_tar_entries();
        owned.push((extra.0.to_string(), extra.1, extra.2, extra.3.map(|_| "harness-view")));
        let v: Vec<(&str, tar::EntryType, &[u8], Option<&str>)> = owned.iter().map(|(n, k, b, l)| (n.as_str(), *k, *b, *l)).collect();
        tgz(&v)
    }

    #[test]
    fn a_good_archive_unpacks_and_inspects() {
        let sb = Sandbox::new();
        assert!(try_unpack(&sb, ASSET_TGZ, &tgz_with((&format!("{TOP}/README.md"), tar::EntryType::Regular, b"r", None))).is_ok());
        let [cli, app] = exes();
        assert!(try_unpack(&sb, ASSET_ZIP, &zip_of(&[(&cli, b"x"), (&app, b"y")], None)).is_ok());
    }

    #[test]
    fn links_and_devices_are_refused() {
        let sb = Sandbox::new();
        let readme = format!("{TOP}/README.md");
        for kind in [tar::EntryType::Symlink, tar::EntryType::Link, tar::EntryType::Char, tar::EntryType::Block, tar::EntryType::Fifo] {
            let link = matches!(kind, tar::EntryType::Symlink | tar::EntryType::Link).then_some("harness-view");
            assert!(refused(try_unpack(&sb, ASSET_TGZ, &tgz_with((&readme, kind, b"", link)))), "a {kind:?} entry was accepted");
        }
        let [cli, app] = exes();
        assert!(refused(try_unpack(&sb, ASSET_ZIP, &zip_of(&[(&cli, b"x"), (&app, b"y")], Some(("README.md", "../../etc/passwd"))))), "a zip symlink was accepted");
    }

    #[test]
    fn duplicate_and_case_colliding_entries_are_refused() {
        let sb = Sandbox::new();
        let [cli, app] = exes();
        // The same file twice: once at the root and once in the top folder.
        let dup = tgz(&[
            (&format!("{TOP}/{cli}"), tar::EntryType::Regular, b"a", None),
            (&cli, tar::EntryType::Regular, b"b", None),
            (&format!("{TOP}/{app}"), tar::EntryType::Regular, b"c", None),
        ]);
        assert!(refused(try_unpack(&sb, ASSET_TGZ, &dup)), "a duplicate entry was accepted");
        let dup_zip = zip_of(&[(&format!("{TOP}/{cli}"), b"a"), (&cli, b"b"), (&app, b"c")], None);
        assert!(refused(try_unpack(&sb, ASSET_ZIP, &dup_zip)), "a duplicate zip entry was accepted");
        // A name that differs only in case: never an allowed name, and never a second README.md.
        for name in ["Readme.md", "readme.md", "HARNESS-VIEW-APP"] {
            let bytes = tgz_with((&format!("{TOP}/{name}"), tar::EntryType::Regular, b"x", None));
            assert!(refused(try_unpack(&sb, ASSET_TGZ, &bytes)), "{name} was accepted");
        }
    }

    #[test]
    fn the_portable_marker_is_never_written_and_a_release_must_carry_it() {
        let sb = Sandbox::new();
        let target = if cfg!(windows) { "x86_64-pc-windows-msvc" } else { "x86_64-unknown-linux-gnu" };
        let marker = format!("{TOP}/{}", crate::paths::PORTABLE_MARKER);
        let entry = |n: &str, mode| (format!("{TOP}/{n}"), "file".to_string(), mode);
        let [cli, app] = exes();
        let with = tgz_modes(&[entry(&cli, 0o755), entry(&app, 0o755), entry(crate::paths::PORTABLE_MARKER, 0o644)]);
        let names = try_unpack(&sb, ASSET_TGZ, &with).expect("the portable download is what an update installs");
        assert!(!names.iter().any(|n| n == crate::paths::PORTABLE_MARKER), "the swap would install the marker");
        assert!(!sb.dir.join("out").join(crate::paths::PORTABLE_MARKER).exists(), "an update could carry the marker into an installed copy");
        let bad = |kind| tgz_with((&marker, kind, b"", Some("harness-view")));
        assert!(refused(try_unpack(&sb, ASSET_TGZ, &bad(tar::EntryType::Symlink))), "a link under the marker's name was accepted");
        std::fs::write(sb.dir.join(ASSET_TGZ), &with).unwrap();
        let portable = || inspect_portable(std::fs::File::open(sb.dir.join(ASSET_TGZ)).unwrap(), ASSET_TGZ, target);
        assert!(portable().is_ok());
        assert!(try_unpack(&sb, ASSET_TGZ, &tgz_with((&format!("{TOP}/README.md"), tar::EntryType::Regular, b"r", None))).is_ok());
        assert_eq!(portable(), Err(Refusal::MissingFile(crate::paths::PORTABLE_MARKER.into())));
    }

    /// The table this version and its frozen copy in `scripts/client_2_0.py` are both held to.
    /// Never edit a row after 2.0.0 is published: those clients cannot change. A later version
    /// that accepts more keeps the table and lists the rows it no longer refuses here.
    #[test]
    fn the_rules_are_the_ones_frozen_for_2_0_clients() {
        let table: serde_json::Value = serde_json::from_slice(&std::fs::read(crate::testkit::fixture("update-client-2.0.json")).unwrap()).unwrap();
        let cases = table["cases"].as_array().unwrap();
        assert!(cases.len() > 30, "the table shrank to {} rows", cases.len());
        let sb = Sandbox::new();
        for (target, asset) in [("x86_64-pc-windows-msvc", "harness-view-9.9.9-x86_64-pc-windows-msvc.zip"), ("x86_64-unknown-linux-gnu", "harness-view-9.9.9-x86_64-unknown-linux-gnu.tar.gz")] {
            let (top, x) = (top_of(asset), exe_suffix_for(target));
            for c in cases {
                let text = |k: &str, or: &str| c[k].as_str().unwrap_or(or).to_string();
                let (what, kind) = (text("what", ""), text("type", "file"));
                let zip = asset.ends_with(".zip");
                if zip && !matches!(kind.as_str(), "file" | "symlink" | "dir") {
                    continue;
                }
                let mut entries: Vec<(String, String, u32)> = Vec::new();
                for base in ["harness-view", "harness-view-app", "README.md"] {
                    if c["without"] != base {
                        let exe = base.starts_with("harness-view");
                        entries.push((format!("{top}/{base}{}", if exe { x } else { "" }), "file".into(), if exe { 0o755 } else { 0o644 }));
                    }
                }
                if let Some(n) = c["entry"].as_str() {
                    let mode = c["mode"].as_str().map_or(0o644, |m| u32::from_str_radix(m, 8).unwrap());
                    let n = n.replace("{top}", top).replace("{exe}", x);
                    if zip && entries.iter().any(|(e, _, _)| *e == n) {
                        continue; // the zip crate writes no second entry of one name
                    }
                    entries.push((n, kind.clone(), mode));
                }
                let path = sb.dir.join(asset);
                std::fs::write(&path, if zip { zip_with(&entries) } else { tgz_modes(&entries) }).unwrap();
                let got = inspect(std::fs::File::open(&path).unwrap(), asset, target);
                assert_eq!(got.is_ok(), c["accept"].as_bool().unwrap(), "{what} ({asset}): {got:?}");
            }
        }
    }

    fn zip_with(entries: &[(String, String, u32)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, kind, mode) in entries {
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).unix_permissions(*mode);
            match kind.as_str() {
                "symlink" => w.add_symlink(n.as_str(), "harness-view", opt).unwrap(),
                "dir" => w.add_directory(n.as_str(), opt).unwrap(),
                _ => {
                    w.start_file(n.as_str(), opt).unwrap();
                    w.write_all(b"x").unwrap();
                }
            }
        }
        // The crate marks what it writes on Windows as made by DOS, which has no modes. Say Unix,
        // as the release archives do, in the central directory ("version made by", high byte).
        let mut bytes = w.finish().unwrap().into_inner();
        for i in 0..bytes.len() - 5 {
            if bytes[i..].starts_with(b"PK\x01\x02") {
                bytes[i + 5] = 3;
            }
        }
        bytes
    }

    fn tgz_modes(entries: &[(String, String, u32)]) -> Vec<u8> {
        let mut t = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::none()));
        for (n, kind, mode) in entries {
            let mut h = tar::Header::new_gnu();
            let (t_kind, body): (_, &[u8]) = match kind.as_str() {
                "symlink" => (tar::EntryType::Symlink, b""),
                "hardlink" => (tar::EntryType::Link, b""),
                "fifo" => (tar::EntryType::Fifo, b""),
                "dir" => (tar::EntryType::Directory, b""),
                _ => (tar::EntryType::Regular, b"x"),
            };
            h.set_size(body.len() as u64);
            h.set_mode(*mode);
            h.set_entry_type(t_kind);
            h.as_old_mut().name[..n.len()].copy_from_slice(n.as_bytes());
            if matches!(kind.as_str(), "symlink" | "hardlink") {
                h.set_link_name("harness-view").unwrap();
            }
            h.set_cksum();
            t.append(&h, body).unwrap();
        }
        t.into_inner().unwrap().finish().unwrap()
    }

    /// What a skipped file means on disk: nothing of it is written, and it is not among the names
    /// the swap will install.
    #[test]
    fn an_unknown_plain_file_is_skipped_and_never_written() {
        let sb = Sandbox::new();
        let [cli, app] = exes();
        let names = |list: &[&str]| list.iter().map(|n| (format!("{TOP}/{n}"), "file".to_string(), if n.starts_with("harness-view") { 0o755 } else { 0o644 })).collect::<Vec<_>>();
        let entries = names(&[&cli, "NOTICE.txt", &app, "README.md"]);
        for (asset, bytes) in [(ASSET_ZIP, zip_with(&entries)), (ASSET_TGZ, tgz_modes(&entries))] {
            assert_eq!(try_unpack(&sb, asset, &bytes), Ok(vec![cli.clone(), app.clone(), "README.md".to_string()]), "{asset}");
            let mut there: Vec<String> = std::fs::read_dir(sb.dir.join("out")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            there.sort();
            let mut want = vec![cli.clone(), app.clone(), "README.md".to_string()];
            want.sort();
            assert_eq!(there, want, "{asset}");
        }
        let with_dll = names(&[&cli, &app, "engine.dll"]);
        assert_eq!(try_unpack(&sb, ASSET_ZIP, &zip_with(&with_dll)), Err(Refusal::UnknownProgram("engine.dll".into())));
        assert!(Refusal::UnknownProgram("engine.dll".into()).describe().contains("engine.dll"));
    }

    #[test]
    fn a_resource_fork_entry_is_refused() {
        // What macOS tar adds without COPYFILE_DISABLE=1.
        let sb = Sandbox::new();
        let bytes = tgz_with((&format!("{TOP}/._harness-view"), tar::EntryType::Regular, b"x", None));
        assert!(refused(try_unpack(&sb, ASSET_TGZ, &bytes)));
    }

    #[test]
    fn inspect_uses_the_target_suffix_not_this_systems() {
        let sb = Sandbox::new();
        let path = sb.dir.join(ASSET_ZIP);
        std::fs::write(&path, zip_of(&[("harness-view.exe", b"x"), ("harness-view-app.exe", b"y")], None)).unwrap();
        assert!(inspect(std::fs::File::open(&path).unwrap(), ASSET_ZIP, "x86_64-pc-windows-msvc").is_ok());
        assert_eq!(
            inspect(std::fs::File::open(&path).unwrap(), ASSET_ZIP, "x86_64-unknown-linux-gnu"),
            Err(Refusal::UnknownProgram("harness-view.exe".into()))
        );
        // Only the CLI: the client needs the app too.
        std::fs::write(&path, zip_of(&[("harness-view.exe", b"x")], None)).unwrap();
        assert_eq!(inspect(std::fs::File::open(&path).unwrap(), ASSET_ZIP, "x86_64-pc-windows-msvc"), Err(Refusal::MissingFile("harness-view-app.exe".into())));
    }
}
