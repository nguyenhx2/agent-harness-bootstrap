//! Per-page view models (ADR 0002, IMPLEMENTATION.md sections 3.2 and 7).
//!
//! Every page is a `PageView`: a `State` that lives on the worker (filters, selection), a `Msg`
//! its callbacks send, and a `View` of plain data that `hv-app` maps to Slint without deciding
//! anything. `build` is pure: snapshot and state in, view out.
//!
//! This file has an entry for every page. A page slice fills its own `view/<page>.rs` (adds `Msg`
//! variants, `State` fields, `View` fields, presets) and never edits this file or the worker.
//! The state comes in two parts (ADR 0012): `States`, one per open folder, and `AppStates`, one
//! for the app.

use crate::config::Config;
use crate::snapshot::Snapshot;
use std::sync::Arc;

pub mod about;
pub mod actions;
pub mod activity;
pub mod assess;
pub mod cjk;
pub mod compare;
pub mod detail;
pub mod editors;
pub mod facts;
pub mod harness;
pub mod key;
pub mod links;
pub mod maps;
pub mod operations;
pub mod plan;
pub mod settings;
pub mod skills;
pub mod status;
pub mod tabs;
pub mod text;
pub mod tools;
pub mod tree;

/// The four states every page can show, and the preset names a page must register for them
/// (ADR 0009).
pub const REQUIRED_PRESETS: [&str; 4] = ["loading", "empty", "normal", "error"];

/// What a page shows when there is no snapshot to build from.
#[derive(Debug, Clone, PartialEq)]
pub enum Placeholder {
    /// A repository is being opened or rebuilt for the first time.
    Loading,
    /// No repository is open.
    NoRepository,
    /// The repository could not be opened or scanned; the reason, already in the UI language.
    Failed(String),
}

/// A page's named presets: a name and the function that fills the view.
pub type Presets<V> = &'static [(&'static str, fn() -> V)];

/// The contract every page implements in `hv_core::view::<page>`.
pub trait PageView {
    /// Filters, selection, sort; lives on the worker.
    type State: Default + Send;
    /// What the page's callbacks send.
    type Msg: Send;
    /// Plain data: strings, numbers, enums, vectors of rows.
    type View: Send + Clone + std::fmt::Debug + 'static;

    /// True while the page is a stub of the skeleton slice. The preset test skips stubs; a page
    /// slice sets this to false when it fills the page in.
    const STUB: bool = false;

    /// False for a page that shows something without a repository (Settings, About). Such a page
    /// is built from an empty snapshot instead of showing a placeholder.
    const NEEDS_REPOSITORY: bool = true;

    fn update(state: &mut Self::State, msg: Self::Msg, snap: &Snapshot, env: &Env);
    fn build(snap: &Snapshot, state: &Self::State, env: &Env) -> Self::View;
    /// The view when there is no snapshot (an addition to the plan's trait; see ADR 0002 note).
    fn placeholder(p: Placeholder) -> Self::View;
    /// Named states for screenshots and review, filled from fixture data, never from the machine.
    fn presets() -> Presets<Self::View>;
}

/// What a page may read besides the snapshot.
#[derive(Debug, Clone)]
pub struct Env {
    pub config: Arc<Config>,
    /// The latest activity snapshot, when activity is on (lane C).
    pub activity: Option<Arc<crate::activity::Snapshot>>,
    /// The last operation of this folder and how far it got, if any (lane B).
    pub operation: Option<crate::ops::Event>,
    /// An operation is running in any open folder: skills and the app itself are not replaced now.
    pub operations_running: bool,
    /// The latest update check result (lane C).
    pub update: Option<crate::update::Status>,
    /// The graph canvas viewport (lane A).
    pub viewport: crate::layout::Viewport,
}

impl Env {
    pub fn new(config: Arc<Config>) -> Env {
        Env {
            config,
            activity: None,
            operation: None,
            operations_running: false,
            update: None,
            viewport: crate::layout::Viewport::default(),
        }
    }
}

/// What part of a graph was on screen, in logical pixels. Kept per folder (ADR 0012).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Canvas {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    /// The user moved it since the last fit; an untouched view is simply fitted again.
    pub touched: bool,
    /// The `fit_key` (as the page holds it) of the picture this view is of.
    pub fitted: i32,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas { zoom: 1.0, pan_x: 0.0, pan_y: 0.0, touched: false, fitted: 0 }
    }
}

/// How the Harness page looked besides its graph's position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HarnessLook {
    pub canvas: Canvas,
    pub key_open: bool,
    pub pane_open: bool,
    pub pane_w: f32,
}

impl Default for HarnessLook {
    fn default() -> Self {
        HarnessLook { canvas: Canvas::default(), key_open: false, pane_open: false, pane_w: 380.0 }
    }
}

