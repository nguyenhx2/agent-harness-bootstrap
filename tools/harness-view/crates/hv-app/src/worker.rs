//! The worker thread (IMPLEMENTATION.md section 7, ADR 0012): it owns the open folders, each with
//! its snapshot, watcher and page states, and builds the view of the page on screen. It never
//! touches Slint: it hands each result to `post`, which the app turns into
//! `slint::invoke_from_event_loop`. That keeps this file testable without a window, and keeps the
//! rule simple - the UI thread never does I/O, and nothing but the UI thread touches Slint.
//!
//! Everything sent here is a `Mail`: a command and the tab it is for. The sender decides the tab
//! when it sends (the tab on screen then, or the one a job was started for), never this file when
//! it arrives. So a command always finds its own folder, whichever is on screen by now, and one
//! for a tab that was closed meanwhile is dropped.
//!
//! Folders are scanned on threads of their own, `MAX_SCANS` at a time, and only the one on screen
//! is: a change in another marks its tab, and it is scanned when it is shown.

use crate::workspace::{self, Scanned, Stale, Workspace};
use hv_core::config::{Config, TabPrefs};
use hv_core::i18n::{self, tr, trf};
use hv_core::layout::Metrics;
use hv_core::ops::RunState;
use hv_core::snapshot::{CoreError, check_root};
use hv_core::view::actions::{self, Act, Entry, Facts, Target};
use hv_core::view::tabs::{self, Tab, TabId};
use hv_core::view::{AppStates, Built, Canvas, Env, Feed, HarnessLook, Msg, PageId, PageView, Placeholder, editors, harness, maps, operations, assess, placeholder, skills, status};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

/// Folders kept whole besides the one on screen: the last used ones. The others keep their light
/// state and are read again when shown.
pub const WARM: usize = 2;
/// Scans at one time. Two, so one slow folder does not hold up the next.
const MAX_SCANS: usize = 2;
/// Closed tabs that can be opened again.
const MAX_CLOSED: usize = 10;

pub enum Cmd {
    /// The folders of the last run; `open` is one named on the command line, shown instead.
    Restore { open: Option<PathBuf> },
    /// Show this folder, in the tab it has or in a new one.
    Open(PathBuf),
    /// The folder asked for was looked at.
    Located { asked: PathBuf, page: Option<PageId>, found: Result<PathBuf, CoreError> },
    Activate(TabId),
    /// Show this node of a folder in the Harness page, in the tab it has or in a new one.
    Show { root: PathBuf, node: String },
    /// `sure`: the user knows what is lost (`Out::AskClose`).
    Close { tab: TabId, sure: bool },
    Move { tab: TabId, to: usize },
    /// Close every other tab, or only those to the right of this one. What would lose something
    /// stays open.
    CloseOthers { keep: TabId, right: bool },
    /// Open the tab closed last again.
    Reopen,
    /// The menu of a thing, to open at this place of the window.
    Menu { target: Target, at: (f32, f32) },
    /// Do one of the actions of a thing without its menu: a button or a key.
    Act { target: Target, act: Act },
    /// A folder of the last run is not there any more.
    Missing(CoreError),
    Reload,
    FsChanged(Vec<PathBuf>),
    Scanned(Box<Scanned>),
    SetPage(PageId),
    SetOnScreen(bool),
    SetLanguage(String),
    Viewport(hv_core::layout::Viewport),
    /// How the graph pages look, before their folder leaves the screen.
    Look { harness: HarnessLook, maps: Canvas },
    /// The harness node under the pointer, "" for none.
    Hover(String),
    Page(Msg),
    /// Write the prompt for these findings (`Out::Prompt`).
    CopyPrompt(assess::What),
    /// An operation of this folder is about to run, or could not start.
    Operation(bool),
    Feed(Feed),
    /// Write down which folders are open, for the program that is about to take over (`Out::Saved`).
    SaveSession,
    Shutdown,
}

/// A command and the tab it is for: `None` for the app itself, or for the window with no folder.
pub struct Mail {
    pub tab: Option<TabId>,
    pub cmd: Cmd,
}

/// The way to the worker for a thread that works for one tab.
#[derive(Clone)]
pub struct Post {
    pub tx: Sender<Mail>,
    pub tab: Option<TabId>,
}

impl Post {
    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(Mail { tab: self.tab, cmd });
    }
}

