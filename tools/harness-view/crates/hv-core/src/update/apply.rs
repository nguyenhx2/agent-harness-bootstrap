// Adapted from ccsk (MIT), src/update.rs (apply_portable_in, remove_old_copies).
//! Putting a verified release in place, and taking it back (ADR 0004, point 5).
//!
//! 1. Everything happens under `update.lock`, so the CLI and the app never update at once.
//! 2. The download and the unpacked files live in a fresh folder with a random name INSIDE the
//!    install folder (`.hv-stage-<random>/`), never in the user's data folder: a copy run with
//!    more rights than its user (an elevated install into a protected folder) must not read back
//!    files an unprivileged process could have swapped.
//! 3. The staged `harness-view --version` must print exactly `harness-view <version>`.
//! 4. The swap: each installed file is renamed aside in its own folder (a running executable can
//!    be renamed on every system, not overwritten), then the new file is moved in. If any step
//!    fails, every new file is removed and every old one renamed back, so the installed copy is
//!    left as it was; a file that cannot be put back is named in the error and left as
//!    `.<name>.hv-old`, which the next start restores (`remove_old_copies`).
//! 5. The old files are then copied to `.hv-previous/<old version>/` in the install folder for
//!    `rollback`, and their SHA-256 recorded in `state.json`. They sit beside the executables, not
//!    in the user's data folder, for the same reason as the stage: an elevated rollback must not
//!    install files a less privileged process could have written. A rollback copies them into a
//!    fresh stage and installs them only when every copy matches its recorded digest.

use super::Refusal;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where this copy lives and where the updater keeps its own files.
#[derive(Debug, Clone)]
pub struct Layout {
    /// The folder holding both executables.
    pub install: PathBuf,
    /// `<data folder>/update`: `state.json`, `update.lock`.
    pub work: PathBuf,
}

const ASIDE: &str = ".hv-old";
const STAGE: &str = ".hv-stage-";
const PREVIOUS: &str = ".hv-previous";

impl Layout {
    /// The kept copy of `version`, or `None` when `version` is not `X.Y.Z`: a value read from
    /// `state.json` never becomes a path component unchecked.
    pub fn previous(&self, version: &str) -> Option<PathBuf> {
        super::manifest::is_semver(version).then(|| self.install.join(PREVIOUS).join(version))
    }
    pub fn state_file(&self) -> PathBuf {
        self.work.join("state.json")
    }
    pub fn lock_file(&self) -> PathBuf {
        self.work.join("update.lock")
    }
    /// A new, empty folder with a random name inside the install folder.
    pub fn new_stage(&self) -> std::io::Result<PathBuf> {
        use std::hash::{BuildHasher, Hasher};
        let mut last = None;
        for i in 0..8u32 {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u32(std::process::id());
            h.write_u32(i);
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            let dir = self.install.join(format!("{STAGE}{:016x}", h.finish()));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(dir),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| std::io::Error::other("no stage folder")))
    }
}

/// Held while an update or a rollback runs; released when dropped.
pub struct Lock(#[allow(dead_code)] std::fs::File);

/// Take `update.lock`, or `Busy` when another harness-view holds it. The lock is the system's
/// file lock, so a crashed process never leaves it taken.
pub fn lock(layout: &Layout) -> Result<Lock, Refusal> {
    let io = |e: std::io::Error| Refusal::Io(e.to_string());
    std::fs::create_dir_all(&layout.work).map_err(io)?;
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(layout.lock_file()).map_err(io)?;
    match f.try_lock() {
        Ok(()) => Ok(Lock(f)),
        Err(std::fs::TryLockError::WouldBlock) => Err(Refusal::Busy),
        Err(std::fs::TryLockError::Error(e)) => Err(io(e)),
    }
}

/// The SHA-256 of a file, lower-case hex.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Run `exe --version` with no shell and no input, for at most 20 seconds; its first line.
pub fn probe(exe: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut child = std::process::Command::new(exe)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("it did not finish".into());
            }
        }
    }
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.by_ref().take(4096).read_to_string(&mut out);
    }
    Ok(out.lines().next().unwrap_or("").trim().to_string())
}

