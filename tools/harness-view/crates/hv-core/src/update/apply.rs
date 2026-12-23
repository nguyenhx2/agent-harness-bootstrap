// Adapted from ccsk (MIT), src/update.rs (apply_portable_in, remove_old_copies).
//! Putting a verified release in place, and taking it back (ADR 0004, point 5).
//!
//! 1. Everything happens under `.hv-update.lock` in the install folder, so no two harness-views
//!    update one copy at once, whichever user or data folder each of them runs with.
//! 2. The download and the unpacked files live in a fresh folder with a random name INSIDE the
//!    install folder (`.hv-stage-<random>/`), never in the user's data folder: a copy run with
//!    more rights than its user (an elevated install into a protected folder) must not read back
//!    files an unprivileged process could have swapped.
//! 3. The staged `harness-view --version` must print exactly `harness-view <version>`.
//! 4. The swap: `.hv-swap` is written first and removed last, so its presence means "not
//!    finished". Then, file by file, the installed one is renamed aside in its own folder (a
//!    running executable can be renamed on every system, not overwritten) as `.<name>.hv-old` and
//!    the new one is moved in. One file at a time: at every moment at least one of the two
//!    executables is there to be started, and starting it repairs the copy. If a step fails, or
//!    the next start finds `.hv-swap`, everything goes back as it was (`undo`): a new command line
//!    is never left beside an old app. A file that cannot be put back is named in the error, and
//!    `.hv-swap` stays for the next try.
//! 5. The old files are then copied to `.hv-previous/<old version>/` for `rollback`, with
//!    `.hv-previous/kept.json` naming that version and the SHA-256 of each file; every other kept
//!    version is deleted. They sit beside the executables, not in the user's data folder, for the
//!    same reason as the stage, and because they belong to the copy: two data folders used with
//!    one install must not disagree about what a rollback puts back. A rollback copies them into
//!    a fresh stage and installs them only when every copy matches its recorded digest.

use super::Refusal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where this copy lives and where the updater keeps its own files.
#[derive(Debug, Clone)]
pub struct Layout {
    /// The folder holding both executables.
    pub install: PathBuf,
    /// `<data folder>/update`: `state.json`, what this user's checks have seen.
    pub work: PathBuf,
}

const ASIDE: &str = ".hv-old";
const STAGE: &str = ".hv-stage-";
const PREVIOUS: &str = ".hv-previous";
const KEPT: &str = "kept.json";
const SWAP: &str = ".hv-swap";
const LOCK: &str = ".hv-update.lock";

impl Layout {
    /// The kept copy of `version`, or `None` when `version` is not `X.Y.Z`: a value read from
    /// `kept.json` never becomes a path component unchecked.
    pub fn previous(&self, version: &str) -> Option<PathBuf> {
        super::manifest::is_semver(version).then(|| self.install.join(PREVIOUS).join(version))
    }
    pub fn state_file(&self) -> PathBuf {
        self.work.join("state.json")
    }
    pub fn lock_file(&self) -> PathBuf {
        self.install.join(LOCK)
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

/// What `.hv-previous` holds for a rollback: `kept.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub sha256: BTreeMap<String, String>,
    pub version: String,
}

impl Kept {
    fn file(layout: &Layout) -> PathBuf {
        layout.install.join(PREVIOUS).join(KEPT)
    }

