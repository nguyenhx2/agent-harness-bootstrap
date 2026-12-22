//! Write containment: a path the viewer is about to create, replace, move or
//! delete must resolve inside the repository it was asked to change.
//!
//! The writers never take a path - they take a NAME and build the path from the
//! root (the step editor's command lookup in `view::editors`,
//! `agentedit::resolve_agent`, `instruction::build`, the toggle quarantine).
//! That stops `..` and absolute
//! paths before a path exists, but not a link: a `.claude/commands` that is a
//! symlink (or a Windows junction) to somewhere else makes a perfectly valid
//! name land outside the repository. The read side already canonicalises before
//! its prefix check (`preview::resolve`); this is the same rule for writes.
//!
//! The target usually exists, but not always - a toggle's quarantine folder and
//! the reference overlay are created on first use - so the check resolves the
//! deepest part of the path that DOES exist, follows every link in it, and
//! requires the result to sit under the canonical root. The part that does not
//! exist yet is appended unchanged, and it cannot hold a link because it does
//! not exist. A link that points nowhere is refused: what it would create is
//! decided by its target, which is exactly what this check exists to see.

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The canonical form of `target`, or a refusal when it resolves outside the
/// canonical `root`. Write to the returned path, not to `target`.
pub fn within_root(root: &Path, target: &Path) -> Result<PathBuf, String> {
    let root_c = root
        .canonicalize()
        .map_err(|e| format!("refused: the repository root cannot be resolved ({e})"))?;
    let shown = crate::paths::shown(target.strip_prefix(root).unwrap_or(target));
    let mut existing = target.to_path_buf();
    let mut tail: Vec<OsString> = Vec::new();
    // symlink_metadata, not exists(): a dangling link exists as a link, and
    // exists() would follow it, report false and let the walk climb past it.
    while fs::symlink_metadata(&existing).is_err() {
        let (Some(name), Some(parent)) = (existing.file_name(), existing.parent()) else {
            return Err(format!("refused: {shown} has no existing parent inside the repository"));
        };
        tail.push(name.to_os_string());
        existing = parent.to_path_buf();
    }
    let base = existing
        .canonicalize()
        .map_err(|_| format!("refused: {shown} goes through a link that points nowhere"))?;
    if !base.starts_with(&root_c) {
        return Err(format!(
            "refused: {shown} resolves outside the repository (through a symlink or junction)"
        ));
    }
    let mut out = base;
    for part in tail.iter().rev() {
        // file_name() never yields `..` or a root, but say so rather than trust it.
        if !matches!(Path::new(part).components().next(), Some(Component::Normal(_))) {
            return Err(format!("refused: {shown} is not a plain path"));
        }
        out.push(part);
    }
    Ok(out)
}

/// `target` with its DIRECTORY resolved and contained, and its last component
/// kept as is - not followed. For a path that is renamed or replaced as a
/// directory entry: renaming a link moves the link, and the file it points to
/// stays where it is. `within_root` would follow that last link too, and a
/// hook that links to `scripts/x.sh` would then quarantine `scripts/x.sh`.
pub fn entry_within_root(root: &Path, target: &Path) -> Result<PathBuf, String> {
    let shown = crate::paths::shown(target.strip_prefix(root).unwrap_or(target));
    let (Some(name), Some(parent)) = (target.file_name(), target.parent()) else {
        return Err(format!("refused: {shown} is not a file path"));
    };
    if !matches!(Path::new(name).components().next(), Some(Component::Normal(_))) {
        return Err(format!("refused: {shown} is not a plain path"));
    }
    Ok(within_root(root, parent)?.join(name))
}

