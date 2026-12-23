//! Several folders in one worker (ADR 0012): nothing of one is shown in, or written to, another.
//! The worker's loop runs in the test's own thread, so each test says exactly what has arrived
//! when; scans, watchers and operations run on their real threads.

use super::*;
use crate::jobs;
use hv_core::activity;
use hv_core::ops::{self, Catalog};
use hv_core::testkit::Sandbox;
use hv_core::view::{compare, editors, operations};
use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_secs(20);

/// Folders whose finished scans are kept back.
#[derive(Default)]
struct Hold(Mutex<HashSet<PathBuf>>, Condvar);

impl Hold {
    fn keep(&self, root: &Path) {
        self.0.lock().unwrap().insert(root.to_path_buf());
    }
    fn free(&self, root: &Path) {
        self.0.lock().unwrap().remove(root);
        self.1.notify_all();
    }
    fn wait(&self, root: &Path) {
        let mut held = self.0.lock().unwrap();
        while held.contains(root) {
            held = self.1.wait(held).unwrap();
        }
    }
}

/// The worker with the window it draws in: which tab that shows, and every view it was given.
struct Bench {
    l: Loop<Box<dyn Fn(Out)>>,
    mail: Receiver<Mail>,
    out: Receiver<Out>,
    hold: Arc<Hold>,
    tabs: Vec<Tab>,
    shown: Option<TabId>,
    /// The active tab as the strip has it.
    listed: Option<TabId>,
    page: Vec<Built>,
    last: Option<Box<Activated>>,
    asked: Option<(TabId, Option<String>, bool)>,
    refused: usize,
    /// The last menu and the last action answered.
    menu: Option<Vec<Entry>>,
    act: Option<Entry>,
    saved: Option<Result<(), String>>,
    /// Text that marks each folder's own content.
    marks: Vec<(PathBuf, String)>,
}

impl Bench {
    fn new() -> Bench {
        let (tx, mail) = mpsc::channel();
        let (otx, out) = mpsc::channel();
        let hold = Arc::new(Hold::default());
        let h = hold.clone();
        let gate: Gate = Arc::new(move |root| h.wait(root));
        let post: Box<dyn Fn(Out)> = Box::new(move |o| {
            let _ = otx.send(o);
        });
        let mut l = Loop::new(tx, Config::load(), true, Arc::new(Counters::default()), Some(gate), post);
        l.start();
        let (tabs, page, marks) = (Vec::new(), Vec::new(), Vec::new());
        Bench { l, mail, out, hold, tabs, shown: None, listed: None, page, last: None, asked: None, refused: 0, menu: None, act: None, saved: None, marks }
    }

    /// Hand one mail to the worker, then show what it answers as the window does (app.rs).
    fn give(&mut self, mail: Mail) {
        assert!(self.l.handle(mail));
        while let Ok(o) = self.out.try_recv() {
            match o {
                Out::Built { tab, views, .. } if tab == self.shown => self.show(views),
                Out::Built { .. } => {}
                Out::Activated(mut a) => {
                    self.shown = a.tab;
                    self.show(std::mem::take(&mut a.views));
                    self.last = Some(a);
                }
                Out::Tabs { tabs, active } => {
                    self.tabs = tabs;
                    self.listed = active;
                }
                Out::AskClose { tab, running, draft, .. } => self.asked = Some((tab, running, draft)),
                Out::Refused(_) => self.refused += 1,
                Out::Menu { entries, .. } => self.menu = Some(entries),
                Out::Act { entry, .. } => self.act = Some(entry),
                Out::Saved(done) => self.saved = Some(done),
                _ => {}
            }
        }
        assert_eq!((self.shown, self.listed), (self.l.active, self.l.active), "the window, the strip and the worker disagree");
    }

    /// Every view the window takes is checked: it may hold nothing of a folder not on screen.
    fn show(&mut self, views: Vec<Built>) {
        let root = self.root(self.shown);
        let text = format!("{views:?}");
        for (other, mark) in self.marks.iter().filter(|(r, _)| Some(r) != root.as_ref()) {
            assert!(!text.contains(mark.as_str()), "{} is on screen in the tab of {root:?}", other.display());
        }
        self.page = views;
    }

    fn root(&self, tab: Option<TabId>) -> Option<PathBuf> {
        Some(self.l.tabs[self.l.at(tab?)?].root.clone())
    }

    fn cmd(&mut self, tab: Option<TabId>, cmd: Cmd) {
        self.give(Mail { tab, cmd });
    }

    fn editors(&mut self, tab: TabId, m: editors::Msg) {
        self.cmd(Some(tab), Cmd::Page(Msg::Editors(m)));
    }

    /// Answer what arrives until `done`.
    fn until(&mut self, what: &str, done: impl Fn(&Bench) -> bool) {
        let end = Instant::now() + LONG;
        while !done(self) {
            let left = end.saturating_duration_since(Instant::now());
            match self.mail.recv_timeout(left) {
                Ok(m) => self.give(m),
                Err(_) => panic!("never happened: {what}"),
            }
        }
    }

