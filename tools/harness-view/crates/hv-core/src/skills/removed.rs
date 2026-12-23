//! Copies the clean-up moved away (#114): `<data>/skills/removed/<id>/`, with the folder in `copy`
//! and what is needed to put it back in `record.json`.
//!
//! **Nothing is lost on the way.** At every moment either the old place or the new one holds the
//! whole folder. On one drive the move is one rename. Across drives the folder is copied under
//! another name, compared with what the user confirmed, given its name, and only then does the old
//! one go: first renamed, so its place never holds half a skill, then deleted file by file from the
//! list. The record says "moving" or "returning" until that is over, and `recover` finishes or undoes
//! what a crash or a power cut left.
//!
//! **What may be moved** is checked right before the move, whatever the page said: a known skill
//! folder (`copies::known_place`), no link in its path or in it, and exactly the files that were
//! confirmed. It is compared once more after the move, and goes back if something changed in between.
//!
//! One app at a time does any of this (`hold`): a second window that starts must not take a move that
//! is under way for one that was interrupted.

use super::copies::{files_of, known_place, movable, Files};
use super::{is_link, linked_below, Homes};
use crate::i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// One folder the user confirmed, as it was when it was shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirmed {
    pub dir: PathBuf,
    pub skill: String,
    pub files: Files,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MoveError {
    /// Not one of the known skill folders, a link, or not there.
    NotAllowed,
    /// Something in it changed since the user looked.
    Changed,
    /// Another Harness View is moving copies.
    Busy,
    /// Something is there already.
    Occupied(PathBuf),
    /// The kept copy is not what was moved there.
    Damaged(PathBuf),
    Io(String),
}

impl MoveError {
    pub fn describe(&self) -> String {
        match self {
            MoveError::NotAllowed => tr("It is not a skill folder the app may move: it is gone, a link, or lies in a linked folder. It was left as it is."),
            MoveError::Changed => tr("Something in it changed since you looked, so it was left as it is. Look again."),
            MoveError::Busy => tr("Another Harness View is moving copies. Try again when it is done."),
            MoveError::Occupied(p) => trf("There is something in {} already. Move it away first.", &[&crate::paths::shown(p)]),
            MoveError::Damaged(p) => trf("The copy in {} is not what was moved there, so it was not put back. Look at it by hand.", &[&crate::paths::shown(p)]),
            MoveError::Io(e) => trf("It could not be moved: {}", &[e]),
        }
    }
}

fn io_err(e: io::Error) -> MoveError {
    MoveError::Io(e.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    Moving,
    Kept,
    Returning,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    stage: Stage,
    skill: String,
    from: PathBuf,
    /// The repository, for a copy that was in one.
    root: Option<PathBuf>,
    version: Option<String>,
    /// Unix seconds.
    removed_at: u64,
    files: Files,
}

/// A copy that was moved away and can be put back.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub id: String,
    pub skill: String,
    pub from: PathBuf,
    pub version: Option<String>,
    pub removed_at: u64,
    pub bytes: u64,
}

/// Where they are kept.
pub fn folder() -> PathBuf {
    crate::paths::data_dir().join("skills").join("removed")
}

/// Held while the copies are moved, put back, deleted or recovered; the system lets go of it when the
/// app ends, however it ends.
fn hold() -> Result<std::fs::File, MoveError> {
    let base = folder();
    std::fs::create_dir_all(&base).map_err(io_err)?;
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(base.with_extension("lock")).map_err(io_err)?;
    f.try_lock().map_err(|_| MoveError::Busy)?;
    Ok(f)
}

/// The disk. A test answers "another drive" for a rename, or stops at a step.
pub trait Disk {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }
    /// Called before each step that changes the disk.
    fn step(&self, _name: &str) {}
}

pub struct RealDisk;

impl Disk for RealDisk {}

fn save(entry: &Path, r: &Record) -> Result<(), MoveError> {
    let bytes = serde_json::to_vec_pretty(r).map_err(|e| MoveError::Io(e.to_string()))?;
    crate::store::write_atomic(&entry.join("record.json"), &bytes).map_err(|e| MoveError::Io(format!("{e:#}")))
}

