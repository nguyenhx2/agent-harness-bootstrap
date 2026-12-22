//! The worker thread (IMPLEMENTATION.md section 7): it owns the repository snapshot, the page
//! states and the watcher, and builds the view of the page on screen. It never touches Slint: it
//! hands each result to `post`, which the app turns into `slint::invoke_from_event_loop`. That
//! keeps this file testable without a window, and keeps the rule simple - the UI thread never
//! does I/O, and nothing but the UI thread touches Slint.
//!
//! The worker is generic over pages through `hv_core::view::States`; a page slice adds variants
//! to its own `Msg` and never edits this file.

use hv_core::config::Config;
use hv_core::i18n::{self, trf};
use hv_core::snapshot::{CoreError, SnapshotService};
use hv_core::view::{Built, Env, Feed, Msg, PageId, PageView, Placeholder, States};
use hv_core::watch::watcher::Watcher;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

// `Viewport` (slice A1) and `Feed` (the job threads of lanes B and C) are sent by later slices.
#[allow(dead_code)]
pub enum Cmd {
    Open(PathBuf),
    Reload,
    FsChanged(Vec<PathBuf>),
    SetPage(PageId),
    SetOnScreen(bool),
    SetLanguage(String),
    Viewport(hv_core::layout::Viewport),
    /// The harness node under the pointer, "" for none.
    Hover(String),
    Page(Msg),
    Feed(Feed),
    Shutdown,
}

/// What the worker hands to the UI thread.
#[allow(dead_code)] // the roots are for the log and later slices
pub enum Out {
    /// Views of the page on screen; `generation` increases with every build.
    Built { generation: u64, views: Vec<Built> },
    /// A repository is being opened.
    Opening(PathBuf),
    Opened { root: PathBuf, name: String, has_plan: bool },
    /// The folder could not be opened; the message is in the UI language.
    OpenFailed { root: PathBuf, message: String },
    /// The language now in use, for `slint::select_bundled_translation`.
    Language(&'static str),
    /// The recently opened roots, most recent first.
    Recent(Vec<PathBuf>),
}

/// How much work the worker has done; tests read it to prove that nothing is rebuilt off screen.
#[derive(Default)]
pub struct Counters {
    /// Snapshot rebuilds (scan and assess).
    pub rebuilds: AtomicU64,
    /// View builds.
    pub builds: AtomicU64,
}

pub struct Worker {
    pub tx: Sender<Cmd>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub counters: Arc<Counters>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Worker {
    pub fn spawn(config: Config, on_screen: bool, post: impl Fn(Out) + Send + 'static) -> Worker {
        let (tx, rx) = mpsc::channel();
        let counters = Arc::new(Counters::default());
        let c2 = counters.clone();
        let tx2 = tx.clone();
        let thread = std::thread::Builder::new()
            .name("hv-worker".into())
            .spawn(move || run(rx, tx2, config, on_screen, c2, post))
            .ok();
        if thread.is_none() {
            hv_core::log::error("could not start the worker thread");
        }
        Worker { tx, counters, thread }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Loop<P: Fn(Out)> {
    tx: Sender<Cmd>,
    post: P,
    counters: Arc<Counters>,
    service: Option<SnapshotService>,
    watcher: Option<Watcher>,
    states: States,
    env: Env,
    page: PageId,
    on_screen: bool,
    dirty: bool,
    generation: u64,
    /// What a page shows with no repository: nothing opened yet, or the last failure.
    none: Placeholder,
}

fn run(rx: Receiver<Cmd>, tx: Sender<Cmd>, config: Config, on_screen: bool, counters: Arc<Counters>, post: impl Fn(Out)) {
    let page = PageId::parse(&config.last_page).unwrap_or(PageId::Assess);
    let mut l = Loop {
        tx,
        post,
        counters,
        service: None,
        watcher: None,
        states: States::default(),
        env: Env::new(Arc::new(config)),
        page,
        on_screen,
        dirty: false,
        generation: 0,
        none: Placeholder::NoRepository,
    };
    (l.post)(Out::Recent(l.env.config.recent_roots.clone()));
    l.build();
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Shutdown => break,
            Cmd::Open(root) => l.open(root),
            Cmd::Reload => l.changed(Vec::new()),
            Cmd::FsChanged(paths) => l.changed(paths),
            Cmd::SetPage(p) => {
                l.page = p;
                let name = p.as_str().to_string();
                let _ = Config::update(|c| c.last_page = name);
                l.build();
            }
            Cmd::SetOnScreen(on) => {
                l.on_screen = on;
                if on && l.dirty {
                    l.dirty = false;
                    l.rebuild(Vec::new());
                    l.build();
                }
            }
            Cmd::SetLanguage(code) => {
                let used = i18n::set_language(&code);
                let _ = Config::update(|c| c.language = code);
                l.reload_config();
                (l.post)(Out::Language(used));
                l.build();
            }
            Cmd::Viewport(v) => {
                l.env.viewport = v;
                l.build_canvas();
            }
            Cmd::Hover(id) => {
                l.states.harness.hovered = id;
                // A selection's trace wins over the pointer: nothing would change.
                if l.states.harness.selected.is_empty() {
                    l.build_canvas();
                }
            }
            Cmd::Page(msg) => {
                let empty = hv_core::snapshot::Snapshot::empty();
                let current = l.service.as_ref().map(|s| s.current());
                let snap = current.as_deref().unwrap_or(&empty);
                let page = l.states.update(msg, snap, &l.env);
                // A page message may have saved a setting.
                l.reload_config();
                if page == l.page {
                    l.build();
                }
            }
            Cmd::Feed(feed) => {
                match feed {
                    Feed::Activity(a) => l.env.activity = Some(a),
                    Feed::Op(e) => l.env.operation = Some(e),
                    Feed::Update(s) => l.env.update = Some(s),
                    Feed::Skills(_) => {}
                }
                l.build();
            }
        }
    }
}

impl<P: Fn(Out)> Loop<P> {
    fn reload_config(&mut self) {
        self.env.config = Arc::new(Config::load());
    }