    /// Answer what arrives for this long.
    fn during(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while let Ok(m) = self.mail.recv_timeout(end.saturating_duration_since(Instant::now())) {
            self.give(m);
        }
    }

    fn ws(&self, tab: TabId) -> &Workspace {
        &self.l.tabs[self.l.at(tab).expect("the tab is open")]
    }

    fn tab(&self, id: TabId) -> &Tab {
        self.tabs.iter().find(|t| t.id == id).expect("the tab is in the strip")
    }

    /// Open a folder and wait for its tab, not for its scan.
    fn open(&mut self, root: &Path) -> TabId {
        let real = root.canonicalize().unwrap();
        self.cmd(None, Cmd::Open(root.to_path_buf()));
        self.until("the tab opens", |b| b.l.tabs.iter().any(|w| w.root == real));
        self.l.tabs.iter().find(|w| w.root == real).unwrap().id.unwrap()
    }

    fn open_read(&mut self, root: &Path) -> TabId {
        let id = self.open(root);
        self.until("the folder is read", |b| b.ws(id).snap.is_some());
        id
    }

    fn scans(&self) -> u64 {
        self.l.counters.rebuilds.load(Ordering::Relaxed)
    }

    fn on_screen(&self, mark: &str) -> bool {
        format!("{:?}", self.page).contains(mark)
    }
}

/// A copy of the fixture named `name`, with a seat only it has: `<name>-seat`.
fn folder(sb: &Sandbox, b: &mut Bench, name: &str) -> PathBuf {
    let made = sb.repo("fixture");
    let root = sb.dir.join("repos").join(name);
    std::fs::rename(&made, &root).unwrap();
    let mark = format!("{name}-seat");
    std::fs::write(root.join(format!(".claude/agents/{mark}.md")), format!("---\nname: {mark}\ndescription: x\n---\nx\n")).unwrap();
    // The same in every folder.
    std::fs::write(root.join(".claude/rules/shared.md"), "# Shared\n").unwrap();
    let root = root.canonicalize().unwrap();
    settle(&root);
    b.marks.push((root.clone(), mark));
    root
}

/// Read a folder that was just written once: Windows reports the first read of new directories as a
/// change of them.
pub fn settle(root: &Path) {
    hv_core::snapshot::SnapshotService::open(root).unwrap();
}

fn agents_md(root: &Path) -> String {
    std::fs::read_to_string(root.join("AGENTS.md")).unwrap()
}

/// The node of the root instruction file.
fn instruction_node(b: &Bench, id: TabId) -> String {
    let snap = b.ws(id).snap.clone().unwrap();
    snap.model.nodes.iter().find(|n| n.file.as_deref() == Some("AGENTS.md")).expect("AGENTS.md is a node").id.clone()
}

#[test]
fn switching_quickly_while_both_folders_are_read_shows_only_the_active_one() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    b.cmd(None, Cmd::SetPage(PageId::Harness));
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    b.hold.keep(&ra);
    b.hold.keep(&rb);
    let one = b.open(&ra);
    let two = b.open(&rb);
    for i in 0..40 {
        let tab = if i % 2 == 0 { one } else { two };
        b.cmd(None, Cmd::Activate(tab));
        b.cmd(Some(tab), Cmd::Reload);
        if i == 11 {
            b.hold.free(&rb);
        }
        if i == 25 {
            b.hold.free(&ra);
        }
        b.during(Duration::from_millis(if i > 8 { 15 } else { 0 }));
    }
    b.until("both are read", |b| [one, two].iter().all(|t| b.ws(*t).snap.is_some() && !b.ws(*t).scanning) && b.l.scans == 0);
    assert_eq!(b.shown, Some(two));
    assert!(b.on_screen("beta-seat"));
    b.cmd(None, Cmd::Activate(one));
    assert!(b.on_screen("alpha-seat"), "the folder kept in memory was not there at once");
    assert!(b.l.scans <= MAX_SCANS);
}

#[test]
fn a_late_scan_is_kept_for_its_own_tab_and_dropped_when_that_is_closed() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    b.cmd(None, Cmd::SetPage(PageId::Harness));
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let two = b.open_read(&rb);
    b.hold.keep(&ra);
    let one = b.open(&ra);
    b.cmd(None, Cmd::Activate(two));
    b.hold.free(&ra);
    b.until("the late scan arrives", |b| b.ws(one).snap.is_some());
    assert!(b.on_screen("beta-seat") && b.shown == Some(two));
    // Its result was not thrown away: shown at once, without a second scan.
    let n = b.scans();
    b.cmd(None, Cmd::Activate(one));
    assert!(b.on_screen("alpha-seat"));
    assert_eq!(b.scans(), n);

    // The same for a tab closed meanwhile: its scan finds nobody, also when the folder has a new tab.
    b.hold.keep(&ra);
    b.cmd(Some(one), Cmd::Reload);
    b.cmd(None, Cmd::Close { tab: one, sure: false });
    assert_eq!(b.shown, Some(two));
    b.hold.free(&ra);
    let again = b.open(&ra);
    assert_ne!(again, one, "a tab id was used twice");
    b.until("every scan is back", |b| b.l.scans == 0);
    assert_eq!(b.l.tabs.len(), 2);
    b.cmd(Some(one), Cmd::FsChanged(Vec::new()));
    assert_eq!(b.l.scans, 0, "a change reported for the closed tab reached the new one");
}

