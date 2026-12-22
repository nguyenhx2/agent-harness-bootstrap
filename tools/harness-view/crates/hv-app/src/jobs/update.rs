//! The update job (slice C1, ADR 0004 point 6): one thread that checks, downloads and installs,
//! and posts every change of status to the worker as `Feed::Update`. It never touches Slint.
//!
//! When it checks: once the window is first on screen, then every four hours while it is on
//! screen, never twice within 15 minutes (the last check time lives in `update/state.json`, so a
//! restart does not check again either), and only while Settings allows it. A check that failed
//! does not count as the last one: it is tried again after 15 minutes. "Check now" always
//! checks; the API request carries the ETag of the last answer, so an unchanged one costs
//! GitHub's rate limit nothing. It installs only when told to, which the About page does after the
//! user confirmed.

use crate::worker::Cmd;
use hv_core::config::Config;
use hv_core::update::{self, HttpFetch, Layout, Phase, State, Status, Updater};
use hv_core::view::Feed;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const EVERY: u64 = 4 * 60 * 60;
const AT_MOST: u64 = 15 * 60;

/// Whether to check on its own now. `phase`: where the last check left things; `since`: seconds
/// since the last check that got an answer, in any run; `tried`: since the last one this run
/// started, whatever came of it.
fn due(phase: &Phase, since: u64, tried: Option<u64>) -> bool {
    if tried.is_some_and(|t| t < AT_MOST) {
        return false;
    }
    match phase {
        // Installed or rolled back: the status stays until the restart.
        Phase::Installed { .. } | Phase::RolledBack { .. } => false,
        Phase::Checking | Phase::Downloading { .. } | Phase::Installing { .. } => false,
        Phase::Failed(_) => true,
        Phase::Idle => since >= AT_MOST,
        _ => since >= EVERY,
    }
}

pub enum Job {
    CheckNow,
    Install,
    Rollback,
}

/// Start the job. `on_screen` is kept current by the UI thread; `notify` hands each status to the
/// status bar (it schedules the change on the UI thread itself).
pub fn start(worker: Sender<Cmd>, on_screen: Arc<AtomicBool>, notify: impl Fn(&Status) + Send + 'static) -> Option<Sender<Job>> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("hv-update".into()).spawn(move || run(rx, worker, on_screen, notify));
    match spawned {
        Ok(_) => Some(tx),
        Err(e) => {
            hv_core::log::error(format!("could not start the update job: {e}"));
            None
        }
    }
}

struct Runner<N: Fn(&Status)> {
    worker: Sender<Cmd>,
    notify: N,
    layout: Option<Layout>,
    state: State,
    status: Status,
    /// When this run last started a check.
    tried: Option<Instant>,
}

impl<N: Fn(&Status)> Runner<N> {
    fn post(&mut self, phase: Phase) {
        self.status.phase = phase;
        self.status.previous = self.layout.as_ref().and_then(update::has_previous).unwrap_or_default();
        self.status.previous_withdrawn = self.state.withdrew(&self.status.previous);
        (self.notify)(&self.status);
        let _ = self.worker.send(Cmd::Feed(Feed::Update(self.status.clone())));
    }

    fn check(&mut self, fetch: &HttpFetch) {
        self.post(Phase::Checking);
        self.tried = Some(Instant::now());
        let up = Updater::for_this_copy(fetch);
        let phase = up.check(&mut self.state);
        if let Some(l) = &self.layout {
            self.state.save(l);
        }
        if let Phase::Failed(p) = &phase {
            hv_core::log::warn(format!("update check: {}", hv_core::log::one_line(&format!("{p:?}"))));
        }
        self.post(phase);
    }

