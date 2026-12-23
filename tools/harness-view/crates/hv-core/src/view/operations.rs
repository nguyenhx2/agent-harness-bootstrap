//! The Operations page (slice B3): the closed catalogue as a table grouped by purpose, each entry
//! with what it writes and whether it can run in this folder; the plan of one, made before it runs;
//! the running operation's output; and the recent runs from the log, on a tab of their own.
//!
//! The plan is made here, in the worker. The run itself is a job thread the app starts with the
//! plan this view hands over (`View::plan_ref`), and its progress comes back as `Env::operation`.

use super::assess::{Chip, chips};
use super::{Env, PageView, Placeholder};
use crate::i18n::{n_, tr, trf};
use crate::ops::{self, ArgType, Catalog, Confirm, Kind, Plan, RunState};
use crate::snapshot::Snapshot;
use crate::table::{self, Row};
use std::collections::BTreeMap;
use std::sync::Arc;

pub enum Msg {
    /// Open the plan of an operation, with the arguments given so far.
    Prepare(String),
    /// An argument of the open operation changed; the plan is made again.
    SetArg { name: String, value: String },
    ClosePlan,
    /// The operations, or the recent runs.
    Show(Tab),
    Table(table::Msg),
    RunsTable(table::Msg),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Operations,
    Runs,
}

