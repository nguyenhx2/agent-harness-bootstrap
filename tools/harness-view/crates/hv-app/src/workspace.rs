//! One open folder (ADR 0012): its snapshot, its watcher, the state of its pages, and the scan
//! that brings it up to date. The worker (worker.rs) owns the list and decides what runs when.

use crate::worker::{Cmd, Post};
use hv_core::i18n::{tr, trf};
use hv_core::snapshot::{CoreError, Snapshot, SnapshotService};
use hv_core::view::status::ReadAt;
use hv_core::view::tabs::TabId;
use hv_core::view::{Env, PageId, Placeholder, States};
use hv_core::watch::watcher::Watcher;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Paths kept while nobody looks at a folder; past this many, everything counts as changed.
const MAX_PATHS: usize = 1000;

/// What changed since the last scan began.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Stale {
    #[default]
    No,
    Paths(Vec<PathBuf>),
    /// Nothing read before is trusted.
    All,
}

impl Stale {
    /// The watcher's report: an empty list means everything.
    pub fn add(&mut self, paths: Vec<PathBuf>) {
        let mut kept = match std::mem::take(self) {
            Stale::All => return *self = Stale::All,
            Stale::No => Vec::new(),
            Stale::Paths(p) => p,
        };
        if paths.is_empty() {
            return *self = Stale::All;
        }
        for p in paths {
            if !kept.contains(&p) {
                kept.push(p);
            }
            if kept.len() > MAX_PATHS {
                return *self = Stale::All;
            }
        }
        *self = Stale::Paths(kept);
    }
}

pub struct Workspace {
    /// `None` for the state behind the window while no folder is open.
    pub id: Option<TabId>,
    pub root: PathBuf,
    /// In a scan thread's hands while `scanning`.
    pub service: Option<SnapshotService>,
    pub watcher: Option<Watcher>,
    /// What the pages are built from; the last good one while a new scan runs.
    pub snap: Option<Arc<Snapshot>>,
    /// When `snap` was read.
    pub read_at: Option<ReadAt>,
    pub states: States,
    pub env: Env,
    pub page: PageId,
    pub stale: Stale,
    /// Something changed on disk that is not on screen yet.
    pub changed: bool,
    pub scanning: bool,
    /// The scan under way started from nothing.
    pub fresh: bool,
    /// Why the last scan failed, in the UI language.
    pub failed: String,
    /// It failed because the folder is not there.
    pub missing: bool,
    pub has_plan: bool,
    /// The skills found for this folder (the Skills page itself belongs to the app).
    pub inventory: Option<hv_core::skills::Inventory>,
    /// Larger is later.
    pub last_used: u64,
}

impl Workspace {
    pub fn new(id: Option<TabId>, root: PathBuf, page: PageId, env: Env) -> Workspace {
        Workspace {
            id,
            root,
            service: None,
            watcher: None,
            snap: None,
            read_at: None,
            states: States::default(),
            env,
            page,
            stale: Stale::No,
            changed: false,
            scanning: false,
            fresh: false,
            failed: String::new(),
            missing: false,
            has_plan: false,
            inventory: None,
            last_used: 0,
        }
    }

    /// What a message is answered from. A folder with no snapshot still says which folder it is.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snap.clone().unwrap_or_else(|| Arc::new(Snapshot { root: self.root.clone(), ..Snapshot::empty() }))
    }

    pub fn placeholder(&self) -> Placeholder {
        match (self.id, self.failed.is_empty()) {
            (_, false) => Placeholder::Failed(self.failed.clone()),
            (Some(_), true) => Placeholder::Loading,
            (None, true) => Placeholder::NoRepository,
        }
    }

    /// Holds more than its light state.
    pub fn is_warm(&self) -> bool {
        self.service.is_some() || self.snap.is_some()
    }

    /// Must stay whole: an edit that is not written, or a scan about to come back.
    pub fn is_pinned(&self) -> bool {
        self.scanning || self.states.editors.is_open()
    }

    /// Keep the light state only: the folder, the page, what was selected, filtered and typed.
    pub fn suspend(&mut self) {
        drop_later((self.service.take(), self.watcher.take(), self.snap.take()));
        self.states.shed();
        self.env.activity = None;
        self.stale = Stale::All;
    }

    /// Take what the next scan needs. `None` when there is nothing to do.
    pub fn next_scan(&mut self) -> Option<Scan> {
        if self.scanning || self.stale == Stale::No {
            return None;
        }
        let mut stale = std::mem::take(&mut self.stale);
        // The folder may have been away: its old watcher sees nothing of a new one.
        if !self.failed.is_empty() {
            drop_later((self.service.take(), self.watcher.take()));
        }
        if self.service.is_none() {
            stale = Stale::All;
        }
        self.fresh = stale == Stale::All;
        self.scanning = true;
        self.changed = false;
        Some(Scan { root: self.root.clone(), service: self.service.take(), stale })
    }

    /// Say why the folder cannot be read, or that it can.
    pub fn fails(&mut self, e: Option<&CoreError>) {
        self.failed = e.map(problem).unwrap_or_default();
        self.missing = matches!(e, Some(CoreError::NotFound(_)));
    }

    /// A scan of this folder came back.
    pub fn scanned(&mut self, done: Scanned) {
        self.scanning = false;
        self.fresh = false;
        self.fails(done.error.as_ref());
        self.has_plan = done.has_plan;
        if done.opened {
            // A new service counts its generations from one again, and caches are kept by them.
            self.states.shed();
            self.watcher = done.watcher;
        }
        self.service = done.service;
        if let Some(s) = &self.service {
            self.snap = Some(s.current());
            self.read_at = Some(ReadAt::now());
        }
    }
}