/// A harness file about to be written - settings.json, disabled.json, the
/// reference overlay, an agent, a command, an instruction file, the journal.
/// Its directory must resolve inside `root`, and the file itself must not be a
/// link. Writing through a link changes a file the editor never showed (a
/// `settings.json` linking to `docs/shared.json` would rewrite that), and
/// replacing the link instead would silently undo a setup the user made on
/// purpose (`CLAUDE.md` linking to `AGENTS.md`). Refusing names the file to
/// edit instead. The generated graph is the one exception: it is a cache the
/// tool owns, so `replaceable_file` replaces a link there.
pub fn writable_file(root: &Path, target: &Path) -> Result<PathBuf, String> {
    let path = entry_within_root(root, target)?;
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        let shown = crate::paths::shown(target.strip_prefix(root).unwrap_or(target));
        let to = fs::read_link(&path)
            .map(|t| format!(" (it points to {})", crate::paths::shown(&t)))
            .unwrap_or_default();
        return Err(format!(
            "refused: {shown} is a symbolic link{to}; harness-view does not write through a \
             link - edit the file it points to, or replace the link with a regular file"
        ));
    }
    Ok(path)
}

/// A file the caller will REPLACE (atomically, by renaming a sibling over it):
/// its directory must resolve inside `root`, and the file's own name is kept
/// as is rather than followed. `within_root` follows a link in the last
/// component too, which is right for a file edited in place but would turn a
/// `harness-graph.json` that links to `README.md` into a write to `README.md`.
/// Renaming onto the link replaces the link, so the link's target is never
/// touched, wherever it points. The directory is created if missing, after it
/// has been checked.
pub fn replaceable_file(root: &Path, target: &Path) -> Result<PathBuf, String> {
    let shown = crate::paths::shown(target.strip_prefix(root).unwrap_or(target));
    let (Some(name), Some(parent)) = (target.file_name(), target.parent()) else {
        return Err(format!("refused: {shown} is not a file path"));
    };
    let dir = within_root(root, parent)?;
    fs::create_dir_all(&dir).map_err(|e| format!("could not create {}: {e}", crate::paths::shown(&dir)))?;
    // Checked again now that it exists, so a link planted while it was being
    // created is seen too.
    let dir = within_root(root, &dir)?;
    Ok(dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hv-contain-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("repo/.claude/commands")).unwrap();
        fs::create_dir_all(d.join("outside")).unwrap();
        d
    }

    #[test]
    fn a_plain_path_inside_the_root_is_admitted_existing_or_not() {
        let d = tmp("plain");
        let root = d.join("repo");
        fs::write(root.join(".claude/commands/x.md"), "x").unwrap();
        let got = within_root(&root, &root.join(".claude/commands/x.md")).unwrap();
        assert!(got.ends_with("x.md"));
        // not there yet: the quarantine folder a first toggle creates
        let got = within_root(&root, &root.join(".claude/disabled/commands/x.md")).unwrap();
        assert!(got.starts_with(root.canonicalize().unwrap()));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_dotdot_that_climbs_out_is_refused() {
        let d = tmp("dotdot");
        let root = d.join("repo");
        let e = within_root(&root, &root.join(".claude/../../outside/x.md"));
        assert!(e.is_err(), "{e:?}");
        let _ = fs::remove_dir_all(&d);
    }

    /// The case this module exists for. Skipped (with a note) where the OS will
    /// not let an unprivileged process make a link - Windows without developer
    /// mode - because a skipped test that says so is honest and a fake one is not.
    #[test]
    fn a_symlinked_directory_that_leaves_the_root_is_refused() {
        let d = tmp("link");
        let root = d.join("repo");
        let link = root.join(".claude/agents");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(d.join("outside"), &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(d.join("outside"), &link).is_ok();
        if !made {
            eprintln!("SKIP: this machine refused to create a directory symlink");
            let _ = fs::remove_dir_all(&d);
            return;
        }
        fs::write(d.join("outside/app.md"), "outside").unwrap();
        let e = within_root(&root, &link.join("app.md")).unwrap_err();
        assert!(e.contains("outside the repository"), "{e}");
        // and a file that does not exist yet behind the same link
        assert!(within_root(&root, &link.join("new.md")).is_err());
        let _ = fs::remove_dir_all(&d);
    }
}