    fn open(&mut self, root: PathBuf) {
        (self.post)(Out::Opening(root.clone()));
        match SnapshotService::open(&root) {
            Ok(svc) => {
                self.counters.rebuilds.fetch_add(1, Ordering::Relaxed);
                let root = svc.root().to_path_buf();
                let tx = self.tx.clone();
                // Replace the old watcher first, so no event of the old root arrives late.
                self.watcher = None;
                self.watcher = match Watcher::start(&root, move |paths| {
                    let _ = tx.send(Cmd::FsChanged(paths));
                }) {
                    Ok(w) => Some(w),
                    Err(e) => {
                        hv_core::log::warn(format!("watch {}: {e}", hv_core::paths::shown(&root)));
                        None
                    }
                };
                let _ = Config::update(|c| c.remember_root(&root));
                self.reload_config();
                self.service = Some(svc);
                self.states = States::default();
                self.dirty = false;
                let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let has_plan = root.join("docs").join("tasks").join("master-plan.md").is_file();
                (self.post)(Out::Opened { root, name, has_plan });
                (self.post)(Out::Recent(self.env.config.recent_roots.clone()));
                self.build();
            }
            Err(e) => {
                let message = match &e {
                    CoreError::NoHarness(p) => trf(
                        "{} has no .claude/ folder. Choose the root of a repository that ran harness-bootstrap.",
                        &[&hv_core::paths::shown(p)],
                    ),
                    CoreError::NotFound(p) => trf("{} does not exist or cannot be read.", &[&hv_core::paths::shown(p)]),
                    CoreError::Failed(why) => trf("The scan failed: {}", &[why]),
                };
                hv_core::log::warn(format!("open {}: {e}", hv_core::paths::shown(&root)));
                if self.service.is_none() {
                    self.none = Placeholder::Failed(message.clone());
                    self.build();
                }
                (self.post)(Out::OpenFailed { root, message });
            }
        }
    }

