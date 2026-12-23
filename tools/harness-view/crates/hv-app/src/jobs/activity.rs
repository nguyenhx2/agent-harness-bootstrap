//! The activity job (slice C3, ADR 0005 point 7): owns the `hv_core::activity::Tracker` of the
//! open repository. The tracker runs only while activity is on for it and the Activity page is on
//! screen, and stops otherwise (writing its cache as it stops); each snapshot goes to the worker
//! as `Feed::Activity`. Lives on the UI thread, which is the only one that knows what is on
//! screen.

use crate::worker::{Cmd, Post};
use hv_core::activity::{Tracker, TrackerOptions};
use hv_core::view::Feed;
use hv_core::view::tabs::TabId;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

thread_local! {
    static TRACKER: RefCell<Option<(Option<TabId>, PathBuf, Tracker)>> = const { RefCell::new(None) };
}

/// Make the tracker match: one for `root` when `run`, none otherwise. What it reads goes to the tab
/// of `worker`, also when another is on screen by then.
pub fn sync(root: &Path, run: bool, worker: &Post) {
    TRACKER.with(|t| {
        let mut t = t.borrow_mut();
        let same = t.as_ref().is_some_and(|(tab, r, _)| r == root && *tab == worker.tab);
        if run && same {
            return;
        }
        // Dropping a tracker stops its thread and writes its cache once more.
        *t = None;
        if run && !root.as_os_str().is_empty() {
            let post = worker.clone();
            let started = Tracker::start(TrackerOptions { root: root.to_path_buf() }, move |snap| {
                post.send(Cmd::Feed(Feed::Activity(snap)));
            });
            *t = started.map(|tr| (worker.tab, root.to_path_buf(), tr));
        }
    });
}