fn progress(run: u64, state: RunState, line: &str) -> ops::Event {
    ops::Event {
        run,
        id: "x".into(),
        title: "Harness graph".into(),
        state,
        lines: vec![line.into()],
        dropped: 0,
        code: None,
        elapsed_ms: 1,
        message: String::new(),
    }
}

#[test]
fn a_late_job_or_feed_reaches_only_its_own_tab() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    let two = b.open_read(&rb);
    let builds = |b: &Bench| b.l.counters.builds.load(Ordering::Relaxed);
    for page in [PageId::Operations, PageId::Activity] {
        b.cmd(Some(two), Cmd::SetPage(page));
        let n = builds(&b);
        b.cmd(Some(one), Cmd::Feed(Feed::Op(progress(1, RunState::Running, "alpha-seat runs"))));
        let snap = activity::Snapshot { root: ra.clone(), ..Default::default() };
        b.cmd(Some(one), Cmd::Feed(Feed::Activity(Arc::new(snap))));
        assert_eq!(builds(&b), n, "a feed of a folder in the background drew the page");
    }
    assert!(b.ws(two).env.operation.is_none() && b.ws(two).env.activity.is_none());
    assert!(b.ws(one).env.operation.is_some() && b.ws(one).env.activity.is_some());
    assert!(b.tab(one).running && !b.tab(two).running);
    // The skills found in one folder are not listed in the other, and are there on return.
    b.cmd(Some(two), Cmd::SetPage(PageId::Skills));
    let target = hv_core::skills::Target {
        tool: hv_core::skills::Tool::ClaudeCode,
        scope: hv_core::skills::Scope::Project,
        skill: "alpha-seat".into(),
        path: ra.join("alpha-seat"),
    };
    let found = hv_core::skills::Inventory { targets: vec![target], ..Default::default() };
    b.cmd(Some(one), Cmd::Page(Msg::Skills(skills::Msg::Detected(found))));
    b.cmd(Some(two), Cmd::Page(Msg::Skills(skills::Msg::CancelPlan)));
    assert!(!b.on_screen("alpha-seat"));
    b.cmd(None, Cmd::Activate(one));
    b.cmd(Some(one), Cmd::SetPage(PageId::Skills));
    assert!(b.on_screen("alpha-seat"));
}

#[test]
fn an_edit_begun_in_one_folder_is_saved_there_when_another_is_on_screen() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    b.cmd(None, Cmd::SetPage(PageId::Harness));
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    let two = b.open_read(&rb);
    let before = agents_md(&rb);
    assert_eq!(agents_md(&ra), before, "the two folders start with the same file");
    // What a click just after the click on the other tab sends: it still speaks for alpha.
    let node = instruction_node(&b, one);
    b.editors(one, editors::Msg::OpenInstruction(node));
    b.editors(one, editors::Msg::InstructionText(format!("{before}\nOnly in alpha.\n")));
    assert_eq!(b.shown, Some(two));
    b.editors(one, editors::Msg::Save);
    assert!(agents_md(&ra).contains("Only in alpha."), "the edit was not saved in its own folder");
    assert_eq!(agents_md(&rb), before, "the edit was written into the folder on screen");

    // A toggle asked for in alpha and confirmed there.
    let rule = {
        let snap = b.ws(one).snap.clone().unwrap();
        let n = snap.model.nodes.iter().find(|n| n.file.as_deref() == Some(".claude/rules/shared.md")).unwrap();
        (n.id.clone(), n.file.clone().unwrap())
    };
    b.editors(one, editors::Msg::Toggle(rule.0));
    b.editors(one, editors::Msg::ToggleReason("test".into()));
    b.editors(one, editors::Msg::ToggleConfirm(String::new()));
    assert!(!ra.join(&rule.1).exists() && rb.join(&rule.1).exists(), "the toggle moved {} in the wrong folder", rule.1);

    // Closed between the two: nothing is written anywhere.
    let node = instruction_node(&b, two);
    let kept = agents_md(&ra);
    b.editors(two, editors::Msg::OpenInstruction(node));
    b.editors(two, editors::Msg::InstructionText("lost".into()));
    let i = b.l.at(two).unwrap();
    b.l.tabs.remove(i);
    b.editors(two, editors::Msg::Save);
    assert_eq!((agents_md(&ra), agents_md(&rb)), (kept, before));
}