    /// Files changed (empty: everything). Off screen this only marks the snapshot dirty.
    fn changed(&mut self, paths: Vec<PathBuf>) {
        if self.service.is_none() {
            return;
        }
        if !self.on_screen {
            self.dirty = true;
            return;
        }
        self.rebuild(paths);
        self.build();
    }

    fn rebuild(&mut self, paths: Vec<PathBuf>) {
        if let Some(svc) = self.service.as_mut() {
            self.counters.rebuilds.fetch_add(1, Ordering::Relaxed);
            if let Err(e) = svc.rebuild(&paths) {
                hv_core::log::warn(format!("rebuild: {e}"));
            }
        }
    }

    /// After a pan or zoom: only the graph of the page on screen changes (its visible node set),
    /// so only that view is built. The detail and editors panes beside it stay as they are.
    fn build_canvas(&mut self) {
        let Some(snap) = self.service.as_ref().map(|s| s.current()) else { return };
        let view = match self.page {
            PageId::Harness => Built::Harness(hv_core::view::harness::Page::build(&snap, &self.states.harness, &self.env)),
            PageId::Maps => Built::Maps(hv_core::view::maps::Page::build(&snap, &self.states.maps, &self.env)),
            _ => return,
        };
        self.generation += 1;
        self.counters.builds.fetch_add(1, Ordering::Relaxed);
        (self.post)(Out::Built { generation: self.generation, views: vec![view] });
    }

    /// Build the page on screen and hand it to the UI. Only the current page is ever built.
    fn build(&mut self) {
        self.generation += 1;
        self.counters.builds.fetch_add(1, Ordering::Relaxed);
        let snap = self.service.as_ref().map(|s| s.current());
        let views = self.states.show(self.page, snap.as_deref(), self.none.clone(), &self.env);
        (self.post)(Out::Built { generation: self.generation, views });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hv_core::testkit::Sandbox;
    use hv_core::view::assess;
    use std::time::{Duration, Instant};

    fn views(rx: &Receiver<Out>, within: Duration) -> Vec<Built> {
        let end = Instant::now() + within;
        let mut out = Vec::new();
        while let Ok(o) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if let Out::Built { views, .. } = o {
                out.extend(views);
            }
        }
        out
    }

    fn last_assess(v: &[Built]) -> Option<assess::View> {
        v.iter().rev().find_map(|b| match b {
            Built::Assess(a) => Some(a.clone()),
            _ => None,
        })
    }

    fn wait_for(rx: &Receiver<Out>, within: Duration, pred: impl Fn(&assess::View) -> bool) -> Option<Duration> {
        let t0 = Instant::now();
        let end = t0 + within;
        while let Ok(o) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if let Out::Built { views, .. } = o
                && last_assess(&views).is_some_and(|a| pred(&a))
            {
                return Some(t0.elapsed());
            }
        }
        None
    }

    /// The acceptance test of slice S1: the worker opens a fixture and shows its assessment,
    /// follows a file change within a second while on screen, does no work at all for a change
    /// while off screen (the counters prove it), catches up once when back on screen, and
    /// switches language live.
    #[test]
    fn follows_changes_on_screen_and_stops_off_screen() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let (otx, orx) = mpsc::channel();
        let w = Worker::spawn(Config::default(), true, move |o| {
            let _ = otx.send(o);
        });
        let first = views(&orx, Duration::from_millis(300));
        assert_eq!(last_assess(&first).map(|a| a.status), Some(assess::Status::Empty), "no repository yet");

        w.tx.send(Cmd::Open(root.clone())).unwrap();
        let shown = wait_for(&orx, Duration::from_secs(10), |a| a.status == assess::Status::Normal);
        assert!(shown.is_some(), "the fixture's assessment never arrived");

        // On screen: a change reaches the page within a second.
        std::thread::sleep(Duration::from_millis(300));
        let settings = root.join(".claude/settings.json");
        let mut text = std::fs::read_to_string(&settings).unwrap();
        text = text.replacen("\"deny\": [", "\"deny\": [\"Bash(git push --force *)\", \"Bash(rm -rf *)\", ", 1);
        std::fs::write(&settings, &text).unwrap();
        let took = wait_for(&orx, Duration::from_secs(5), |a| !a.findings.iter().any(|f| f.rubric == "SAF-08"));
        let took = took.expect("the edit to settings.json never reached the Assess page");
        assert!(took < Duration::from_secs(1), "the change took {took:?}");

