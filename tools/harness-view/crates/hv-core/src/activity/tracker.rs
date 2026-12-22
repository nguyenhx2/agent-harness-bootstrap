//! The tracker thread (ADR 0005 points 1 and 7). Adapted from ccsk (MIT), src/activity.rs
//! (`Tracker`).
//!
//! `Tracker::start` returns `None` unless the config says activity is on for the repository, and
//! every tick checks again before it reads anything: turning activity off stops the reading at
//! once and deletes the cache. It reads only while `set_active(true)` (the app sets that while
//! the Activity page is on screen), and writes the cache at most every three minutes and when it
//! stops.

use super::store::{self, ActivityStore};
use super::{now_ms, Snapshot};
use crate::config::Config;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(2);
const SAVE_EVERY: Duration = Duration::from_secs(180);
/// Bytes read per tick at most: the first enable on a long history catches up over several ticks.
const BUDGET: u64 = 8 << 20;

#[derive(Debug, Clone)]
pub struct TrackerOptions {
    pub root: PathBuf,
}

/// Activity is on for `root` in the saved config.
pub fn enabled(root: &Path) -> bool {
    Config::load().repo(root).activity
}

/// Turn activity on or off for `root`. Off deletes its cache (ADR 0005 point 1). Either way the
/// hooks' log switch follows (`hooklog::set_switch`); failing to write it leaves the setting
/// saved and the hooks silent, and is logged.
pub fn set_enabled(root: &Path, on: bool) -> anyhow::Result<()> {
    Config::update(|c| {
        let r = c.repos.entry(crate::paths::root_id(root)).or_default();
        r.path = root.to_path_buf();
        r.activity = on;
        if !on {
            r.activity_text = false;
        }
    })?;
    if !on {
        store::delete_cache(root);
    }
    if let Err(e) = super::hooklog::set_switch(root, on) {
        crate::log::warn(format!("hook log switch: {e}"));
    }
    Ok(())
}

pub struct Tracker {
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Tracker {
    /// Start tracking `opts.root`, or `None` when activity is off for it.
    pub fn start(opts: TrackerOptions, on_snapshot: impl Fn(Arc<Snapshot>) + Send + 'static) -> Option<Tracker> {
        if !enabled(&opts.root) {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(true));
        let (s, a) = (stop.clone(), active.clone());
        let handle = std::thread::Builder::new().name("hv-activity".into()).spawn(move || run(opts.root, s, a, on_snapshot)).ok()?;
        Some(Tracker { stop, active, handle: Some(handle) })
    }

    pub fn set_active(&self, on: bool) {
        self.active.store(on, Ordering::Relaxed);
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// One round of reading, for the thread and for tests: `None`, and nothing opened, when activity
/// is off for `root`.
pub fn tick(store: &mut ActivityStore, root: &Path) -> Option<Snapshot> {
    if !enabled(root) {
        return None;
    }
    let mut budget = BUDGET;
    Some(store.poll(root, &mut budget, now_ms()))
}

fn run(root: PathBuf, stop: Arc<AtomicBool>, active: Arc<AtomicBool>, on_snapshot: impl Fn(Arc<Snapshot>)) {
    let mut store = ActivityStore::load(&root);
    let mut saved = Instant::now();
    let mut last: Option<Snapshot> = None;
    while !stop.load(Ordering::Relaxed) {
        if active.load(Ordering::Relaxed) {
            match tick(&mut store, &root) {
                None => {
                    // Turned off meanwhile: nothing more is read or written.
                    store::delete_cache(&root);
                    return;
                }
                Some(snap) => {
                    let changed = last.as_ref().is_none_or(|l| l.sessions != snap.sessions || l.verdicts != snap.verdicts || l.ledger != snap.ledger);
                    if changed {
                        on_snapshot(Arc::new(snap.clone()));
                        last = Some(snap);
                    }
                }
            }
            if store.is_dirty() && saved.elapsed() >= SAVE_EVERY {
                store.save(&root);
                saved = Instant::now();
            }
        }
        let until = Instant::now() + TICK;
        while Instant::now() < until && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    if store.is_dirty() && enabled(&root) {
        store.save(&root);
    }
}