#[test]
fn the_folder_does_not_change_under_an_open_editor() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let rc = folder(&sb, &mut b, "gamma");
    let two = b.open_read(&rb);
    let one = b.open_read(&ra);
    let node = instruction_node(&b, one);
    b.editors(one, editors::Msg::OpenInstruction(node));
    b.cmd(None, Cmd::Activate(two));
    b.cmd(None, Cmd::Close { tab: one, sure: true });
    assert_eq!((b.shown, b.refused, b.l.tabs.len()), (Some(one), 2, 2));
    // A folder found meanwhile gets its tab, in the background.
    b.open(&rc);
    assert_eq!((b.shown, b.tabs.len()), (Some(one), 3));
    b.editors(one, editors::Msg::Close);
    b.cmd(None, Cmd::Activate(two));
    assert_eq!(b.shown, Some(two));
}

/// A real operation, confirmed in one folder and running when another is on screen.
#[test]
fn an_operation_runs_in_the_folder_it_was_confirmed_in() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    let native = Catalog::embedded().operations.iter().find(|o| o.kind == ops::Kind::Native).expect("a native operation").id.clone();
    b.cmd(Some(one), Cmd::SetPage(PageId::Operations));
    b.cmd(Some(one), Cmd::Page(Msg::Operations(operations::Msg::Prepare(native))));
    let plan = b.page.iter().find_map(|v| match v {
        Built::Operations(o) => o.plan_ref.clone(),
        _ => None,
    });
    let plan = plan.expect("the operation has a plan");
    let two = b.open_read(&rb);
    let typed = plan.phrase.clone();
    let graph = ".claude/state/harness-graph.json";
    assert!(!ra.join(graph).exists() && !rb.join(graph).exists());
    jobs::ops::start(Post { tx: b.l.tx.clone(), tab: Some(one) }, plan, typed);
    b.until("the operation ends", |b| b.ws(one).env.operation.as_ref().is_some_and(|e| e.state != RunState::Running));
    assert_eq!(b.ws(one).env.operation.as_ref().unwrap().state, RunState::Succeeded);
    assert!(ra.join(graph).exists() && !rb.join(graph).exists(), "the operation wrote into the wrong folder");
    assert!(b.ws(two).env.operation.is_none());
    assert!(!b.tab(one).running, "the running mark stayed");
}

#[test]
fn closing_a_tab_with_a_running_operation_asks_first() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    let two = b.open_read(&rb);
    // Confirmed, and not yet heard of again: this already counts as running.
    b.cmd(Some(one), Cmd::Operation(true));
    b.cmd(None, Cmd::Close { tab: one, sure: false });
    assert!(matches!(&b.asked, Some((t, Some(_), false)) if *t == one), "{:?}", b.asked);
    b.cmd(Some(one), Cmd::Feed(Feed::Op(progress(7, RunState::Running, "x"))));
    b.asked = None;
    b.cmd(None, Cmd::Close { tab: one, sure: false });
    assert_eq!(b.asked.take(), Some((one, Some("Harness graph".to_string()), false)));
    assert_eq!(b.l.tabs.len(), 2, "the tab went without an answer");
    b.cmd(None, Cmd::Close { tab: one, sure: true });
    assert_eq!(b.l.tabs.len(), 1);
    // It may take a moment to stop: until then nothing replaces the app or a skill.
    assert!(b.ws(two).env.operations_running);
    b.cmd(Some(one), Cmd::Feed(Feed::Op(progress(7, RunState::Cancelled, "alpha-seat"))));
    assert!(!b.ws(two).env.operations_running && b.ws(two).env.operation.is_none());
    // A finished one does not ask.
    b.cmd(Some(two), Cmd::Feed(Feed::Op(progress(8, RunState::Succeeded, "x"))));
    b.cmd(None, Cmd::Close { tab: two, sure: false });
    assert!(b.asked.is_none() && b.l.tabs.is_empty() && b.shown.is_none());
}

#[test]
fn a_change_in_the_background_marks_the_tab_and_scans_nothing() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    b.cmd(None, Cmd::SetPage(PageId::Harness));
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    let two = b.open_read(&rb);
    b.during(Duration::from_millis(500));
    assert!(!b.tab(one).changed && !b.tab(two).changed);
    let n = b.scans();
    std::fs::write(ra.join(".claude/agents/alpha-new.md"), "---\nname: alpha-new\ndescription: x\n---\nx\n").unwrap();
    b.until("the tab is marked", |b| b.tab(one).changed);
    b.during(Duration::from_millis(600));
    assert_eq!(b.scans(), n, "a folder in the background was scanned");
    // Shown: what was there at once, the change right after, for one scan.
    b.hold.keep(&ra);
    b.cmd(None, Cmd::Activate(one));
    assert!(b.on_screen("alpha-seat") && !b.on_screen("alpha-new"));
    assert!(!b.tab(one).changed);
    b.hold.free(&ra);
    b.until("the change is on screen", |b| b.on_screen("alpha-new"));
    assert_eq!(b.scans(), n + 1);
}