/// What the worker hands to the UI thread.
pub enum Out {
    /// Views of the page on screen; `generation` increases with every build. The UI drops them
    /// when another tab is on screen by then.
    Built { tab: Option<TabId>, generation: u64, views: Vec<Built> },
    /// Another tab is on screen now, or none. The views cover every page of a folder, so nothing of
    /// the one before is left.
    Activated(Box<Activated>),
    /// The open folders in order, and the active one.
    Tabs { tabs: Vec<Tab>, active: Option<TabId> },
    /// A folder is being looked for.
    Opening,
    /// It has a tab now.
    Opened,
    /// The folder could not be opened; the message is in the UI language.
    OpenFailed { message: String },
    /// Closing this tab would lose something: ask, then send `Cmd::Close` again.
    AskClose { tab: TabId, name: String, running: Option<String>, draft: bool },
    /// The actions of a thing of this tab; empty when it is not there any more.
    Menu { tab: Option<TabId>, entries: Vec<Entry>, at: (f32, f32) },
    /// The action asked for with `Cmd::Act`; not possible when it says why.
    Act { tab: Option<TabId>, entry: Entry },
    /// The tab cannot change now, and why, in the UI language.
    Refused(String),
    /// The language now in use, for `slint::select_bundled_translation`.
    Language(&'static str),
    /// The prompt asked for, to be put on the clipboard.
    Prompt(Box<hv_core::prompt::Prompt>),
    /// The open folders are written down, or why not.
    Saved(Result<(), String>),
    /// The recently opened roots, most recent first.
    Recent(Vec<PathBuf>),
    /// The status bar; sent only when it differs from the last one.
    Status(Box<status::View>),
}

pub struct Activated {
    pub tab: Option<TabId>,
    pub page: PageId,
    pub generation: u64,
    pub views: Vec<Built>,
    pub harness: HarnessLook,
    pub maps: Canvas,
    /// The node selected in the graph, and the one in the detail pane.
    pub selected: String,
    pub node: String,
}

/// How much work the worker has done; tests read it to prove that nothing is rebuilt off screen.
#[derive(Default)]
pub struct Counters {
    /// Snapshot rebuilds (scan and assess).
    pub rebuilds: AtomicU64,
    /// View builds.
    pub builds: AtomicU64,
}

/// Called on the scan thread with the root before the result is sent; tests hold a scan with it.
type Gate = Arc<dyn Fn(&Path) + Send + Sync>;

pub struct Worker {
    pub tx: Sender<Mail>,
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
            .spawn(move || run(rx, Loop::new(tx2, config, on_screen, c2, None, post)))
            .ok();
        if thread.is_none() {
            hv_core::log::error("could not start the worker thread");
        }
        Worker { tx, counters, thread }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Mail { tab: None, cmd: Cmd::Shutdown });
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run<P: Fn(Out)>(rx: Receiver<Mail>, mut l: Loop<P>) {
    l.start();
    l.post_status();
    while let Ok(mail) = rx.recv() {
        if !l.handle(mail) {
            break;
        }
        l.post_status();
    }
}

struct Loop<P: Fn(Out)> {
    tx: Sender<Mail>,
    post: P,
    counters: Arc<Counters>,
    gate: Option<Gate>,
    /// The open folders, in tab order.
    tabs: Vec<Workspace>,
    /// The state behind the window while no folder is open.
    home: Workspace,
    active: Option<TabId>,
    /// The tab of the last run to show when the folder asked for at the start cannot be opened.
    fallback: Option<TabId>,
    app: AppStates,
    /// The node `Cmd::Show` asked for, until its folder was looked at.
    node: Option<(PathBuf, String)>,
    /// Tabs with an operation under way, also after they were closed.
    operations: HashSet<TabId>,
    /// The font as a page measured it, for the folders opened later.
    metrics: Option<Metrics>,
    /// The window is narrow, which a page says only when that changes: for every folder too.
    narrow: bool,
    /// Closed tabs, the last one at the end.
    closed: Vec<TabPrefs>,
    on_screen: bool,
    /// Scans under way, those of closed tabs included.
    scans: usize,
    generation: u64,
    clock: u64,
    next_id: u64,
    /// The status bar as the window has it.
    status: Option<status::View>,
}

impl<P: Fn(Out)> Loop<P> {
    fn new(tx: Sender<Mail>, config: Config, on_screen: bool, counters: Arc<Counters>, gate: Option<Gate>, post: P) -> Loop<P> {
        let page = PageId::parse(&config.last_page).unwrap_or(PageId::Assess);
        Loop {
            tx,
            post,
            counters,
            gate,
            tabs: Vec::new(),
            home: Workspace::new(None, PathBuf::new(), page, Env::new(Arc::new(config))),
            active: None,
            fallback: None,
            app: AppStates::default(),
            node: None,
            operations: HashSet::new(),
            metrics: None,
            narrow: false,
            closed: Vec::new(),
            on_screen,
            scans: 0,
            generation: 0,
            clock: 0,
            next_id: 1,
            status: None,
        }
    }

    fn start(&mut self) {
        self.post_recent();
        self.build();
    }

    fn at(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|w| w.id == Some(id))
    }

    /// The folder of `tab`; `None` once it is closed.
    fn of(&mut self, tab: Option<TabId>) -> Option<&mut Workspace> {
        match tab {
            None => Some(&mut self.home),
            Some(id) => self.tabs.iter_mut().find(|w| w.id == Some(id)),
        }
    }

    /// What is on screen.
    fn shown(&self) -> &Workspace {
        self.active.and_then(|id| self.at(id)).map_or(&self.home, |i| &self.tabs[i])
    }