/// Stopping a watcher waits for its thread, and a large snapshot takes time to free: not on the
/// worker.
pub fn drop_later<T: Send + 'static>(what: T) {
    std::thread::spawn(move || drop(what));
}

/// Why a folder cannot be shown, in the UI language.
pub fn problem(e: &CoreError) -> String {
    let shown = |p: &Path| hv_core::paths::shown(p);
    match e {
        CoreError::NoHarness(p) => trf(
            "{} has no .claude/ in it. Choose the folder Harness Bootstrap ran in.",
            &[&shown(p)],
        ),
        CoreError::NotFound(p) => trf("{} does not exist or cannot be read.", &[&shown(p)]),
        CoreError::Failed(why) => trf("The scan failed: {}", &[why]),
    }
}

/// The work of one scan thread.
pub struct Scan {
    root: PathBuf,
    /// `None`: open the folder, with a watcher of its own.
    service: Option<SnapshotService>,
    stale: Stale,
}

pub struct Scanned {
    pub service: Option<SnapshotService>,
    /// The folder was opened by this scan, and `watcher` is its new one.
    pub opened: bool,
    pub watcher: Option<Watcher>,
    pub has_plan: bool,
    pub error: Option<CoreError>,
}

impl Scan {
    /// Runs on its own thread. A change reported from now on goes to `post`, and so to the tab the
    /// scan was started for.
    pub fn run(self, post: Post) -> Scanned {
        let root = self.root.clone();
        let failed = |e| Scanned { service: None, opened: true, watcher: None, has_plan: false, error: Some(e) };
        // `SnapshotService` keeps a panic of the scanner itself; this keeps any other from leaving
        // the tab busy for ever.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || self.work(post)))
            .unwrap_or_else(|_| failed(CoreError::Failed(tr("unknown error"))))
            .with_plan(&root)
    }

    fn work(self, post: Post) -> Scanned {
        let opened = self.service.is_none();
        let done = |service, watcher, error| Scanned { service, opened, watcher, has_plan: false, error };
        if let Some(mut service) = self.service {
            let paths = match self.stale {
                Stale::Paths(p) => p,
                _ => Vec::new(),
            };
            let error = service.rebuild(&paths).err();
            return done(Some(service), None, error);
        }
        let root = match hv_core::snapshot::check_root(&self.root) {
            Ok(r) => r,
            Err(e) => return done(None, None, Some(e)),
        };
        // Watching first: a change during the scan is then seen, and answered by the next one.
        let watcher = match Watcher::start(&root, move |paths| post.send(Cmd::FsChanged(paths))) {
            Ok(w) => Some(w),
            Err(e) => {
                hv_core::log::warn(format!("watch {}: {e}", hv_core::paths::shown(&root)));
                None
            }
        };
        match SnapshotService::open(&root) {
            Ok(s) => done(Some(s), watcher, None),
            Err(e) => {
                drop(watcher);
                done(None, None, Some(e))
            }
        }
    }
}

impl Scanned {
    fn with_plan(mut self, root: &Path) -> Scanned {
        self.has_plan = root.join("docs").join("tasks").join("master-plan.md").is_file();
        self
    }
}

/// Which of the folders that are not on screen to suspend: `(last used, pinned)` of each warm one
/// in, positions out. The `keep` used last stay, and a pinned one always does.
pub fn to_suspend(warm: &[(u64, bool)], keep: usize) -> Vec<usize> {
    let mut by_use: Vec<usize> = (0..warm.len()).collect();
    by_use.sort_by_key(|i| std::cmp::Reverse(warm[*i].0));
    by_use.into_iter().skip(keep).filter(|i| !warm[*i].1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_add_up_until_everything_counts_as_changed() {
        let mut s = Stale::No;
        s.add(vec!["/a".into()]);
        s.add(vec!["/a".into(), "/b".into()]);
        assert_eq!(s, Stale::Paths(vec!["/a".into(), "/b".into()]));
        s.add(Vec::new());
        s.add(vec!["/c".into()]);
        assert_eq!(s, Stale::All, "a lost event was forgotten");
        let mut s = Stale::No;
        s.add((0..=MAX_PATHS).map(|i| format!("/{i}").into()).collect());
        assert_eq!(s, Stale::All);
    }

    #[test]
    fn the_last_used_stay_and_a_pinned_folder_always_does() {
        assert_eq!(to_suspend(&[(1, false), (4, false), (3, false), (2, false)], 2), [3, 0]);
        assert_eq!(to_suspend(&[(1, true), (4, false), (3, false), (2, false)], 2), [3]);
        assert!(to_suspend(&[(1, false), (2, false)], 2).is_empty());
    }
}