#[derive(Debug)]
pub struct State {
    pub tab: Tab,
    /// Grouped by purpose until the user says otherwise.
    pub table: table::Query,
    pub runs: table::Query,
    open: Option<String>,
    args: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for State {
    fn default() -> State {
        State { tab: Tab::default(), table: table::Query::grouped(), runs: table::Query::default(), open: None, args: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    Empty,
    Normal,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArgRow {
    pub name: String,
    pub label: String,
    /// "enum", "id", "path" or "text".
    pub kind: String,
    pub values: Vec<String>,
    pub required: bool,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpRow {
    pub id: String,
    pub title: String,
    pub summary: String,
    /// "native", "script" or "handoff".
    pub kind: String,
    /// "none", "soft" or "hard".
    pub confirm: String,
    pub writes: Vec<String>,
    /// Why it cannot run here; empty when it can.
    pub unavailable: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    pub title: String,
    pub ops: Vec<OpRow>,
}

impl OpRow {
    /// Whether it can run here, as the filter of the table and the tone of the line know it, and in
    /// words.
    fn here(&self, python_missing: bool) -> (&'static str, &'static str, String) {
        if !self.unavailable.is_empty() {
            ("unavailable", "caution", tr("Not in this folder"))
        } else if python_missing && self.kind == "script" {
            ("unavailable", "caution", tr("Needs Python 3"))
        } else if self.kind == "handoff" {
            ("person", "neutral", tr("You run it"))
        } else {
            ("ready", "success", tr("Ready"))
        }
    }

    fn writes_text(&self) -> String {
        match (self.kind.as_str(), self.writes.is_empty()) {
            ("handoff", _) => tr("Runs nothing here"),
            (_, true) => tr("Reads only"),
            _ => self.writes.join(", "),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanView {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub kind: String,
    pub args: Vec<ArgRow>,
    /// The command line exactly as it will run (or, for a handoff, as a person runs it).
    pub command: String,
    pub writes: Vec<String>,
    /// How many files are there now under what it writes, hashed for the check before the run.
    pub hashed: usize,
    pub confirm: String,
    pub phrase: String,
    /// Why there is no plan yet; empty when there is one.
    pub problem: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunView {
    pub run: u64,
    pub id: String,
    pub title: String,
    /// "running", "succeeded", "failed", "cancelled", "timed-out" or "refused".
    pub state: String,
    pub done: bool,
    pub lines: Vec<String>,
    pub dropped: usize,
    pub code: Option<i32>,
    pub elapsed_ms: u64,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogRow {
    pub id: String,
    pub state: String,
    pub code: Option<i64>,
    pub duration_ms: Option<u64>,
    /// When it ended, in seconds since 1970; a run of an app before 2.1 does not say.
    pub at: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct View {
    pub status: Status,
    pub message: String,
    pub tab: Tab,
    pub groups: Vec<Group>,
    pub table: table::View,
    pub chips: Vec<Chip>,
    /// Which Python the scripts run with, or why there is none.
    pub python: String,
    pub python_missing: bool,
    pub plan: Option<PlanView>,
    /// The plan itself, for the job thread that runs it once it is confirmed.
    pub plan_ref: Option<Arc<Plan>>,
    pub run: Option<RunView>,
    pub log: Vec<LogRow>,
    pub runs: table::View,
    pub runs_chips: Vec<Chip>,
}

pub struct Page;

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Native => "native",
        Kind::Script => "script",
        Kind::Handoff => "handoff",
    }
}

fn confirm_name(c: Confirm) -> &'static str {
    match c {
        Confirm::None => "none",
        Confirm::Soft => "soft",
        Confirm::Hard => "hard",
    }
}

const GROUPS: &[(&str, &str)] = &[
    ("check", n_("Checks")),
    ("maps", n_("Maps")),
    ("board", n_("Board and spec")),
    ("handoff", n_("Needs a person")),
];

fn groups(catalog: &Catalog, root: Option<&std::path::Path>) -> Vec<Group> {
    GROUPS
        .iter()
        .map(|(key, title)| Group {
            title: tr(title),
            ops: catalog
                .operations
                .iter()
                .filter(|o| o.group == *key)
                .map(|o| OpRow {
                    id: o.id.clone(),
                    title: tr(&o.title),
                    summary: tr(&o.summary),
                    kind: kind_name(o.kind).into(),
                    confirm: confirm_name(o.confirm).into(),
                    writes: o.writes.clone(),
                    unavailable: root.and_then(|r| ops::unavailable(o, r)).unwrap_or_default(),
                })
                .collect(),
        })
        .filter(|g| !g.ops.is_empty())
        .collect()
}

fn arg_rows(op: &ops::Operation, given: &BTreeMap<String, String>) -> Vec<ArgRow> {
    op.args
        .iter()
        .map(|a| {
            let (kind, values) = match &a.ty {
                ArgType::Enum(v) => ("enum", v.clone()),
                ArgType::Id(_) => ("id", Vec::new()),
                ArgType::Path => ("path", Vec::new()),
                ArgType::Text(_) => ("text", Vec::new()),
            };
            ArgRow {
                name: a.name.clone(),
                label: tr(&a.label),
                kind: kind.into(),
                values,
                required: a.required,
                value: given.get(&a.name).cloned().unwrap_or_default(),
            }
        })
        .collect()
}

/// The plan section for `id`: the plan, or why there is none.
pub fn plan_view(catalog: &Catalog, root: &std::path::Path, id: &str, given: &BTreeMap<String, String>) -> (PlanView, Option<Arc<Plan>>) {
    let Some(op) = catalog.get(id) else {
        return (PlanView { id: id.into(), problem: trf("refused: {} is not an operation this app knows.", &[&id]), ..PlanView::default() }, None);
    };
    let mut v = PlanView {
        id: op.id.clone(),
        title: tr(&op.title),
        summary: tr(&op.summary),
        kind: kind_name(op.kind).into(),
        args: arg_rows(op, given),
        writes: op.writes.clone(),
        confirm: confirm_name(op.confirm).into(),
        ..PlanView::default()
    };
    let given: BTreeMap<String, String> = given.iter().filter(|(_, v)| !v.trim().is_empty()).map(|(k, v)| (k.clone(), v.clone())).collect();
    match ops::plan(catalog, root, id, &given) {
        Ok(p) => {
            v.command = p.display();
            v.hashed = p.hashes.iter().filter(|h| h.1.is_some()).count();
            v.phrase = p.phrase.clone();
            (v, Some(Arc::new(p)))
        }
        Err(e) => {
            v.problem = e;
            (v, None)
        }
    }
}

fn run_view(e: &ops::Event) -> RunView {
    RunView {
        run: e.run,
        id: e.id.clone(),
        title: tr(&e.title),
        state: ops::log::state_name(e.state).into(),
        done: e.state != RunState::Running,
        lines: e.lines.clone(),
        dropped: e.dropped,
        code: e.code,
        elapsed_ms: e.elapsed_ms,
        message: e.message.clone(),
    }
}

fn seconds(ms: u64) -> String {
    trf("{} s", &[&format!("{:.1}", ms as f64 / 1000.0)])
}

fn log_rows(root: &std::path::Path) -> Vec<LogRow> {
    ops::log::recent(root, 200)
        .iter()
        .map(|v| LogRow {
            id: v["id"].as_str().unwrap_or_default().into(),
            state: v["state"].as_str().unwrap_or_default().into(),
            code: v["exit"].as_i64(),
            duration_ms: v["duration_ms"].as_u64(),
            at: v["at"].as_u64(),
        })
        .collect()
}

/// The state of a run in words. The window draws it in the colour of `state_tone`.
pub fn state_label(state: &str) -> String {
    match state {
        "running" => tr("Running"),
        "succeeded" => tr("Succeeded"),
        "failed" => tr("Failed"),
        "cancelled" => tr("Cancelled"),
        "timed-out" => tr("Timed out"),
        "refused" => tr("Refused"),
        other => other.to_string(),
    }
}

fn state_tone(state: &str) -> &'static str {
    match state {
        "succeeded" => "success",
        "running" => "attention",
        "cancelled" => "neutral",
        _ => "critical",
    }
}

/// The table of the catalogue: title, what it does, what it writes, and whether it can run here.
fn op_rows(groups: &[Group], python_missing: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    for g in groups {
        for o in &g.ops {
            let (filter, tone, here) = o.here(python_missing);
            rows.push(Row {
                key: o.id.clone(),
                cells: vec![o.title.clone(), o.summary.clone(), o.writes_text(), here],
                // The catalogue's own order, until a header is clicked.
                rank: rows.len() as i64,
                order: vec![(3, ["ready", "person", "unavailable"].iter().position(|k| *k == filter).unwrap_or(0) as i64)],
                filter: filter.into(),
                group: g.title.clone(),
                tone: tone.into(),
                ..Row::default()
            });
        }
    }
    rows
}

/// The table of the recent runs, newest first.
fn run_rows(log: &[LogRow], now: u64) -> Vec<Row> {
    log.iter()
        .enumerate()
        .map(|(n, l)| Row {
            key: format!("{n}/{}", l.id),
            cells: vec![
                Catalog::embedded().get(&l.id).map_or(l.id.clone(), |o| tr(&o.title)),
                state_label(&l.state),
                l.code.map(|c| c.to_string()).unwrap_or_default(),
                l.duration_ms.map(seconds).unwrap_or_default(),
                l.at.map(|at| super::activity::ago(Some((at * 1000) as _), (now * 1000) as _)).unwrap_or_default(),
            ],
            rank: n as i64,
            order: vec![(2, l.code.unwrap_or(-1)), (3, l.duration_ms.map_or(-1, |d| d as i64)), (4, -(n as i64))],
            filter: if state_tone(&l.state) == "critical" { "bad" } else { "good" }.into(),
            tone: state_tone(&l.state).into(),
            ..Row::default()
        })
        .collect()
}

impl View {
    /// The two tables from the lists, as `state` wants them.
    fn tables(mut self, state: &State, now: u64) -> View {
        let rows = op_rows(&self.groups, self.python_missing);
        let names = [("ready", tr("Ready")), ("person", tr("You run it")), ("unavailable", tr("Cannot run here"))];
        self.chips = chips(&rows, &state.table.filter, tr("All operations"), &names);
        self.table = table::view(&rows, &state.table, table::PAGE_SIZE);
        let rows = run_rows(&self.log, now);
        self.runs_chips = chips(&rows, &state.runs.filter, tr("All runs"), &[("bad", tr("Did not succeed"))]);
        self.runs = table::view(&rows, &state.runs, table::PAGE_SIZE);
        self.tab = state.tab;
        self
    }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, _snap: &Snapshot, _env: &Env) {
        match msg {
            Msg::Prepare(id) => state.open = Some(id),
            Msg::SetArg { name, value } => {
                if let Some(id) = &state.open {
                    state.args.entry(id.clone()).or_default().insert(name, value.replace(['\r', '\n'], " "));
                }
            }
            Msg::ClosePlan => state.open = None,
            Msg::Show(tab) => state.tab = tab,
            Msg::Table(m) => state.table.update(m),
            Msg::RunsTable(m) => state.runs.update(m),
        }
    }

    fn build(snap: &Snapshot, state: &State, env: &Env) -> View {
        let catalog = Catalog::embedded();
        let (plan, plan_ref) = match &state.open {
            Some(id) => {
                let given = state.args.get(id).cloned().unwrap_or_default();
                let (v, p) = plan_view(catalog, &snap.root, id, &given);
                (Some(v), p)
            }
            None => (None, None),
        };
        View {
            status: Status::Normal,
            message: String::new(),
            groups: groups(catalog, Some(&snap.root)),
            python: match ops::python() {
                Some(p) => trf("Scripts run with {}, from this app's own copies and never from the folder.", &[&format!("{} {}", p.program, p.prefix.join(" ")).trim().to_string()]),
                None => tr("Python 3 was not found (python3, python or py -3). Script operations need it; everything else works without."),
            },
            python_missing: ops::python().is_none(),
            plan,
            plan_ref,
            run: env.operation.as_ref().map(run_view),
            log: log_rows(&snap.root),
            ..View::default()
        }
        .tables(state, crate::ops::log::now())
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View::default(),
            _ => View { status: Status::Empty, message: tr("Open a folder to run operations on it."), ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", preset_normal),
            ("runs", || preset_normal().tables(&State { tab: Tab::Runs, ..State::default() }, SAMPLE_NOW)),
            ("no-runs", || {
                let v = View { log: Vec::new(), ..preset_normal() };
                v.tables(&State { tab: Tab::Runs, ..State::default() }, SAMPLE_NOW)
            }),
            ("no-python", || {
                let v = View {
                    python: tr("Python 3 was not found (python3, python or py -3). Script operations need it; everything else works without."),
                    python_missing: true,
                    ..preset_normal()
                };
                v.tables(&State::default(), SAMPLE_NOW)
            }),
            ("error", || {
                let mut v = preset_normal();
                v.plan = Some(PlanView {
                    id: "task-move".into(),
                    title: tr("Move a task"),
                    summary: tr("Change a task's state, with the note the state needs, and keep its board row in step."),
                    kind: "script".into(),
                    confirm: "soft".into(),
                    writes: vec!["docs/tasks/**".into()],
                    args: arg_rows(Catalog::embedded().get("task-move").expect("task-move"), &BTreeMap::from([("task".to_string(), "-h".to_string())])),
                    problem: trf("{}: a value that starts with - is refused.", &[&tr("Task")]),
                    ..PlanView::default()
                });
                v
            }),
            ("plan", || {
                let mut v = preset_normal();
                v.plan = Some(PlanView {
                    id: "code-graph".into(),
                    title: tr("Rebuild the code map"),
                    summary: tr("Module edges from the source, written to the code map and its state file."),
                    kind: "script".into(),
                    command: "python code-graph.py --target C:/work/example-repo".into(),
                    writes: vec!["docs/context/code-graph.md".into(), ".claude/state/code-graph.json".into()],
                    hashed: 2,
                    confirm: "soft".into(),
                    ..PlanView::default()
                });
                v
            }),
            ("handoff", || {
                let mut v = preset_normal();
                v.plan = Some(PlanView {
                    id: "harness-update".into(),
                    title: tr("Update the harness"),
                    summary: tr("Bring the harness to the skill's current version; conflicts need a person's judgment."),
                    kind: "handoff".into(),
                    command: "claude \"/harness-update\"".into(),
                    confirm: "none".into(),
                    ..PlanView::default()
                });
                v
            }),
            ("running", || {
                let mut v = preset_normal();
                v.run = Some(RunView {
                    run: 3,
                    id: "board-check".into(),
                    title: tr("Check the task board"),
                    state: "running".into(),
                    lines: vec!["board-check: 3 task files, 3 rows".into(), "  TASK-01 active/TASK-01-app.md".into()],
                    elapsed_ms: 1400,
                    ..RunView::default()
                });
                v
            }),
            ("done", || {
                let mut v = preset_normal();
                v.run = Some(RunView {
                    run: 3,
                    id: "board-check".into(),
                    title: tr("Check the task board"),
                    state: "failed".into(),
                    done: true,
                    lines: vec![
                        "board-check: 3 task files, 3 rows".into(),
                        "  BRD-02 docs/tasks/active/TASK-03-api.md: the board says Blocked, the file says Active".into(),
                        "board-check: 1 finding".into(),
                    ],
                    code: Some(1),
                    elapsed_ms: 2100,
                    ..RunView::default()
                });
                v
            }),
        ]
    }
}

const SAMPLE_NOW: u64 = 1_790_000_000;

fn preset_normal() -> View {
    let catalog = Catalog::embedded();
    let mut groups = groups(catalog, None);
    for g in &mut groups {
        for o in &mut g.ops {
            if o.id == "spec-check" || o.id == "spec-write" {
                o.unavailable = trf(
                    "This folder's harness has no {}. Run /harness-update to bring it to the version this operation works with.",
                    &[&"docs/specs"],
                );
            }
        }
    }
    View {
        status: Status::Normal,
        groups,
        python: trf("Scripts run with {}, from this app's own copies and never from the folder.", &[&"py -3"]),
        log: vec![
            LogRow { id: "code-graph".into(), state: "succeeded".into(), code: Some(0), duration_ms: Some(3200), at: Some(SAMPLE_NOW - 240) },
            LogRow { id: "board-check".into(), state: "failed".into(), code: Some(1), duration_ms: Some(800), at: Some(SAMPLE_NOW - 7300) },
            LogRow { id: "verify-plan".into(), state: "cancelled".into(), code: None, duration_ms: Some(61_000), at: Some(SAMPLE_NOW - 90_000) },
            LogRow { id: "docs-graph".into(), state: "timed-out".into(), code: None, duration_ms: Some(120_000), at: None },
        ],
        ..View::default()
    }
    .tables(&State::default(), SAMPLE_NOW)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell<'a>(v: &'a table::View, key: &str, n: usize) -> &'a str {
        let l = v.lines.iter().find(|l| l.key == key).unwrap_or_else(|| panic!("no line {key}"));
        &l.cells[n]
    }

    #[test]
    fn every_operation_is_listed_under_its_purpose_with_whether_it_can_run_here() {
        let v = preset_normal();
        let all = Catalog::embedded().operations.len();
        assert_eq!((v.table.total, v.chips[0].count), (all, all));
        assert_eq!(v.chips[1..].iter().map(|c| c.count).sum::<usize>(), all);
        // In the catalogue's order, not the alphabet's.
        let titles: Vec<&str> = v.table.lines.iter().filter(|l| l.group).map(|l| l.key.as_str()).collect();
        assert_eq!(titles, v.groups.iter().map(|g| g.title.as_str()).collect::<Vec<_>>());
        assert_eq!(cell(&v.table, "spec-check", 3), tr("Not in this folder"));
        assert_eq!(cell(&v.table, "harness-update", 3), tr("You run it"));
        assert_eq!((cell(&v.table, "board-check", 2), cell(&v.table, "board-check", 3)), (tr("Reads only").as_str(), tr("Ready").as_str()));
        assert!(cell(&v.table, "code-graph", 2).contains("code-graph.md"), "what it writes is not said");
        // Without Python a script is not called ready; what needs none is as before.
        let v = View { python_missing: true, ..v }.tables(&State::default(), SAMPLE_NOW);
        assert_eq!(cell(&v.table, "board-check", 3), tr("Needs Python 3"));
        assert_eq!(cell(&v.table, "harness-update", 3), tr("You run it"));
    }

    #[test]
    fn the_plan_of_what_cannot_run_here_says_why() {
        let sb = crate::testkit::Sandbox::new();
        let root = sb.dir.join("bare");
        std::fs::create_dir_all(&root).unwrap();
        let g = groups(Catalog::embedded(), Some(&root));
        let off = g.iter().flat_map(|g| &g.ops).find(|o| !o.unavailable.is_empty()).expect("an operation a bare folder cannot run");
        let (p, plan) = plan_view(Catalog::embedded(), &root, &off.id, &BTreeMap::new());
        assert!(plan.is_none() && p.problem.contains(&off.unavailable), "{:?}", p.problem);
    }

    #[test]
    fn the_runs_are_newest_first_and_sort_by_what_they_mean() {
        let v = preset_normal();
        let names = |v: &table::View| v.lines.iter().map(|l| l.key.split_once('/').unwrap().1.to_string()).collect::<Vec<_>>();
        assert_eq!(names(&v.runs), ["code-graph", "board-check", "verify-plan", "docs-graph"]);
        assert_eq!(v.runs.lines[1].cells[0], tr("Check the task board"), "the id is shown instead of the name");
        let sorted = |col: usize| {
            let mut st = State::default();
            st.runs.update(table::Msg::Sort(col));
            names(&preset_normal().tables(&st, SAMPLE_NOW).runs)
        };
        // 0.8 s before 3.2 s before 61 s before 120 s, which the text does not give.
        assert_eq!(sorted(3), ["board-check", "code-graph", "verify-plan", "docs-graph"]);
        assert_eq!(v.runs_chips[1].count, 2);
        // A run of an older app has no time, and says nothing rather than something wrong.
        assert_eq!(v.runs.lines[3].cells[4], "");
    }
}
