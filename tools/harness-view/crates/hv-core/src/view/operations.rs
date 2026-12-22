//! The Operations page (slice B3): the closed catalogue grouped by purpose, each entry with what
//! it writes and whether this repository can run it; the plan of one, made before it runs; the
//! running operation's output; and the recent runs from the log.
//!
//! The plan is made here, in the worker. The run itself is a job thread the app starts with the
//! plan this view hands over (`View::plan_ref`), and its progress comes back as `Env::operation`.

use super::{Env, PageView, Placeholder};
use crate::i18n::{n_, tr, trf};
use crate::ops::{self, ArgType, Catalog, Confirm, Kind, Plan, RunState};
use crate::snapshot::Snapshot;
use std::collections::BTreeMap;
use std::sync::Arc;

pub enum Msg {
    /// Open the plan of an operation, with the arguments given so far.
    Prepare(String),
    /// An argument of the open operation changed; the plan is made again.
    SetArg { name: String, value: String },
    ClosePlan,
}

#[derive(Debug, Default)]
pub struct State {
    open: Option<String>,
    args: BTreeMap<String, BTreeMap<String, String>>,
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
    pub code: String,
    pub duration: String,
}

#[derive(Debug, Clone, Default)]
pub struct View {
    pub status: Status,
    pub message: String,
    pub groups: Vec<Group>,
    /// Which Python the scripts run with, or why there is none.
    pub python: String,
    pub plan: Option<PlanView>,
    /// The plan itself, for the job thread that runs it once it is confirmed.
    pub plan_ref: Option<Arc<Plan>>,
    pub run: Option<RunView>,
    pub log: Vec<LogRow>,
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
    ops::log::recent(root, 20)
        .iter()
        .map(|v| LogRow {
            id: v["id"].as_str().unwrap_or_default().into(),
            state: v["state"].as_str().unwrap_or_default().into(),
            code: v["exit"].as_i64().map(|c| c.to_string()).unwrap_or_default(),
            duration: v["duration_ms"].as_u64().map(seconds).unwrap_or_default(),
        })
        .collect()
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
                Some(p) => trf("Scripts run with {}, from the copies bundled in this app.", &[&format!("{} {}", p.program, p.prefix.join(" ")).trim().to_string()]),
                None => tr("Python 3 was not found (python3, python or py -3). Script operations need it; everything else works without."),
            },
            plan,
            plan_ref,
            run: env.operation.as_ref().map(run_view),
            log: log_rows(&snap.root),
        }
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View::default(),
            _ => View { status: Status::Empty, message: tr("Open a repository to run operations on it."), ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", preset_normal),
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

fn preset_normal() -> View {
    let catalog = Catalog::embedded();
    let mut groups = groups(catalog, None);
    for g in &mut groups {
        for o in &mut g.ops {
            if o.id == "spec-check" || o.id == "spec-write" {
                o.unavailable = trf(
                    "This repository's harness has no {}. Run /harness-update to bring it to the version this operation works with.",
                    &[&"docs/specs"],
                );
            }
        }
    }
    View {
        status: Status::Normal,
        groups,
        python: trf("Scripts run with {}, from the copies bundled in this app.", &[&"py -3"]),
        log: vec![
            LogRow { id: "code-graph".into(), state: "succeeded".into(), code: "0".into(), duration: seconds(3200) },
            LogRow { id: "board-check".into(), state: "failed".into(), code: "1".into(), duration: seconds(800) },
        ],
        ..View::default()
    }
}