#[test]
fn the_folders_come_back_after_a_restart_and_a_missing_one_says_so() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let roots = ["alpha", "beta", "gamma"].map(|n| folder(&sb, &mut b, n));
    let ids = roots.each_ref().map(|r| b.open_read(r));
    b.cmd(Some(ids[2]), Cmd::SetPage(PageId::Plan));
    b.cmd(None, Cmd::Move { tab: ids[2], to: 0 });
    b.cmd(None, Cmd::Activate(ids[1]));
    b.cmd(Some(ids[1]), Cmd::SetPage(PageId::Maps));
    drop(b);
    // The watcher of a closed run holds the folder on Windows for a moment.
    let away = sb.dir.join("alpha-away");
    let end = Instant::now() + LONG;
    while std::fs::rename(&roots[0], &away).is_err() {
        assert!(Instant::now() < end, "the folder stayed in use");
        std::thread::sleep(Duration::from_millis(50));
    }

    let mut b = Bench::new();
    b.cmd(None, Cmd::Restore { open: None });
    let order: Vec<_> = b.l.tabs.iter().map(|w| (w.root.clone(), w.page)).collect();
    assert_eq!(order, [(roots[2].clone(), PageId::Plan), (roots[0].clone(), PageId::Assess), (roots[1].clone(), PageId::Maps)]);
    let (gamma, alpha, beta) = (b.tabs[0].id, b.tabs[1].id, b.tabs[2].id);
    assert_eq!(b.shown, Some(beta));
    b.until("the active one is read", |b| b.ws(beta).snap.is_some());
    b.until("the missing one says so", |b| !b.tab(alpha).failed.is_empty());
    assert_eq!(b.scans(), 1, "a folder in the background was read at the start");
    assert!(b.tab(gamma).failed.is_empty() && !b.tab(gamma).changed);

    // Shown, it is tried once and stays an error; then the folder returns and is tried again.
    b.cmd(None, Cmd::Activate(alpha));
    b.until("the error is on screen", |b| !b.ws(alpha).scanning);
    b.during(Duration::from_millis(100));
    assert!(!b.tab(alpha).failed.is_empty() && b.scans() == 2);
    std::fs::rename(&away, &roots[0]).unwrap();
    b.cmd(Some(alpha), Cmd::Reload);
    b.until("the folder is back", |b| b.ws(alpha).snap.is_some());
    assert!(b.tab(alpha).failed.is_empty());
    b.cmd(None, Cmd::Close { tab: alpha, sure: false });
    assert_eq!(Config::load().session().0.len(), 2);
    b.cmd(None, Cmd::Reopen);
    b.until("the closed tab is back", |b| b.l.tabs.len() == 3);
}

#[test]
fn a_folder_named_at_the_start_is_shown_instead_of_the_last_one() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    b.open_read(&ra);
    drop(b);
    let mut b = Bench::new();
    b.cmd(None, Cmd::Restore { open: Some(rb.clone()) });
    b.until("beta is on screen", |b| b.root(b.shown).as_ref() == Some(&rb));
    assert_eq!((b.scans(), b.l.tabs.len()), (1, 2), "the folder of the last run was read as well");
    drop(b);
    // One that cannot be opened: the last run's folder after all.
    let mut b = Bench::new();
    b.cmd(None, Cmd::Restore { open: Some(sb.dir.clone()) });
    b.until("beta is on screen", |b| b.root(b.shown).as_ref() == Some(&rb));
}

#[test]
fn only_the_folders_used_last_stay_in_memory_and_never_a_draft_goes() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    b.cmd(None, Cmd::SetPage(PageId::Harness));
    let names = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"];
    let roots = names.map(|n| folder(&sb, &mut b, n));
    let one = b.open_read(&roots[0]);
    let two = b.open_read(&roots[1]);
    let node = instruction_node(&b, one);
    b.editors(one, editors::Msg::OpenInstruction(node));
    b.editors(one, editors::Msg::InstructionText("A draft.\n".into()));
    b.cmd(Some(two), Cmd::Page(Msg::Harness(harness::Msg::Select("agent:beta-seat".into()))));
    let rest: Vec<TabId> = roots[2..].iter().map(|r| b.open_read(r)).collect();
    b.until("every scan is back", |b| b.l.scans == 0);
    let warm = |b: &Bench| -> Vec<bool> { b.l.tabs.iter().map(Workspace::is_warm).collect() };
    assert_eq!(warm(&b), [true, false, false, true, true, true], "draft, two gone, two used last, active");
    assert!(b.ws(two).watcher.is_none() && b.ws(one).watcher.is_some());
    // The draft is saved where it belongs; without it the folder may go as well.
    b.editors(one, editors::Msg::Save);
    assert_eq!(agents_md(&roots[0]), "A draft.\n");
    assert_ne!(agents_md(&roots[5]), "A draft.\n");
    b.cmd(None, Cmd::Activate(rest[2]));
    assert_eq!(warm(&b), [false, false, false, true, true, true]);
    // One that was let go keeps its light state, and is read again.
    let n = b.scans();
    b.cmd(None, Cmd::Activate(two));
    assert_eq!(b.last.as_ref().unwrap().selected, "agent:beta-seat");
    b.until("beta is read again", |b| b.on_screen("beta-seat") && b.ws(two).snap.is_some());
    assert_eq!(b.scans(), n + 1);
}