/// The pages of the navigation pane, top to bottom (ADR 0002). The detail pane and the editors
/// are parts of the Harness page, not pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageId {
    Harness,
    Assess,
    Plan,
    Maps,
    Activity,
    Operations,
    Skills,
    Settings,
    About,
    Compare,
    Tools,
}

impl PageId {
    pub const ALL: [PageId; 11] = [
        PageId::Harness,
        PageId::Assess,
        PageId::Plan,
        PageId::Maps,
        PageId::Activity,
        PageId::Operations,
        PageId::Skills,
        PageId::Settings,
        PageId::About,
        PageId::Compare,
        PageId::Tools,
    ];

    /// The name used in `HV_DEV_PRESET`, the config's `last_page` and `Nav.page` order.
    pub fn as_str(self) -> &'static str {
        match self {
            PageId::Harness => "harness",
            PageId::Assess => "assess",
            PageId::Plan => "plan",
            PageId::Maps => "maps",
            PageId::Activity => "activity",
            PageId::Operations => "operations",
            PageId::Skills => "skills",
            PageId::Settings => "settings",
            PageId::About => "about",
            PageId::Compare => "compare",
            PageId::Tools => "tools",
        }
    }

    /// Whether the page shows the open folder; the others are the app's own, whatever is open.
    pub fn of_folder(self) -> bool {
        !matches!(self, PageId::Skills | PageId::Settings | PageId::About | PageId::Compare)
    }

    pub fn parse(s: &str) -> Option<PageId> {
        PageId::ALL.into_iter().find(|p| p.as_str() == s)
    }

    /// The index `Nav.page` uses in `ui/app.slint`.
    pub fn index(self) -> i32 {
        PageId::ALL.iter().position(|p| *p == self).unwrap_or(0) as i32
    }

    pub fn from_index(i: i32) -> Option<PageId> {
        usize::try_from(i).ok().and_then(|i| PageId::ALL.get(i).copied())
    }
}

/// A message for one page's `update`.
pub enum Msg {
    Harness(harness::Msg),
    Detail(detail::Msg),
    Editors(editors::Msg),
    Assess(assess::Msg),
    Plan(plan::Msg),
    Maps(maps::Msg),
    Activity(activity::Msg),
    Operations(operations::Msg),
    Skills(skills::Msg),
    Settings(settings::Msg),
    About(about::Msg),
    Compare(compare::Msg),
    Tools(tools::Msg),
}

/// What a job thread posts to the worker (IMPLEMENTATION.md section 7).
pub enum Feed {
    Activity(Arc<crate::activity::Snapshot>),
    Op(crate::ops::Event),
    Update(crate::update::Status),
    Skills(crate::skills::Inventory),
}

/// The worker-side state of one open folder's pages.
#[derive(Default)]
pub struct States {
    pub harness: harness::State,
    pub detail: detail::State,
    pub editors: editors::State,
    pub assess: assess::State,
    pub plan: plan::State,
    pub maps: maps::State,
    pub activity: activity::State,
    pub operations: operations::State,
    pub tools: tools::State,
}

/// The state of the pages that belong to the app, not to a folder.
#[derive(Default)]
pub struct AppStates {
    pub skills: skills::State,
    pub settings: settings::State,
    pub about: about::State,
    pub compare: compare::State,
}

/// A built view, tagged by the part of the window it is for. Moved once from the worker to the
/// UI thread, so the size difference between pages costs nothing worth a box.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Built {
    Harness(harness::View),
    Detail(detail::View),
    Editors(editors::View),
    Assess(assess::View),
    Plan(plan::View),
    Maps(maps::View),
    Activity(activity::View),
    Operations(operations::View),
    Skills(skills::View),
    Settings(settings::View),
    About(about::View),
    Compare(compare::View),
    Tools(tools::View),
}

impl States {
    /// Forget everything that can be made again from the folder, and nothing the user chose or typed.
    pub fn shed(&mut self) {
        self.harness.shed();
        self.maps.shed();
        self.detail.shed();
    }