    /// The version a rollback would put back, when one is kept: its name is `X.Y.Z`, its folder
    /// exists and its digests are known.
    pub fn load(layout: &Layout) -> Option<Kept> {
        let k: Kept = crate::store::read_json(&Kept::file(layout))?;
        (!k.sha256.is_empty() && layout.previous(&k.version).is_some_and(|d| d.is_dir())).then_some(k)
    }
}

/// Held while an update or a rollback runs; released when dropped.
pub struct Lock(#[allow(dead_code)] std::fs::File);

/// Take `.hv-update.lock`, or `Busy` when another harness-view holds it. The lock is the system's
/// file lock, so a crashed process never leaves it taken.
pub fn lock(layout: &Layout) -> Result<Lock, Refusal> {
    let io = |e: std::io::Error| Refusal::Io(e.to_string());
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
    let mut cmd = std::process::Command::new(exe);
    // The app has no console: without this, Windows opens one for the moment the child runs.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd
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

/// The version of the files in the install folder, as their own `harness-view --version` says it.
/// Another harness-view may have replaced them since this process started. One that does not answer
/// (a slow disk, a virus scanner) is read from the `VERSION` file the swap replaces with it: taking
/// the running version instead would install what is there once more.
pub fn installed_version(layout: &Layout) -> Option<String> {
    version_in(&layout.install)
}

fn version_in(dir: &Path) -> Option<String> {
    let said = probe(&dir.join(&super::archive::exe_names()[0])).ok();
    let said = said.and_then(|l| l.strip_prefix("harness-view ").map(str::to_string));
    let v = said.or_else(|| Some(std::fs::read_to_string(dir.join("VERSION")).ok()?.trim().to_string()))?;
    super::manifest::is_semver(&v).then_some(v)
}

/// `installed_version`, or `None` while a swap is under way or was cut short: the files are of two
/// versions then.
pub(super) fn settled_version(dir: &Path) -> Option<String> {
    let whole = || !dir.join(SWAP).exists();
    if !whole() {
        return None;
    }
    version_in(dir).filter(|_| whole())
}

/// The size and the time of the installed command line: another one means that it was replaced.
pub(super) fn stamp(dir: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(dir.join(&super::archive::exe_names()[0])).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// The app in the install folder. After an update this is not where the running one is: the swap
/// renamed that aside, and some systems then answer the new name for it.
pub fn app_exe(dir: &Path) -> PathBuf {
    dir.join(&super::archive::exe_names()[1])
}

/// Test hook: make the swap fail after this many files were moved in.
#[cfg(any(test, feature = "testkit"))]
pub static FAIL_SWAP_AFTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Test hook: make putting an old file back fail, as a locked or vanished file would.
#[cfg(any(test, feature = "testkit"))]
pub static FAIL_RESTORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Test hook: stop dead (a panic, so no cleanup runs) at the n-th step that changes the install
/// folder, as a crash or a power cut would.
#[cfg(any(test, feature = "testkit"))]
pub static CRASH_AT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

fn crash_point() {
    #[cfg(any(test, feature = "testkit"))]
    {
        use std::sync::atomic::Ordering::Relaxed;
        // From 0 the counter wraps to MAX, which is off.
        if CRASH_AT.load(Relaxed) != usize::MAX && CRASH_AT.fetch_sub(1, Relaxed) == 0 {
            panic!("injected crash");
        }
    }
}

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

fn new_of(dir: &Path, n: &str) -> PathBuf {
    dir.join(format!(".{n}.hv-new"))
}

/// `.hv-swap`: the names a swap adds that were not installed before, so undoing it can remove
/// them. The other files are known by their `.<name>.hv-old`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Swap {
    added: Vec<String>,
}

/// Move `names` from `from` into `dir`, renaming each file already there to `.<name>.hv-old`.
/// All or nothing: on an error the folder is put back as it was, and anything that could not be
/// put back is named in the error. Returns the names renamed aside.
fn swap(from: &Path, dir: &Path, names: &[String]) -> Result<Vec<String>, Refusal> {
    // `undo` must only ever find the old files of this swap, so those of an earlier one go first.
    // Windows does not delete one that is still running (an app that updated itself and was not
    // restarted), but renames it; `tidy` deletes it later.
    for n in super::archive::allowed_names() {
        let (old, out) = (aside_of(dir, &n), new_of(dir, &n));
        if !old.exists() || std::fs::remove_file(&old).is_ok() {
            continue;
        }
        let _ = std::fs::remove_file(&out);
        if std::fs::rename(&old, &out).is_err() {
            return Err(Refusal::SwapFailed(crate::i18n::tr("The version before this one is still running. Close it and try again.")));
        }
    }
    let marker = dir.join(SWAP);
    let mut moved_aside: Vec<String> = Vec::new();
    let result = (|| -> std::io::Result<()> {
        let added = names.iter().filter(|n| !dir.join(n).exists()).cloned().collect();
        let mut f = std::fs::File::create(&marker)?;
        std::io::Write::write_all(&mut f, &serde_json::to_vec(&Swap { added })?)?;
        f.sync_all()?;
        crash_point();
        for (i, n) in names.iter().enumerate() {
            if injected_failure(i) {
                return Err(std::io::Error::other("injected failure"));
            }
            let dest = dir.join(n);
            if dest.exists() {
                std::fs::rename(&dest, aside_of(dir, n))?;
                moved_aside.push(n.clone());
                crash_point();
            }
            if std::fs::rename(from.join(n), &dest).is_err() {
                // Another volume: copy beside the target, then rename into place.
                let tmp = new_of(dir, n);
                let _ = std::fs::remove_file(&tmp);
                std::fs::copy(from.join(n), &tmp)?;
                std::fs::rename(&tmp, &dest)?;
            }
            crash_point();
        }
        // From here on the new version is the installed one.
        std::fs::remove_file(&marker)
    })();
    crash_point();
    if let Err(e) = result {
        let stuck = undo(dir);
        if stuck.is_empty() {
            return Err(Refusal::SwapFailed(e.to_string()));
        }
        let why = format!("{e}; and {}", stuck.join("; "));
        crate::log::error(format!("update: {why}"));
        return Err(Refusal::SwapFailed(why));
    }
    Ok(moved_aside)
}

/// Put `.<n>.hv-old` back as `n`.
fn put_back(dir: &Path, n: &str) -> std::io::Result<()> {
    let (old, dest, out) = (aside_of(dir, n), dir.join(n), new_of(dir, n));
    match restore(&old, &dest) {
        Err(_) if dest.exists() => {}
        done => return done,
    }
    // The new file is running (it may be this very process): Windows renames it, but does not
    // replace it. `tidy` deletes it once it has ended.
    let _ = std::fs::remove_file(&out);
    std::fs::rename(&dest, &out)?;
    crash_point();
    let done = restore(&old, &dest);
    if done.is_err() {
        let _ = std::fs::rename(&out, &dest);
    }
    let _ = std::fs::remove_file(&out);
    done
}

/// Undo an unfinished swap: every old file back, every added file gone, then `.hv-swap`. Each step
/// can be repeated, so an interrupted `undo` is finished by the next. Returns what did not work;
/// `.hv-swap` then stays.
fn undo(dir: &Path) -> Vec<String> {
    let marker = dir.join(SWAP);
    let swap: Swap = crate::store::read_json(&marker).unwrap_or_default();
    let mut stuck = Vec::new();
    for n in super::archive::allowed_names() {
        if aside_of(dir, &n).exists() {
            if let Err(e) = put_back(dir, &n) {
                stuck.push(format!("{n} was not put back and is kept as .{n}{ASIDE} ({e})"));
            }
            crash_point();
        } else if swap.added.contains(&n) && dir.join(&n).exists() {
            if let Err(e) = std::fs::remove_file(dir.join(&n)) {
                stuck.push(format!("the new {n} was not removed ({e})"));
            }
            crash_point();
        }
    }
    if stuck.is_empty() && marker.exists() {
        if let Err(e) = std::fs::remove_file(&marker) {
            stuck.push(format!("{SWAP} was not removed ({e})"));
        }
    }
    stuck
}

/// Keep the files renamed aside as `.hv-previous/<version>/`, record them, and delete every other
/// kept version.
fn keep_aside(layout: &Layout, aside: &[String], version: &str) -> std::io::Result<()> {
    let dir = &layout.install;
    let to = layout.previous(version).ok_or_else(|| std::io::Error::other(format!("{version:?} is not X.Y.Z")))?;
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to)?;
    let mut kept = Kept { version: version.to_string(), ..Kept::default() };
    for n in aside {
        std::fs::copy(aside_of(dir, n), to.join(n))?;
        kept.sha256.insert(n.clone(), sha256_file(&to.join(n))?);
    }
    crash_point();
    let mut bytes = serde_json::to_vec_pretty(&kept)?;
    bytes.push(b'\n');
    crate::store::write_atomic(&Kept::file(layout), &bytes).map_err(|e| std::io::Error::other(format!("{e:#}")))?;
    crash_point();
    // Only now: until the record names the new one, the older version is what a rollback uses.
    for e in std::fs::read_dir(dir.join(PREVIOUS))?.flatten() {
        if e.path() != to && e.file_name() != KEPT {
            let gone = if e.path().is_dir() { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
            if let Err(why) = gone {
                crate::log::warn(format!("update: {} was not deleted: {why}", crate::paths::shown(&e.path())));
            }
        }
    }
    Ok(())
}

/// Keep what was renamed aside as `version`. When that fails nothing is kept, the older version
/// neither: a rollback goes back one version or is not offered. The log says why.
fn keep(layout: &Layout, aside: &[String], version: &str) {
    if let Err(e) = keep_aside(layout, aside, version) {
        crate::log::warn(format!("update: version {version} was not kept for a rollback: {e}"));
        let _ = std::fs::remove_dir_all(layout.install.join(PREVIOUS));
    }
    for n in aside {
        let _ = std::fs::remove_file(aside_of(&layout.install, n));
    }
}

/// Install the files unpacked in `staged` as `version`, keeping the replaced `current` ones for a
/// rollback. Check 3 (the staged version line) runs first; nothing in `install` changes before it
/// passes.
pub fn apply(layout: &Layout, staged: &Path, names: &[String], version: &str, current: &str) -> Result<(), Refusal> {
    let cli = staged.join(&super::archive::exe_names()[0]);
    let want = format!("harness-view {version}");
    match probe(&cli) {
        Ok(line) if line == want => {}
        Ok(line) => return Err(Refusal::StagedVersion(line)),
        Err(e) => return Err(Refusal::StagedVersion(e)),
    }
    let aside = swap(staged, &layout.install, names)?;
    keep(layout, &aside, current);
    Ok(())
}

/// Put `kept` back in place of the installed files, keeping the replaced ones as `current` so the
/// rollback itself can be undone. Only the files `kept` lists are installed, and only when each
/// copy matches its recorded SHA-256.
pub fn rollback(layout: &Layout, kept: &Kept, current: &str) -> Result<(), Refusal> {
    let from = layout.previous(&kept.version).ok_or(Refusal::NoPrevious)?;
    let want = &kept.sha256;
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
    keep(layout, &result?, current);
    Ok(())
}

/// After a crash or a failed swap: undo a swap that did not finish; else delete the old copies an
/// earlier update could not delete while they were running. Remove stale stage folders. The
/// caller holds the lock.
pub fn tidy(layout: &Layout) {
    let dir = &layout.install;
    if dir.join(SWAP).exists() {
        let stuck = undo(dir);
        if stuck.is_empty() {
            crate::log::warn("update: an update was interrupted; the version before it is back in place");
        } else {
            crate::log::error(format!("update: an interrupted update could not be undone: {}", stuck.join("; ")));
        }
    }
    for n in super::archive::allowed_names() {
        let old = aside_of(dir, &n);
        if old.is_file() && !dir.join(SWAP).exists() {
            if dir.join(&n).exists() {
                let _ = std::fs::remove_file(&old);
            } else if let Err(e) = std::fs::rename(&old, dir.join(&n)) {
                crate::log::error(format!("update: {n} is missing and .{n}{ASIDE} could not be put back: {e}"));
            }
        }
        let _ = std::fs::remove_file(new_of(dir, &n));
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with(STAGE) && e.path().is_dir() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

/// Both executables are in `dir`, counting one an interrupted update left as `.<name>.hv-old`:
/// `tidy` puts it back, and it only runs on a folder this accepts.
pub(super) fn is_a_copy(dir: &Path) -> bool {
    super::archive::exe_names().iter().all(|n| dir.join(n).is_file() || aside_of(dir, n).is_file())
}

/// `tidy` at start-up, unless another harness-view is updating right now.
pub fn remove_old_copies(layout: &Layout) {
    if let Ok(_held) = lock(layout) {
        tidy(layout);
    }
}
