//! The Compare page (issue #108): what differs between the harnesses of two folders. It belongs to
//! the app, not to a folder, and it only reads.
//!
//! The page keeps a digest of each folder (`crate::compare`), never a snapshot. `View::reads` says
//! which folders must be read now, each under a ticket of its own; the app's job follows that list
//! (hv-app `jobs/compare.rs`) and answers with `Step`, `Loaded`, `Failed` and `Changed`. An answer
//! for a ticket the page no longer holds is dropped, so a folder replaced, cancelled or read again
//! meanwhile can never show.

mod words;

use super::editors::{DiffKind, DiffLine};
use super::{tabs, Env, PageView, Placeholder, Presets};
use crate::compare::{diff, Comparison, Domain, HarnessDigest, Place, Property, Row, Side, State as RowState, Value};
use crate::i18n::{current, tr, trf};
use crate::paths::shown;
use crate::snapshot::Snapshot;
use crate::table;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Lines of a file difference shown at once.
const MOST_LINES: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    A,
    B,
}

/// How far the reading of a folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Looking,
    Scanning,
    Reading,
}

pub enum Msg {
    /// The page is on screen with nothing chosen: begin with the open folders.
    Start,
    /// "Compare with..." on the tab this comes from.
    With,
    Choose(Which, PathBuf),
    Swap,
    /// Read one folder again, or both.
    Read(Option<Which>),
    Cancel(Which),
    Step(u64, Step),
    Loaded(u64, Box<HarnessDigest>),
    /// The folder cannot be read; the reason, in the UI language.
    Failed(u64, String),
    /// Something changed in the folder after it was read.
    Changed(u64),
    /// `Domain::as_str`, "" for every one.
    Domain(String),
    /// Also list what is identical.
    Everything(bool),
    /// One of the summary's lines, by its place: list what it is about.
    Look(usize),
    Table(table::Msg),
    /// The row whose difference is shown, "" for none.
    Select(String),
    /// The two texts of a row's file (`Detail::files`), or why they cannot be shown.
    Texts { key: String, texts: Result<(String, String), String> },
}

#[derive(Debug, Clone, Default)]
struct Source {
    folder: Option<PathBuf>,
    /// Which reading of it the page waits for or shows.
    ticket: u64,
    reading: Option<Step>,
    digest: Option<HarnessDigest>,
    problem: String,
    changed: bool,
    stopped: bool,
}

pub struct State {
    a: Source,
    b: Source,
    tickets: u64,
    domain: Option<Domain>,
    everything: bool,
    table: table::Query,
    selected: String,
    /// The texts of `selected`, already as lines, or why there are none.
    lines: Option<Result<Vec<DiffLine>, String>>,
    /// Of the two digests; computed once per reading, not per keystroke in the search.
    result: Option<Comparison>,
}

