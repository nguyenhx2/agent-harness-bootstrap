//! Reading the folders of the Compare page (issue #108), each on a thread of its own, whether it
//! has a tab or not. The page says which readings it wants (`view::compare::View::reads`); this
//! starts what is missing and stops what is not wanted any more. A scan cannot be interrupted, so a
//! stopped one ends at its next step and what it found is dropped.
//!
//! After a folder was read its thread stays to say when the folder changes or goes away. It reads
//! and watches, and writes nothing.

use crate::worker::{Cmd, Post};
use crate::workspace::problem;
use hv_core::compare::{HarnessDigest, Side};
use hv_core::i18n::{tr, trf};
use hv_core::snapshot::{SnapshotService, check_root};
use hv_core::view::Msg as PageMsg;
use hv_core::view::compare::{Msg, Step};
use hv_core::watch::watcher::Watcher;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// How often a folder that was read is looked for again: no event says that it was moved away.
const LOOK_AGAIN: Duration = Duration::from_secs(2);
/// The largest file whose text is compared.
const TEXT_CAP: u64 = 512 * 1024;

enum Event {
    Stop,
    Changed,
}

/// A reading under way, or a folder that is watched. Dropping it stops it.
struct Reading(Sender<Event>);

impl Drop for Reading {
    fn drop(&mut self) {
        let _ = self.0.send(Event::Stop);
    }
}

thread_local! {
    static READINGS: RefCell<HashMap<u64, Reading>> = RefCell::new(HashMap::new());
}

pub fn send(post: &Post, m: Msg) {
    post.send(Cmd::Page(PageMsg::Compare(m)));
}

/// Make the readings match what the page wants, by their tickets.
pub fn sync(wanted: &[(u64, PathBuf)], post: &Post) {
    READINGS.with(|r| {
        let mut r = r.borrow_mut();
        r.retain(|ticket, _| wanted.iter().any(|w| w.0 == *ticket));
        for (ticket, folder) in wanted {
            r.entry(*ticket).or_insert_with(|| start(*ticket, folder.clone(), post.clone()));
        }
    });
}

fn start(ticket: u64, folder: PathBuf, post: Post) -> Reading {
    let (tx, rx) = channel();
    let (changes, p) = (tx.clone(), post.clone());
    let started = std::thread::Builder::new().name("hv-compare".into()).spawn(move || {
        let run = std::panic::AssertUnwindSafe(|| run(ticket, &folder, &p, changes, &rx));
        if std::panic::catch_unwind(run).is_err() {
            send(&p, Msg::Failed(ticket, trf("The scan failed: {}", &[&tr("unknown error")])));
        }
    });
    if let Err(e) = started {
        send(&post, Msg::Failed(ticket, trf("The scan failed: {}", &[&e])));
    }
    Reading(tx)
}

fn run(ticket: u64, folder: &Path, post: &Post, changes: Sender<Event>, events: &Receiver<Event>) {
    let mut changed = false;
    let stopped = |changed: &mut bool| {
        while let Ok(e) = events.try_recv() {
            match e {
                Event::Stop => return true,
                Event::Changed => *changed = true,
            }
        }
        false
    };
    let failed = |why: String| send(post, Msg::Failed(ticket, why));
    let root = match check_root(folder) {
        Ok(r) => r,
        Err(e) => return failed(problem(&e)),
    };
    if stopped(&mut changed) {
        return;
    }
    send(post, Msg::Step(ticket, Step::Scanning));
    // Watching first: a change during the scan is then seen.
    let mut watcher = Watcher::start(&root, move |_| {
        let _ = changes.send(Event::Changed);
    })
    .inspect_err(|e| hv_core::log::warn(format!("watch {}: {e}", hv_core::paths::shown(&root))))
    .ok();
    let snap = match SnapshotService::open(&root) {
        Ok(s) => s.current(),
        Err(e) => return failed(problem(&e)),
    };
    if stopped(&mut changed) {
        return;
    }
    send(post, Msg::Step(ticket, Step::Reading));
    let digest: HarnessDigest = match Side::of(&snap) {
        Side::Ready(d) => d,
        Side::Failed(why) => return failed(trf("The scan failed: {}", &[&why])),
        Side::Missing => return failed(trf("The scan failed: {}", &[&tr("unknown error")])),
    };
    drop(snap);
    if stopped(&mut changed) {
        return;
    }
    send(post, Msg::Loaded(ticket, Box::new(digest.clone())));
    loop {
        // An event is not yet a difference: a file saved as it was, or one the comparison does not
        // use. So the folder is read again, and only another result is said, once.
        if std::mem::take(&mut changed) && watcher.is_some() && !same(&root, &digest) {
            watcher = None;
            send(post, Msg::Changed(ticket));
        }
        match events.recv_timeout(LOOK_AGAIN) {
            Ok(Event::Changed) => changed = true,
            Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if let Err(e) = check_root(&root) {
                    return failed(problem(&e));
                }
            }
        }
    }
}