    /// Hand a message to its page. Returns the page whose view should be rebuilt.
    pub fn update(&mut self, app: &mut AppStates, msg: Msg, snap: &Snapshot, env: &Env) -> PageId {
        match msg {
            Msg::Harness(m) => {
                harness::Page::update(&mut self.harness, m, snap, env);
                PageId::Harness
            }
            Msg::Detail(m) => {
                detail::Page::update(&mut self.detail, m, snap, env);
                PageId::Harness
            }
            Msg::Editors(m) => {
                editors::Page::update(&mut self.editors, m, snap, env);
                PageId::Harness
            }
            Msg::Assess(m) => {
                assess::Page::update(&mut self.assess, m, snap, env);
                PageId::Assess
            }
            Msg::Plan(m) => {
                plan::Page::update(&mut self.plan, m, snap, env);
                PageId::Plan
            }
            Msg::Maps(m) => {
                maps::Page::update(&mut self.maps, m, snap, env);
                PageId::Maps
            }
            Msg::Activity(m) => {
                // Revoke and the text switch come from Settings, which must show the result.
                let from_settings = matches!(m, activity::Msg::Revoke(_) | activity::Msg::SetText(_));
                activity::Page::update(&mut self.activity, m, snap, env);
                if from_settings { PageId::Settings } else { PageId::Activity }
            }
            Msg::Operations(m) => {
                operations::Page::update(&mut self.operations, m, snap, env);
                PageId::Operations
            }
            Msg::Skills(m) => {
                skills::Page::update(&mut app.skills, m, snap, env);
                PageId::Skills
            }
            Msg::Settings(m) => {
                settings::Page::update(&mut app.settings, m, snap, env);
                PageId::Settings
            }
            Msg::About(m) => {
                about::Page::update(&mut app.about, m, snap, env);
                PageId::About
            }
            Msg::Compare(m) => {
                compare::Page::update(&mut app.compare, m, snap, env);
                PageId::Compare
            }
            Msg::Tools(m) => {
                tools::Page::update(&mut self.tools, m, snap, env);
                PageId::Tools
            }
        }
    }

    /// Build what `page` shows. The Harness page also carries its detail pane and editors.
    pub fn build(&self, app: &AppStates, page: PageId, snap: &Snapshot, env: &Env) -> Vec<Built> {
        match page {
            PageId::Harness => vec![
                Built::Harness(harness::Page::build(snap, &self.harness, env)),
                Built::Detail(detail::Page::build(snap, &self.detail, env)),
                Built::Editors(editors::Page::build(snap, &self.editors, env)),
            ],
            PageId::Assess => vec![Built::Assess(assess::Page::build(snap, &self.assess, env))],
            PageId::Plan => vec![Built::Plan(plan::Page::build(snap, &self.plan, env))],
            PageId::Maps => vec![Built::Maps(maps::Page::build(snap, &self.maps, env))],
            PageId::Activity => vec![Built::Activity(activity::Page::build(snap, &self.activity, env))],
            PageId::Operations => {
                vec![Built::Operations(operations::Page::build(snap, &self.operations, env))]
            }
            PageId::Skills => vec![Built::Skills(skills::Page::build(snap, &app.skills, env))],
            // The Updates, Activity and Skills sections of Settings show the views of their own
            // pages (lane C), so those are built with it (ADR 0002 note).
            PageId::Settings => vec![
                Built::Settings(settings::Page::build(snap, &app.settings, env)),
                Built::About(about::Page::build(snap, &app.about, env)),
                Built::Skills(skills::Page::build(snap, &app.skills, env)),
                Built::Activity(activity::Page::build(snap, &self.activity, env)),
            ],
            PageId::About => vec![Built::About(about::Page::build(snap, &app.about, env))],
            PageId::Compare => vec![Built::Compare(compare::Page::build(snap, &app.compare, env))],
            PageId::Tools => vec![Built::Tools(tools::Page::build(snap, &self.tools, env))],
        }
    }
}

impl States {
    /// What `page` shows: built from `snap`, or, with no repository open, either built from an
    /// empty snapshot (a page that does not need one) or the page's placeholder.
    pub fn show(&self, app: &AppStates, page: PageId, snap: Option<&Snapshot>, none: Placeholder, env: &Env) -> Vec<Built> {
        if let Some(s) = snap {
            return self.build(app, page, s, env);
        }
        if !needs_repository(page) {
            return self.build(app, page, &Snapshot::empty(), env);
        }
        placeholder(page, none)
    }
}

/// Whether `page` needs an open repository.
pub fn needs_repository(page: PageId) -> bool {
    match page {
        PageId::Harness => harness::Page::NEEDS_REPOSITORY,
        PageId::Assess => assess::Page::NEEDS_REPOSITORY,
        PageId::Plan => plan::Page::NEEDS_REPOSITORY,
        PageId::Maps => maps::Page::NEEDS_REPOSITORY,
        PageId::Activity => activity::Page::NEEDS_REPOSITORY,
        PageId::Operations => operations::Page::NEEDS_REPOSITORY,
        PageId::Skills => skills::Page::NEEDS_REPOSITORY,
        PageId::Settings => settings::Page::NEEDS_REPOSITORY,
        PageId::About => about::Page::NEEDS_REPOSITORY,
        PageId::Compare => compare::Page::NEEDS_REPOSITORY,
        PageId::Tools => tools::Page::NEEDS_REPOSITORY,
    }
}