    /// Answer one mail. False: stop.
    fn handle(&mut self, mail: Mail) -> bool {
        let Mail { tab, cmd } = mail;
        match cmd {
            Cmd::Shutdown => return false,
            Cmd::Restore { open } => self.restore(open),
            Cmd::Open(root) => self.locate(root, None),
            Cmd::Located { asked, page, found } => self.located(&asked, page, found),
            Cmd::Activate(id) => self.activate(id),
            Cmd::Show { root, node } => {
                self.node = Some((root.clone(), node));
                self.locate(root, Some(PageId::Harness));
            }
            Cmd::Close { tab, sure } => self.close(tab, sure),
            Cmd::Move { tab, to } => {
                if let Some(from) = self.at(tab) {
                    let w = self.tabs.remove(from);
                    self.tabs.insert(to.min(self.tabs.len()), w);
                    let _ = self.save_session();
                    self.post_tabs();
                }
            }
            Cmd::CloseOthers { keep, right } => self.close_others(keep, right),
            // Of a folder that left the screen since: its window is gone, and so is the thing.
            Cmd::Menu { .. } | Cmd::Act { .. } if tab != self.active => {}
            Cmd::Menu { target, at } => {
                let entries = self.actions(&target);
                (self.post)(Out::Menu { tab, entries, at });
            }
            Cmd::Act { target, act } => {
                if let Some(entry) = self.actions(&target).into_iter().find(|e| e.act == act) {
                    (self.post)(Out::Act { tab, entry });
                }
            }
            Cmd::Reopen => {
                if let Some(t) = self.closed.pop() {
                    self.locate(t.root, PageId::parse(&t.page));
                }
            }
            Cmd::Missing(e) => {
                if let Some(w) = self.of(tab).filter(|w| w.id.is_some() && !w.is_warm() && !w.scanning) {
                    w.fails(Some(&e));
                    self.post_tabs();
                }
            }
            Cmd::Reload => self.changed(tab, Vec::new()),
            Cmd::FsChanged(paths) => self.changed(tab, paths),
            Cmd::Scanned(done) => self.scanned(tab, *done),
            Cmd::SetPage(p) => {
                let Some(w) = self.of(tab) else { return true };
                w.page = p;
                if tab.is_none() {
                    let name = p.as_str().to_string();
                    let _ = Config::update(|c| c.last_page = name);
                } else {
                    let _ = self.save_session();
                }
                self.build_if(tab);
            }
            Cmd::SetOnScreen(on) => {
                self.on_screen = on;
                self.scan_shown();
            }
            Cmd::SetLanguage(code) => {
                let used = i18n::set_language(&code);
                let _ = Config::update(|c| c.language = code);
                self.reload_config();
                (self.post)(Out::Language(used));
                self.build();
            }
            Cmd::Viewport(v) => {
                let Some(w) = self.of(tab) else { return true };
                w.env.viewport = v;
                if tab == self.active {
                    self.build_canvas();
                }
            }
            Cmd::Look { harness, maps } => {
                if let Some(w) = self.of(tab) {
                    w.states.harness.look = harness;
                    w.states.maps.look = maps;
                }
            }
            Cmd::Hover(id) => {
                let Some(w) = self.of(tab) else { return true };
                w.states.harness.hovered = id;
                // A selection's trace wins over the pointer: nothing would change.
                if w.states.harness.selected.is_empty() && tab == self.active {
                    self.build_canvas();
                }
            }
            Cmd::Page(msg) => self.page(tab, msg),
            Cmd::CopyPrompt(what) => {
                let Some(w) = self.of(tab) else { return true };
                let a = w.snapshot().assessment.clone();
                let p = w.states.assess.prompt(&a, &what, assess::prompt_ja(&w.env), hv_core::prompt::program());
                (self.post)(Out::Prompt(Box::new(p)));
            }
            Cmd::Operation(runs) => {
                if let Some(id) = tab {
                    self.operation(id, runs);
                }
            }
            Cmd::Feed(feed) => self.feed(tab, feed),
            Cmd::SaveSession => {
                // Another window may have written its own folders since this one last did. With none
                // open here, what is there stays.
                let saved = if self.tabs.is_empty() { Ok(()) } else { self.save_session() };
                (self.post)(Out::Saved(saved));
            }
        }
        true
    }

    /// Settings are one for the app: every folder reads the same.
    fn reload_config(&mut self) {
        let config = Arc::new(Config::load());
        for w in self.tabs.iter_mut().chain([&mut self.home]) {
            w.env.config = config.clone();
        }
    }

    fn page(&mut self, tab: Option<TabId>, msg: Msg) {
        match msg {
            Msg::Harness(harness::Msg::Metrics(m)) | Msg::Maps(maps::Msg::Metrics(m)) => {
                self.metrics = Some(m);
                for w in self.tabs.iter_mut().chain([&mut self.home]) {
                    measured(w, &mut self.app, m);
                }
                self.build_if(tab);
            }
            Msg::Harness(harness::Msg::Narrow(on)) => {
                self.narrow = on;
                for w in self.tabs.iter_mut().chain([&mut self.home]) {
                    w.states.harness.narrow = on;
                }
                self.build_if(tab);
            }
            // Which skills there are depends on the folder the job looked in.
            Msg::Skills(skills::Msg::Detected(found)) => {
                let Some(w) = self.of(tab) else { return };
                w.inventory = Some(found.clone());
                if tab == self.active {
                    self.update(tab, Msg::Skills(skills::Msg::Detected(found)));
                }
            }
            msg => self.update(tab, msg),
        }
    }

