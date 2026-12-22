//! The Plan page (IMPLEMENTATION.md section 6, slice B1): `docs/tasks/master-plan.md` rendered,
//! its task index as rows with a status mark, each row checked against the task file the scanner
//! found, and the board check - the assessment's "Board health" findings, so the page and
//! `assess` cannot disagree.
//!
//! The navigation lists Plan only when the file exists (ADR 0002); this page still says so
//! plainly when it does not, because a preset or a deleted file can reach it.

use super::{Env, PageView, Placeholder};
use crate::i18n::{current, tr, trf};
use crate::markdown::Block;
use crate::model::{Graph, NodeKind};
use crate::preview::{self, Preview};
use crate::snapshot::Snapshot;
use serde_json::Value;

/// The plan file, repository-relative.
pub const FILE: &str = "docs/tasks/master-plan.md";

pub enum Msg {
    /// Show the task rows of one status only; "" for all.
    Filter(String),
    /// A link clicked in the plan: a web address opens in the browser.
    OpenLink(String),
}

#[derive(Debug, Default)]
pub struct State {
    pub filter: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    Empty,
    /// A repository is open and it has no plan file.
    NoPlan,
    Normal,
    Error,
}

/// One row of the plan's task index.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub owner: String,
    pub phase: String,
    pub priority: String,
    /// As the plan states it (Planned, Active, Blocked, Pending, Done; anything else as written).
    pub status: String,
    /// The graph node of the task file, or "" when the scanner found none.
    pub node: String,
    /// The `status:` of the task file, or "".
    pub file_status: String,
    /// The plan and the task file disagree.
    pub drift: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardFinding {
    pub severity: String,
    pub rubric: String,
    pub title: String,
    pub evidence: String,
    pub node: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusCount {
    pub status: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub status: Status,
    pub message: String,
    pub file: String,
    pub title: String,
    /// The whole file, rendered.
    pub blocks: Vec<Block>,
    /// After the status filter.
    pub tasks: Vec<Task>,
    pub total_tasks: usize,
    pub counts: Vec<StatusCount>,
    pub filter: String,
    /// The board check: the assessment's Board health findings; empty means it passed.
    pub board: Vec<BoardFinding>,
    pub diagnostics: Vec<String>,
}

pub struct Page;

/// The five states of `docs/templates/TASK.md`, in board order.
pub const STATES: [&str; 5] = ["Planned", "Active", "Blocked", "Pending", "Done"];

/// A status as the board spells it: the five states case-insensitively, the orchestrator-kit
/// folder names (`completed`, `canceled`) mapped onto them, anything else as written.
pub fn canonical_status(s: &str) -> String {
    let t = s.trim().trim_matches('`').trim();
    let lower = t.to_ascii_lowercase();
    match lower.as_str() {
        "completed" | "complete" | "done" => "Done".into(),
        "canceled" | "cancelled" => "Canceled".into(),
        "in progress" | "in-progress" | "active" => "Active".into(),
        _ => STATES.iter().find(|x| x.eq_ignore_ascii_case(t)).map(|x| x.to_string()).unwrap_or_else(|| t.to_string()),
    }
}

/// The rows of every table in `blocks` that has a Task and a Status column.
pub fn task_rows(blocks: &[Block]) -> Vec<Task> {
    let mut out = Vec::new();
    for b in blocks {
        let Block::Table { header, rows, .. } = b else { continue };
        let col = |name: &str| header.iter().position(|h| h.plain.trim().eq_ignore_ascii_case(name));
        let (Some(task), Some(status)) = (col("task"), col("status")) else { continue };
        let cell = |r: &Vec<crate::markdown::Inline>, c: Option<usize>| {
            c.and_then(|c| r.get(c)).map(|x| x.plain.trim().to_string()).unwrap_or_default()
        };
        for r in rows {
            let id = cell(r, Some(task));
            if id.is_empty() {
                continue;
            }
            out.push(Task {
                id,
                title: cell(r, col("title")),
                owner: cell(r, col("owner")),
                phase: cell(r, col("phase")),
                priority: cell(r, col("priority")),
                status: canonical_status(&cell(r, Some(status))),
                ..Task::default()
            });
        }
    }
    out
}

/// Fill each task's node and file status from the graph's task nodes, and mark disagreement.
fn link_tasks(tasks: &mut [Task], g: &Graph) {
    for t in tasks.iter_mut() {
        let found = g.nodes.iter().find(|n| {
            n.kind == NodeKind::Task && (crate::scan::task_id(&n.label) == t.id || n.label == t.id)
        });
        if let Some(n) = found {
            t.node = n.id.clone();
            t.file_status = n.meta.get("status").and_then(Value::as_str).map(canonical_status).unwrap_or_default();
            t.drift = !t.file_status.is_empty() && t.file_status != t.status;
        }
    }
}

fn board(assessment: &Value) -> Vec<BoardFinding> {
    let ja = current() == "ja";
    let pick = |f: &Value, k: &str| {
        let s = if ja { f.get(format!("{k}_ja")).or_else(|| f.get(k)) } else { f.get(k) };
        s.and_then(Value::as_str).unwrap_or_default().to_string()
    };
    assessment
        .get("findings")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter(|f| f.get("rubric").and_then(Value::as_str).is_some_and(|r| r.starts_with("BRD-")))
                .map(|f| BoardFinding {
                    severity: pick(f, "severity"),
                    rubric: pick(f, "rubric"),
                    // Shown as plain text: the rubric's code spans as quotes, not backticks.
                    title: super::text::code_quoted(&pick(f, "title"), ja),
                    evidence: pick(f, "evidence"),
                    node: pick(f, "node"),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The view of the plan file's preview `p`, linked to graph `g`, with `assessment`'s board check.
pub fn from_parts(p: &Preview, g: &Graph, assessment: &Value, state: &State) -> View {
    let (frontmatter, blocks) = match p {
        Preview::Markdown { frontmatter, blocks, .. } => (frontmatter, blocks),
        Preview::Missing(_) => {
            return View {
                status: Status::NoPlan,
                message: trf("This repository has no {}, so there is no plan to show.", &[&FILE]),
                file: FILE.into(),
                ..View::default()
            }
        }
        other => {
            let why = match other {
                Preview::TooLarge { bytes } => trf("{} is {} KB, over what the preview reads.", &[&FILE, &bytes.div_ceil(1024)]),
                _ => trf("{} could not be read.", &[&FILE]),
            };
            return View { status: Status::Error, message: why, file: FILE.into(), ..View::default() };
        }
    };
    let mut all = task_rows(blocks);
    link_tasks(&mut all, g);
    let mut counts: Vec<StatusCount> = Vec::new();
    for t in &all {
        match counts.iter_mut().find(|c| c.status == t.status) {
            Some(c) => c.count += 1,
            None => counts.push(StatusCount { status: t.status.clone(), count: 1 }),
        }
    }
    counts.sort_by_key(|c| STATES.iter().position(|s| *s == c.status).unwrap_or(STATES.len()));
    let total_tasks = all.len();
    let tasks = all.into_iter().filter(|t| state.filter.is_empty() || t.status == state.filter).collect();
    View {
        status: Status::Normal,
        message: String::new(),
        file: FILE.into(),
        title: frontmatter
            .iter()
            .find(|(k, _)| k == "title")
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| tr("Master plan")),
        blocks: blocks.clone(),
        tasks,
        total_tasks,
        counts,
        filter: state.filter.clone(),
        board: board(assessment),
        diagnostics: Vec::new(),
    }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, _snap: &Snapshot, _env: &Env) {
        match msg {
            Msg::Filter(f) => state.filter = f,
            Msg::OpenLink(href) => crate::markdown::open_web(&href),
        }
    }

    fn build(snap: &Snapshot, state: &State, _env: &Env) -> View {
        let p = preview::read(&snap.root, FILE);
        let mut v = from_parts(&p, &snap.model, &snap.assessment, state);
        v.diagnostics = snap.diagnostics.clone();
        v
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View { status: Status::Loading, ..View::default() },
            Placeholder::NoRepository => View {
                status: Status::Empty,
                message: tr("Open a repository to see its master plan."),
                ..View::default()
            },
            Placeholder::Failed(why) => View { status: Status::Error, message: why, ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", || preset(&State::default())),
            ("error", || Page::placeholder(Placeholder::Failed(tr("The scan failed: the repository could not be read.")))),
            ("no-plan", || {
                from_parts(&Preview::Missing(FILE.into()), &Graph::default(), &Value::Null, &State::default())
            }),
            ("filtered", || preset(&State { filter: "Active".into() })),
        ]
    }
}

/// The plan fixture of `hv-core/tests/plan-fixture/` with the golden graph and assessment of the
/// main fixture: preset data compiled in, never read from the machine.
const PLAN: &str = include_str!("../../tests/plan-fixture/docs/tasks/master-plan.md");
const GRAPH: &str = include_str!("../../../../tests/golden/fixture/graph.json");
const ASSESS: &str = include_str!("../../../../tests/golden/fixture/assess.json");

fn preset(state: &State) -> View {
    let p = preview::from_bytes(FILE, PLAN.as_bytes().to_vec());
    let g = Graph::from_value(&serde_json::from_str(GRAPH).unwrap_or(Value::Null));
    let a: Value = serde_json::from_str(ASSESS).unwrap_or(Value::Null);
    from_parts(&p, &g, &a, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::SnapshotService;
    use crate::testkit::Sandbox;
    use std::sync::Arc;

    /// The acceptance case of slice B1: the Plan page shows the fixture plan.
    #[test]
    fn the_page_shows_the_fixture_plan_linked_to_its_task_files() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        std::fs::create_dir_all(root.join("docs/tasks")).unwrap();
        std::fs::write(root.join(FILE), PLAN).unwrap();
        let svc = SnapshotService::open(&root).unwrap();
        let env = Env::new(Arc::new(crate::config::Config::default()));
        let v = Page::build(&svc.current(), &State::default(), &env);
        assert_eq!(v.status, Status::Normal);
        assert_eq!(v.title, "Master plan - example");
        assert!(v.blocks.iter().any(|b| matches!(b, Block::Heading { text, .. } if text.plain == "Task index")));
        assert_eq!(v.total_tasks, 3);
        let t1 = v.tasks.iter().find(|t| t.id == "TASK-01").expect("TASK-01 row");
        assert_eq!(t1.node, "task:TASK-01", "the row is linked to the scanned task file");
        assert_eq!(t1.status, "Active");
        assert!(v.board.iter().all(|f| f.rubric.starts_with("BRD-")));
        assert!(v.counts.iter().any(|c| c.status == "Done" && c.count == 1));

        let filtered = Page::build(&svc.current(), &State { filter: "Done".into() }, &env);
        assert_eq!(filtered.tasks.len(), 1);

        std::fs::remove_file(root.join(FILE)).unwrap();
        assert_eq!(Page::build(&svc.current(), &State::default(), &env).status, Status::NoPlan);
    }

    #[test]
    fn statuses_are_spelled_as_the_board_spells_them() {
        assert_eq!(canonical_status("`done`"), "Done");
        assert_eq!(canonical_status("completed"), "Done");
        assert_eq!(canonical_status("BLOCKED"), "Blocked");
        assert_eq!(canonical_status("Waiting"), "Waiting");
    }

    #[test]
    fn every_preset_builds() {
        for (_, f) in Page::presets() {
            let _ = f();
        }
        assert_eq!(preset(&State::default()).status, Status::Normal);
    }
}
