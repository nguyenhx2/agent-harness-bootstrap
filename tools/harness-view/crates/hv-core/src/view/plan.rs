//! The Plan page: the task index of `docs/tasks/master-plan.md` as a table, each task checked
//! against the task file the scanner found and shown whole beside the table; the board check - the
//! assessment's "Board health" findings, so the page and `assess` cannot disagree; and the plan as
//! it is written.
//!
//! The navigation lists Plan only when the file exists (ADR 0002); this page still says so
//! plainly when it does not, because a preset or a deleted file can reach it.

use super::assess::{chips, severities, severity_rank, severity_word, Chip};
use super::{Env, PageView, Placeholder};
use crate::i18n::{current, tr, trf};
use crate::markdown::Block;
use crate::model::{Graph, NodeKind};
use crate::frontmatter;
use crate::preview::{self, Preview};
use crate::snapshot::Snapshot;
use crate::table::{self, Query, Row};
use serde_json::Value;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// The plan file, repository-relative.
pub const FILE: &str = "docs/tasks/master-plan.md";

/// The parts of the page, in the order of their tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Tasks,
    Board,
    Written,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Tasks, Tab::Board, Tab::Written];

    pub fn index(self) -> i32 {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0) as i32
    }

    pub fn from_index(i: i32) -> Tab {
        usize::try_from(i).ok().and_then(|i| Tab::ALL.get(i).copied()).unwrap_or_default()
    }
}

/// The filter of the tasks whose file says something else than the plan.
pub const DRIFT: &str = "drift";

pub enum Msg {
    Show(Tab),
    /// The table of tasks.
    Table(table::Msg),
    /// The table of the board check.
    BoardTable(table::Msg),
    /// Show this task in the detail; "" closes it.
    Open(String),
    /// A link clicked in the plan: a web address opens in the browser.
    OpenLink(String),
}

#[derive(Debug)]
pub struct State {
    pub tab: Tab,
    pub query: Query,
    pub board_query: Query,
    /// The id of the task in the detail, or "".
    pub open: String,
}

impl Default for State {
    fn default() -> State {
        State { tab: Tab::default(), query: Query::grouped(), board_query: Query::default(), open: String::new() }
    }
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
    /// What it waits for, as the plan states it.
    pub deps: String,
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
    pub key: String,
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

/// One task whole: what the plan says of it, and its own file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub task: Task,
    /// The first sentence of the title, and the whole title when that is more.
    pub lead: String,
    pub text: String,
    /// Repository-relative, or "" when the scanner found none.
    pub file: String,
    /// The `key: value` lines at the top of the file, as written.
    pub facts: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    /// Why there is no text of the file.
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub status: Status,
    pub tab: Tab,
    pub message: String,
    pub file: String,
    pub title: String,
    /// The whole file, rendered.
    pub blocks: Vec<Block>,
    /// Every task; the table below shows a page of them.
    pub tasks: Vec<Task>,
    pub counts: Vec<StatusCount>,
    pub table: table::View,
    pub chips: Vec<Chip>,
    pub detail: Option<Detail>,
    /// The board check: the assessment's Board health findings; empty means it passed.
    pub board: Vec<BoardFinding>,
    pub board_table: table::View,
    pub board_chips: Vec<Chip>,
    pub diagnostics: Vec<String>,
}

pub struct Page;

/// The five states of `docs/templates/TASK.md`, in board order.
pub const STATES: [&str; 5] = ["Planned", "Active", "Blocked", "Pending", "Done"];

/// A board state in the UI language; anything the board does not define stays as written.
pub fn status_label(status: &str) -> String {
    match status {
        "Planned" => tr("Planned"),
        "Active" => tr("Active"),
        "Blocked" => tr("Blocked"),
        "Pending" => tr("Pending"),
        "Done" => tr("Done"),
        "Canceled" => tr("Canceled"),
        "" => tr("No status"),
        other => other.to_string(),
    }
}