#[test]
fn a_running_operation_keeps_its_folder_in_memory() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let roots = ["alpha", "beta", "gamma", "delta"].map(|n| folder(&sb, &mut b, n));
    let one = b.open_read(&roots[0]);
    b.cmd(Some(one), Cmd::Operation(true));
    for r in &roots[1..] {
        b.open_read(r);
    }
    assert!(b.ws(one).is_warm());
    b.cmd(Some(one), Cmd::Operation(false));
    b.l.make_room();
    assert!(!b.ws(one).is_warm());
}

#[test]
fn each_folder_keeps_its_page_its_view_and_the_font() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    b.cmd(Some(one), Cmd::SetPage(PageId::Harness));
    let font = Metrics { cell: 9.0, upper: 10.0, wide: 15.0, ..Metrics::default() };
    b.cmd(Some(one), Cmd::Page(Msg::Harness(harness::Msg::Metrics(font))));
    b.cmd(Some(one), Cmd::Page(Msg::Harness(harness::Msg::Narrow(true))));
    b.cmd(Some(one), Cmd::Page(Msg::Harness(harness::Msg::Select("agent:alpha-seat".into()))));
    let look = HarnessLook { canvas: Canvas { zoom: 2.0, pan_x: -40.0, pan_y: 7.0, touched: true, fitted: 5 }, key_open: true, pane_open: true, pane_w: 444.0 };
    b.cmd(Some(one), Cmd::Look { harness: look, maps: Canvas { zoom: 0.5, ..Canvas::default() } });
    let two = b.open_read(&rb);
    let l = b.last.take().unwrap();
    assert_eq!((l.page, l.harness, l.selected.as_str()), (PageId::Harness, HarnessLook::default(), ""));
    assert_eq!(b.ws(two).states.harness.metrics.cell, 9.0, "the page measures its font only once");
    assert!(b.ws(two).states.harness.narrow, "the page says only once that the window is narrow");
    b.cmd(Some(two), Cmd::SetPage(PageId::Plan));
    b.cmd(None, Cmd::Activate(one));
    let l = b.last.take().unwrap();
    assert_eq!((l.page, l.harness, l.selected.as_str(), l.maps.zoom), (PageId::Harness, look, "agent:alpha-seat", 0.5));
    // A wider window is one for the folders in the background too.
    b.cmd(Some(one), Cmd::Page(Msg::Harness(harness::Msg::Narrow(false))));
    assert!(!b.ws(two).states.harness.narrow);
    // The same folder asked for again is the tab it has.
    b.cmd(None, Cmd::Open(rb.join("docs").join("..")));
    b.until("beta is on screen", |b| b.shown == Some(two));
    assert_eq!(b.l.tabs.len(), 2);
    let kept: BTreeMap<_, _> = Config::load().session().0.into_iter().map(|t| (t.root, t.page)).collect();
    assert_eq!((kept[&ra].as_str(), kept[&rb].as_str()), ("harness", "plan"));
}

/// The editor on screen.
fn editor(b: &Bench) -> editors::View {
    b.page.iter().rev().find_map(|v| if let Built::Editors(e) = v { Some(e.clone()) } else { None }).expect("the page has an editor")
}

/// A draft can only be left in the background by a click that was faster than the switch; it is
/// kept, marked, and never goes without a question.
#[test]
fn a_draft_in_the_background_is_marked_and_no_close_drops_it_unasked() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    let two = b.open_read(&rb);
    let before = agents_md(&ra);
    let node = instruction_node(&b, one);
    b.editors(one, editors::Msg::OpenInstruction(node.clone()));
    assert!(!b.tab(one).draft, "an open editor with nothing typed in it is no draft");
    b.editors(one, editors::Msg::InstructionText("A draft.\n".into()));
    assert!(b.tab(one).draft && !b.tab(two).draft && b.shown == Some(two));
    b.cmd(None, Cmd::Close { tab: one, sure: false });
    assert_eq!(b.asked.take(), Some((one, None, true)));
    assert_eq!(b.l.tabs.len(), 2);

    // What the window sends when it is closed over that draft (tabs.rs): the folder comes on
    // screen with the question, and the draft is still there.
    let close = || Cmd::Page(Msg::Editors(editors::Msg::Close));
    let other = instruction_node(&b, two);
    b.editors(two, editors::Msg::OpenInstruction(other));
    b.cmd(Some(two), close());
    b.cmd(Some(two), Cmd::Activate(one));
    b.cmd(Some(one), close());
    assert_eq!(b.shown, Some(one));
    let view = editor(&b);
    assert!(view.asking && view.dirty && view.text == "A draft.\n", "{view:?}");
    // On screen, with the question open: neither closing the tab nor leaving it gets past it.
    b.cmd(None, Cmd::Close { tab: one, sure: true });
    b.cmd(None, Cmd::Activate(two));
    assert_eq!((b.shown, b.refused, b.l.tabs.len()), (Some(one), 2, 2));
    b.editors(one, editors::Msg::Discard);
    assert!(!b.tab(one).draft);
    assert_eq!(agents_md(&ra), before);

    // With nothing typed there is nothing to ask about.
    b.editors(two, editors::Msg::Close);
    b.cmd(None, Cmd::Activate(two));
    b.editors(one, editors::Msg::OpenInstruction(node));
    b.cmd(None, Cmd::Close { tab: one, sure: false });
    assert!(b.asked.is_none() && b.l.tabs.len() == 1);
}

