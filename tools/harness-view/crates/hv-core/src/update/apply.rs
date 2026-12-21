// Adapted from ccsk (MIT), src/update.rs (apply_portable_in, remove_old_copies).
//! Putting a verified release in place, and taking it back (ADR 0004, point 5).
//!
//! 1. The staged `harness-view --version` must print exactly `harness-view <version>`.
//! 2. The swap: each installed file is renamed aside in its own folder (a running executable can
//!    be renamed on every system, not overwritten), then the new file is moved in. If any step
//!    fails, every new file is removed and every old one renamed back, so the installed copy is
//!    left as it was.
//! 3. The old files are then copied to `update/previous/<old version>/` for `rollback`. The
//!    renamed-aside copies are deleted, or, for a running executable Windows will not delete, on
//!    the next start (`remove_old_copies`).

use super::Refusal;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where this copy lives and where the updater keeps its own files.
#[derive(Debug, Clone)]
pub struct Layout {
    /// The folder holding both executables.
    pub install: PathBuf,
    /// `<data folder>/update`: `staging/`, `download/`, `previous/<version>/`, `state.json`.
    pub work: PathBuf,
}

impl Layout {
    pub fn staging(&self) -> PathBuf {
        self.work.join("staging")
    }
    pub fn download(&self) -> PathBuf {
        self.work.join("download")
    }
    pub fn previous(&self, version: &str) -> PathBuf {
        self.work.join("previous").join(version)
    }
    pub fn state_file(&self) -> PathBuf {
        self.work.join("state.json")
    }
}

const ASIDE: &str = ".hv-old";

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

fn injected_failure(moved: usize) -> bool {
    #[cfg(any(test, feature = "testkit"))]
    if moved >= FAIL_SWAP_AFTER.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    let _ = moved;
    false
}

/// Move `names` from `from` into `dir`, renaming each file already there to `.<name>.hv-old`.
/// All or nothing: on an error the folder is put back as it was. Returns the names renamed aside.
fn swap(from: &Path, dir: &Path, names: &[String]) -> Result<Vec<String>, Refusal> {
    let aside = |n: &str| dir.join(format!(".{n}{ASIDE}"));
    let mut moved_aside: Vec<String> = Vec::new();
    let mut placed: Vec<String> = Vec::new();
    let result = (|| -> std::io::Result<()> {
        for n in names {
            if injected_failure(placed.len()) {
                return Err(std::io::Error::other("injected failure"));
            }
            let dest = dir.join(n);
            if dest.exists() {
                let _ = std::fs::remove_file(aside(n));
                std::fs::rename(&dest, aside(n))?;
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
        for n in &placed {
            let _ = std::fs::remove_file(dir.join(n));
        }
        for n in &moved_aside {
            let _ = std::fs::rename(aside(n), dir.join(n));
        }
        return Err(Refusal::SwapFailed(e.to_string()));
    }
    Ok(moved_aside)
}

/// Keep the files renamed aside as `keep/<name>`, then delete them where the system allows.
fn keep_aside(dir: &Path, aside: &[String], keep: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_dir_all(keep);
    std::fs::create_dir_all(keep)?;
    for n in aside {
        std::fs::copy(dir.join(format!(".{n}{ASIDE}")), keep.join(n))?;
    }
    for n in aside {
        let _ = std::fs::remove_file(dir.join(format!(".{n}{ASIDE}")));
    }
    Ok(())
}

/// Install the files unpacked in `staged` as `version`, keeping the replaced `current` ones for a
/// rollback. Check 1 (the staged version line) runs first; nothing in `install` changes before it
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
    if let Err(e) = keep_aside(&layout.install, &aside, &layout.previous(current)) {
        // Installed, but without a rollback copy: say so in the log, not as a failure.
        crate::log::warn(format!("update: the previous version was not kept for a rollback: {e}"));
    }
    Ok(())
}

/// Put `update/previous/<previous>/` back in place of the installed files, keeping the replaced
/// ones as `update/previous/<current>/` so the rollback itself can be undone.
pub fn rollback(layout: &Layout, previous: &str, current: &str) -> Result<(), Refusal> {
    let from = layout.previous(previous);
    let names: Vec<String> = super::archive::allowed_names().into_iter().filter(|n| from.join(n).is_file()).collect();
    for exe in super::archive::exe_names() {
        if !names.contains(&exe) {
            return Err(Refusal::MissingFile(exe));
        }
    }
    // Copy first: the swap moves files, and the kept folder must survive a failed swap.
    let stage = layout.staging();
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| Refusal::Io(e.to_string()))?;
    for n in &names {
        std::fs::copy(from.join(n), stage.join(n)).map_err(|e| Refusal::Io(e.to_string()))?;
    }
    let aside = swap(&stage, &layout.install, &names)?;
    let _ = std::fs::remove_dir_all(&stage);
    if let Err(e) = keep_aside(&layout.install, &aside, &layout.previous(current)) {
        crate::log::warn(format!("update: the replaced version was not kept: {e}"));
    }
    Ok(())
}

/// Delete the renamed-aside files an earlier update could not delete while they were running.
pub fn remove_old_copies(dir: &Path) {
    for n in super::archive::allowed_names() {
        let p = dir.join(format!(".{n}{ASIDE}"));
        if p.is_file() {
            let _ = std::fs::remove_file(p);
        }
    }
}