    fn install(&mut self, fetch: &HttpFetch) {
        let Some(layout) = self.layout.clone() else { return };
        let version = match &self.status.phase {
            Phase::Available(o) => o.version.clone(),
            _ => return,
        };
        self.post(Phase::Downloading { version: version.clone(), done: 0, total: 0 });
        let up = Updater::for_this_copy(fetch);
        let mut last = Instant::now();
        let (worker, status) = (self.worker.clone(), self.status.clone());
        let mut progress = |done: u64, total: u64| {
            // At most ten posts a second (IMPLEMENTATION.md section 7).
            if done == total || last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                let phase = if done == total {
                    Phase::Installing { version: version.clone() }
                } else {
                    Phase::Downloading { version: version.clone(), done, total }
                };
                let _ = worker.send(Cmd::Feed(Feed::Update(Status { phase, ..status.clone() })));
            }
        };
        let result = up.install(&layout, &mut self.state, &mut progress);
        match result {
            Ok(v) => {
                hv_core::log::log(format!("update: installed {v}"));
                self.post(Phase::Installed { version: v });
            }
            Err(p) => {
                hv_core::log::warn(format!("update: not installed: {p:?}"));
                self.post(Phase::Failed(p));
            }
        }
    }

    fn rollback(&mut self, fetch: &HttpFetch) {
        let Some(layout) = self.layout.clone() else { return };
        let up = Updater::for_this_copy(fetch);
        match up.rollback(&layout, &self.status.previous) {
            Ok(v) => {
                hv_core::log::log(format!("update: rolled back to {v}"));
                self.post(Phase::RolledBack { version: v });
            }
            Err(p) => self.post(Phase::Failed(p)),
        }
    }
}

fn run(rx: Receiver<Job>, worker: Sender<Cmd>, on_screen: Arc<AtomicBool>, notify: impl Fn(&Status)) {
    let layout = update::layout_for_this_copy();
    if let Some(l) = &layout {
        update::apply::remove_old_copies(l);
    }
    let work = layout.clone().map(|l| l.work).unwrap_or_else(|| hv_core::paths::data_dir().join("update"));
    let state = State::load(&Layout { install: Default::default(), work });
    let status = Status { phase: Phase::Idle, previous: String::new(), previous_withdrawn: false, can_self_update: layout.is_some() };
    let mut job = Runner { worker, notify, layout, state, status, tried: None };
    job.post(Phase::Idle);
    let fetch = HttpFetch::new();
    // The first look comes soon after start, the rest every half minute.
    let mut wait = Duration::from_secs(3);
    loop {
        let cmd = match rx.recv_timeout(wait) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        wait = Duration::from_secs(30);
        let busy = matches!(job.status.phase, Phase::Downloading { .. } | Phase::Installing { .. });
        match cmd {
            Some(Job::CheckNow) if !busy => job.check(&fetch),
            Some(Job::Install) if !busy => job.install(&fetch),
            Some(Job::Rollback) if !busy => job.rollback(&fetch),
            Some(_) => {}
            None => {
                let since = update::now().saturating_sub(job.state.checked_at);
                let tried = job.tried.map(|t| t.elapsed().as_secs());
                if due(&job.status.phase, since, tried) && on_screen.load(Ordering::Relaxed) && Config::load().update.enabled {
                    job.check(&fetch);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hv_core::update::Problem;

    #[test]
    fn a_failed_check_is_tried_again_after_a_quarter_of_an_hour_not_every_half_minute() {
        let failed = Phase::Failed(Problem::Offline("no network".into()));
        // The last answer is a day old, so without `tried` every tick would check.
        assert!(!due(&failed, 86_400, Some(30)) && !due(&failed, 86_400, Some(AT_MOST - 1)));
        assert!(due(&failed, 86_400, Some(AT_MOST)));
        // Nor does a recent answer put the retry off for four hours.
        assert!(due(&failed, 3_600, Some(AT_MOST)));
    }

    #[test]
    fn a_check_that_got_an_answer_is_repeated_every_four_hours_and_once_after_a_restart() {
        let fine = Phase::UpToDate { latest: "2.0.0".into() };
        assert!(!due(&fine, EVERY - 1, Some(EVERY - 1)) && due(&fine, EVERY, Some(EVERY)));
        assert!(!due(&Phase::Idle, AT_MOST - 1, None) && due(&Phase::Idle, AT_MOST, None));
        assert!(!due(&Phase::Installed { version: "2.0.1".into() }, u64::MAX, None));
    }
}