/// What `page` shows with no snapshot.
pub fn placeholder(page: PageId, p: Placeholder) -> Vec<Built> {
    match page {
        PageId::Harness => vec![
            Built::Harness(harness::Page::placeholder(p.clone())),
            Built::Detail(detail::Page::placeholder(p.clone())),
            Built::Editors(editors::Page::placeholder(p)),
        ],
        PageId::Assess => vec![Built::Assess(assess::Page::placeholder(p))],
        PageId::Plan => vec![Built::Plan(plan::Page::placeholder(p))],
        PageId::Maps => vec![Built::Maps(maps::Page::placeholder(p))],
        PageId::Activity => vec![Built::Activity(activity::Page::placeholder(p))],
        PageId::Operations => vec![Built::Operations(operations::Page::placeholder(p))],
        PageId::Skills => vec![Built::Skills(skills::Page::placeholder(p))],
        PageId::Settings => vec![Built::Settings(settings::Page::placeholder(p))],
        PageId::About => vec![Built::About(about::Page::placeholder(p))],
        PageId::Compare => vec![Built::Compare(compare::Page::placeholder(p))],
        PageId::Tools => vec![Built::Tools(tools::Page::placeholder(p))],
    }
}

/// The preset `name` of `page`, for `HV_DEV_PRESET`. `None` when the page has no such preset.
pub fn preset(page: &str, name: &str) -> Option<Vec<Built>> {
    fn find<P: PageView>(name: &str, wrap: fn(P::View) -> Built) -> Option<Built> {
        P::presets().iter().find(|(n, _)| *n == name).map(|(_, f)| wrap(f()))
    }
    let one = |b: Option<Built>| b.map(|b| vec![b]);
    match page {
        "harness" => one(find::<harness::Page>(name, Built::Harness)),
        "detail" => one(find::<detail::Page>(name, Built::Detail)),
        "editors" => one(find::<editors::Page>(name, Built::Editors)),
        "assess" => one(find::<assess::Page>(name, Built::Assess)),
        "plan" => one(find::<plan::Page>(name, Built::Plan)),
        "maps" => one(find::<maps::Page>(name, Built::Maps)),
        "activity" => one(find::<activity::Page>(name, Built::Activity)),
        "operations" => one(find::<operations::Page>(name, Built::Operations)),
        "skills" => one(find::<skills::Page>(name, Built::Skills)),
        "settings" => one(find::<settings::Page>(name, Built::Settings)),
        "about" => one(find::<about::Page>(name, Built::About)),
        "compare" => one(find::<compare::Page>(name, Built::Compare)),
        "tools" => one(find::<tools::Page>(name, Built::Tools)),
        _ => None,
    }
}

/// Every page's preset names and whether it is still a stub; the preset test reads this.
pub fn preset_table() -> Vec<(&'static str, bool, Vec<&'static str>)> {
    fn names<P: PageView>() -> Vec<&'static str> {
        P::presets().iter().map(|(n, _)| *n).collect()
    }
    vec![
        ("harness", harness::Page::STUB, names::<harness::Page>()),
        ("detail", detail::Page::STUB, names::<detail::Page>()),
        ("editors", editors::Page::STUB, names::<editors::Page>()),
        ("assess", assess::Page::STUB, names::<assess::Page>()),
        ("plan", plan::Page::STUB, names::<plan::Page>()),
        ("maps", maps::Page::STUB, names::<maps::Page>()),
        ("activity", activity::Page::STUB, names::<activity::Page>()),
        ("operations", operations::Page::STUB, names::<operations::Page>()),
        ("skills", skills::Page::STUB, names::<skills::Page>()),
        ("settings", settings::Page::STUB, names::<settings::Page>()),
        ("about", about::Page::STUB, names::<about::Page>()),
        ("compare", compare::Page::STUB, names::<compare::Page>()),
        ("tools", tools::Page::STUB, names::<tools::Page>()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0009: a page cannot be merged without presets for its four states.
    #[test]
    fn every_finished_page_has_the_four_presets() {
        let mut missing = Vec::new();
        for (page, stub, names) in preset_table() {
            if stub {
                continue;
            }
            for want in REQUIRED_PRESETS {
                if !names.contains(&want) {
                    missing.push(format!("{page}:{want}"));
                }
            }
        }
        assert!(missing.is_empty(), "pages without a required preset: {missing:?}");
    }

    #[test]
    fn page_ids_round_trip() {
        for p in PageId::ALL {
            assert_eq!(PageId::parse(p.as_str()), Some(p));
            assert_eq!(PageId::from_index(p.index()), Some(p));
        }
        assert_eq!(PageId::from_index(-1), None);
    }
}