/// Whether the folder still gives this digest. A folder that is gone is told by `check_root`.
fn same(root: &Path, digest: &HarnessDigest) -> bool {
    match SnapshotService::open(root) {
        Ok(s) => matches!(Side::of(&s.current()), Side::Ready(d) if d == *digest),
        Err(_) => check_root(root).is_err(),
    }
}

/// The text of a file the user asked to compare.
fn text(path: &Path) -> Result<String, String> {
    let name = hv_core::paths::shown(path);
    let read = || -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?.take(TEXT_CAP + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().map_err(|e| trf("could not read {}: {}", &[&name, &e]))?;
    if bytes.len() as u64 > TEXT_CAP {
        return Err(trf("{} is larger than {} KB, so its text is not compared here.", &[&name, &(TEXT_CAP / 1024)]));
    }
    String::from_utf8(bytes).map_err(|_| trf("{} is not a text file.", &[&name]))
}

/// Read the two files of a row for its difference.
pub fn texts(key: String, (a, b): (PathBuf, PathBuf), post: Post) {
    std::thread::spawn(move || {
        let texts = text(&a).and_then(|a| Ok((a, text(&b)?)));
        send(&post, Msg::Texts { key, texts });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Mail;
    use hv_core::testkit::Sandbox;
    use std::time::Instant;

    const LONG: Duration = Duration::from_secs(20);

    fn next(rx: &Receiver<Mail>, within: Duration) -> Option<Msg> {
        let mail = rx.recv_timeout(within).ok()?;
        assert!(mail.tab.is_none(), "a comparison belongs to no folder's tab");
        match mail.cmd {
            Cmd::Page(PageMsg::Compare(m)) => Some(m),
            _ => panic!("not a message of the page"),
        }
    }

    fn until(rx: &Receiver<Mail>, what: &str, hit: impl Fn(&Msg) -> bool) -> Msg {
        let end = Instant::now() + LONG;
        loop {
            match next(rx, end.saturating_duration_since(Instant::now())) {
                Some(m) if hit(&m) => return m,
                Some(_) => {}
                None => panic!("never came: {what}"),
            }
        }
    }

    #[test]
    fn a_folder_is_read_once_then_watched_until_it_goes_away() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        SnapshotService::open(&root).unwrap();
        let (tx, rx) = channel();
        let post = Post { tx, tab: None };
        sync(&[(7, root.clone())], &post);
        sync(&[(7, root.clone())], &post);
        assert!(matches!(next(&rx, LONG), Some(Msg::Step(7, Step::Scanning))));
        assert!(matches!(next(&rx, LONG), Some(Msg::Step(7, Step::Reading))));
        assert!(matches!(next(&rx, LONG), Some(Msg::Loaded(7, _))));
        std::thread::sleep(Duration::from_millis(300));
        // Written as it was: an event, and no change.
        let settings = root.join(".claude/settings.json");
        std::fs::write(&settings, std::fs::read(&settings).unwrap()).unwrap();
        assert!(next(&rx, Duration::from_secs(2)).is_none(), "nothing changed");
        std::fs::write(root.join(".claude/rules/new.md"), "# New\n").unwrap();
        until(&rx, "the change", |m| matches!(m, Msg::Changed(7)));
        std::fs::remove_dir_all(&root).unwrap();
        let Msg::Failed(7, why) = until(&rx, "the folder is gone", |m| matches!(m, Msg::Failed(..))) else { panic!() };
        assert!(why.contains("does not exist") || why.contains(".claude/"), "{why}");
        sync(&[], &post);
    }

    #[test]
    fn a_reading_that_is_not_wanted_any_more_says_nothing() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let (tx, rx) = channel();
        let post = Post { tx, tab: None };
        sync(&[(1, root.clone())], &post);
        sync(&[], &post);
        let end = Instant::now() + Duration::from_secs(3);
        while let Some(m) = next(&rx, end.saturating_duration_since(Instant::now())) {
            assert!(!matches!(m, Msg::Loaded(..) | Msg::Changed(_)), "a stopped reading still answered");
        }
        // Another folder takes its place, and a folder without a harness says why.
        sync(&[(2, sb.dir.clone())], &post);
        assert!(matches!(next(&rx, LONG), Some(Msg::Failed(2, why)) if why.contains(".claude/")));
        sync(&[], &post);
    }

    #[test]
    fn only_a_text_of_a_sensible_size_is_compared() {
        let sb = Sandbox::new();
        let file = |name: &str, bytes: &[u8]| {
            let p = sb.dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        assert_eq!(text(&file("a.md", b"one\n")), Ok("one\n".into()));
        assert!(text(&file("b.bin", &[0xff, 0xfe, 0])).unwrap_err().contains("not a text file"));
        assert!(text(&file("c.md", &vec![b'x'; TEXT_CAP as usize + 1])).unwrap_err().contains("512 KB"));
        assert!(text(&sb.dir.join("none.md")).is_err());
    }
}