/// The rows of the task table: task, title, status, owner, phase, priority. What is being worked
/// on or stuck comes first, and brings its group; then the plan's own order.
fn task_table_rows(tasks: &[Task], filter: &str) -> Vec<Row> {
    const FIRST: [&str; 4] = ["Active", "Blocked", "Pending", "Planned"];
    let look = |s: &str| match s {
        "Done" => 5,
        "Canceled" => 6,
        _ => FIRST.iter().position(|x| *x == s).unwrap_or(4) as i64,
    };
    let row = |(i, t): (usize, &Task)| {
        let label = status_label(&t.status);
        let note = if t.drift { trf("the task file says {}", &[&status_label(&t.file_status)]) } else { String::new() };
        Row {
            key: t.id.clone(),
            cells: vec![t.id.clone(), t.title.clone(), label.clone(), t.owner.clone(), t.phase.clone(), t.priority.clone()],
            rank: look(&t.status) * 100_000 + i as i64,
            order: vec![(2, look(&t.status))],
            filter: if t.drift && filter == DRIFT { DRIFT.into() } else { t.status.clone() },
            group: label,
            tone: t.status.clone(),
            note,
            ..Row::default()
        }
    };
    tasks.iter().enumerate().map(row).collect()
}

/// The rows of the board check: severity, finding, rule, place.
fn board_rows(board: &[BoardFinding]) -> Vec<Row> {
    let row = |(i, f): (usize, &BoardFinding)| Row {
        key: f.key.clone(),
        cells: vec![severity_word(&f.severity), f.title.clone(), f.rubric.clone(), f.evidence.clone()],
        rank: severity_rank(&f.severity) * 100_000 + i as i64,
        order: vec![(0, severity_rank(&f.severity))],
        filter: f.severity.clone(),
        tone: f.severity.clone(),
        ..Row::default()
    };
    board.iter().enumerate().map(row).collect()
}

/// The widest a heading of a task gets, in columns of a fixed-width font.
const LEAD: usize = 120;

/// The first sentence of a title. In some plans a title is a paragraph; one whose first sentence is
/// long too ends at a pause, or after a word, with "...".
fn first_sentence(title: &str) -> String {
    let after = |i: usize, c: char| title[i + c.len_utf8()..].chars().next();
    let ends = |i: usize, c: char| match c {
        '\u{3002}' | '\u{ff01}' | '\u{ff1f}' => true,
        // Not "e.g. this", "v2.0" or "app.slint": a capital or a digit starts a sentence.
        '.' | '!' | '?' => {
            after(i, c).is_some_and(char::is_whitespace)
                && title[i + 1..].trim_start().chars().next().is_some_and(|n| !n.is_lowercase())
        }
        _ => false,
    };
    let end = title.char_indices().find(|(i, c)| ends(*i, *c)).map_or(title.len(), |(i, c)| i + c.len_utf8());
    let lead = title[..end].trim();
    if UnicodeWidthStr::width(lead) <= LEAD {
        return lead.to_string();
    }
    let mut width = 0;
    let room = lead.char_indices().find(|(_, c)| {
        width += UnicodeWidthChar::width(*c).unwrap_or(0);
        width > LEAD - 3
    });
    let cut = &lead[..room.map_or(lead.len(), |(i, _)| i)];
    // A word is not cut in two; Japanese has no spaces to stop at.
    let cut = cut.rfind([' ', '\u{3001}']).filter(|i| *i > cut.len() / 2).map_or(cut, |i| &cut[..i]);
    format!("{}...", cut.trim_end_matches([' ', ',', ';', ':', '-', '(', '.', '\u{3001}']))
}