/// "Models and tools" opens over a seat: the seat's draft is behind it.
#[test]
fn a_draft_behind_another_editor_counts() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    b.editors(one, editors::Msg::OpenRoster("agent:alpha-seat".into()));
    b.editors(one, editors::Msg::RosterDescription("Changed".into()));
    assert!(b.tab(one).draft);
    b.editors(one, editors::Msg::OpenReference);
    let e = editor(&b);
    assert!(e.nested && !e.dirty, "the editor in front has nothing typed in it");
    assert!(b.tab(one).draft, "the seat's draft is forgotten");
    b.editors(one, editors::Msg::Close);
    assert!(b.tab(one).draft && editor(&b).roster.description == "Changed");
    b.editors(one, editors::Msg::Discard);
    b.open_read(&rb);
    assert!(!b.tab(one).draft);
}

#[test]
fn a_difference_is_shown_in_its_own_folder_and_any_tab_can_be_compared() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    let two = b.open_read(&rb);
    b.cmd(Some(two), Cmd::SetPage(PageId::Compare));
    // "Compare with..." on the tab in the background takes that folder, on the page on screen.
    b.cmd(Some(one), Cmd::Page(Msg::Compare(compare::Msg::With)));
    let Some(Built::Compare(v)) = b.page.first() else { panic!("the page was not drawn") };
    assert!(v.a.path.ends_with("alpha") && v.b.path.ends_with("beta"), "{} and {}", v.a.path, v.b.path);

    let show = |root: &Path, name: &str| Cmd::Show { root: root.to_path_buf(), node: format!("agent:{name}-seat") };
    b.cmd(None, show(&ra, "alpha"));
    b.until("alpha comes on screen", |b| b.shown == Some(one));
    let a = b.last.take().unwrap();
    assert_eq!((a.page, a.selected.as_str(), a.node.as_str()), (PageId::Harness, "agent:alpha-seat", "agent:alpha-seat"));
    assert!(a.harness.pane_open && b.on_screen("alpha-seat"));
    // The folder that is on screen already leaves the Compare page too.
    b.cmd(Some(one), Cmd::SetPage(PageId::Compare));
    b.cmd(None, show(&ra, "alpha"));
    b.until("the graph comes on screen", |b| b.last.is_some());
    assert_eq!((b.shown, b.last.take().unwrap().page, b.ws(one).page), (Some(one), PageId::Harness, PageId::Harness));
    // An open editor keeps its folder on screen, and its page.
    let node = instruction_node(&b, one);
    b.editors(one, editors::Msg::OpenInstruction(node));
    b.cmd(None, show(&rb, "beta"));
    b.until("beta is looked at", |b| b.refused > 0);
    assert_eq!(b.shown, Some(one));
}

#[test]
fn a_menu_is_answered_from_the_folder_on_screen_and_only_for_it() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    let one = b.open_read(&ra);
    let two = b.open_read(&rb);
    let node = |name: &str| Cmd::Menu { target: Target::Node(format!("agent:{name}-seat")), at: (1.0, 2.0) };
    b.cmd(Some(two), node("beta"));
    assert!(b.menu.take().is_some_and(|m| m.iter().any(|e| e.act == Act::EditSeat && e.arg == "agent:beta-seat")));
    // A thing of the other folder is not there, and a menu asked for just before the switch is not
    // answered from the wrong folder.
    b.cmd(Some(two), node("alpha"));
    assert_eq!(b.menu.take().map(|m| m.len()), Some(0));
    b.cmd(Some(one), node("alpha"));
    assert!(b.menu.is_none() && b.act.is_none());
    b.cmd(Some(one), Cmd::Act { target: Target::Node("agent:alpha-seat".into()), act: Act::SwitchOff });
    assert!(b.act.is_none(), "an action for a folder in the background was answered");
    b.cmd(Some(two), Cmd::Act { target: Target::Tab(two), act: Act::ReopenFolder });
    assert!(b.act.take().is_some_and(|e| !e.enabled()), "nothing was closed yet");
}