/// Test hook: make the swap fail after this many files were moved in.
#[cfg(any(test, feature = "testkit"))]
pub static FAIL_SWAP_AFTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Test hook: make putting an old file back fail, as a locked or vanished file would.
#[cfg(any(test, feature = "testkit"))]
pub static FAIL_RESTORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn injected_failure(moved: usize) -> bool {
    #[cfg(any(test, feature = "testkit"))]
    if moved >= FAIL_SWAP_AFTER.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    let _ = moved;
    false
}

fn restore(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(any(test, feature = "testkit"))]
    if FAIL_RESTORE.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(std::io::Error::other("injected restore failure"));
    }
    std::fs::rename(from, to)
}

fn aside_of(dir: &Path, n: &str) -> PathBuf {
    dir.join(format!(".{n}{ASIDE}"))
}

/// Move `names` from `from` into `dir`, renaming each file already there to `.<name>.hv-old`.
/// All or nothing: on an error the folder is put back as it was, and anything that could not be
/// put back is named in the error. Returns the names renamed aside.
fn swap(from: &Path, dir: &Path, names: &[String]) -> Result<Vec<String>, Refusal> {
    let mut moved_aside: Vec<String> = Vec::new();
    let mut placed: Vec<String> = Vec::new();
    let result = (|| -> std::io::Result<()> {
        for n in names {
            if injected_failure(placed.len()) {
                return Err(std::io::Error::other("injected failure"));
            }
            let dest = dir.join(n);
            if dest.exists() {
                let _ = std::fs::remove_file(aside_of(dir, n));
                std::fs::rename(&dest, aside_of(dir, n))?;
                moved_aside.push(n.clone());
            }
            if std::fs::rename(from.join(n), &dest).is_err() {
                // Another volume: copy beside the target, then rename into place.
                let tmp = dir.join(format!(".{n}.hv-new"));
                let _ = std::fs::remove_file(&tmp);
                std::fs::copy(from.join(n), &tmp)?;
                if let Err(e) = std::fs::rename(&tmp, &dest) {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
            }
            placed.push(n.clone());
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut stuck = Vec::new();
        for n in placed.iter().rev() {
            if let Err(e) = std::fs::remove_file(dir.join(n)) {
                stuck.push(format!("the new {n} was not removed ({e})"));
            }
        }
        for n in moved_aside.iter().rev() {
            if let Err(e) = restore(&aside_of(dir, n), &dir.join(n)) {
                stuck.push(format!("{n} was not put back and is kept as .{n}{ASIDE} ({e})"));
            }
        }
        if stuck.is_empty() {
            return Err(Refusal::SwapFailed(e.to_string()));
        }
        let why = format!("{e}; and {}", stuck.join("; "));
        crate::log::error(format!("update: {why}"));
        return Err(Refusal::SwapFailed(why));
    }
    Ok(moved_aside)
}

/// Keep the files renamed aside as `keep/<name>`, then delete them where the system allows.
/// Returns the SHA-256 of every kept file.
fn keep_aside(dir: &Path, aside: &[String], keep: &Path) -> std::io::Result<BTreeMap<String, String>> {
    let _ = std::fs::remove_dir_all(keep);
    std::fs::create_dir_all(keep)?;
    let mut digests = BTreeMap::new();
    for n in aside {
        std::fs::copy(aside_of(dir, n), keep.join(n))?;
        digests.insert(n.clone(), sha256_file(&keep.join(n))?);
    }
    for n in aside {
        let _ = std::fs::remove_file(aside_of(dir, n));
    }
    Ok(digests)
}

/// Keep what was renamed aside as `version`, or nothing (and say so in the log).
fn keep(layout: &Layout, aside: &[String], version: &str) -> BTreeMap<String, String> {
    let kept = layout
        .previous(version)
        .ok_or_else(|| std::io::Error::other(format!("{version:?} is not X.Y.Z")))
        .and_then(|to| keep_aside(&layout.install, aside, &to));
    match kept {
        Ok(d) => d,
        Err(e) => {
            // Installed, but without a rollback copy: say so in the log, not as a failure.
            crate::log::warn(format!("update: version {version} was not kept for a rollback: {e}"));
            BTreeMap::new()
        }
    }
}

/// Install the files unpacked in `staged` as `version`, keeping the replaced `current` ones for a
/// rollback. Check 3 (the staged version line) runs first; nothing in `install` changes before it
/// passes. Returns the digests of the kept files (empty when nothing could be kept).
pub fn apply(layout: &Layout, staged: &Path, names: &[String], version: &str, current: &str) -> Result<BTreeMap<String, String>, Refusal> {
    let cli = staged.join(&super::archive::exe_names()[0]);
    let want = format!("harness-view {version}");
    match probe(&cli) {
        Ok(line) if line == want => {}
        Ok(line) => return Err(Refusal::StagedVersion(line)),
        Err(e) => return Err(Refusal::StagedVersion(e)),
    }
    let aside = swap(staged, &layout.install, names)?;
    Ok(keep(layout, &aside, current))
}

/// Put `.hv-previous/<previous>/` back in place of the installed files, keeping the replaced
/// ones as `.hv-previous/<current>/` so the rollback itself can be undone. Only the files in
/// `want` are installed, and only when each copy matches its recorded SHA-256. Returns the
/// digests of the files kept for `current`.
pub fn rollback(layout: &Layout, previous: &str, current: &str, want: &BTreeMap<String, String>) -> Result<BTreeMap<String, String>, Refusal> {
    let from = layout.previous(previous).ok_or(Refusal::NoPrevious)?;
    let allowed = super::archive::allowed_names();
    if let Some(n) = want.keys().find(|n| !allowed.contains(n)) {
        return Err(Refusal::UnexpectedEntry(n.clone()));
    }
    for exe in super::archive::exe_names() {
        if !want.contains_key(&exe) {
            return Err(Refusal::MissingFile(exe));
        }
    }
    let names: Vec<String> = want.keys().cloned().collect();
    // Copy first, then check the copies: what is checked is what gets installed. The swap moves
    // files, and the kept folder must survive a failed swap.
    let stage = layout.new_stage().map_err(|e| Refusal::Io(e.to_string()))?;
    let result = (|| {
        for n in &names {
            std::fs::copy(from.join(n), stage.join(n)).map_err(|_| Refusal::MissingFile(n.clone()))?;
            if sha256_file(&stage.join(n)).map_err(|e| Refusal::Io(e.to_string()))? != want[n] {
                return Err(Refusal::DigestMismatch);
            }
        }
        swap(&stage, &layout.install, &names)
    })();
    let _ = std::fs::remove_dir_all(&stage);
    let aside = result?;
    Ok(keep(layout, &aside, current))
}

/// After a crash or a failed swap: put back an old file whose new one is missing, delete the
/// old copies an earlier update could not delete while they were running, and remove stale stage
/// folders. The caller holds the lock.
pub fn tidy(layout: &Layout) {
    let dir = &layout.install;
    for n in super::archive::allowed_names() {
        let old = aside_of(dir, &n);
        if !old.is_file() {
            continue;
        }
        if dir.join(&n).exists() {
            let _ = std::fs::remove_file(&old);
        } else if let Err(e) = std::fs::rename(&old, dir.join(&n)) {
            crate::log::error(format!("update: {n} is missing and .{n}{ASIDE} could not be put back: {e}"));
        } else {
            crate::log::warn(format!("update: {n} was missing after an interrupted update; the old copy is back"));
        }
        let _ = std::fs::remove_file(dir.join(format!(".{n}.hv-new")));
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with(STAGE) && e.path().is_dir() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

/// `tidy` at start-up, unless another harness-view is updating right now.
pub fn remove_old_copies(layout: &Layout) {
    if let Ok(_held) = lock(layout) {
        tidy(layout);
    }
}