    /// Hand a message to its page, in its own folder, and show the result when that is on screen.
    fn update(&mut self, tab: Option<TabId>, msg: Msg) {
        let w = match tab {
            None => &mut self.home,
            Some(id) => match self.tabs.iter_mut().find(|w| w.id == Some(id)) {
                Some(w) => w,
                None => return,
            },
        };
        let snap = w.snapshot();
        let had = w.states.editors.has_draft();
        let editors = matches!(msg, Msg::Editors(_));
        let page = w.states.update(&mut self.app, msg, &snap, &w.env);
        let draft = w.states.editors.has_draft();
        // A page message may have saved a setting.
        self.reload_config();
        if (editors || page == self.shown().page) && (tab == self.active || !page.of_folder()) {
            self.build();
        }
        if had != draft {
            self.post_tabs();
        }
    }

    fn feed(&mut self, tab: Option<TabId>, feed: Feed) {
        match feed {
            Feed::Activity(a) => {
                if let Some(w) = self.of(tab) {
                    w.env.activity = Some(a);
                }
            }
            Feed::Op(e) => {
                let runs = e.state == RunState::Running;
                if let Some(w) = self.of(tab) {
                    w.env.operation = Some(e);
                }
                if let Some(id) = tab {
                    self.operation(id, runs);
                }
            }
            Feed::Update(s) => {
                for w in self.tabs.iter_mut().chain([&mut self.home]) {
                    w.env.update = Some(s.clone());
                }
                return self.build();
            }
            Feed::Skills(_) => {}
        }
        self.build_if(tab);
    }

    fn operation(&mut self, id: TabId, runs: bool) {
        let changed = if runs { self.operations.insert(id) } else { self.operations.remove(&id) };
        if !changed {
            return;
        }
        let any = !self.operations.is_empty();
        for w in self.tabs.iter_mut().chain([&mut self.home]) {
            w.env.operations_running = any;
        }
        self.post_tabs();
        if !self.shown().page.of_folder() {
            self.build();
        }
    }

    // The tabs.