impl Default for State {
    fn default() -> State {
        State {
            a: Source::default(),
            b: Source::default(),
            tickets: 0,
            domain: None,
            everything: false,
            table: table::Query::grouped(),
            selected: String::new(),
            lines: None,
            result: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    /// A folder is still to be chosen.
    #[default]
    Empty,
    Loading,
    Normal,
    /// A folder cannot be read, and there is nothing from before to show.
    Error,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SourceStatus {
    #[default]
    NotChosen,
    Reading,
    /// The user stopped the reading.
    Stopped,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourceView {
    /// The value of its choice.
    pub value: String,
    pub name: String,
    pub path: String,
    pub status: SourceStatus,
    /// What is being done, with the step's place among all.
    pub step: String,
    pub problem: String,
    pub score: String,
}

/// A folder that can be compared, or a kind of thing the list can be narrowed to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub detail: String,
    pub folder: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notice {
    /// "caution" or "critical".
    pub tone: String,
    pub title: String,
    pub message: String,
    /// Reading both folders again answers it.
    pub refresh: bool,
}

/// One line of what differs that matters.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub text: String,
    /// A key of `Theme.status-color`.
    pub tone: &'static str,
    domain: Option<Domain>,
    state: Option<RowState>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chip {
    pub key: String,
    pub label: String,
    /// The state in one sentence.
    pub means: String,
    pub count: usize,
    pub on: bool,
}

/// A labelled piece of one side's value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub label: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SideDetail {
    pub name: String,
    pub file: String,
    pub parts: Vec<Part>,
    /// The node to open in the folder, "" when it has none.
    pub node: String,
    pub root: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub key: String,
    pub title: String,
    /// Its kind and the property.
    pub about: String,
    pub state: String,
    pub tone: String,
    pub means: String,
    pub a: SideDetail,
    pub b: SideDetail,
    /// The two files whose text the page still waits for.
    pub files: Option<(PathBuf, PathBuf)>,
    pub lines: Vec<DiffLine>,
    /// Said where the lines would be.
    pub lines_note: String,
    /// The row as text, for the clipboard.
    pub copy: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub status: Status,
    /// What to do next, or what is happening, while there is nothing to list.
    pub message: String,
    pub a: SourceView,
    pub b: SourceView,
    pub choices: Vec<Choice>,
    /// Nothing is chosen and a folder is open: `Msg::Start` is wanted.
    pub start: bool,
    /// Every folder that is to be read or watched now.
    pub reads: Vec<(u64, PathBuf)>,
    pub notices: Vec<Notice>,
    pub summary: String,
    pub score_difference: String,
    pub highlights: Vec<Highlight>,
    pub chips: Vec<Chip>,
    pub means: String,
    pub domains: Vec<Choice>,
    pub domain: String,
    pub everything: bool,
    pub table: table::View,
    pub empty_text: String,
    pub detail: Option<Detail>,
}

fn same(a: &Path, b: &Path) -> bool {
    shown(a) == shown(b)
}

impl State {
    fn source(&mut self, w: Which) -> &mut Source {
        if w == Which::A { &mut self.a } else { &mut self.b }
    }

    fn of_ticket(&mut self, ticket: u64) -> Option<&mut Source> {
        [&mut self.a, &mut self.b].into_iter().find(|s| s.ticket == ticket && s.folder.is_some() && !s.stopped)
    }

    /// Read `w` under a new ticket; what was read of the same folder stays until then.
    fn read(&mut self, w: Which) {
        self.tickets += 1;
        let ticket = self.tickets;
        let s = self.source(w);
        if s.folder.is_some() {
            *s = Source { folder: s.folder.take(), ticket, reading: Some(Step::Looking), digest: s.digest.take(), changed: s.changed, ..Source::default() };
        }
    }

    fn choose(&mut self, w: Which, folder: PathBuf) {
        *self.source(w) = Source { folder: Some(folder), ..Source::default() };
        self.read(w);
        self.recompute();
    }

    fn recompute(&mut self) {
        self.result = match (&self.a.digest, &self.b.digest) {
            (Some(a), Some(b)) => Some(diff(&Side::Ready(a.clone()), &Side::Ready(b.clone()))),
            _ => None,
        };
        // A row that is gone, or whose file may have changed, is not shown any more.
        self.lines = None;
        if self.result.as_ref().is_none_or(|c| !c.rows.iter().any(|r| key(r) == self.selected)) {
            self.selected.clear();
        }
    }
}

fn key(r: &Row) -> String {
    format!("{}\u{1f}{}\u{1f}{}", r.domain.as_str(), r.object, r.property.map_or("", |p| p.as_str()))
}

fn state_of(name: &str) -> Option<RowState> {
    RowState::ALL.into_iter().find(|s| s.as_str() == name)
}

/// The other open folder, when there are exactly two.
fn other(tabs: &[PathBuf], first: &Path) -> Option<PathBuf> {
    match tabs {
        [a, b] if same(a, first) => Some(b.clone()),
        [a, b] if same(b, first) => Some(a.clone()),
        _ => None,
    }
}

fn open_folders(env: &Env) -> Vec<PathBuf> {
    env.config.session().0.into_iter().map(|t| t.root).collect()
}

pub fn update(state: &mut State, msg: Msg, root: &Path, env: &Env) {
    match msg {
        Msg::Start | Msg::With => {
            let open = open_folders(env);
            let first = Some(root.to_path_buf()).filter(|r| !r.as_os_str().is_empty()).or_else(|| open.first().cloned());
            let Some(first) = first else { return };
            if matches!(msg, Msg::Start) && (state.a.folder.is_some() || state.b.folder.is_some()) {
                return;
            }
            let second = other(&open, &first);
            state.b = Source::default();
            state.choose(Which::A, first);
            if let Some(second) = second {
                state.choose(Which::B, second);
            }
        }
        Msg::Choose(w, folder) => state.choose(w, folder),
        Msg::Swap => {
            std::mem::swap(&mut state.a, &mut state.b);
            // What is only in one is now only in the other: the list shows the same rows.
            state.table.filter = match state_of(&state.table.filter) {
                Some(RowState::OnlyA) => RowState::OnlyB.as_str().into(),
                Some(RowState::OnlyB) => RowState::OnlyA.as_str().into(),
                _ => std::mem::take(&mut state.table.filter),
            };
            state.recompute();
        }
        Msg::Read(which) => {
            for w in [Which::A, Which::B].into_iter().filter(|w| which.is_none_or(|x| x == *w)) {
                state.read(w);
            }
        }
        Msg::Cancel(w) => {
            let s = state.source(w);
            if s.reading.take().is_some() {
                s.stopped = true;
            }
        }
        Msg::Step(ticket, step) => {
            if let Some(s) = state.of_ticket(ticket) {
                s.reading = Some(step);
            }
        }
        Msg::Loaded(ticket, digest) => {
            if let Some(s) = state.of_ticket(ticket) {
                s.reading = None;
                s.changed = false;
                s.problem.clear();
                s.digest = Some(*digest);
                state.recompute();
            }
        }
        Msg::Failed(ticket, why) => {
            if let Some(s) = state.of_ticket(ticket) {
                s.reading = None;
                s.problem = why;
            }
        }
        Msg::Changed(ticket) => {
            if let Some(s) = state.of_ticket(ticket) {
                s.changed = true;
            }
        }
        Msg::Domain(d) => {
            state.domain = Domain::ALL.into_iter().find(|x| x.as_str() == d);
            state.table.page = 0;
        }
        Msg::Everything(on) => {
            state.everything = on;
            state.table.page = 0;
        }
        Msg::Look(n) => {
            if let Some(h) = state.result.as_ref().and_then(|c| highlights(c).into_iter().nth(n)) {
                state.domain = h.domain;
                state.table.update(table::Msg::Clear);
                state.table.filter = h.state.map(|s| s.as_str().to_string()).unwrap_or_default();
                state.table.folded.clear();
            }
        }
        Msg::Table(m) => state.table.update(m),
        Msg::Select(k) => {
            if k != state.selected {
                state.selected = k;
                state.lines = None;
            }
        }
        Msg::Texts { key, texts } => {
            if key == state.selected {
                state.lines = Some(texts.map(|(a, b)| super::editors::diff(&a, &b, 2)));
            }
        }
    }
}

pub fn build(state: &State, env: &Env) -> View {
    let choices = choices(state, &open_folders(env), &env.config.recent_roots);
    let sources = [&state.a, &state.b];
    let mut v = View {
        a: source(&state.a, &choices),
        b: source(&state.b, &choices),
        start: sources.iter().all(|s| s.folder.is_none()) && !open_folders(env).is_empty(),
        reads: sources.iter().filter(|s| !s.stopped).filter_map(|s| Some((s.ticket, s.folder.clone()?))).collect(),
        choices,
        everything: state.everything,
        domain: state.domain.map_or("", Domain::as_str).into(),
        ..View::default()
    };
    v.notices = notices(state, &v);
    let Some(c) = &state.result else {
        // A reading that stands in for no result yet: a folder that failed first says so.
        let any = |st: SourceStatus| v.a.status == st || v.b.status == st;
        (v.status, v.message) = if any(SourceStatus::Failed) {
            (Status::Error, tr("Nothing is compared until both folders can be read."))
        } else if any(SourceStatus::NotChosen) {
            (Status::Empty, tr("Choose two folders above to see what differs between their harnesses."))
        } else if any(SourceStatus::Stopped) {
            (Status::Empty, tr("The reading was stopped. Read the folder again to compare."))
        } else {
            (Status::Loading, tr("Reading the folders..."))
        };
        v.table = table::view(&[], &state.table, table::PAGE_SIZE);
        return v;
    };
    v.status = Status::Normal;
    v.summary = summary(c);
    v.score_difference = match c.summary.score_difference {
        Some(0) => tr("The same score"),
        Some(d) if d > 0 => trf("B scores {} higher", &[&d]),
        Some(d) => trf("B scores {} lower", &[&-d]),
        None => String::new(),
    };
    v.highlights = highlights(c);

    let filter = state_of(&state.table.filter);
    let in_domain: Vec<&Row> = c.rows.iter().filter(|r| state.domain.is_none_or(|d| d == r.domain)).collect();
    v.chips = RowState::ALL
        .into_iter()
        .map(|s| Chip {
            key: s.as_str().into(),
            label: words::state(s),
            means: words::means(s),
            count: in_domain.iter().filter(|r| r.state == s).count(),
            on: filter == Some(s),
        })
        .filter(|c| c.count > 0 || c.on)
        .collect();
    // Identical comes first in the engine's order and last here: it is what matters least.
    v.chips.sort_by_key(|c| c.key == RowState::Identical.as_str());
    v.means = filter.map(words::means).unwrap_or_default();
    v.domains = domains(c);
    let listed: Vec<table::Row> = in_domain
        .iter()
        .filter(|r| state.everything || filter == Some(RowState::Identical) || r.state != RowState::Identical)
        .map(|r| table_row(r))
        .collect();
    v.table = table::view(&listed, &state.table, table::PAGE_SIZE);
    v.empty_text = if c.rows.is_empty() {
        tr("Neither folder has anything to compare.")
    } else if state.domain.is_some() {
        tr("Nothing of this kind differs.")
    } else {
        tr("Nothing differs. The two harnesses are the same.")
    };
    v.detail = c.rows.iter().find(|r| key(r) == state.selected).map(|r| detail(r, state, &v));
    v
}

/// The open folders, then those chosen here, then the recent ones; equal names told apart.
fn choices(state: &State, open: &[PathBuf], recent: &[PathBuf]) -> Vec<Choice> {
    let mut list: Vec<(&PathBuf, bool)> = Vec::new();
    let all = open.iter().map(|p| (p, true)).chain([&state.a, &state.b].into_iter().filter_map(|s| s.folder.as_ref()).chain(recent).map(|p| (p, false)));
    for (p, is_open) in all {
        if !list.iter().any(|(q, _)| same(p, q)) {
            list.push((p, is_open));
        }
    }
    let names = tabs::names(&list.iter().map(|(p, _)| PathBuf::from(shown(p))).collect::<Vec<_>>());
    list.into_iter()
        .zip(names)
        .map(|((p, is_open), label)| {
            let path = shown(p);
            Choice { label, detail: if is_open { trf("open: {}", &[&path]) } else { path.clone() }, value: path, folder: p.clone() }
        })
        .collect()
}

fn source(s: &Source, choices: &[Choice]) -> SourceView {
    let Some(folder) = &s.folder else { return SourceView::default() };
    let path = shown(folder);
    let mut v = SourceView {
        name: choices.iter().find(|c| c.value == path).map(|c| c.label.clone()).unwrap_or_default(),
        value: path.clone(),
        path,
        problem: s.problem.clone(),
        score: s.digest.as_ref().map(|d| d.overall.map_or_else(|| tr("Not assessed"), |n| n.to_string())).unwrap_or_default(),
        ..SourceView::default()
    };
    if let Some(step) = s.reading {
        v.status = SourceStatus::Reading;
        let (n, what) = match step {
            Step::Looking => (1, tr("looking for the folder")),
            Step::Scanning => (2, tr("scanning its harness")),
            Step::Reading => (3, tr("reading its files")),
        };
        v.step = trf("Step {} of 3: {}", &[&n, &what]);
    } else {
        v.status = match (s.stopped, s.problem.is_empty()) {
            (true, _) => SourceStatus::Stopped,
            (_, false) => SourceStatus::Failed,
            _ => SourceStatus::Ready,
        };
    }
    v
}

fn notices(state: &State, v: &View) -> Vec<Notice> {
    let mut out = Vec::new();
    let sides = [(&state.a, "A", &v.a), (&state.b, "B", &v.b)];
    if let (Some(a), Some(b)) = (&state.a.folder, &state.b.folder)
        && same(a, b)
    {
        out.push(Notice {
            tone: "caution".into(),
            title: tr("A and B are the same folder"),
            message: tr("Choose another folder for one of them."),
            refresh: false,
        });
    }
    for (s, letter, view) in sides {
        if state.result.is_some() && !s.problem.is_empty() {
            out.push(Notice {
                tone: "critical".into(),
                title: trf("{} ({}) cannot be read any more", &[&letter, &view.name]),
                message: format!("{} {}", s.problem, tr("What is shown here was read before that.")),
                refresh: true,
            });
        }
    }
    let changed: Vec<String> = sides.iter().filter(|(s, ..)| s.changed && s.problem.is_empty()).map(|(_, l, v)| format!("{l} ({})", v.name)).collect();
    if state.result.is_some() && !changed.is_empty() {
        out.push(Notice {
            tone: "caution".into(),
            title: match &changed[..] {
                [one] => trf("{} changed after it was read", &[one]),
                _ => tr("Both folders changed after they were read"),
            },
            message: tr("What is shown here is from before that."),
            refresh: true,
        });
    }
    out
}

fn summary(c: &Comparison) -> String {
    let all: usize = RowState::ALL.iter().map(|s| c.summary.total(*s)).sum();
    let unknown = c.summary.total(RowState::Unavailable) + c.summary.total(RowState::NotAssessed);
    match (c.summary.differences(), unknown) {
        (0, 0) => trf("All {} things in the two harnesses are the same.", &[&all]),
        (0, u) => trf("Nothing differs among {} things, and {} could not be compared.", &[&all, &u]),
        (d, 0) => trf("{} of {} things differ.", &[&d, &all]),
        (d, u) => trf("{} of {} things differ, and {} could not be compared.", &[&d, &all, &u]),
    }
}

/// The settings that decide what an agent may do.
const GUARDS: [Property; 9] = [
    Property::Deny,
    Property::Ask,
    Property::Allow,
    Property::DefaultMode,
    Property::BypassMode,
    Property::AllHooksOff,
    Property::Sandbox,
    Property::ProjectMcp,
    Property::ExtraFolders,
];

/// What a reader should see first: what guards the repository, then who works in it and how, then
/// what is not known. Each is counted in objects, and names what to list for it.
fn highlights(c: &Comparison) -> Vec<Highlight> {
    let count = |hit: &dyn Fn(&Row) -> bool| c.rows.iter().filter(|r| hit(r)).map(|r| (r.domain, &r.object)).collect::<BTreeSet<_>>().len();
    let mut out = Vec::new();
    let mut add = |n: usize, one: &dyn Fn() -> String, many: &dyn Fn(usize) -> String, tone, domain, state| {
        if n > 0 {
            out.push(Highlight { text: if n == 1 { one() } else { many(n) }, tone, domain, state });
        }
    };
    let high = |r: &Row, v: &Option<Value>| {
        r.domain == Domain::Findings && matches!(v, Some(Value::Object(f)) if f.contains(&(Property::Severity, Value::Text("high".into()))))
    };
    let findings = Some(Domain::Findings);
    add(count(&|r| r.state == RowState::OnlyA && high(r, &r.a)), &|| tr("1 high finding only in A"), &|n| trf("{} high findings only in A", &[&n]), "critical", findings, Some(RowState::OnlyA));
    add(count(&|r| r.state == RowState::OnlyB && high(r, &r.b)), &|| tr("1 high finding only in B"), &|n| trf("{} high findings only in B", &[&n]), "critical", findings, Some(RowState::OnlyB));

    let guards = c.rows.iter().filter(|r| r.domain == Domain::Settings && r.state.is_difference());
    let named: Vec<String> = guards.filter_map(|r| r.property.filter(|p| GUARDS.contains(p))).map(words::property).collect();
    add(named.len(), &|| trf("Permissions differ: {}", &[&named.join(", ")]), &|_| trf("Permissions differ: {}", &[&named.join(", ")]), "caution", Some(Domain::Settings), None);

    let differs = |d: Domain| move |r: &Row| r.domain == d && r.state.is_difference();
    add(count(&differs(Domain::Gates)), &|| tr("1 gate differs"), &|n| trf("{} gates differ", &[&n]), "caution", Some(Domain::Gates), None);
    add(count(&differs(Domain::Hooks)), &|| tr("1 hook differs"), &|n| trf("{} hooks differ", &[&n]), "caution", Some(Domain::Hooks), None);

    let seats = Some(Domain::Seats);
    let seat = |s: RowState| move |r: &Row| r.domain == Domain::Seats && r.state == s;
    add(count(&seat(RowState::OnlyA)), &|| tr("1 agent only in A"), &|n| trf("{} agents only in A", &[&n]), "attention", seats, Some(RowState::OnlyA));
    add(count(&seat(RowState::OnlyB)), &|| tr("1 agent only in B"), &|n| trf("{} agents only in B", &[&n]), "attention", seats, Some(RowState::OnlyB));
    let changed = |ps: &'static [Property]| move |r: &Row| seat(RowState::Changed)(r) && r.property.is_some_and(|p| ps.contains(&p));
    add(count(&changed(&[Property::Model, Property::Effort])), &|| tr("1 agent with another model or effort"), &|n| trf("{} agents with another model or effort", &[&n]), "attention", seats, Some(RowState::Changed));
    add(count(&changed(&[Property::Tools, Property::DisallowedTools])), &|| tr("1 agent with other tools"), &|n| trf("{} agents with other tools", &[&n]), "attention", seats, Some(RowState::Changed));

    add(count(&|r| r.state == RowState::Unavailable), &|| tr("1 thing could not be read"), &|n| trf("{} things could not be read", &[&n]), "critical", None, Some(RowState::Unavailable));
    out
}

fn domains(c: &Comparison) -> Vec<Choice> {
    let word = |n: usize| match n {
        0 => tr("nothing differs"),
        1 => tr("1 differs"),
        n => trf("{} differ", &[&n]),
    };
    let one = |value: &str, label: String, n: usize| Choice { value: value.into(), label, detail: word(n), ..Choice::default() };
    let mut out = vec![one("", tr("Everything"), c.summary.differences())];
    out.extend(c.summary.domains.iter().map(|(d, n)| one(d.as_str(), words::domain(*d), n.differences())));
    out
}

fn label(r: &Row) -> String {
    let l = &r.label[usize::from(current() == "ja")];
    if l.is_empty() { r.object.clone() } else { l.clone() }
}

/// The value in one line of the table. `absent`: this folder does not have the object at all.
fn cell(r: &Row, v: &Option<Value>, place: &Option<Place>) -> String {
    match v {
        Some(v) => words::value(r.property, v).split_whitespace().collect::<Vec<_>>().join(" "),
        None if place.is_none() => "-".into(),
        None => tr("Not set"),
    }
}

fn table_row(r: &Row) -> table::Row {
    // What is known to differ comes first, then what is not known, then what is the same.
    const ORDER: [RowState; 7] =
        [RowState::Changed, RowState::OnlyA, RowState::OnlyB, RowState::Ambiguous, RowState::Unavailable, RowState::NotAssessed, RowState::Identical];
    let place = |l: &[RowState]| l.iter().position(|s| *s == r.state).unwrap_or(0) as i64;
    let domain = Domain::ALL.iter().position(|d| *d == r.domain).unwrap_or(0) as i64;
    table::Row {
        key: key(r),
        cells: vec![
            label(r),
            r.property.map(words::property).unwrap_or_default(),
            words::state(r.state),
            cell(r, &r.a, &r.place_a),
            cell(r, &r.b, &r.place_b),
        ],
        ranked: Some(2),
        rank: place(&ORDER) * 100 + domain,
        filter: r.state.as_str().into(),
        group: words::domain(r.domain),
        tone: words::tone(r.state).into(),
        ..table::Row::default()
    }
}

/// One side of a row in full. A list says what only this side has before what both have.
fn side(r: &Row, v: &Option<Value>, place: &Option<Place>, only: &[String], source: &Source, name: &str) -> SideDetail {
    let part = |label: String, text: String| Part { label, text };
    let list = |l: &[String]| l.join(", ");
    let parts = match v {
        None if place.is_none() => vec![part(String::new(), tr("This folder does not have it."))],
        None => vec![part(String::new(), tr("Not set"))],
        Some(Value::Set(all)) if r.state == RowState::Changed => {
            let both: Vec<String> = all.iter().filter(|x| !only.contains(x)).cloned().collect();
            let mut p = vec![part(tr("Only here"), if only.is_empty() { tr("None") } else { list(only) })];
            if !both.is_empty() {
                p.push(part(tr("In both"), list(&both)));
            }
            p
        }
        Some(Value::Hash(h)) => vec![part(tr("SHA-256 of the file"), h.clone())],
        Some(v) => vec![part(String::new(), words::value(r.property, v))],
    };
    let place = place.clone().unwrap_or_default();
    SideDetail {
        name: name.into(),
        file: place.file.unwrap_or_default(),
        parts,
        node: place.node.unwrap_or_default(),
        root: source.folder.clone().unwrap_or_default(),
    }
}

/// The two files behind a row whose content differs.
fn files(r: &Row, state: &State) -> Option<(PathBuf, PathBuf)> {
    let file = |s: &Source, p: &Option<Place>| {
        let mut rel = PathBuf::from(p.as_ref()?.file.as_ref()?);
        // A hook may come in two forms, and its node names one of them.
        if r.domain == Domain::Hooks {
            rel.set_extension(if r.property == Some(Property::ContentPs1) { "ps1" } else { "sh" });
        }
        // A link that leads out of the folder is not followed.
        let folder = s.folder.as_ref()?;
        crate::contain::within_root(folder, &folder.join(rel)).ok()
    };
    Some((file(&state.a, &r.place_a)?, file(&state.b, &r.place_b)?))
}

fn detail(r: &Row, state: &State, v: &View) -> Detail {
    let mut d = Detail {
        key: key(r),
        title: label(r),
        about: [Some(words::domain(r.domain)), r.property.map(words::property)].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} "),
        state: words::state(r.state),
        tone: words::tone(r.state).into(),
        means: words::means(r.state),
        a: side(r, &r.a, &r.place_a, &r.removed, &state.a, &v.a.name),
        b: side(r, &r.b, &r.place_b, &r.added, &state.b, &v.b.name),
        ..Detail::default()
    };
    if r.state == RowState::Changed && matches!(r.property, Some(Property::Content | Property::ContentPs1)) {
        match &state.lines {
            // Its values can be secrets.
            _ if r.domain == Domain::Settings => d.lines_note = tr("Settings can hold secrets, so their text is not shown here."),
            None => match files(r, state) {
                Some(f) => {
                    d.files = Some(f);
                    d.lines_note = tr("Reading the two files...");
                }
                None => d.lines_note = tr("The text of this file cannot be shown."),
            },
            Some(Err(why)) => d.lines_note = why.clone(),
            Some(Ok(lines)) if lines.iter().all(|l| matches!(l.kind, DiffKind::Same | DiffKind::Skipped)) => {
                d.lines_note = tr("The two files are the same by now. Read the folders again.");
            }
            Some(Ok(lines)) => {
                d.lines = lines.iter().take(MOST_LINES).cloned().collect();
                d.lines_note = tr("+ is only in B, - is only in A");
                if lines.len() > MOST_LINES {
                    d.lines_note = format!("{}. {}", d.lines_note, trf("The first {} of {} lines are shown.", &[&MOST_LINES, &lines.len()]));
                }
            }
        }
    }
    let line = |letter: &str, s: &SideDetail| {
        let parts: Vec<String> = s.parts.iter().map(|p| if p.label.is_empty() { p.text.clone() } else { format!("{}: {}", p.label, p.text) }).collect();
        format!("{letter} ({}): {}", s.name, parts.join("; "))
    };
    d.copy = [format!("{} - {} - {}", d.title, d.about, d.state), line("A", &d.a), line("B", &d.b)].join("\n");
    d
}

pub struct Page;

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;
    const NEEDS_REPOSITORY: bool = false;

    fn update(state: &mut State, msg: Msg, snap: &Snapshot, env: &Env) {
        update(state, msg, &snap.root, env);
    }

    fn build(_: &Snapshot, state: &State, env: &Env) -> View {
        build(state, env)
    }

    fn placeholder(_: Placeholder) -> View {
        View::default()
    }

    fn presets() -> Presets<View> {
        &[
            ("loading", || preset::view(preset::Kind::Loading)),
            ("empty", || preset::view(preset::Kind::Empty)),
            ("normal", || preset::view(preset::Kind::Normal)),
            ("error", || preset::view(preset::Kind::Error)),
            ("detail", || preset::view(preset::Kind::Detail)),
            ("text", || preset::view(preset::Kind::Text)),
            ("changed", || preset::view(preset::Kind::Changed)),
            ("same", || preset::view(preset::Kind::Same)),
            #[cfg(any(test, feature = "testkit"))]
            ("large", || preset::view(preset::Kind::Large)),
            #[cfg(any(test, feature = "testkit"))]
            ("large-detail", || preset::view(preset::Kind::LargeDetail)),
        ]
    }
}

mod preset;
#[cfg(test)]
mod tests;