#[test]
fn closing_the_others_leaves_what_runs_or_is_not_saved() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let roots: Vec<PathBuf> = ["alpha", "beta", "gamma", "delta"].iter().map(|n| folder(&sb, &mut b, n)).collect();
    let ids: Vec<TabId> = roots.iter().map(|r| b.open_read(r)).collect();
    b.cmd(Some(ids[0]), Cmd::Operation(true));
    let left = |b: &Bench| b.tabs.iter().map(|t| t.id).collect::<Vec<_>>();
    // The one on screen is among those to close: the kept one comes on screen first.
    b.cmd(None, Cmd::CloseOthers { keep: ids[2], right: true });
    assert_eq!((left(&b), b.shown, b.refused), (ids[..3].to_vec(), Some(ids[2]), 0));
    b.cmd(None, Cmd::CloseOthers { keep: ids[2], right: false });
    assert_eq!((left(&b), b.refused), (vec![ids[0], ids[2]], 1), "the running one went, or nothing was said");
    assert!(b.asked.is_none());
    // An open editor holds its folder, whoever asks.
    let node = instruction_node(&b, ids[2]);
    b.editors(ids[2], editors::Msg::OpenInstruction(node));
    b.cmd(Some(ids[0]), Cmd::Operation(false));
    b.cmd(None, Cmd::CloseOthers { keep: ids[0], right: false });
    assert_eq!((left(&b).len(), b.shown), (2, Some(ids[2])));
}

/// Issue #113: "I switched tabs back and forth and it showed the update again". What an update left
/// is one status in every folder, and only the update job changes it: pages and folders, also ones
/// opened, closed and opened again later, all show the one before.
#[test]
fn an_installed_update_stays_installed_on_every_page_and_in_every_folder() {
    use hv_core::update::{Phase, Status};
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb, rc) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"), folder(&sb, &mut b, "gamma"));
    let one = b.open_read(&ra);
    let two = b.open_read(&rb);
    let st = |phase, installed: &str| {
        let installed = installed.to_string();
        Status { phase, previous: String::new(), previous_withdrawn: false, can_self_update: true, installed, installed_withdrawn: false }
    };
    let sentence = "99.1.0 is installed. Restart to use it.";
    let about = |b: &Bench| {
        let v = b.page.iter().find_map(|v| if let Built::About(v) = v { Some(v.clone()) } else { None }).expect("About is built");
        assert_eq!((v.restart.as_str(), v.status_bar.as_str(), v.can_install), (sentence, "restart", false));
    };
    // Whatever tab the job was started from, and with another page on screen.
    b.cmd(Some(one), Cmd::Feed(Feed::Update(st(Phase::Checking, hv_core::VERSION))));
    b.cmd(None, Cmd::Feed(Feed::Update(st(Phase::Installed { version: "99.1.0".into() }, "99.1.0"))));
    for _ in 0..2 {
        for tab in [one, two] {
            b.cmd(None, Cmd::Activate(tab));
            for page in PageId::ALL {
                b.cmd(Some(tab), Cmd::SetPage(page));
                if matches!(page, PageId::About | PageId::Settings) {
                    about(&b);
                }
            }
        }
    }
    let three = b.open_read(&rc);
    b.cmd(Some(three), Cmd::SetPage(PageId::About));
    about(&b);
    for tab in [one, two, three] {
        b.cmd(None, Cmd::Close { tab, sure: true });
    }
    b.cmd(None, Cmd::SetPage(PageId::About));
    about(&b);
    b.cmd(None, Cmd::Reopen);
    b.until("the folder is back", |b| b.shown.is_some());
    let back = b.shown;
    b.cmd(back, Cmd::SetPage(PageId::About));
    about(&b);
}

/// A restart never loses the open folders, also when another window wrote its own list meanwhile.
#[test]
fn the_open_folders_are_written_down_before_a_restart() {
    let sb = Sandbox::new();
    let mut b = Bench::new();
    let (ra, rb) = (folder(&sb, &mut b, "alpha"), folder(&sb, &mut b, "beta"));
    b.open_read(&ra);
    let two = b.open_read(&rb);
    b.cmd(Some(two), Cmd::SetPage(PageId::About));
    Config::update(|c| c.set_session(Vec::new(), 0)).unwrap();
    b.cmd(None, Cmd::SaveSession);
    assert_eq!(b.saved.take(), Some(Ok(())));
    let (tabs, active) = Config::load().session();
    assert_eq!(tabs.iter().map(|t| &t.root).collect::<Vec<_>>(), [&ra, &rb]);
    assert_eq!((active, tabs[1].page.as_str()), (1, "about"));
    // With none open the list of the other window stays.
    let mut empty = Bench::new();
    empty.cmd(None, Cmd::SaveSession);
    assert_eq!((empty.saved.take(), Config::load().session().0.len()), (Some(Ok(())), 2));
    // It cannot be written: the restart hears it.
    std::fs::remove_file(hv_core::paths::config_file()).unwrap();
    std::fs::create_dir(hv_core::paths::config_file()).unwrap();
    b.cmd(None, Cmd::SaveSession);
    assert!(matches!(b.saved.take(), Some(Err(_))));
}