    fn restore(&mut self, open: Option<PathBuf>) {
        let (saved, active) = self.home.env.config.session();
        let mut look_for = Vec::new();
        for t in saved {
            let id = self.add(t.root.clone(), PageId::parse(&t.page).unwrap_or(PageId::Assess));
            look_for.push((id, t.root));
        }
        let first = look_for.get(active).map(|(id, _)| *id);
        self.post_tabs();
        // The others are read when they are shown; until then, only say which are gone.
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            for (id, root) in look_for {
                if let Err(e) = check_root(&root) {
                    Post { tx: tx.clone(), tab: Some(id) }.send(Cmd::Missing(e));
                }
            }
        });
        match (open, first) {
            (Some(root), first) => {
                self.fallback = first;
                self.locate(root, None);
            }
            (None, Some(id)) => self.activate(id),
            (None, None) => {}
        }
    }

    /// Look at a folder on a thread: one on a sleeping disk or a lost share can take long.
    fn locate(&mut self, asked: PathBuf, page: Option<PageId>) {
        (self.post)(Out::Opening);
        let post = Post { tx: self.tx.clone(), tab: None };
        std::thread::spawn(move || {
            let found = check_root(&asked);
            post.send(Cmd::Located { asked, page, found });
        });
    }

    fn located(&mut self, asked: &Path, page: Option<PageId>, found: Result<PathBuf, CoreError>) {
        let node = self.node.take_if(|n| n.0 == asked).map(|n| n.1);
        match found {
            Ok(root) => {
                self.fallback = None;
                let id = match self.tabs.iter().find(|w| w.root == root).and_then(|w| w.id) {
                    Some(id) => id,
                    None => {
                        let page = page.unwrap_or_else(|| self.first_page());
                        self.add(root.clone(), page)
                    }
                };
                self.closed.retain(|t| t.root != root);
                let _ = Config::update(|c| c.remember_root(&root));
                self.reload_config();
                self.post_recent();
                (self.post)(Out::Opened);
                self.point_at(id, node);
                self.activate(id);
                // Also when an open editor kept the tab in the background.
                let _ = self.save_session();
                self.post_tabs();
            }
            Err(e) => {
                let message = workspace::problem(&e);
                hv_core::log::warn(format!("open {}: {e}", hv_core::paths::shown(asked)));
                if let Some(id) = self.fallback.take() {
                    self.activate(id);
                } else if self.active.is_none() {
                    self.home.failed = message.clone();
                    self.build();
                }
                (self.post)(Out::OpenFailed { message });
            }
        }
    }

    /// Select `node` in the Harness page of a tab. Not while its editor is open: the page stays.
    fn point_at(&mut self, id: TabId, node: Option<String>) {
        let (Some(node), Some(i)) = (node, self.at(id)) else { return };
        let w = &mut self.tabs[i];
        if w.states.editors.is_open() {
            return;
        }
        w.page = PageId::Harness;
        w.states.harness.look.pane_open = true;
        let snap = w.snapshot();
        w.states.update(&mut self.app, Msg::Harness(harness::Msg::Select(node.clone())), &snap, &w.env);
        w.states.update(&mut self.app, Msg::Detail(hv_core::view::detail::Msg::Select(node)), &snap, &w.env);
        if self.active == Some(id) {
            self.show();
        }
    }

    /// The page a new folder opens on: the one on screen, when it is one of a folder.
    fn first_page(&self) -> PageId {
        let page = self.shown().page;
        if self.active.is_none() || page.of_folder() { page } else { PageId::Assess }
    }

    fn add(&mut self, root: PathBuf, page: PageId) -> TabId {
        let id = TabId(self.next_id);
        self.next_id += 1;
        let mut env = Env::new(self.home.env.config.clone());
        env.update = self.home.env.update.clone();
        env.operations_running = self.home.env.operations_running;
        env.viewport = self.home.env.viewport;
        let mut w = Workspace::new(Some(id), root, page, env);
        if let Some(m) = self.metrics {
            measured(&mut w, &mut self.app, m);
        }
        w.states.harness.narrow = self.narrow;
        self.tabs.push(w);
        id
    }

    /// An editor or a toggle is open on screen: its dialog belongs to this folder.
    fn held(&self) -> bool {
        let held = self.shown().states.editors.is_open();
        if held {
            (self.post)(Out::Refused(tr("Save or close the open editor first. The folder stays the same until then.")));
        }
        held
    }

    fn activate(&mut self, id: TabId) {
        if self.active == Some(id) || self.at(id).is_none() || self.held() {
            return;
        }
        self.leave();
        self.enter(Some(id));
    }

    /// The folder on screen goes to the background.
    fn leave(&mut self) {
        self.clock += 1;
        let i = self.active.and_then(|id| self.at(id));
        let w = i.map_or(&mut self.home, |i| &mut self.tabs[i]);
        w.last_used = self.clock;
        w.states.harness.hovered.clear();
        // Its dialog is gone, so a plan that was never confirmed goes too.
        let snap = w.snapshot();
        w.states.update(&mut self.app, Msg::Operations(operations::Msg::ClosePlan), &snap, &w.env);
    }

    /// Put a folder, or none, on screen.
    fn enter(&mut self, tab: Option<TabId>) {
        self.active = tab;
        if let Some(w) = self.of(tab) {
            if tab.is_some() && !w.is_warm() {
                // What it could not be read for may be over.
                w.fails(None);
                w.stale = Stale::All;
            }
            let found = w.inventory.clone();
            self.app.skills.list(found);
        }
        self.start_scan();
        self.show();
        self.post_tabs();
        let _ = self.save_session();
        self.make_room();
    }

    fn close(&mut self, id: TabId, sure: bool) {
        let Some(i) = self.at(id) else { return };
        if self.active == Some(id) && self.held() {
            return;
        }
        let running = self.operations.contains(&id);
        let draft = self.tabs[i].states.editors.has_draft();
        if !sure && (running || draft) {
            let title = self.tabs[i].env.operation.as_ref().filter(|e| e.state == RunState::Running).map(|e| tr(&e.title));
            let name = self.names().swap_remove(i);
            let running = running.then(|| title.unwrap_or_else(|| tr("An operation")));
            return (self.post)(Out::AskClose { tab: id, name, running, draft });
        }
        let w = self.tabs.remove(i);
        self.closed.push(TabPrefs { root: w.root.clone(), page: w.page.as_str().into() });
        if self.closed.len() > MAX_CLOSED {
            self.closed.remove(0);
        }
        if self.active == Some(id) {
            let next = self.tabs.get(i).or(self.tabs.last()).and_then(|w| w.id);
            if next.is_none() {
                self.home.page = w.page;
                self.home.failed.clear();
            }
            self.enter(next);
        } else {
            self.post_tabs();
            let _ = self.save_session();
        }
        workspace::drop_later(w);
    }

    fn close_others(&mut self, keep: TabId, right: bool) {
        let Some(at) = self.at(keep) else { return };
        let from = if right { at + 1 } else { 0 };
        let ids: Vec<TabId> = self.tabs[from..].iter().filter_map(|w| w.id).filter(|id| *id != keep).collect();
        if self.active.is_some_and(|id| ids.contains(&id)) {
            // Not possible under an open editor, and it said so.
            self.activate(keep);
            if self.active != Some(keep) {
                return;
            }
        }
        let mut stay = 0;
        for id in ids {
            let draft = self.at(id).is_some_and(|i| self.tabs[i].states.editors.has_draft());
            if draft || self.operations.contains(&id) {
                stay += 1;
            } else {
                self.close(id, false);
            }
        }
        if stay > 0 {
            (self.post)(Out::Refused(trf("Folders left open: {}. An operation runs there, or an edit is not saved.", &[&stay])));
        }
    }

    /// The menu of `target` as things are now.
    fn actions(&self, target: &Target) -> Vec<Entry> {
        let w = self.shown();
        actions::menu(
            target,
            &Facts {
                tabs: &self.list(),
                active: self.active,
                can_reopen: !self.closed.is_empty(),
                page: w.page,
                snap: &w.snapshot(),
                states: &w.states,
                skills: &self.app.skills,
                env: &w.env,
            },
        )
    }

    /// Suspend the folders beyond the ones used last.
    fn make_room(&mut self) {
        let warm: Vec<usize> = (0..self.tabs.len()).filter(|i| self.tabs[*i].id != self.active && self.tabs[*i].is_warm()).collect();
        let what: Vec<(u64, bool)> = warm
            .iter()
            .map(|i| &self.tabs[*i])
            .map(|w| (w.last_used, w.is_pinned() || w.id.is_some_and(|id| self.operations.contains(&id))))
            .collect();
        for n in workspace::to_suspend(&what, WARM) {
            self.tabs[warm[n]].suspend();
        }
    }

    fn names(&self) -> Vec<String> {
        tabs::names(&self.tabs.iter().map(|w| w.root.clone()).collect::<Vec<_>>())
    }

    /// The open folders as the strip shows them.
    fn list(&self) -> Vec<Tab> {
        self.tabs
            .iter()
            .zip(self.names())
            .filter_map(|(w, name)| {
                let id = w.id?;
                Some(Tab {
                    id,
                    name,
                    path: hv_core::paths::shown(&w.root),
                    changed: w.changed && self.active != Some(id),
                    busy: (w.scanning && w.fresh) || (self.active == Some(id) && !w.is_warm() && w.failed.is_empty()),
                    running: self.operations.contains(&id),
                    draft: w.states.editors.has_draft(),
                    failed: w.failed.clone(),
                    missing: w.missing,
                    has_plan: w.has_plan,
                })
            })
            .collect()
    }

    fn post_tabs(&self) {
        (self.post)(Out::Tabs { tabs: self.list(), active: self.active });
    }

    fn post_recent(&self) {
        (self.post)(Out::Recent(self.home.env.config.recent_roots.clone()));
    }

    fn save_session(&mut self) -> Result<(), String> {
        let list = self.tabs.iter().map(|w| TabPrefs { root: w.root.clone(), page: w.page.as_str().into() }).collect();
        let active = self.active.and_then(|id| self.at(id)).unwrap_or(0);
        let saved = Config::update(|c| c.set_session(list, active)).map(|_| ()).map_err(|e| e.to_string());
        if let Err(e) = &saved {
            hv_core::log::warn(format!("save the open folders: {e}"));
        }
        self.reload_config();
        saved
    }

    // Scans.

    /// Files changed (empty: everything). Only the folder on screen is scanned for it.
    fn changed(&mut self, tab: Option<TabId>, paths: Vec<PathBuf>) {
        let Some(w) = self.of(tab).filter(|w| w.id.is_some()) else { return };
        w.stale.add(paths);
        let news = !std::mem::replace(&mut w.changed, true);
        if tab == self.active {
            self.scan_shown();
        } else if news {
            self.post_tabs();
        }
    }

    /// Bring the folder on screen up to date, and say so when it starts from nothing.
    fn scan_shown(&mut self) {
        if self.start_scan() && self.shown().fresh {
            self.post_tabs();
        }
    }

    /// Start the scan the folder on screen needs, if it needs one and one more may run. Off screen
    /// a change waits; a folder never read does not.
    fn start_scan(&mut self) -> bool {
        let (on_screen, free) = (self.on_screen, self.scans < MAX_SCANS);
        let Some(id) = self.active else { return false };
        let Some(w) = self.of(Some(id)).filter(|w| free && (on_screen || !w.is_warm())) else { return false };
        let Some(scan) = w.next_scan() else { return false };
        let root = w.root.clone();
        self.scans += 1;
        self.counters.rebuilds.fetch_add(1, Ordering::Relaxed);
        let post = Post { tx: self.tx.clone(), tab: Some(id) };
        let gate = self.gate.clone();
        let started = std::thread::Builder::new().name("hv-scan".into()).spawn(move || {
            let done = scan.run(post.clone());
            if let Some(g) = gate {
                g(&root);
            }
            post.send(Cmd::Scanned(Box::new(done)));
        });
        if let Err(e) = started {
            let failed = Scanned { service: None, opened: true, watcher: None, has_plan: false, error: Some(CoreError::Failed(e.to_string())) };
            Post { tx: self.tx.clone(), tab: Some(id) }.send(Cmd::Scanned(Box::new(failed)));
        }
        true
    }

    fn scanned(&mut self, tab: Option<TabId>, done: Scanned) {
        self.scans = self.scans.saturating_sub(1);
        if let Some(e) = &done.error {
            hv_core::log::warn(format!("scan: {e}"));
        }
        match self.of(tab) {
            Some(w) => {
                w.scanned(done);
                self.build_if(tab);
                self.post_tabs();
            }
            None => workspace::drop_later(done),
        }
        self.scan_shown();
        self.make_room();
    }

    // Views.

    fn post_status(&mut self) {
        let w = self.shown();
        let v = status::view(&status::Facts {
            snap: w.snap.as_deref().filter(|_| w.failed.is_empty()),
            reading: w.scanning,
            read_at: w.read_at.as_ref().filter(|_| w.failed.is_empty()),
            page: w.page,
            env: &w.env,
        });
        if self.status.as_ref() != Some(&v) {
            self.status = Some(v.clone());
            (self.post)(Out::Status(Box::new(v)));
        }
    }

    fn build_if(&mut self, tab: Option<TabId>) {
        if tab == self.active {
            self.build();
        }
    }

    /// After a pan or zoom: only the graph of the page on screen changes (its visible node set),
    /// so only that view is built. The detail and editors panes beside it stay as they are.
    fn build_canvas(&mut self) {
        let w = self.shown();
        let Some(snap) = &w.snap else { return };
        let view = match w.page {
            PageId::Harness => Built::Harness(harness::Page::build(snap, &w.states.harness, &w.env)),
            PageId::Maps => Built::Maps(maps::Page::build(snap, &w.states.maps, &w.env)),
            _ => return,
        };
        self.post_built(vec![view]);
    }

    /// Build the page on screen and hand it to the UI. Only the current page is ever built.
    fn build(&mut self) {
        let views = self.views();
        self.post_built(views);
    }

    fn views(&self) -> Vec<Built> {
        let w = self.shown();
        let mut views = w.states.show(&self.app, w.page, w.snap.as_deref(), w.placeholder(), &w.env);
        // An open editor holds its folder on screen, so it is seen, and seen to close, on any page.
        if w.id.is_some() && !views.iter().any(|v| matches!(v, Built::Editors(_))) {
            views.push(Built::Editors(editors::Page::build(&w.snapshot(), &w.states.editors, &w.env)));
        }
        views
    }

    /// The canvas shows what a graph view was made for: when that is its fitted view and not the
    /// one asked for (`harness::View::viewport`), the next build starts from there.
    fn remember_viewport(&mut self, views: &[Built]) {
        let made_for = views.iter().find_map(|v| match v {
            Built::Harness(h) => Some(h.viewport),
            Built::Maps(m) => Some(m.viewport),
            _ => None,
        });
        if let (Some(vp), Some(w)) = (made_for.filter(|vp| vp.width > 0.0), self.of(self.active)) {
            w.env.viewport = vp;
        }
    }

    fn post_built(&mut self, views: Vec<Built>) {
        self.remember_viewport(&views);
        self.generation += 1;
        self.counters.builds.fetch_add(1, Ordering::Relaxed);
        (self.post)(Out::Built { tab: self.active, generation: self.generation, views });
    }

    /// Hand the window to the active tab: its page, and every other page of a folder blank, so a
    /// page opened next never shows a moment of the folder before.
    fn show(&mut self) {
        let page = self.shown().page;
        let mut views: Vec<Built> =
            PageId::ALL.into_iter().filter(|p| p.of_folder() && *p != page).flat_map(|p| placeholder(p, Placeholder::Loading)).collect();
        views.extend(self.views());
        self.remember_viewport(&views);
        self.generation += 1;
        self.counters.builds.fetch_add(1, Ordering::Relaxed);
        let w = self.shown();
        (self.post)(Out::Activated(Box::new(Activated {
            tab: self.active,
            page,
            generation: self.generation,
            views,
            harness: w.states.harness.look,
            maps: w.states.maps.look,
            selected: w.states.harness.selected.clone(),
            node: w.states.detail.node.clone(),
        })));
    }
}