/// The task `id` with its file, read through `read`.
fn detail(tasks: &[Task], id: &str, g: &Graph, read: &dyn Fn(&str) -> Preview) -> Option<Detail> {
    let task = tasks.iter().find(|t| !id.is_empty() && t.id == id)?.clone();
    let file = g.nodes.iter().find(|n| n.id == task.node).and_then(|n| n.file.clone()).unwrap_or_default();
    let lead = first_sentence(&task.title);
    let text = if lead == task.title { String::new() } else { task.title.clone() };
    let mut d = Detail { task, lead, text, file, ..Detail::default() };
    if d.file.is_empty() {
        d.note = tr("No file of this task was found in docs/tasks, so there is only what the plan says.");
        return Some(d);
    }
    match read(&d.file) {
        Preview::Markdown { frontmatter, blocks, .. } => (d.facts, d.blocks) = (frontmatter::pairs(&frontmatter), blocks),
        Preview::TooLarge { bytes } => d.note = trf("{} is {} KB, over what the preview reads.", &[&d.file, &bytes.div_ceil(1024)]),
        _ => d.note = trf("{} could not be read.", &[&d.file]),
    }
    Some(d)
}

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
                deps: Some(cell(r, ["deps", "dependencies", "depends on"].iter().find_map(|n| col(n)))).filter(|d| d != "-").unwrap_or_default(),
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
                    key: f.get("key").and_then(Value::as_str).unwrap_or_default().to_string(),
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

