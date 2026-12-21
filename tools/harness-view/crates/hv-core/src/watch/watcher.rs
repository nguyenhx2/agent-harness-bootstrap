//! The library watcher the app uses (IMPLEMENTATION.md section 3.2): the same inputs as the CLI's
//! `watch` command (`super::is_input`, `super::resync`), but instead of rebuilding the graph file
//! it reports which inputs changed. The app never writes `.claude/state/harness-graph.json` on
//! its own.
//!
//! Events are debounced: a burst is collected for 300 ms and reported once. A watcher error is
//! reported as a change of everything (an empty list), because a lost event is a change nobody
//! saw. Dropping the `Watcher` stops its thread.

use super::{board, is_input, resync, DEBOUNCE};
use notify::recommended_watcher;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

pub struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Watcher {
    /// Watch `root`. `on_change` runs on the watcher's own thread with the changed input paths
    /// (absolute), or an empty list for "everything".
    pub fn start(
        root: &Path,
        on_change: impl Fn(Vec<PathBuf>) + Send + 'static,
    ) -> Result<Watcher, String> {
        let root = root.to_path_buf();
        let (tx, rx) = mpsc::channel();
        let mut watcher = recommended_watcher(tx).map_err(|e| e.to_string())?;
        let mut registered: BTreeMap<PathBuf, bool> = BTreeMap::new();
        resync(&root, &mut watcher, &mut registered)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let thread = std::thread::Builder::new()
            .name("hv-watch".into())
            .spawn(move || {
                while !stop2.load(Ordering::Relaxed) {
                    let first = match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(ev) => ev,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    let board = board(&root);
                    let mut changed: BTreeSet<PathBuf> = BTreeSet::new();
                    let mut everything = false;
                    let mut note = |res: notify::Result<notify::Event>| match res {
                        Ok(ev) => {
                            for p in ev.paths {
                                if is_input(&root, &p, board.as_deref()) {
                                    changed.insert(p);
                                }
                            }
                        }
                        Err(e) => {
                            crate::log::warn(format!("watcher error ({e}): treating it as a change of everything"));
                            everything = true;
                        }
                    };
                    note(first);
                    let deadline = Instant::now() + DEBOUNCE;
                    loop {
                        let left = deadline.saturating_duration_since(Instant::now());
                        if left.is_zero() {
                            break;
                        }
                        match rx.recv_timeout(left) {
                            Ok(ev) => note(ev),
                            Err(_) => break,
                        }
                    }
                    if !everything && changed.is_empty() {
                        continue;
                    }
                    if let Err(e) = resync(&root, &mut watcher, &mut registered) {
                        crate::log::warn(format!("could not re-register watches: {e}"));
                        everything = true;
                    }
                    on_change(if everything { Vec::new() } else { changed.into_iter().collect() });
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Watcher { stop, thread: Some(thread) })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
