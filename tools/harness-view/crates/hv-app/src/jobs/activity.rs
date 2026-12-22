//! The activity job (slice C3, ADR 0005 point 7): owns the `hv_core::activity::Tracker` of the
//! open repository. The tracker runs only while activity is on for it and the Activity page is on
//! screen, and stops otherwise (writing its cache as it stops); each snapshot goes to the worker
//! as `Feed::Activity`. Lives on the UI thread, which is the only one that knows what is on
//! screen.

use crate::worker::Cmd;
use hv_core::activity::{Tracker, TrackerOptions};
use hv_core::view::Feed;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

thread_local! {
    static TRACKER: RefCell<Option<(PathBuf, Tracker)>> = const { RefCell::new(None) };
}

/// Make the tracker match: one for `root` when `run`, none otherwise.
pub fn sync(root: &Path, run: bool, worker: &Sender<Cmd>) {
    TRACKER.with(|t| {
        let mut t = t.borrow_mut();
        let same = t.as_ref().is_some_and(|(r, _)| r == root);
        if run && same {
            return;
        }
        // Dropping a tracker stops its thread and writes its cache once more.
        *t = None;
        if run && !root.as_os_str().is_empty() {
            let tx = worker.clone();
            let started = Tracker::start(TrackerOptions { root: root.to_path_buf() }, move |snap| {
                let _ = tx.send(Cmd::Feed(Feed::Activity(snap)));
            });
            *t = started.map(|tr| (root.to_path_buf(), tr));
        }
    });
}