fn load(entry: &Path) -> Option<Record> {
    crate::store::read_json(&entry.join("record.json"))
}

fn there(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// The name a folder has beside its place while it goes or comes.
fn beside(place: &Path, what: &str, id: &str) -> PathBuf {
    place.with_file_name(format!(".hv-{what}-{id}"))
}

fn is(dir: &Path, files: &Files) -> bool {
    !is_link(dir) && files_of(dir).is_ok_and(|f| &f == files)
}

/// Copy the listed files, each one on disk before the next.
fn copy_files(from: &Path, to: &Path, files: &Files) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for rel in files.keys() {
        let dest = to.join(rel);
        if rel.ends_with('/') {
            std::fs::create_dir_all(&dest)?;
            continue;
        }
        if let Some(d) = dest.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::copy(from.join(rel), &dest)?;
        // A file that may not be written cannot be synced; it is compared below like the others.
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&dest) {
            f.sync_all()?;
        }
    }
    Ok(())
}

/// Delete the listed files of `dir` and the folders that are empty then. A file that is not in the
/// list stays, and so does its folder. `ours` is a copy the app was still making, which may hold half
/// a file; anywhere else a file with other contents than the list says stays too.
fn delete_files(dir: &Path, files: &Files, ours: bool) -> io::Result<()> {
    if !there(dir) {
        return Ok(());
    }
    if is_link(dir) {
        return Err(io::Error::other(tr("a link is in its place")));
    }
    let mut dirs = std::collections::BTreeSet::from([dir.to_path_buf()]);
    for (rel, want) in files {
        let p = dir.join(rel);
        let mut up = if rel.ends_with('/') { Some(p.as_path()) } else { p.parent() };
        while let Some(d) = up.filter(|d| *d != dir) {
            dirs.insert(d.to_path_buf());
            up = d.parent();
        }
        if linked_below(dir, p.parent().unwrap_or(dir)) {
            return Err(io::Error::other(tr("a link is in its place")));
        }
        if rel.ends_with('/') || !there(&p) {
            continue;
        }
        if !ours && super::sha_of(&p).as_ref() != Some(want) {
            return Err(io::Error::other(trf("{} changed", &[&crate::paths::shown(&p)])));
        }
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    // The deepest first.
    for d in dirs.iter().rev() {
        match std::fs::remove_dir(d) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Give `from` the place `to`, whole or not at all. `via` is the name it has beside `to` while it is
/// copied, `gone` the one beside `from` while it is deleted.
fn hand_over(disk: &dyn Disk, from: &Path, to: &Path, via: &Path, gone: &Path, files: &Files) -> Result<(), MoveError> {
    disk.step("rename");
    match disk.rename(from, to) {
        Ok(()) => {
            disk.step("compare");
            if is(to, files) {
                return Ok(());
            }
            // Written to between the check and the move: back, with whatever is in it now.
            return Err(match disk.rename(to, from) {
                Ok(()) => MoveError::Changed,
                Err(e) => MoveError::Io(trf("It changed while it was moved, and is now in {}: {}", &[&crate::paths::shown(to), &e])),
            });
        }
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
        Err(e) => return Err(io_err(e)),
    }
    let undo = |e: MoveError| {
        let _ = delete_files(via, files, true);
        Err(e)
    };
    disk.step("copy");
    if let Err(e) = copy_files(from, via, files) {
        return undo(io_err(e));
    }
    disk.step("compare");
    // What arrived, and what is still there: both are what was confirmed.
    if !is(via, files) || !is(from, files) {
        return undo(MoveError::Changed);
    }
    disk.step("name");
    if let Err(e) = disk.rename(via, to) {
        return undo(io_err(e));
    }
    disk.step("leave");
    if let Err(e) = disk.rename(from, gone) {
        // In use: the old one stays whole, so the new one goes.
        let _ = delete_files(to, files, true);
        return Err(io_err(e));
    }
    disk.step("delete");
    if !is(gone, files) {
        // Written to since it was compared: it goes back to its place as it is now.
        return match disk.rename(gone, from) {
            Ok(()) => {
                let _ = delete_files(to, files, true);
                Err(MoveError::Changed)
            }
            Err(e) => Err(MoveError::Io(trf("It changed while it was moved, and is now in {}: {}", &[&crate::paths::shown(gone), &e]))),
        };
    }
    if let Err(e) = delete_files(gone, files, false) {
        // The new one is whole. `recover` tries again.
        crate::log::warn(format!("skills: {} is not deleted yet: {e}", crate::paths::shown(gone)));
        return Ok(());
    }
    Ok(())
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Move one confirmed copy away. Another copy of the list is not touched by what comes of this one.
pub fn remove(homes: &Homes, root: Option<&Path>, c: &Confirmed) -> Result<(), MoveError> {
    remove_with(&RealDisk, homes, root, c)
}

pub fn remove_with(disk: &dyn Disk, homes: &Homes, root: Option<&Path>, c: &Confirmed) -> Result<(), MoveError> {
    let _held = hold()?;
    if !movable(homes, root, &c.dir, &c.skill) {
        return Err(MoveError::NotAllowed);
    }
    match files_of(&c.dir) {
        Ok(f) if f == c.files => {}
        Ok(_) => return Err(MoveError::Changed),
        Err(e) => return Err(MoveError::Io(e)),
    }
    let base = folder();
    let at = now();
    let id = (0..).map(|n| format!("{at}-{n}")).find(|id| !there(&base.join(id))).expect("a free name");
    let entry = base.join(&id);
    let in_root = known_place(homes, None, &c.dir, &c.skill).is_none();
    let mut record = Record {
        stage: Stage::Moving,
        skill: c.skill.clone(),
        from: c.dir.clone(),
        root: root.filter(|_| in_root).map(Path::to_path_buf),
        version: super::version_of(&c.dir),
        removed_at: at,
        files: c.files.clone(),
    };
    disk.step("record");
    save(&entry, &record)?;
    let gone = beside(&c.dir, "removed", &id);
    if let Err(e) = hand_over(disk, &c.dir, &entry.join("copy"), &entry.join("part"), &gone, &c.files) {
        if there(&entry.join("copy")) && there(&c.dir) {
            // The old place is what counts; `recover` takes the rest of the copy away.
        } else if there(&entry.join("copy")) {
            // It could not go back: what is there now is kept, and can be put back.
            record.files = files_of(&entry.join("copy")).unwrap_or(record.files);
            record.stage = Stage::Kept;
            let _ = save(&entry, &record);
        } else {
            drop_entry(&entry);
        }
        return Err(e);
    }
    disk.step("kept");
    if !there(&gone) {
        record.stage = Stage::Kept;
        save(&entry, &record)?;
    }
    Ok(())
}

/// Remove an entry that holds no copy.
fn drop_entry(entry: &Path) {
    let _ = std::fs::remove_file(entry.join("record.json"));
    let _ = std::fs::remove_dir(entry);
}

fn entries() -> Vec<(String, PathBuf, Record)> {
    let mut out: Vec<_> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path(), load(&e.path())?)))
        .collect();
    out.sort_by(|a, b| (b.2.removed_at, &b.0).cmp(&(a.2.removed_at, &a.0)));
    out
}

fn size(entry: &Path, files: &Files) -> u64 {
    files.keys().filter_map(|rel| std::fs::symlink_metadata(entry.join("copy").join(rel)).ok()).map(|m| m.len()).sum()
}

/// What can be put back, the last one first.
pub fn list() -> Vec<Kept> {
    entries()
        .into_iter()
        .filter(|(_, p, r)| p.join("copy").is_dir() && !there(&r.from) || r.stage == Stage::Kept)
        .map(|(id, p, r)| Kept { id, bytes: size(&p, &r.files), skill: r.skill, from: r.from, version: r.version, removed_at: r.removed_at })
        .collect()
}

/// Put a copy back where it was. Nothing that is there now is replaced.
pub fn put_back(homes: &Homes, id: &str) -> Result<PathBuf, MoveError> {
    put_back_with(&RealDisk, homes, id)
}

pub fn put_back_with(disk: &dyn Disk, homes: &Homes, id: &str) -> Result<PathBuf, MoveError> {
    let _held = hold()?;
    let (_, entry, mut record) = entries().into_iter().find(|(i, _, _)| i == id).ok_or(MoveError::NotAllowed)?;
    let (from, copy) = (record.from.clone(), entry.join("copy"));
    // The record is a file: what it names must still be a skill folder.
    let top = known_place(homes, record.root.as_deref(), &from, &record.skill).ok_or(MoveError::NotAllowed)?;
    if there(&from) {
        return Err(MoveError::Occupied(from));
    }
    let parent = from.parent().ok_or(MoveError::NotAllowed)?;
    if record.root.as_ref().is_some_and(|r| !r.is_dir()) || linked_below(&top, parent) {
        return Err(MoveError::NotAllowed);
    }
    if !is(&copy, &record.files) {
        return Err(MoveError::Damaged(copy));
    }
    // What a removal could not delete goes first, or nothing would remember it.
    delete_files(&beside(&from, "removed", id), &record.files, false).map_err(io_err)?;
    std::fs::create_dir_all(parent).map_err(io_err)?;
    record.stage = Stage::Returning;
    disk.step("record");
    save(&entry, &record)?;
    let result = hand_over(disk, &copy, &from, &beside(&from, "new", id), &entry.join("gone"), &record.files);
    disk.step("kept");
    match result {
        Ok(()) => {
            if !there(&entry.join("gone")) {
                drop_entry(&entry);
            }
            Ok(from)
        }
        Err(e) => {
            record.stage = Stage::Kept;
            let _ = save(&entry, &record);
            Err(e)
        }
    }
}

/// Delete the kept copies with these ids, the ones the user confirmed, for good. The bytes that were
/// freed, and why one is still there.
pub fn empty(ids: &[String]) -> (u64, Vec<String>) {
    let (mut freed, mut problems) = (0, Vec::new());
    if is_link(&folder()) {
        return (0, vec![MoveError::NotAllowed.describe()]);
    }
    let _held = match hold() {
        Ok(f) => f,
        Err(e) => return (0, vec![e.describe()]),
    };
    for (id, entry, r) in entries().into_iter().filter(|(id, _, _)| ids.contains(id)) {
        if let Err(e) = delete_files(&beside(&r.from, "removed", &id), &r.files, false) {
            problems.push(format!("{}: {e}", crate::paths::shown(&r.from)));
            continue;
        }
        let bytes = size(&entry, &r.files);
        // `entries` lists real folders only, and this does not follow a link inside one.
        match std::fs::remove_dir_all(&entry) {
            Ok(()) => freed += bytes,
            Err(e) => problems.push(format!("{}: {e}", crate::paths::shown(&entry))),
        }
    }
    (freed, problems)
}

/// Finish or undo a move that was interrupted. Called at start, before anything else is moved.
pub fn recover() {
    if !folder().is_dir() {
        return;
    }
    let Ok(_held) = hold() else { return };
    for (id, entry, mut r) in entries() {
        let copy = entry.join("copy");
        let done = match r.stage {
            Stage::Kept => continue,
            Stage::Moving => {
                let gone = beside(&r.from, "removed", &id);
                if is(&copy, &r.files) && !is(&r.from, &r.files) {
                    // It arrived and the old place was left: finish.
                    delete_files(&gone, &r.files, false).is_ok().then_some(true)
                } else if is(&r.from, &r.files) || !there(&copy) {
                    // It never left, or not completely: the old place counts.
                    let back = there(&r.from) || !there(&gone) || std::fs::rename(&gone, &r.from).is_ok();
                    let _ = delete_files(&copy, &r.files, true);
                    let _ = delete_files(&entry.join("part"), &r.files, true);
                    back.then_some(false)
                } else {
                    // The copy is not what was confirmed, and the old place is not either: keep both.
                    Some(true)
                }
            }
            Stage::Returning => {
                let new = beside(&r.from, "new", &id);
                if is(&r.from, &r.files) {
                    let clean = [copy.clone(), entry.join("gone")].iter().all(|d| delete_files(d, &r.files, false).is_ok());
                    clean.then_some(false)
                } else {
                    let _ = delete_files(&new, &r.files, true);
                    Some(true)
                }
            }
        };
        crate::log::log(format!("skills: an interrupted move of {} was looked at again: {done:?}", crate::paths::shown(&r.from)));
        match done {
            Some(true) => {
                r.stage = Stage::Kept;
                let _ = save(&entry, &r);
            }
            Some(false) => drop_entry(&entry),
            None => {}
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::skills::detect;
    use crate::testkit::Sandbox;
    use std::cell::RefCell;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    fn homes(sb: &Sandbox) -> Homes {
        Homes { claude: sb.claude.clone(), codex: sb.dir.join("codex"), user: sb.dir.join("user") }
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// A copy of a skill for all folders, with a folder in a folder and an empty one.
    fn a_copy(h: &Homes) -> Confirmed {
        let dir = h.claude.join("skills/harness-bootstrap");
        put(&dir.join("SKILL.md"), "---\nversion: 1.19.0\n---\n");
        put(&dir.join("assets/deep/a.md"), "a");
        std::fs::create_dir_all(dir.join("assets/empty")).unwrap();
        Confirmed { files: files_of(&dir).unwrap(), dir, skill: "harness-bootstrap".into() }
    }

    /// Another drive when `far`; it ends the process at step `at`, or runs `then` there.
    struct Fake<'a> {
        far: bool,
        at: Option<usize>,
        seen: RefCell<Vec<String>>,
        then: Option<(&'a str, &'a dyn Fn())>,
    }

    impl Fake<'_> {
        fn new(far: bool, at: Option<usize>) -> Fake<'static> {
            Fake { far, at, seen: RefCell::default(), then: None }
        }
    }

    impl Disk for Fake<'_> {
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            // Within one folder it is the same drive, whatever the drive.
            if self.far && from.parent() != to.parent() {
                return Err(io::ErrorKind::CrossesDevices.into());
            }
            std::fs::rename(from, to)
        }
        fn step(&self, name: &str) {
            self.seen.borrow_mut().push(name.into());
            if self.at == Some(self.seen.borrow().len()) {
                panic!("the power went out");
            }
            if let Some((when, what)) = self.then {
                if when == name {
                    what();
                }
            }
        }
    }

    fn beside_it(dir: &Path) -> Vec<String> {
        let all = std::fs::read_dir(dir.parent().unwrap()).unwrap().flatten();
        all.map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with(".hv-")).collect()
    }

    #[test]
    fn a_copy_goes_and_comes_back_whole_also_across_drives() {
        for far in [false, true] {
            let sb = Sandbox::new();
            let h = homes(&sb);
            let c = a_copy(&h);
            put(&h.claude.join("skills/my-own/SKILL.md"), "mine");
            remove_with(&Fake::new(far, None), &h, None, &c).unwrap();
            assert!(!c.dir.exists() && h.claude.join("skills/my-own/SKILL.md").is_file());
            let kept = list();
            assert_eq!((kept.len(), kept[0].from.clone(), kept[0].version.as_deref()), (1, c.dir.clone(), Some("1.19.0")));
            assert!(kept[0].bytes > 20);
            assert!(detect(&h, None).installs.is_empty(), "the kept copy is found as an installed one");
            // Something is there again: it is never written over.
            put(&c.dir.join("SKILL.md"), "another");
            assert_eq!(put_back(&h, &kept[0].id), Err(MoveError::Occupied(c.dir.clone())));
            assert_eq!(std::fs::read_to_string(c.dir.join("SKILL.md")).unwrap(), "another");
            std::fs::remove_dir_all(&c.dir).unwrap();
            assert_eq!(put_back_with(&Fake::new(far, None), &h, &kept[0].id), Ok(c.dir.clone()));
            assert_eq!(files_of(&c.dir).unwrap(), c.files, "far: {far}");
            assert!(list().is_empty() && beside_it(&c.dir).is_empty());
            assert_eq!(std::fs::read_dir(folder()).unwrap().count(), 0, "something stayed behind");
        }
    }

    /// The process ends at each step in turn. One place is whole at that moment and after the next
    /// start, never both gone, and nothing half is left.
    #[test]
    fn an_interrupted_move_leaves_the_old_place_or_the_new_one_whole() {
        let mut cuts = 0;
        for far in [false, true] {
            for back in [false, true] {
                for at in 1.. {
                    let sb = Sandbox::new();
                    let h = homes(&sb);
                    let c = a_copy(&h);
                    if back {
                        remove(&h, None, &c).unwrap();
                    }
                    let id = list().first().map(|k| k.id.clone()).unwrap_or_default();
                    let disk = Fake::new(far, Some(at));
                    let ended = catch_unwind(AssertUnwindSafe(|| {
                        if back {
                            put_back_with(&disk, &h, &id).map(|_| ())
                        } else {
                            remove_with(&disk, &h, None, &c)
                        }
                    }));
                    if ended.is_ok() {
                        break;
                    }
                    cuts += 1;
                    let kept = || std::fs::read_dir(folder()).into_iter().flatten().flatten().any(|e| is(&e.path().join("copy"), &c.files));
                    let step = disk.seen.borrow().last().cloned();
                    assert!(is(&c.dir, &c.files) || kept(), "far {far}, back {back}, {step:?}: no whole copy");
                    recover();
                    assert_ne!(is(&c.dir, &c.files), kept(), "far {far}, back {back}, {step:?}: not in one place");
                    assert_eq!((c.dir.exists(), list().len()), (is(&c.dir, &c.files), usize::from(kept())), "{step:?}");
                    assert_eq!(beside_it(&c.dir), Vec::<String>::new(), "far {far}, back {back}, {step:?}");
                    for k in list() {
                        assert_eq!(put_back(&h, &k.id), Ok(c.dir.clone()), "{step:?}");
                    }
                    assert_eq!(files_of(&c.dir).unwrap(), c.files);
                }
            }
        }
        assert!(cuts >= 20, "only {cuts} steps were cut");
    }

    #[test]
    fn a_copy_that_changed_since_it_was_shown_is_left_alone() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let c = a_copy(&h);
        let own = c.dir.join("assets/deep/a.md");
        for (rel, text) in [("assets/deep/a.md", "my edit"), ("notes.md", "a new file")] {
            let before = std::fs::read_to_string(c.dir.join(rel)).ok();
            put(&c.dir.join(rel), text);
            assert_eq!(remove(&h, None, &c), Err(MoveError::Changed), "{rel}");
            assert_eq!(std::fs::read_to_string(c.dir.join(rel)).unwrap(), text);
            match before {
                Some(b) => put(&c.dir.join(rel), &b),
                None => std::fs::remove_file(c.dir.join(rel)).unwrap(),
            }
        }
        // Written to while it is moved, at any step: it stays or comes back, with the edit in it.
        for far in [false, true] {
            for step in ["record", "rename", "compare", "name", "leave"] {
                let edit = || {
                    if own.exists() {
                        std::fs::write(&own, "my edit").unwrap();
                    }
                };
                let disk = Fake { far, at: None, seen: RefCell::default(), then: Some((step, &edit)) };
                let r = remove_with(&disk, &h, None, &c);
                if std::fs::read_to_string(&own).is_ok_and(|t| t == "my edit") {
                    assert_eq!(r, Err(MoveError::Changed), "far {far}, {step}");
                    std::fs::write(&own, "a").unwrap();
                } else {
                    // The step does not come on one drive, or comes when nothing is there to write to.
                    assert_eq!(r, Ok(()), "far {far}, {step}");
                    put_back(&h, &list()[0].id).unwrap();
                }
                assert!(is(&c.dir, &c.files) && list().is_empty() && beside_it(&c.dir).is_empty(), "far {far}, {step}");
            }
        }
    }

    /// Across drives the copy is wrong when it arrives: the old one stays, and nothing of the new one.
    #[test]
    fn a_copy_that_arrived_damaged_does_not_replace_the_whole_one() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let c = a_copy(&h);
        let harm = || {
            for e in std::fs::read_dir(folder()).unwrap().flatten() {
                std::fs::write(e.path().join("part/SKILL.md"), "half").unwrap();
            }
        };
        let disk = Fake { far: true, at: None, seen: RefCell::default(), then: Some(("compare", &harm)) };
        assert_eq!(remove_with(&disk, &h, None, &c), Err(MoveError::Changed));
        assert!(is(&c.dir, &c.files) && list().is_empty() && beside_it(&c.dir).is_empty());
        assert_eq!(std::fs::read_dir(folder()).unwrap().count(), 0);
    }

    #[test]
    fn only_the_known_skill_folders_are_moved() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let root = sb.dir.join("repo");
        let plugin = h.claude.join("plugins/cache/m/harness-bootstrap/1.19.0/skills/harness-bootstrap");
        let other = h.claude.join("skills/my-own");
        let elsewhere = sb.dir.join("elsewhere/skills/harness-bootstrap");
        let project = root.join(".claude/skills/harness-bootstrap");
        for d in [&plugin, &other, &elsewhere, &project] {
            put(&d.join("SKILL.md"), "x");
        }
        let c = |dir: &Path, skill: &str| Confirmed { dir: dir.to_path_buf(), skill: skill.into(), files: files_of(dir).unwrap_or_default() };
        let dots = h.claude.join("skills/x/../harness-bootstrap");
        for (dir, skill) in [(&plugin, "harness-bootstrap"), (&other, "my-own"), (&other, "harness-bootstrap"), (&elsewhere, "harness-bootstrap"), (&project, "harness-bootstrap"), (&dots, "harness-bootstrap")] {
            assert_eq!(remove(&h, None, &c(dir, skill)), Err(MoveError::NotAllowed), "{}", dir.display());
        }
        assert_eq!(remove(&h, None, &c(&h.claude.join("skills/spec-builder"), "spec-builder")), Err(MoveError::NotAllowed), "not there");
        for d in [&plugin, &other, &elsewhere, &project] {
            assert!(d.join("SKILL.md").is_file());
        }
        // With its repository it is a known place, and it goes back there.
        remove(&h, Some(&root), &c(&project, "harness-bootstrap")).unwrap();
        assert_eq!(put_back(&h, &list()[0].id), Ok(project.clone()));
        // A record that names another place is not followed.
        remove(&h, Some(&root), &c(&project, "harness-bootstrap")).unwrap();
        let entry = folder().join(&list()[0].id);
        let mut r = load(&entry).unwrap();
        r.from = sb.dir.join("elsewhere/new");
        save(&entry, &r).unwrap();
        assert_eq!(put_back(&h, &list()[0].id), Err(MoveError::NotAllowed));
        assert!(!sb.dir.join("elsewhere/new").exists());
    }

    /// A link to a folder, or a junction, which needs no special right on Windows.
    pub(in crate::skills) fn link(to: &Path, at: &Path) {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        {
            let done = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).args([at, to].map(|p| p.components().collect::<PathBuf>())).output().unwrap();
            assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        }
        assert!(is_link(at));
    }

    #[test]
    fn links_are_never_followed() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let source = sb.dir.join("source/harness-bootstrap");
        put(&source.join("SKILL.md"), "the user's own source");
        let files = files_of(&source).unwrap();
        // The skill is a link.
        let dir = h.claude.join("skills/harness-bootstrap");
        link(&source, &dir);
        let c = Confirmed { dir: dir.clone(), skill: "harness-bootstrap".into(), files: files.clone() };
        assert_eq!(remove(&h, None, &c), Err(MoveError::NotAllowed));
        // The skills folder is.
        let codex = h.user.join(".agents/skills");
        link(source.parent().unwrap(), &codex);
        assert_eq!(remove(&h, None, &Confirmed { dir: codex.join("harness-bootstrap"), ..c.clone() }), Err(MoveError::NotAllowed));
        // A folder in the skill is.
        let cursor = h.user.join(".cursor/skills/harness-bootstrap");
        put(&cursor.join("SKILL.md"), "x");
        link(&source, &cursor.join("assets"));
        assert!(files_of(&cursor).is_err(), "a link in the folder is read through");
        assert!(matches!(remove(&h, None, &Confirmed { dir: cursor.clone(), ..c.clone() }), Err(MoveError::Io(_))));
        // The folder it goes back to became one.
        let real = h.codex.join("skills/harness-bootstrap");
        put(&real.join("SKILL.md"), "x");
        remove(&h, None, &Confirmed { dir: real.clone(), skill: "harness-bootstrap".into(), files: files_of(&real).unwrap() }).unwrap();
        std::fs::remove_dir(h.codex.join("skills")).unwrap();
        let outside = sb.dir.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        link(&outside, &h.codex.join("skills"));
        assert_eq!(put_back(&h, &list()[0].id), Err(MoveError::NotAllowed));
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
        // Emptying does not reach through one either.
        link(&source, &folder().join(&list()[0].id).join("copy/linked"));
        empty(&[list()[0].id.clone()]);
        assert_eq!(files_of(&source).unwrap(), files, "a file behind a link was touched");
    }

    #[test]
    fn emptying_deletes_only_what_was_confirmed() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let c = a_copy(&h);
        remove(&h, None, &c).unwrap();
        let first = list()[0].clone();
        a_copy(&h);
        remove(&h, None, &c).unwrap();
        assert_eq!(list().len(), 2);
        for wrong in ["", "..", "../..", "nothing"] {
            assert_eq!(empty(&[wrong.to_string()]), (0, vec![]), "{wrong}");
        }
        assert_eq!(empty(std::slice::from_ref(&first.id)), (first.bytes, vec![]));
        assert!(list().len() == 1 && list()[0].id != first.id);
        // A kept copy somebody changed is not put back as if it were whole.
        let id = list()[0].id.clone();
        std::fs::remove_file(folder().join(&id).join("copy/assets/deep/a.md")).unwrap();
        assert!(matches!(put_back(&h, &id), Err(MoveError::Damaged(_))));
        assert!(!c.dir.exists());
    }

    /// A second window starts, and is used, at every step of a move of the first.
    #[test]
    fn a_second_window_leaves_a_move_that_is_under_way_alone() {
        for far in [false, true] {
            let sb = Sandbox::new();
            let h = homes(&sb);
            let c = a_copy(&h);
            let steps = RefCell::new(0);
            let other = || {
                recover();
                assert_eq!(remove(&h, None, &c), Err(MoveError::Busy));
                assert_eq!(put_back(&h, "1-0"), Err(MoveError::Busy));
                assert_eq!(empty(&["1-0".into()]).1.len(), 1);
                *steps.borrow_mut() += 1;
            };
            struct Shared<'a>(bool, &'a dyn Fn());
            impl Disk for Shared<'_> {
                fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
                    if self.0 && from.parent() != to.parent() {
                        return Err(io::ErrorKind::CrossesDevices.into());
                    }
                    std::fs::rename(from, to)
                }
                fn step(&self, _: &str) {
                    (self.1)();
                }
            }
            remove_with(&Shared(far, &other), &h, None, &c).unwrap();
            assert_eq!(list().len(), 1);
            put_back_with(&Shared(far, &other), &h, &list()[0].id).unwrap();
            assert!(is(&c.dir, &c.files) && list().is_empty() && *steps.borrow() > 6, "far {far}");
        }
    }

    /// A file in use cannot be moved on Windows: the folder stays as it is, on one drive and across.
    #[test]
    fn a_folder_that_cannot_leave_stays_whole() {
        struct Stuck<'a>(&'a Path, bool);
        impl Disk for Stuck<'_> {
            fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
                if self.1 && from.parent() != to.parent() {
                    return Err(io::ErrorKind::CrossesDevices.into());
                }
                if from == self.0 {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                std::fs::rename(from, to)
            }
        }
        for far in [false, true] {
            let sb = Sandbox::new();
            let h = homes(&sb);
            let c = a_copy(&h);
            assert!(matches!(remove_with(&Stuck(&c.dir, far), &h, None, &c), Err(MoveError::Io(_))));
            assert!(is(&c.dir, &c.files) && list().is_empty() && beside_it(&c.dir).is_empty(), "far {far}");
            assert_eq!(std::fs::read_dir(folder()).unwrap().count(), 0, "far {far}");
        }
    }
}