        // Off screen: a change costs nothing.
        std::thread::sleep(Duration::from_millis(500));
        w.tx.send(Cmd::SetOnScreen(false)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let (r0, b0) = (w.counters.rebuilds.load(Ordering::Relaxed), w.counters.builds.load(Ordering::Relaxed));
        std::fs::write(root.join("docs/tasks/active/TASK-01.md"), "---\nid: TASK-01\nstatus: Pending\n---\n# Task\n").unwrap();
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(w.counters.rebuilds.load(Ordering::Relaxed), r0, "a rebuild ran while off screen");
        assert_eq!(w.counters.builds.load(Ordering::Relaxed), b0, "a view was built while off screen");
        let _ = views(&orx, Duration::from_millis(10));

        // Back on screen: exactly one catch-up.
        w.tx.send(Cmd::SetOnScreen(true)).unwrap();
        let caught = wait_for(&orx, Duration::from_secs(5), |a| !a.findings.iter().any(|f| f.rubric == "BRD-02"));
        assert!(caught.is_some(), "the change made off screen was not picked up on return");
        assert_eq!(w.counters.rebuilds.load(Ordering::Relaxed), r0 + 1, "more than one catch-up rebuild");

        // Live language switch: the next build is in Japanese.
        w.tx.send(Cmd::SetLanguage("ja".into())).unwrap();
        let ja = wait_for(&orx, Duration::from_secs(5), |a| a.categories.iter().any(|c| c.name == "Safety" && c.label != "Safety"));
        assert!(ja.is_some(), "the language switch did not rebuild the page in Japanese");
        i18n::set_language("en");
        drop(w);
    }

    /// A pan or zoom rebuilds the graph and nothing beside it.
    #[test]
    fn a_viewport_change_builds_only_the_graph() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let (otx, orx) = mpsc::channel();
        let w = Worker::spawn(Config::default(), true, move |o| {
            let _ = otx.send(o);
        });
        w.tx.send(Cmd::SetPage(PageId::Harness)).unwrap();
        w.tx.send(Cmd::Open(root)).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        let mut opened = false;
        while let Ok(o) = orx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if let Out::Built { views, .. } = o
                && views.iter().any(|b| matches!(b, Built::Harness(h) if h.status == hv_core::view::harness::Status::Normal))
            {
                assert!(views.iter().any(|b| matches!(b, Built::Detail(_))), "a full build carries the detail pane");
                opened = true;
                break;
            }
        }
        assert!(opened, "the Harness page never showed the fixture");
        let _ = views(&orx, Duration::from_millis(200));
        let vp = hv_core::layout::Viewport { x: 0.0, y: 0.0, width: 300.0, height: 200.0, zoom: 1.0 };
        w.tx.send(Cmd::Viewport(vp)).unwrap();
        let built = views(&orx, Duration::from_millis(800));
        assert_eq!(built.len(), 1, "a viewport change built {} views", built.len());
        let Built::Harness(h) = &built[0] else { panic!("a viewport change built something other than the graph") };
        assert!(h.scene.nodes.len() < h.scene.total, "the visible set did not follow the viewport");
        drop(w);
    }

    #[test]
    fn a_folder_without_a_harness_is_refused_with_a_reason() {
        let sb = Sandbox::new();
        let (otx, orx) = mpsc::channel();
        let w = Worker::spawn(Config::default(), true, move |o| {
            let _ = otx.send(o);
        });
        w.tx.send(Cmd::Open(sb.dir.clone())).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        let mut failed = None;
        while let Ok(o) = orx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if let Out::OpenFailed { message, .. } = o {
                failed = Some(message);
                break;
            }
        }
        let msg = failed.expect("opening a folder with no .claude/ did not fail");
        assert!(msg.contains(".claude/"), "{msg}");
    }
}