/// Tell both graph pages of a folder how wide the font is.
fn measured(w: &mut Workspace, app: &mut AppStates, m: Metrics) {
    let snap = w.snapshot();
    w.states.update(app, Msg::Harness(harness::Msg::Metrics(m)), &snap, &w.env);
    w.states.update(app, Msg::Maps(maps::Msg::Metrics(m)), &snap, &w.env);
}

#[cfg(test)]
mod tests {
    use super::*;
    use hv_core::testkit::Sandbox;
    use hv_core::view::assess;
    use std::time::{Duration, Instant};

    fn tell(w: &Worker, cmd: Cmd) {
        w.tx.send(Mail { tab: None, cmd }).unwrap();
    }

    fn views(rx: &Receiver<Out>, within: Duration) -> Vec<Built> {
        let end = Instant::now() + within;
        let mut out = Vec::new();
        while let Ok(o) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            out.extend(shown(o));
        }
        out
    }

    fn shown(o: Out) -> Vec<Built> {
        match o {
            Out::Built { views, .. } => views,
            Out::Activated(a) => a.views,
            _ => Vec::new(),
        }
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
            if last_assess(&shown(o)).is_some_and(|a| pred(&a)) {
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

        tell(&w, Cmd::Open(root.clone()));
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
        tell(&w, Cmd::SetOnScreen(false));
        std::thread::sleep(Duration::from_millis(100));
        let (r0, b0) = (w.counters.rebuilds.load(Ordering::Relaxed), w.counters.builds.load(Ordering::Relaxed));
        std::fs::write(root.join("docs/tasks/active/TASK-01.md"), "---\nid: TASK-01\nstatus: Pending\n---\n# Task\n").unwrap();
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(w.counters.rebuilds.load(Ordering::Relaxed), r0, "a rebuild ran while off screen");
        assert_eq!(w.counters.builds.load(Ordering::Relaxed), b0, "a view was built while off screen");
        let _ = views(&orx, Duration::from_millis(10));

        // Back on screen: exactly one catch-up.
        tell(&w, Cmd::SetOnScreen(true));
        let caught = wait_for(&orx, Duration::from_secs(5), |a| !a.findings.iter().any(|f| f.rubric == "BRD-02"));
        assert!(caught.is_some(), "the change made off screen was not picked up on return");
        assert_eq!(w.counters.rebuilds.load(Ordering::Relaxed), r0 + 1, "more than one catch-up rebuild");

        // Live language switch: the next build is in Japanese.
        tell(&w, Cmd::SetLanguage("ja".into()));
        let ja = wait_for(&orx, Duration::from_secs(5), |a| a.categories.iter().any(|c| c.name == "Safety" && c.label != "Safety"));
        assert!(ja.is_some(), "the language switch did not rebuild the page in Japanese");
        i18n::set_language("en");
        drop(w);
    }

    /// The status bar is told when something it says has changed, and not after every message.
    #[test]
    fn the_status_bar_is_told_only_of_changes() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let (otx, orx) = mpsc::channel();
        let w = Worker::spawn(Config::default(), true, move |o| {
            let _ = otx.send(o);
        });
        let on = std::cell::Cell::new(None);
        let told = |ms| {
            let end = Instant::now() + Duration::from_millis(ms);
            let mut out = Vec::new();
            while let Ok(o) = orx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                match o {
                    Out::Status(v) => out.push(v),
                    Out::Tabs { active, .. } => on.set(active),
                    _ => {}
                }
            }
            out
        };
        tell(&w, Cmd::Open(root));
        let first = told(2500);
        assert!(first.last().is_some_and(|v| !v.read.text.is_empty()), "nothing says when the folder was read");
        assert!(first.windows(2).all(|p| p[0] != p[1]));
        for _ in 0..5 {
            tell(&w, Cmd::SetOnScreen(true));
        }
        assert_eq!(told(500).len(), 0, "told again of the same");
        for page in [PageId::Assess, PageId::Maps] {
            w.tx.send(Mail { tab: on.get(), cmd: Cmd::SetPage(page) }).unwrap();
        }
        assert!(!told(500).is_empty(), "another page says something else");
        drop(w);
    }

    /// The prompt is written from the folder it was asked in, in the language of prompts and not of
    /// the window, and a folder that was closed gets none.
    #[test]
    fn a_prompt_is_written_from_the_folder_it_was_asked_in() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let (otx, orx) = mpsc::channel();
        let w = Worker::spawn(Config::default(), true, move |o| {
            let _ = otx.send(o);
        });
        tell(&w, Cmd::Open(root));
        let mut findings = Vec::new();
        assert!(orx.iter().any(|o| last_assess(&shown(o)).is_some_and(|a| {
            findings = a.findings;
            a.status == assess::Status::Normal
        })));
        let ask = |tab: Option<TabId>, what: assess::What| w.tx.send(Mail { tab, cmd: Cmd::CopyPrompt(what) }).unwrap();
        let answer = || loop {
            match orx.recv_timeout(Duration::from_secs(5)) {
                Ok(Out::Prompt(p)) => return p,
                Ok(_) => {}
                Err(e) => panic!("no prompt came: {e}"),
            }
        };
        let here = Some(TabId(1));
        ask(Some(TabId(9)), assess::What::All);
        ask(here, assess::What::One(findings[0].key.clone()));
        let p = answer();
        assert!(p.total == 1 && p.text.contains(&findings[0].rubric), "a closed folder answered, or another finding: {}", p.text);
        ask(here, assess::What::All);
        let en = answer();
        assert_eq!(en.total, findings.len());
        let set = assess::Msg::PromptLang("ja".into());
        w.tx.send(Mail { tab: here, cmd: Cmd::Page(Msg::Assess(set)) }).unwrap();
        ask(here, assess::What::All);
        let ja = answer();
        assert!(ja.total == en.total && ja.text != en.text, "the language of prompts changed nothing");
        assert_eq!(i18n::current(), "en");
        assert_eq!(Config::load().prompt_lang, "ja");
        drop(w);
    }

    /// A pan or zoom rebuilds the graph and nothing beside it.
    #[test]
    fn a_viewport_change_builds_only_the_graph() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        super::tabs_tests::settle(&root);
        let (otx, orx) = mpsc::channel();
        let w = Worker::spawn(Config::default(), true, move |o| {
            let _ = otx.send(o);
        });
        tell(&w, Cmd::SetPage(PageId::Harness));
        tell(&w, Cmd::Open(root));
        let end = Instant::now() + Duration::from_secs(10);
        let mut opened = false;
        while let Ok(o) = orx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            let views = shown(o);
            if views.iter().any(|b| matches!(b, Built::Harness(h) if h.status == hv_core::view::harness::Status::Normal)) {
                assert!(views.iter().any(|b| matches!(b, Built::Detail(_))), "a full build carries the detail pane");
                opened = true;
                break;
            }
        }
        assert!(opened, "the Harness page never showed the fixture");
        let _ = views(&orx, Duration::from_millis(200));
        let vp = hv_core::layout::Viewport { x: 0.0, y: 0.0, width: 300.0, height: 200.0, zoom: 1.0 };
        w.tx.send(Mail { tab: Some(TabId(1)), cmd: Cmd::Viewport(vp) }).unwrap();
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
        tell(&w, Cmd::Open(sb.dir.clone()));
        let end = Instant::now() + Duration::from_secs(5);
        let mut failed = None;
        while let Ok(o) = orx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if let Out::OpenFailed { message } = o {
                failed = Some(message);
                break;
            }
        }
        let msg = failed.expect("opening a folder with no .claude/ did not fail");
        assert!(msg.contains(".claude/"), "{msg}");
    }
}

#[cfg(test)]
#[path = "worker_tabs_tests.rs"]
mod tabs_tests;