/// The view of the plan file's preview `p`, linked to graph `g`, with `assessment`'s board check;
/// `read` gives the file of the task in the detail.
pub fn from_parts(p: &Preview, g: &Graph, assessment: &Value, state: &State, read: &dyn Fn(&str) -> Preview) -> View {
    let (frontmatter, blocks) = match p {
        Preview::Markdown { frontmatter, blocks, .. } => (frontmatter, blocks),
        Preview::Missing(_) => {
            return View {
                status: Status::NoPlan,
                message: trf("This folder has no {}, so there is no plan to show.", &[&FILE]),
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
    let mut tasks = task_rows(blocks);
    link_tasks(&mut tasks, g);
    let mut counts: Vec<StatusCount> = Vec::new();
    for t in &tasks {
        match counts.iter_mut().find(|c| c.status == t.status) {
            Some(c) => c.count += 1,
            None => counts.push(StatusCount { status: t.status.clone(), count: 1 }),
        }
    }
    counts.sort_by_key(|c| STATES.iter().position(|s| *s == c.status).unwrap_or(STATES.len()));
    let query = &state.query;
    let rows = task_table_rows(&tasks, &query.filter);
    let mut names: Vec<(&str, String)> = counts.iter().map(|c| (c.status.as_str(), status_label(&c.status))).collect();
    // One left from before every task was put right still says why the table is empty.
    names.retain(|n| !n.0.is_empty());
    // Counted by their status, whatever the filter is.
    let mut task_chips = chips(&task_table_rows(&tasks, ""), &query.filter, tr("All"), &names);
    let drift = tasks.iter().filter(|t| t.drift).count();
    if drift > 0 || query.filter == DRIFT {
        task_chips.push(Chip { key: DRIFT.into(), label: tr("Differs from its file"), count: drift, on: query.filter == DRIFT });
    }
    let board = board(assessment);
    let board_rows = board_rows(&board);
    View {
        status: Status::Normal,
        tab: state.tab,
        message: String::new(),
        file: FILE.into(),
        title: frontmatter
            .iter()
            .find_map(|f| match &f.value {
                frontmatter::Value::Text(t) if f.key == "title" => Some(t.clone()),
                _ => None,
            })
            .unwrap_or_else(|| tr("Master plan")),
        // The plan as written can be long: only while its tab is on screen.
        blocks: if state.tab == Tab::Written { blocks.clone() } else { Vec::new() },
        table: table::view(&rows, query, table::PAGE_SIZE),
        chips: task_chips,
        detail: detail(&tasks, &state.open, g, read),
        counts,
        tasks,
        board_table: table::view(&board_rows, &state.board_query, table::PAGE_SIZE),
        board_chips: chips(&board_rows, &state.board_query.filter, tr("All"), &severities()),
        board,
        diagnostics: Vec::new(),
    }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, _snap: &Snapshot, _env: &Env) {
        match msg {
            Msg::Show(t) => state.tab = t,
            Msg::Table(m) => state.query.update(m),
            Msg::BoardTable(m) => state.board_query.update(m),
            Msg::Open(id) => state.open = id,
            Msg::OpenLink(href) => crate::markdown::open_web(&href),
        }
    }

    fn build(snap: &Snapshot, state: &State, _env: &Env) -> View {
        let p = preview::read(&snap.root, FILE);
        let mut v = from_parts(&p, &snap.model, &snap.assessment, state, &|rel| preview::read(&snap.root, rel));
        v.diagnostics = snap.diagnostics.clone();
        v
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View { status: Status::Loading, ..View::default() },
            Placeholder::NoRepository => View {
                status: Status::Empty,
                message: tr("Open a folder to see its master plan."),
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
            ("error", || Page::placeholder(Placeholder::Failed(tr("The scan failed: the folder could not be read.")))),
            ("no-plan", || {
                from_parts(&Preview::Missing(FILE.into()), &Graph::default(), &Value::Null, &State::default(), &|f| Preview::Missing(f.into()))
            }),
            ("filtered", || preset(&State { query: Query { filter: "Active".into(), ..Query::default() }, ..State::default() })),
            ("task", || preset(&State { open: "TASK-01".into(), ..State::default() })),
            ("task-no-file", || preset(&State { open: "TASK-03".into(), ..State::default() })),
            ("board", || preset(&State { tab: Tab::Board, ..State::default() })),
            ("written", || preset(&State { tab: Tab::Written, ..State::default() })),
        ]
    }
}

/// The plan fixture of `hv-core/tests/plan-fixture/` with the golden graph and assessment of the
/// main fixture: preset data compiled in, never read from the machine.
const PLAN: &str = include_str!("../../tests/plan-fixture/docs/tasks/master-plan.md");
const TASK: &str = include_str!("../../tests/plan-fixture/docs/tasks/active/TASK-01.md");
const GRAPH: &str = include_str!("../../../../tests/golden/fixture/graph.json");
const ASSESS: &str = include_str!("../../../../tests/golden/fixture/assess.json");

fn preset(state: &State) -> View {
    let p = preview::from_bytes(FILE, PLAN.as_bytes().to_vec());
    let g = Graph::from_value(&serde_json::from_str(GRAPH).unwrap_or(Value::Null));
    let a: Value = serde_json::from_str(ASSESS).unwrap_or(Value::Null);
    from_parts(&p, &g, &a, state, &|rel| preview::from_bytes(rel, TASK.as_bytes().to_vec()))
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
        assert!(v.blocks.is_empty(), "the plan's text is built only for its tab");
        let written = Page::build(&svc.current(), &State { tab: Tab::Written, ..State::default() }, &env);
        assert!(written.blocks.iter().any(|b| matches!(b, Block::Heading { text, .. } if text.plain == "Task index")));
        assert_eq!((v.tasks.len(), v.table.total), (3, 3));
        let t1 = v.tasks.iter().find(|t| t.id == "TASK-01").expect("TASK-01 row");
        assert_eq!(t1.node, "task:TASK-01", "the row is linked to the scanned task file");
        assert_eq!(t1.status, "Active");
        assert!(v.board.iter().all(|f| f.rubric.starts_with("BRD-")));
        assert!(v.counts.iter().any(|c| c.status == "Done" && c.count == 1));

        let done = Query { filter: "Done".into(), ..Query::default() };
        let filtered = Page::build(&svc.current(), &State { query: done, ..State::default() }, &env);
        assert_eq!(filtered.table.matched, 1);

        // The whole task: its row of the plan and its own file.
        let open = |id: &str| Page::build(&svc.current(), &State { open: id.into(), ..State::default() }, &env).detail;
        let d = open("TASK-01").expect("the detail of TASK-01");
        assert_eq!((d.task.owner.as_str(), d.file.as_str(), d.note.as_str()), ("app-dev", "docs/tasks/active/TASK-01.md", ""));
        assert!(d.blocks.iter().any(|b| matches!(b, Block::Paragraph(t) if t.plain.contains("Touches src/app only"))), "{:?}", d.blocks);
        let d = open("TASK-03").expect("a task without a file still opens");
        assert!(d.file.is_empty() && !d.note.is_empty() && d.task.deps == "TASK-02");
        assert!(open("TASK-99").is_none());

        std::fs::remove_file(root.join(FILE)).unwrap();
        assert_eq!(Page::build(&svc.current(), &State::default(), &env).status, Status::NoPlan);
    }

    /// A board of 100: pages of 50, what is worked on first, counts that add up, and the tasks
    /// whose file disagrees behind one chip.
    #[test]
    fn a_large_board_is_grouped_paged_and_counted() {
        use crate::testkit::large;
        let snap = large::snapshot();
        let p = preview::from_bytes(FILE, large::plan_markdown().into_bytes());
        let view = |q: Query| from_parts(&p, &snap.model, &snap.assessment, &State { query: q, ..State::default() }, &|f| Preview::Missing(f.into()));
        let v = view(Query::grouped());
        assert_eq!((v.tasks.len(), v.table.pages), (100, 2));
        assert_eq!(v.table.lines[0].key, status_label("Active"));
        assert_eq!(v.chips.iter().filter(|c| !c.key.is_empty() && c.key != DRIFT).map(|c| c.count).sum::<usize>(), 100);
        let drift = v.tasks.iter().filter(|t| t.drift).count();
        assert!(drift > 0);
        // Such a row has the short status of the others; the words are its note.
        let all = view(Query { search: "the task file says".into(), ..Query::default() });
        let noted: Vec<_> = all.table.lines.iter().filter(|l| !l.group).collect();
        assert!(noted.len() == drift && noted.iter().all(|l| !l.note.is_empty() && !l.cells[2].contains("says")), "{noted:?}");
        assert_eq!(v.chips.last().map(|c| (c.key.as_str(), c.count)), Some((DRIFT, drift)));
        let f = view(Query { filter: DRIFT.into(), ..Query::default() });
        assert_eq!(f.table.matched, drift);
        assert_eq!(f.chips.iter().map(|c| c.count).collect::<Vec<_>>(), v.chips.iter().map(|c| c.count).collect::<Vec<_>>(), "a filter changes a count");
        assert!(v.board_table.total == v.board.len() && !v.board.is_empty());
    }

    #[test]
    fn a_title_that_is_a_paragraph_is_headed_by_its_first_sentence() {
        for whole in ["Wire the login flow", "Upload, e.g. a zip file, to app.slint v2.0", "\u{3042}\u{3044}\u{3046}\u{3002}", ""] {
            assert_eq!(first_sentence(whole), whole);
        }
        assert_eq!(first_sentence("Upload for FR-01. A FEATURE, not a tweak - spec first."), "Upload for FR-01.");
        assert_eq!(first_sentence("\u{3042}\u{3044}\u{3002}\u{3046}\u{3048}\u{3002}"), "\u{3042}\u{3044}\u{3002}");
        // A first sentence that is a paragraph itself stops after a word.
        let long = "word ".repeat(100);
        let lead = first_sentence(&long);
        assert!(lead.ends_with("word...") && lead.len() <= LEAD, "{lead}");
        let kana = "\u{3042}".repeat(200);
        assert!(UnicodeWidthStr::width(first_sentence(&kana).as_str()) <= LEAD);
        // Nothing is lost: the whole title is the text under it.
        let task = |title: &str| Task { id: "T-1".into(), title: title.into(), ..Task::default() };
        let of = |title: &str| detail(&[task(title)], "T-1", &Graph::default(), &|_| Preview::TooLarge { bytes: 0 }).unwrap();
        assert_eq!((of("One. Two.").lead.as_str(), of("One. Two.").text.as_str()), ("One.", "One. Two."));
        assert_eq!((of("One").lead.as_str(), of("One").text.as_str()), ("One", ""));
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
