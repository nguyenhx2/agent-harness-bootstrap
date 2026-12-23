//! The Plan page (ADR 0018): the tasks of `docs/tasks/master-plan.md` as a tree that opens and
//! closes, each checked against its own file, with a preview beside it whose links lead to other
//! tasks, agents, requirements and files; the board check - the assessment's "Board health" findings,
//! so the page and `assess` cannot disagree; and the plan as it is written.
//!
//! The navigation lists Plan only when the file exists (ADR 0002); this page still says so
//! plainly when it does not, because a preset or a deleted file can reach it.

pub mod read;
pub mod tree;

use super::assess::{chips, severities, severity_rank, severity_word, Chip};
use super::facts::{self, Fact, Said};
use super::links::{self, Go};
use super::{detail, harness, Env, PageView, Placeholder};
use crate::code::Code;
use crate::config::RepoPrefs;
use crate::frontmatter::{self, Field};
use crate::i18n::{current, tr, trf};
use crate::markdown::{self, Block, LinkTarget};
use crate::model::{Graph, NodeKind};
use crate::preview::{self, Preview};
use crate::snapshot::Snapshot;
use crate::table::{self, Query, Row};
use read::{Names, Plan, To};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tree::{By, Col, Folds};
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
/// The filter of the tasks with something wrong about what they wait for.
pub const PROBLEMS: &str = "problems";

pub enum Msg {
    Show(Tab),
    /// Look for tasks.
    Search(String),
    /// Choose a filter chip; the chosen one again clears it.
    Filter(String),
    /// Every task again: no search, no filter.
    Clear,
    /// A heading was clicked: sort by it, turn it around, and back to the plan's own order.
    Sort(Col),
    Group(By),
    /// Open or close a group or a task of the tree.
    Fold(String, bool),
    FoldAll(bool),
    /// The table of the board check.
    BoardTable(table::Msg),
    /// What follows was asked for in this group of the tree.
    In(String),
    /// Show this task in the preview; "" closes it.
    Open(String),
    /// A link: a web address, a file of the folder, or one of the app's own (`links::Go`).
    OpenLink(String),
    /// What was in the preview before.
    Back,
    /// The whole file instead of the one section.
    WholeFile,
    /// The preview was made this wide.
    Pane(u32),
}

/// What the preview shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// A task by its key.
    Task(String),
    File { rel: String, section: Option<String> },
}

/// The most places Back goes through.
const PLACES: usize = 50;

type Homes = BTreeMap<String, String>;

#[derive(Debug, Default)]
pub struct State {
    pub tab: Tab,
    pub search: String,
    pub filter: String,
    /// Groups closed while something is searched for.
    pub shut: BTreeSet<String>,
    pub board_query: Query,
    /// What was opened, the last on screen, each with the tab it was opened from.
    pub places: Vec<(Place, Tab)>,
    /// The row to bring into view instead of the task: a phase a link led to.
    pub focus: String,
    /// The group the user works in: a task with two owners stands in two.
    pub group: String,
    /// The search and the filter were cleared to show this task.
    pub cleared: String,
    /// Where each requirement is, for a root and a generation.
    homes: Mutex<Option<(PathBuf, u64, Arc<Homes>)>>,
}

impl State {
    /// The preview of `key`, as a click on it gives.
    pub fn at_task(key: &str) -> State {
        State { places: vec![(Place::Task(key.into()), Tab::Tasks)], ..State::default() }
    }

    fn narrowed(&self) -> bool {
        !self.search.trim().is_empty() || !self.filter.is_empty()
    }

    fn go(&mut self, to: Place) {
        if self.places.last().is_none_or(|p| p.0 != to) {
            self.places.push((to, self.tab));
            if self.places.len() > PLACES {
                self.places.remove(0);
            }
        }
        self.focus.clear();
        self.tab = Tab::Tasks;
    }

    fn homes(&self, snap: &Snapshot) -> Arc<Homes> {
        let mut c = self.homes.lock().unwrap_or_else(|e| e.into_inner());
        match c.as_ref() {
            Some((root, generation, h)) if *root == snap.root && *generation == snap.generation => h.clone(),
            _ => {
                let h = Arc::new(links::homes(&snap.root));
                *c = Some((snap.root.clone(), snap.generation, h.clone()));
                h
            }
        }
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
    /// The id, and `#2` after it for one the plan has again.
    pub key: String,
    pub id: String,
    pub title: String,
    pub owner: String,
    pub phase: String,
    /// `read::phase_key` of the phase.
    pub phase_key: String,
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
    /// What is wrong with it: tasks that wait for each other, one that is not there.
    pub problems: Vec<String>,
}

impl Task {
    /// What its menu is asked for with: the node of its file, or the id the plan writes.
    pub fn menu_key(&self) -> String {
        if self.node.is_empty() { self.id.clone() } else { self.node.clone() }
    }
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

/// What the preview shows: a task with its own file, or a file a link led to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    /// `None` for a file.
    pub task: Option<Task>,
    /// The id of the task, or the name of the file or of its section.
    pub title: String,
    /// The first sentence of the title, and the whole title when that is more.
    pub lead: String,
    pub text: String,
    /// The node of the harness it is, or "".
    pub node: String,
    /// Repository-relative, or "" when the scanner found none.
    pub file: String,
    /// Only one section of the file is shown.
    pub section: bool,
    pub facts: Vec<Fact>,
    pub blocks: Vec<Block>,
    /// The text of a file that is not Markdown.
    pub code: Arc<Code>,
    /// Why there is no text of the file.
    pub note: String,
    /// There is something to go back to.
    pub back: bool,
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
    /// Every task, in the order of the plan.
    pub tasks: Vec<Task>,
    pub counts: Vec<StatusCount>,
    pub tree: tree::Tree,
    /// The row to bring into view.
    pub at: Option<usize>,
    pub by: By,
    pub sort: Option<(Col, bool)>,
    pub search: String,
    pub chips: Vec<Chip>,
    /// What to know about the rows: where they are from, or that a search was cleared.
    pub notice: String,
    /// The width the preview was left at, 0 for never.
    pub pane: u32,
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
        "Superseded" => tr("Superseded"),
        "" => tr("No status"),
        other => other.to_string(),
    }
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

/// What the head of a file says as `key`, in one line.
fn said_as(head: &[Field], key: &str) -> Option<String> {
    head.iter().find(|f| f.key == key).and_then(|f| match &f.value {
        frontmatter::Value::Text(t) => Some(t.clone()),
        frontmatter::Value::List(l) => Some(l.join(", ")),
        _ => None,
    })
}

/// What the preview is made from.
struct Sources<'a> {
    plan: &'a Plan,
    names: Names<'a>,
    g: &'a Graph,
    homes: &'a Homes,
    read: &'a dyn Fn(&str) -> Preview,
}

impl Sources<'_> {
    /// Where the word `w` of a text leads: a task of the plan, or an id with a heading of its own.
    fn find(&self, w: &str) -> Option<Go> {
        // A bare number in a sentence is a number.
        let id = w.contains(|c: char| c.is_ascii_digit()) && !w.starts_with(|c: char| c.is_ascii_digit());
        match self.names.task(w, "").filter(|_| id) {
            Some(i) => Some(Go::Task(self.plan.tasks[i].key.clone())),
            None => self.homes.contains_key(w).then(|| Go::Id(w.into())),
        }
    }

    /// `own`: what the text is about, which is no link in it.
    fn linked(&self, mut blocks: Vec<Block>, own: Option<&Go>) -> Vec<Block> {
        links::each(&mut blocks, &|i| links::linked(i, &|w| self.find(w).filter(|go| Some(go) != own)));
        blocks
    }

    fn task_chip(&self, i: usize, text: &str) -> facts::Chip {
        let t = &self.plan.tasks[i];
        let tip = if t.title.is_empty() { status_label(&t.status) } else { format!("{} ({})", t.title, status_label(&t.status)) };
        facts::Chip { go: Go::Task(t.key.clone()).href(), kind: "task".into(), menu: ("task".into(), t.menu_key()), tip, ..facts::Chip::text(text) }
    }

    fn deps(&self, i: usize) -> Vec<facts::Chip> {
        let chip = |d: &read::Dep| {
            let mut c = match &d.to {
                To::Task(i) => self.task_chip(*i, &if d.text.contains(' ') { d.text.clone() } else { self.plan.tasks[*i].id.clone() }),
                To::File(node) => facts::Chip { tip: tr("It has a file and no row in the plan."), ..facts::Chip::node(&d.text, node, "task") },
                To::Missing => facts::Chip { missing: tr("There is no such task."), ..facts::Chip::text(&d.text) },
                To::Words => facts::Chip::text(&d.text),
            };
            if d.file_only {
                c.tip = [c.tip, tr("Only the task file says so.")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
            }
            c
        };
        self.plan.needs[i].iter().map(chip).collect()
    }

    fn agents(&self, text: &str) -> Vec<facts::Chip> {
        match facts::fact(self.g, "", "owner", &Value::String(text.into())).map(|f| f.said) {
            Some(Said::Chips(c)) => c,
            _ => Vec::new(),
        }
    }

    /// `FR-02, FR-06` or `FR-01..FR-10`.
    fn requirements(&self, text: &str) -> Vec<facts::Chip> {
        let mut out: Vec<facts::Chip> = Vec::new();
        for piece in facts::list(text) {
            let ids: Vec<String> = match links::ids(&piece)[..] {
                [a, b] if piece.contains("..") => links::range(a, b).unwrap_or_else(|| vec![a.into(), b.into()]),
                ref ids => ids.iter().map(|i| i.to_string()).collect(),
            };
            if ids.is_empty() {
                out.push(facts::Chip::text(&piece));
            }
            for id in ids {
                out.push(match self.homes.get(&id) {
                    Some(rel) => facts::Chip { go: Go::Id(id.clone()).href(), kind: "doc".into(), menu: ("file".into(), rel.clone()), tip: rel.clone(), ..facts::Chip::text(&id) },
                    None => facts::Chip { missing: tr("No document in docs has a heading for it."), ..facts::Chip::text(&id) },
                });
            }
        }
        out
    }

    /// A field at the top of a file.
    fn fact(&self, rel: &str, field: &Field) -> Fact {
        let mut f = facts::of_field(self.g, rel, field);
        if field.key == "fr" {
            let c = self.requirements(&said_as(std::slice::from_ref(field), "fr").unwrap_or_default());
            if !c.is_empty() {
                f.said = Said::Chips(c);
            }
        }
        // A path that can be read opens.
        if let Said::Text(t) = &f.said
            && t.contains('/')
            && !t.contains(char::is_whitespace)
            && matches!(markdown::link_target("", t), Some(LinkTarget::File(x)) if x == *t && !matches!((self.read)(&x), Preview::Missing(_) | Preview::Refused(_)))
        {
            f.said = Said::Chips(vec![facts::Chip::file(t)]);
        }
        f
    }

    fn task(&self, i: usize) -> Detail {
        let task = self.plan.tasks[i].clone();
        let file = self.g.node(&task.node).and_then(|n| n.file.clone()).unwrap_or_default();
        let lead = first_sentence(&task.title);
        let text = if lead == task.title { String::new() } else { task.title.clone() };
        let mut d = Detail { title: task.id.clone(), lead, text, node: task.node.clone(), ..Detail::default() };
        let mut head = Vec::new();
        if file.is_empty() {
            d.note = tr("No file of this task was found in docs/tasks, so there is only what the plan says.");
        } else {
            head = self.body(&mut d, &file, None, Some(&Go::Task(task.key.clone())));
        }
        let of = |key: &str| said_as(&head, key).map(|v| read::said(&v)).unwrap_or_default();
        // The plan's value, and the file's under it where that is another one.
        let mut add = |key: &str, plan: Vec<facts::Chip>, file: Vec<facts::Chip>| {
            if !plan.is_empty() {
                // A single word that leads nowhere is text, as the other facts are.
                let word = plan.len() == 1 && plan[0].go.is_empty() && plan[0].missing.is_empty();
                d.facts.push(Fact::new(key, if word { Said::Text(plan[0].text.clone()) } else { Said::Chips(plan) }));
            }
            if !file.is_empty() {
                let f = Fact::new(key, Said::Chips(file));
                d.facts.push(Fact { label: trf("{} in the task file", &[&f.label]), ..f });
            }
        };
        let words = |t: &str| if t.is_empty() { Vec::new() } else { vec![facts::Chip::text(t)] };
        let sorted = |t: &str| read::owners(t).into_iter().collect::<BTreeSet<_>>();
        let owner = of("owner");
        let other = !owner.is_empty() && sorted(&owner) != sorted(&task.owner);
        add("owner", self.agents(&task.owner), if other { self.agents(&owner) } else { Vec::new() });
        let phase = self.plan.phases.iter().find(|p| p.key == task.phase_key).map(|p| facts::Chip { go: Go::Phase(p.key.clone()).href(), tip: p.goal.clone(), ..facts::Chip::text(tree::phase_name(&p.name)) });
        let said = of("phase");
        let other = !said.is_empty() && read::phase_key(&said) != read::phase_key(&task.phase);
        add("phase", phase.into_iter().collect(), if other { words(&said) } else { Vec::new() });
        let said = of("priority");
        let other = !said.eq_ignore_ascii_case(&task.priority);
        add("priority", words(&task.priority), if other { words(&said) } else { Vec::new() });
        add("deps", self.deps(i), Vec::new());
        let needed: Vec<_> = self.plan.needed[i].iter().map(|n| self.task_chip(*n, &self.plan.tasks[*n].id)).collect();
        if !needed.is_empty() {
            d.facts.push(Fact { label: tr("Needed by"), said: Said::Chips(needed), ..Fact::default() });
        }
        let told = ["id", "title", "status", "owner", "agent", "phase", "priority", "deps", "depends_on"];
        // The comments of the template and what was left empty say nothing of this task.
        let empty = |f: &Fact| matches!(&f.said, Said::Comment(_)) || matches!(&f.said, Said::Chips(c) if c.is_empty()) || matches!(&f.said, Said::Text(t) if t.is_empty());
        let rest: Vec<Fact> = head.iter().filter(|f| !told.contains(&f.key.as_str())).map(|f| Fact { note: String::new(), ..self.fact(&file, f) }).filter(|f| !empty(f)).collect();
        d.facts.extend(rest);
        d.task = Some(task);
        d
    }

    fn file(&self, rel: &str, section: Option<&str>) -> Detail {
        let node = self.g.nodes.iter().find(|n| n.file.as_deref() == Some(rel));
        let mut d = Detail { title: section.unwrap_or(rel.rsplit('/').next().unwrap_or(rel)).into(), node: node.map(|n| n.id.clone()).unwrap_or_default(), ..Detail::default() };
        let head = self.body(&mut d, rel, section, section.map(|id| Go::Id(id.into())).as_ref());
        if !d.section {
            d.facts = head.iter().map(|f| self.fact(rel, f)).collect();
        }
        d
    }

    /// Read `rel` into `d`; returns the lines at its top.
    fn body(&self, d: &mut Detail, rel: &str, section: Option<&str>, own: Option<&Go>) -> Vec<Field> {
        d.file = rel.into();
        let mut head = Vec::new();
        match (self.read)(rel) {
            Preview::Markdown { frontmatter, blocks, .. } => {
                let part = section.map(|id| links::section(&blocks, id)).unwrap_or_default();
                d.section = !part.is_empty();
                d.blocks = self.linked(if d.section { part } else { blocks }, own);
                head = frontmatter;
            }
            p => match detail::shown(self.g, rel, &p, false, false) {
                detail::Shown::Code(c) => d.code = c,
                detail::Shown::Note(n) => d.note = n,
                _ => {}
            },
        }
        head
    }

    /// The plan as it is written: its task ids lead to the tasks, its phases to theirs.
    fn written(&self, blocks: &[Block]) -> Vec<Block> {
        let mut out = blocks.to_vec();
        let whole = |c: &mut markdown::Inline, go: Go| {
            if !c.is_empty() && !c.md.contains("](") {
                c.md = format!("[{}]({})", c.md, go.href());
            }
        };
        let phase = |c: &mut markdown::Inline| {
            let key = read::phase_key(&c.plain);
            if self.plan.phases.iter().any(|p| p.key == key) {
                whole(c, Go::Phase(key));
            }
        };
        for (block, col, ..) in read::phase_tables(blocks) {
            if let Block::Table { rows, .. } = &mut out[block] {
                rows.iter_mut().filter_map(|r| r.get_mut(col)).for_each(phase);
            }
        }
        for (block, columns) in read::indexes(blocks) {
            let Block::Table { rows, .. } = &mut out[block] else { continue };
            for r in rows {
                let near = r.get(columns.task).map(|c| c.plain.clone()).unwrap_or_default();
                if let Some(c) = columns.deps.and_then(|i| r.get_mut(i)) {
                    // Here a bare number is a task.
                    *c = links::linked(c, &|w| match &self.names.deps(w, &near)[..] {
                        [(_, To::Task(i))] => Some(Go::Task(self.plan.tasks[*i].key.clone())),
                        _ => None,
                    });
                }
                if let Some(c) = columns.phase.and_then(|i| r.get_mut(i)) {
                    phase(c);
                }
            }
        }
        self.linked(out, None)
    }
}

/// A status as the board spells it: the five states case-insensitively, the orchestrator-kit
/// folder names (`completed`, `canceled`) mapped onto them, anything else as written.
pub fn canonical_status(s: &str) -> String {
    let t = s.trim().trim_matches('`').trim();
    let lower = t.to_ascii_lowercase();
    match lower.as_str() {
        "completed" | "complete" | "done" => "Done".into(),
        "\u{5b8c}\u{4e86}" | "\u{6e08}" | "\u{6e08}\u{307f}" => "Done".into(),
        "canceled" | "cancelled" | "\u{4e2d}\u{6b62}" => "Canceled".into(),
        "superseded" => "Superseded".into(),
        "in progress" | "in-progress" | "active" | "doing" | "\u{9032}\u{884c}\u{4e2d}" | "\u{4f5c}\u{696d}\u{4e2d}" => "Active".into(),
        "todo" | "to do" | "\u{672a}\u{7740}\u{624b}" | "\u{4e88}\u{5b9a}" => "Planned".into(),
        "\u{4fdd}\u{7559}" => "Pending".into(),
        _ => STATES.iter().find(|x| x.eq_ignore_ascii_case(t)).map(|x| x.to_string()).unwrap_or_else(|| t.to_string()),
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

/// The head of the plan file and its blocks, with the rows Markdown lost.
fn blocks_of(p: &Preview) -> Option<(&[Field], Cow<'_, [Block]>)> {
    let Preview::Markdown { frontmatter, blocks, code } = p else { return None };
    let blocks = match read::mended(code.text()) {
        Some(whole) => Cow::Owned(markdown::parse_at(FILE, markdown::split_frontmatter(&whole).1)),
        None => Cow::Borrowed(blocks.as_slice()),
    };
    Some((frontmatter, blocks))
}

/// What a view is made from, besides the state of the page.
pub struct Parts<'a> {
    /// The plan file.
    pub plan: &'a Preview,
    pub graph: &'a Graph,
    pub assessment: &'a Value,
    pub prefs: &'a RepoPrefs,
    /// Where each requirement is; asked only when a text is shown.
    pub homes: &'a dyn Fn() -> Arc<Homes>,
    /// Any other file.
    pub read: &'a dyn Fn(&str) -> Preview,
}

/// How the tasks are grouped: what was chosen here, or by phase in a plan that has any.
fn grouping(prefs: &RepoPrefs, plan: &Plan) -> By {
    By::parse(&prefs.plan_group).unwrap_or(if plan.phases.is_empty() { By::Status } else { By::Phase })
}

fn status_chips(tasks: &[Task], counts: &[StatusCount], filter: &str) -> Vec<Chip> {
    let chip = |key: &str, label, count| Chip { key: key.into(), label, count, on: filter == key };
    let mut out = vec![chip("", tr("All"), tasks.len())];
    out.extend(counts.iter().filter(|c| !c.status.is_empty()).map(|c| chip(&c.status, status_label(&c.status), c.count)));
    let count = |f: &dyn Fn(&Task) -> bool| tasks.iter().filter(|t| f(t)).count();
    // One that is on stays when its last task was put right: it says why the tree is empty.
    for (key, label, n) in [(DRIFT, tr("Differs from its file"), count(&|t| t.drift)), (PROBLEMS, tr("Dependency problems"), count(&|t| !t.problems.is_empty()))] {
        if n > 0 || filter == key {
            out.push(chip(key, label, n));
        }
    }
    if !out.iter().any(|c| c.on) {
        out.push(chip(filter, status_label(filter), 0));
    }
    out
}

pub fn from_parts(from: &Parts, state: &State) -> View {
    let Some((frontmatter, blocks)) = blocks_of(from.plan) else {
        if let Preview::Missing(_) = from.plan {
            return View {
                status: Status::NoPlan,
                message: trf("This folder has no {}, so there is no plan to show.", &[&FILE]),
                file: FILE.into(),
                ..View::default()
            }
        }
        let why = match from.plan {
            Preview::TooLarge { bytes } => trf("{} is {} KB, over what the preview reads.", &[&FILE, &bytes.div_ceil(1024)]),
            _ => trf("{} could not be read.", &[&FILE]),
        };
        return View { status: Status::Error, message: why, file: FILE.into(), ..View::default() };
    };
    let plan = read::plan(&blocks, from.graph);
    let mut counts: Vec<StatusCount> = Vec::new();
    for t in &plan.tasks {
        match counts.iter_mut().find(|c| c.status == t.status) {
            Some(c) => c.count += 1,
            None => counts.push(StatusCount { status: t.status.clone(), count: 1 }),
        }
    }
    counts.sort_by_key(|c| STATES.iter().position(|s| *s == c.status).unwrap_or(STATES.len()));
    let by = grouping(from.prefs, &plan);
    let place = state.places.last();
    let selected = if let Some((Place::Task(k), _)) = place { k.as_str() } else { "" };
    let folds = Folds { open: &from.prefs.plan_open, closed: &from.prefs.plan_closed };
    let sort = tree::sort_of(&from.prefs.plan_sort);
    let ask = tree::Ask { by, search: &state.search, filter: &state.filter, sort, folds, shut: &state.shut, selected };
    let tree = tree::tree(&plan, &ask);
    let find = |f: &dyn Fn(&tree::Row) -> bool| tree.rows.iter().position(f);
    let at = if state.focus.is_empty() { find(&|r| r.selected && r.group == state.group).or_else(|| find(&|r| r.selected)) } else { find(&|r| r.key == state.focus) };
    let texts = state.tab == Tab::Written || place.is_some();
    let homes = if texts { (from.homes)() } else { Arc::default() };
    let sources = Sources { plan: &plan, names: Names::of(&plan.tasks, from.graph), g: from.graph, homes: &homes, read: from.read };
    let detail = place.and_then(|(p, came)| {
        let d = match p {
            Place::Task(key) => sources.task(plan.at(key)?),
            Place::File { rel, section } => sources.file(rel, section.as_deref()),
        };
        Some(Detail { back: state.places.len() > 1 || *came != Tab::Tasks, ..d })
    });
    // The plan as written can be long: only while its tab is on screen.
    let written = if state.tab == Tab::Written { sources.written(&blocks) } else { Vec::new() };
    let board = board(from.assessment);
    let board_rows = board_rows(&board);
    View {
        status: Status::Normal,
        tab: state.tab,
        message: String::new(),
        file: FILE.into(),
        title: said_as(&frontmatter, "title").unwrap_or_else(|| tr("Master plan")),
        blocks: written,
        tree,
        at,
        by,
        sort,
        search: state.search.clone(),
        chips: status_chips(&plan.tasks, &counts, &state.filter),
        notice: if !state.cleared.is_empty() {
            trf("The search and the filter were cleared: they hid {}.", &[&state.cleared])
        } else if plan.from_files && !plan.tasks.is_empty() {
            tr("The plan lists no tasks, so these are the task files in docs/tasks.")
        } else {
            String::new()
        },
        pane: from.prefs.plan_pane,
        detail,
        counts,
        board_table: table::view(&board_rows, &state.board_query, table::PAGE_SIZE),
        board_chips: chips(&board_rows, &state.board_query.filter, tr("All"), &severities()),
        board,
        diagnostics: Vec::new(),
        tasks: plan.tasks,
    }
}

/// The plan of `snap` again, for a message that needs to know what is in it.
fn plan_of(snap: &Snapshot) -> Plan {
    blocks_of(&preview::read(&snap.root, FILE)).map(|(_, b)| read::plan(&b, &snap.model)).unwrap_or_default()
}

fn fold(p: &mut RepoPrefs, key: String, open: bool) {
    let (into, from) = if open { (&mut p.plan_open, &mut p.plan_closed) } else { (&mut p.plan_closed, &mut p.plan_open) };
    from.remove(&key);
    into.insert(key);
}

/// Go where `go` leads.
fn follow(state: &mut State, go: Go, snap: &Snapshot, env: &Env) {
    let plan = plan_of(snap);
    // A task file is its task; another file is itself.
    let of_file = |rel: &str, section: Option<String>| {
        let node = snap.model.nodes.iter().find(|n| n.kind == NodeKind::Task && n.file.as_deref() == Some(rel));
        match node.and_then(|n| plan.tasks.iter().find(|t| t.node == n.id)) {
            Some(t) => Place::Task(t.key.clone()),
            None => Place::File { rel: rel.into(), section },
        }
    };
    let to = match go {
        Go::Task(key) => plan.at(&key).map(|_| Place::Task(key)),
        Go::Node(id) => snap.model.node(&id).and_then(|n| n.file.as_deref()).map(|f| of_file(f, None)),
        Go::File(rel) => Some(of_file(&rel, None)),
        Go::Id(id) => state.homes(snap).get(&id).map(|rel| of_file(rel, Some(id.clone()))),
        Go::Phase(key) => {
            let key = By::Phase.key(&key);
            state.tab = Tab::Tasks;
            (state.search, state.filter) = Default::default();
            state.focus = key.clone();
            harness::save_prefs(&snap.root, |p| {
                p.plan_group = By::Phase.as_str().into();
                fold(p, key, true);
            });
            return;
        }
    };
    let Some(to) = to else { return };
    state.go(to);
    reveal(state, &plan, snap, env);
}

/// Make the task on screen one that stands in the tree: its group is opened, and a search or a filter
/// that hides it is cleared, which the page then says.
fn reveal(state: &mut State, plan: &Plan, snap: &Snapshot, env: &Env) {
    let Some((Place::Task(key), _)) = state.places.last() else { return };
    let prefs = env.config.repo(&snap.root);
    let by = grouping(&prefs, plan);
    let start = format!("{}:", by.as_str());
    let groups: Vec<String> = tree::holders(plan, key).into_iter().filter(|k| k.starts_with(&start)).collect();
    if state.narrowed() {
        let open = BTreeSet::new();
        let folds = Folds { open: &open, closed: &open };
        let ask = tree::Ask { by, search: &state.search, filter: &state.filter, sort: None, folds, shut: &open, selected: key };
        if tree::tree(plan, &ask).rows.iter().any(|r| r.selected) {
            groups.iter().for_each(|k| {
                state.shut.remove(k);
            });
            return;
        }
        state.cleared = plan.at(key).map(|i| plan.tasks[i].id.clone()).unwrap_or_default();
        (state.search, state.filter) = Default::default();
    }
    if !groups.is_empty() && !groups.iter().any(|k| prefs.plan_open.contains(k)) {
        harness::save_prefs(&snap.root, |p| groups.into_iter().for_each(|k| fold(p, k, true)));
    }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, snap: &Snapshot, env: &Env) {
        if !matches!(msg, Msg::In(_) | Msg::Pane(_)) {
            state.cleared.clear();
        }
        match msg {
            Msg::Show(t) => state.tab = t,
            Msg::Search(s) => {
                state.search = s;
                state.shut.clear();
            }
            Msg::Filter(f) => {
                state.filter = if state.filter == f { String::new() } else { f };
                state.shut.clear();
            }
            Msg::Clear => (state.search, state.filter) = Default::default(),
            Msg::Sort(col) => harness::save_prefs(&snap.root, |p| {
                p.plan_sort = tree::sort_text(match tree::sort_of(&p.plan_sort) {
                    Some((c, false)) if c == col => Some((col, true)),
                    Some((c, true)) if c == col => None,
                    _ => Some((col, false)),
                });
            }),
            Msg::Group(by) => harness::save_prefs(&snap.root, |p| p.plan_group = by.as_str().into()),
            // What is found is open; closing a group then is for this search only.
            Msg::Fold(key, open) if state.narrowed() && !key.starts_with("task:") => {
                if open { state.shut.remove(&key) } else { state.shut.insert(key) };
            }
            Msg::Fold(key, open) => harness::save_prefs(&snap.root, |p| fold(p, key, open)),
            Msg::FoldAll(open) => {
                state.shut.clear();
                if !open && state.narrowed() {
                    let plan = plan_of(snap);
                    state.shut.extend(plan.tasks.iter().flat_map(|t| tree::holders(&plan, &t.key)));
                }
                harness::save_prefs(&snap.root, |p| {
                    let all = BTreeSet::from([tree::ALL.to_string()]);
                    (p.plan_open, p.plan_closed) = if open { (all, BTreeSet::new()) } else { (BTreeSet::new(), all) };
                });
            }
            Msg::BoardTable(m) => state.board_query.update(m),
            Msg::In(group) => state.group = group,
            Msg::Open(key) if key.is_empty() => state.places.clear(),
            Msg::Open(key) => state.go(Place::Task(key)),
            Msg::OpenLink(href) => match Go::parse(&href) {
                Some(go) => follow(state, go, snap, env),
                // Written by `markdown`: a web address, or a path of the folder. Checked again.
                None => match markdown::link_target("", &href) {
                    Some(LinkTarget::Web(url)) => markdown::open_web(&url),
                    Some(LinkTarget::File(rel)) => follow(state, Go::File(rel), snap, env),
                    None => {}
                },
            },
            Msg::Back => {
                if let Some((_, came)) = state.places.pop() {
                    state.tab = came;
                    state.focus.clear();
                    if came == Tab::Tasks {
                        reveal(state, &plan_of(snap), snap, env);
                    }
                }
            }
            Msg::WholeFile => {
                if let Some((Place::File { rel, .. }, _)) = state.places.last().cloned() {
                    state.go(Place::File { rel, section: None });
                }
            }
            Msg::Pane(w) => harness::save_prefs(&snap.root, |p| p.plan_pane = w),
        }
    }

    fn build(snap: &Snapshot, state: &State, env: &Env) -> View {
        let p = preview::read(&snap.root, FILE);
        let from = Parts {
            plan: &p,
            graph: &snap.model,
            assessment: &snap.assessment,
            prefs: &env.config.repo(&snap.root),
            homes: &|| state.homes(snap),
            read: &|rel| preview::read(&snap.root, rel),
        };
        View { diagnostics: snap.diagnostics.clone(), ..from_parts(&from, state) }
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
            ("normal", || preset(PLAN, &State::default(), "")),
            ("error", || Page::placeholder(Placeholder::Failed(tr("The scan failed: the folder could not be read.")))),
            ("no-plan", || view_of(&Preview::Missing(FILE.into()), &State::default(), &RepoPrefs::default())),
            ("filtered", || preset(PLAN, &State { filter: "Active".into(), ..State::default() }, "")),
            ("open", || preset(PLAN, &State::default(), tree::ALL)),
            ("problems", || preset(TANGLED, &State::default(), tree::ALL)),
            ("problem-task", || preset(TANGLED, &State::at_task("TASK-02"), "")),
            ("no-phases", || preset(PLAIN, &State::default(), "")),
            ("task", || preset(PLAN, &State::at_task("TASK-01"), "")),
            ("task-no-file", || preset(PLAN, &State::at_task("TASK-03"), "")),
            ("board", || preset(PLAN, &State { tab: Tab::Board, ..State::default() }, "")),
            ("written", || preset(PLAN, &State { tab: Tab::Written, ..State::default() }, "")),
        ]
    }
}

/// The plan fixture of `hv-core/tests/plan-fixture/` with the golden graph and assessment of the
/// main fixture: preset data compiled in, never read from the machine.
const PLAN: &str = include_str!("../../tests/plan-fixture/docs/tasks/master-plan.md");
/// Tasks that wait for each other, one that is not there, and rows after a comment.
const TANGLED: &str = include_str!("../../tests/plan-fixture/tangled.md");
/// No phases and no dependencies.
const PLAIN: &str = include_str!("../../tests/plan-fixture/plain.md");
const TASK: &str = include_str!("../../tests/plan-fixture/docs/tasks/active/TASK-01.md");
const GRAPH: &str = include_str!("../../../../tests/golden/fixture/graph.json");
const ASSESS: &str = include_str!("../../../../tests/golden/fixture/assess.json");

fn view_of(plan: &Preview, state: &State, prefs: &RepoPrefs) -> View {
    let graph = Graph::from_value(&serde_json::from_str(GRAPH).unwrap_or(Value::Null));
    let assessment: Value = serde_json::from_str(ASSESS).unwrap_or(Value::Null);
    let from = Parts { plan, graph: &graph, assessment: &assessment, prefs, homes: &Arc::default, read: &|rel| preview::from_bytes(rel, TASK.as_bytes().to_vec()) };
    from_parts(&from, state)
}

fn preset(plan: &str, state: &State, open: &str) -> View {
    let prefs = RepoPrefs { plan_open: Some(open.to_string()).filter(|o| !o.is_empty()).into_iter().collect(), ..RepoPrefs::default() };
    view_of(&preview::from_bytes(FILE, plan.as_bytes().to_vec()), state, &prefs)
}

#[cfg(test)]
mod tests {
    use super::tree::{Kind, ALL};
    use super::*;
    use crate::config::Config;
    use crate::snapshot::SnapshotService;
    use crate::testkit::Sandbox;

    /// A repository with this plan, the task file of TASK-01, and a page on it.
    struct Bench {
        _sb: Sandbox,
        svc: SnapshotService,
        st: State,
    }

    impl Bench {
        fn new(plan: &str) -> Bench {
            let sb = Sandbox::new();
            let root = sb.repo("fixture");
            std::fs::create_dir_all(root.join("docs/tasks/active")).unwrap();
            std::fs::write(root.join(FILE), plan).unwrap();
            std::fs::write(root.join("docs/tasks/active/TASK-01.md"), TASK).unwrap();
            let svc = SnapshotService::open(&root).unwrap();
            Bench { _sb: sb, svc, st: State::default() }
        }

        /// The settings are read again, as the worker does.
        fn env(&self) -> Env {
            Env::new(Arc::new(Config::load()))
        }

        fn tell(&mut self, m: Msg) -> View {
            let env = self.env();
            Page::update(&mut self.st, m, &self.svc.current(), &env);
            self.view()
        }

        fn view(&self) -> View {
            Page::build(&self.svc.current(), &self.st, &self.env())
        }
    }

    fn names(v: &View) -> Vec<&str> {
        v.tree.rows.iter().map(|r| r.name.as_str()).collect()
    }

    fn chips_of<'a>(d: &'a Detail, key: &str) -> Vec<&'a facts::Chip> {
        d.facts.iter().filter(|f| f.key == key || f.label == key).flat_map(|f| if let Said::Chips(c) = &f.said { c.iter().collect() } else { Vec::new() }).collect()
    }

    /// The acceptance case of slice B1: the Plan page shows the fixture plan.
    #[test]
    fn the_page_shows_the_fixture_plan_linked_to_its_task_files() {
        let mut b = Bench::new(PLAN);
        let v = b.view();
        assert_eq!((v.status, v.title.as_str(), v.tasks.len()), (Status::Normal, "Master plan - example", 3));
        assert!(v.blocks.is_empty(), "the plan's text is built only for its tab");
        let t1 = v.tasks.iter().find(|t| t.id == "TASK-01").expect("TASK-01 row");
        assert_eq!((t1.node.as_str(), t1.status.as_str()), ("task:TASK-01", "Active"));
        assert!(v.board.iter().all(|f| f.rubric.starts_with("BRD-")));
        assert!(v.counts.iter().any(|c| c.status == "Done" && c.count == 1));
        assert_eq!(b.tell(Msg::Filter("Done".into())).tree.matched, 1);

        // The whole task: its row of the plan and its own file.
        let d = b.tell(Msg::Open("TASK-01".into())).detail.expect("the detail of TASK-01");
        assert_eq!((d.file.as_str(), d.note.as_str(), chips_of(&d, "owner")[0].text.as_str()), ("docs/tasks/active/TASK-01.md", "", "app-dev"));
        assert!(d.blocks.iter().any(|b| matches!(b, Block::Paragraph(t) if t.plain.contains("A visitor signs in"))), "{:?}", d.blocks);
        let d = b.tell(Msg::Open("TASK-03".into())).detail.expect("a task without a file still opens");
        assert!(d.file.is_empty() && !d.note.is_empty());
        assert_eq!(chips_of(&d, "deps")[0].go, Go::Task("TASK-02".into()).href());
        assert!(b.tell(Msg::Open("TASK-99".into())).detail.is_none());

        std::fs::remove_file(b.svc.current().root.join(FILE)).unwrap();
        assert_eq!(b.view().status, Status::NoPlan);
    }

    #[test]
    fn phases_hold_their_tasks_with_goal_and_progress_and_a_task_what_it_waits_for() {
        let mut b = Bench::new(PLAN);
        let v = b.view();
        assert_eq!(names(&v), ["Phase 1", "TASK-01", "TASK-02", "Phase 2", "TASK-03"]);
        let one = &v.tree.rows[0];
        assert_eq!((one.title.as_str(), one.status.as_str(), one.done, one.total), ("Sign-in works end to end, behind the review gate", "Active", 1, 2));
        let v = b.tell(Msg::Fold("task:TASK-02".into(), true));
        assert_eq!(names(&v), ["Phase 1", "TASK-01", "TASK-02", "TASK-01", "TASK-03", "Phase 2", "TASK-03"]);
        assert_eq!((v.tree.rows[3].kind, v.tree.rows[4].kind, v.tree.rows[4].parent), (Kind::Needs, Kind::Needed, 2));
        // What is open is kept for the folder, over a restart of the page.
        b.st = State::default();
        assert_eq!(b.view().tree.rows.len(), 7);
        assert_eq!(names(&b.tell(Msg::FoldAll(false))), ["Phase 1", "Phase 2"]);
        assert_eq!(names(&b.tell(Msg::Fold("phase:2".into(), true))), ["Phase 1", "Phase 2", "TASK-03"]);
        assert_eq!(b.tell(Msg::FoldAll(true)).tree.rows.len(), 5 + 4);
    }

    /// The text of a task links to the others and not to the task itself.
    #[test]
    fn the_text_of_a_task_has_no_link_to_itself() {
        let mut b = Bench::new(PLAN);
        std::fs::write(b.svc.current().root.join("docs/tasks/active/TASK-01.md"), "# TASK-01: sign in\n\nAfter TASK-01 comes TASK-02.\n").unwrap();
        let d = b.tell(Msg::Open("TASK-01".into())).detail.unwrap();
        let md = d.blocks.iter().filter_map(|b| if let Block::Heading { text, .. } | Block::Paragraph(text) = b { Some(text.md.as_str()) } else { None }).collect::<Vec<_>>().join(" ");
        assert!(md.contains("TASK") && md.contains(&Go::Task("TASK-02".into()).href()) && !md.contains(&Go::Task("TASK-01".into()).href()), "{md}");
    }

    #[test]
    fn a_search_and_a_filter_keep_the_parents_of_what_they_find() {
        let mut b = Bench::new(PLAN);
        b.tell(Msg::FoldAll(false));
        assert_eq!(names(&b.tell(Msg::Search("adapter".into()))), ["Phase 2", "TASK-03"]);
        // Closed for this search only.
        assert_eq!(names(&b.tell(Msg::Fold("phase:2".into(), false))), ["Phase 2"]);
        assert_eq!(names(&b.tell(Msg::Search("adapt".into()))), ["Phase 2", "TASK-03"]);
        // A phase found by its goal is found with its tasks.
        assert_eq!(names(&b.tell(Msg::Search("review gate".into()))), ["Phase 1", "TASK-01", "TASK-02"]);
        assert_eq!(names(&b.tell(Msg::Filter("Done".into()))), ["Phase 1", "TASK-02"]);
        assert_eq!(names(&b.tell(Msg::Clear)), ["Phase 1", "Phase 2"]);
    }

    #[test]
    fn a_heading_sorts_inside_each_group_and_the_choice_is_kept() {
        let mut b = Bench::new(PLAN);
        assert_eq!(names(&b.tell(Msg::Sort(Col::Priority))), ["Phase 1", "TASK-01", "TASK-02", "Phase 2", "TASK-03"]);
        assert_eq!(names(&b.tell(Msg::Sort(Col::Priority))), ["Phase 1", "TASK-02", "TASK-01", "Phase 2", "TASK-03"]);
        b.st = State::default();
        assert_eq!(b.view().sort, Some((Col::Priority, true)));
        assert_eq!(names(&b.tell(Msg::Group(By::None))), ["TASK-03", "TASK-02", "TASK-01"]);
        assert_eq!(b.tell(Msg::Sort(Col::Priority)).sort, None);
        assert_eq!(names(&b.tell(Msg::Group(By::Status))), ["Active", "TASK-01", "Blocked", "TASK-03", "Done"], "nothing is left to do in the last");
        assert_eq!(names(&b.tell(Msg::Group(By::Owner))), ["app-dev", "TASK-01", "TASK-03", "TASK-02"]);
        for c in Col::ALL {
            for back in [false, true] {
                assert_eq!(tree::sort_of(&tree::sort_text(Some((c, back)))), Some((c, back)));
            }
        }
    }

    /// Tasks that wait for each other, one that is not there, rows after a comment: all shown.
    #[test]
    fn what_is_wrong_in_the_plan_is_shown_and_said() {
        let v = preset(TANGLED, &State::default(), ALL);
        let ids: Vec<&str> = v.tasks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["TASK-01", "TASK-02", "TASK-03", "TASK-04", "TASK-05", "TASK-06", "TASK-07"], "a row is lost, or a second table counts");
        let wrong: Vec<&str> = v.tasks.iter().filter(|t| !t.problems.is_empty()).map(|t| t.id.as_str()).collect();
        assert_eq!(wrong, ["TASK-02", "TASK-03", "TASK-05", "TASK-07"]);
        assert!(v.chips.iter().any(|c| c.key == PROBLEMS && c.count == 4));
        // A phase without tasks stands there too, a task without a phase comes last.
        assert!(names(&v).contains(&"Phase 3"));
        assert_eq!(v.tree.rows.iter().rfind(|r| r.kind == Kind::Group).unwrap().name, tr("No phase"));
        // Superseded is no part of what is to be done.
        let two = v.tree.rows.iter().find(|r| r.name == "Phase 2").unwrap();
        assert_eq!((two.done, two.total, two.count), (0, 3, 4));
        let none = preset(TANGLED, &State { filter: DRIFT.into(), ..State::default() }, "");
        assert!(none.tree.rows.is_empty() && none.chips.iter().any(|c| c.on && c.count == 0));
    }

    #[test]
    fn a_plan_without_phases_or_an_index_is_still_of_use() {
        let v = preset(PLAIN, &State::default(), "");
        assert_eq!((v.by, v.tasks.len()), (By::Status, 3));
        assert_eq!(names(&v), ["Active", "T-2", "Waiting", "T-3", "Done"]);
        let v = Bench::new("# Plan\n\nNothing here yet.").view();
        assert_eq!((v.tasks.len(), v.tasks[0].id.as_str(), v.notice.is_empty()), (1, "TASK-01", false));
        // Without a status in the plan, the files have it.
        let v = Bench::new("| Task | Title | Owner |\n|---|---|---|\n| TASK-01 | Login | a |\n").view();
        assert_eq!((v.tasks[0].status.as_str(), v.tasks[0].drift, v.notice.as_str()), ("Active", false, ""));
    }

    #[test]
    fn links_open_and_back_returns() {
        let mut b = Bench::new(PLAN);
        let at = |v: &View| v.detail.as_ref().map(|d| (d.title.clone(), d.back));
        assert_eq!(at(&b.tell(Msg::OpenLink("hv:task/TASK%2D03".into()))), Some(("TASK-03".into(), false)));
        assert_eq!(at(&b.tell(Msg::OpenLink(Go::Task("TASK-02".into()).href()))), Some(("TASK-02".into(), true)));
        // A task file is its task, another file is itself, a file that is not there says so.
        assert_eq!(at(&b.tell(Msg::OpenLink("docs/tasks/active/TASK-01.md".into()))), Some(("TASK-01".into(), true)));
        assert_eq!(at(&b.tell(Msg::OpenLink("CLAUDE.md".into()))), Some(("CLAUDE.md".into(), true)));
        for nowhere in ["hv:task/TASK%2D99", "hv:id/FR%2D99", "hv:node/x", "hv:x/y", "javascript:alert(1)", "../x.md"] {
            assert_eq!(at(&b.tell(Msg::OpenLink(nowhere.into()))).unwrap().0, "CLAUDE.md", "{nowhere}");
        }
        for want in [("TASK-01", true), ("TASK-02", true), ("TASK-03", false)] {
            assert_eq!(at(&b.tell(Msg::Back)), Some((want.0.into(), want.1)));
        }
        assert_eq!(at(&b.tell(Msg::Back)), None);
        // From the text of the plan, and back to it.
        b.tell(Msg::Show(Tab::Written));
        let v = b.tell(Msg::OpenLink(Go::Task("TASK-01".into()).href()));
        assert_eq!((v.tab, at(&v)), (Tab::Tasks, Some(("TASK-01".into(), true))));
        assert_eq!(b.tell(Msg::Back).tab, Tab::Written);
        let v = b.tell(Msg::OpenLink(Go::Phase("2".into()).href()));
        assert_eq!((v.tab, v.at.map(|i| v.tree.rows[i].name.as_str())), (Tab::Tasks, Some("Phase 2")));
    }

    /// A link leads to a row: its group opens, and a search that hides it goes, which the page says.
    #[test]
    fn the_task_a_link_leads_to_is_in_the_tree() {
        let mut b = Bench::new(PLAN);
        let seen = |v: &View| v.at.map(|i| v.tree.rows[i].name.clone());
        b.tell(Msg::FoldAll(false));
        let to = |id: &str| Msg::OpenLink(Go::Task(id.into()).href());
        assert_eq!(seen(&b.tell(to("TASK-03"))).as_deref(), Some("TASK-03"));
        b.tell(Msg::Search("login".into()));
        let v = b.tell(to("TASK-03"));
        assert_eq!((v.search.as_str(), seen(&v).as_deref()), ("", Some("TASK-03")));
        assert!(v.notice.contains("TASK-03"), "{}", v.notice);
        b.tell(Msg::Search("billing".into()));
        let v = b.tell(to("TASK-03"));
        assert_eq!((v.search.as_str(), v.notice.as_str()), ("billing", ""));
        // With two owners it stands twice: the row in the group it was clicked in.
        drop(b);
        let mut b = Bench::new(TANGLED);
        b.tell(Msg::Group(By::Owner));
        for group in ["owner:app-dev", "owner:code-reviewer"] {
            b.tell(Msg::In(group.into()));
            let v = b.tell(to("TASK-02"));
            assert_eq!(v.at.map(|i| v.tree.rows[i].group.as_str()), Some(group));
        }
    }

    #[test]
    fn requirements_lead_to_their_heading_and_a_whole_id_only() {
        let mut b = Bench::new(PLAN);
        let root = b.svc.current().root.clone();
        std::fs::create_dir_all(root.join("docs/specs")).unwrap();
        std::fs::write(root.join("docs/specs/05-fr.md"), "# FR\n\n## FR-10 Ten\n\nten\n\n## FR-12 Twelve\n\ntwelve\n").unwrap();
        std::fs::write(root.join("docs/a.md"), "# FR-12 again\n").unwrap();
        std::fs::write(root.join("docs/tasks/active/TASK-01.md"), TASK.replace("phase: 1\n", "phase: 1\nfr: FR-1, FR-10..FR-12\n")).unwrap();
        let v = b.tell(Msg::Open("TASK-01".into()));
        let d = v.detail.unwrap();
        let got: Vec<_> = chips_of(&d, "fr").iter().map(|c| (c.text.as_str(), c.missing.is_empty())).collect();
        assert_eq!(got, [("FR-1", false), ("FR-10", true), ("FR-11", false), ("FR-12", true)]);
        let d = b.tell(Msg::OpenLink(Go::Id("FR-12".into()).href())).detail.unwrap();
        assert_eq!((d.file.as_str(), d.section, d.blocks.len()), ("docs/specs/05-fr.md", true, 2));
        assert!(b.tell(Msg::WholeFile).detail.unwrap().blocks.len() > 4);
        assert!(b.tell(Msg::Back).detail.unwrap().section);
    }

    #[test]
    fn the_plan_as_written_links_its_ids_its_numbers_and_its_phases() {
        let v = preset(TANGLED, &State { tab: Tab::Written, ..State::default() }, "");
        let cells = |first: &str| {
            v.blocks.iter().find_map(|b| if let Block::Table { rows, .. } = b { rows.iter().find(|r| r[0].plain == first) } else { None }).unwrap().iter().map(|c| c.md.clone()).collect::<Vec<_>>()
        };
        let to = |md: &str, id: &str| md.contains(&Go::Task(id.into()).href());
        let r = cells("TASK-02");
        assert!(to(&r[0], "TASK-02") && to(&r[3], "TASK-01") && to(&r[3], "TASK-03"), "{r:?}");
        assert!(!r[1].contains("hv:"), "a number in a title is no task: {}", r[1]);
        assert!(r[5].contains(&Go::Phase("1".into()).href()));
        assert!(to(&cells("TASK-04")[0], "TASK-04"));
        assert!(!cells("TASK-05")[3].contains("hv:"));
        assert!(cells("2")[0].contains(&Go::Phase("2".into()).href()));
    }

    /// A board of 100: what is worked on first, counts that add up, and the tasks whose file
    /// disagrees behind one chip.
    #[test]
    fn a_large_board_is_grouped_and_counted() {
        use crate::testkit::large;
        let snap = large::snapshot();
        let p = preview::from_bytes(FILE, large::plan_markdown().into_bytes());
        let view = |st: State, group: &str| {
            let prefs = RepoPrefs { plan_group: group.into(), ..RepoPrefs::default() };
            from_parts(&Parts { plan: &p, graph: &snap.model, assessment: &snap.assessment, prefs: &prefs, homes: &Arc::default, read: &|f| Preview::Missing(f.into()) }, &st)
        };
        let v = view(State::default(), "status");
        assert_eq!((v.tasks.len(), v.tree.rows[0].name.as_str()), (100, status_label("Active").as_str()));
        let own = |c: &&Chip| !c.key.is_empty() && c.key != DRIFT && c.key != PROBLEMS;
        assert_eq!(v.chips.iter().filter(own).map(|c| c.count).sum::<usize>(), 100);
        let drift = v.tasks.iter().filter(|t| t.drift).count();
        assert!(drift > 0);
        let all = view(State { search: "the task file says".into(), ..State::default() }, "none");
        assert!(all.tree.rows.len() == drift && all.tree.rows.iter().all(|r| !r.mark.is_empty() && !r.status_label.contains("says")));
        assert!(v.chips.iter().any(|c| c.key == DRIFT && c.count == drift));
        let f = view(State { filter: DRIFT.into(), ..State::default() }, "none");
        assert_eq!(f.tree.matched, drift);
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
        let of = |title: &str| {
            let plan = format!("| Task | Title | Status |\n|---|---|---|\n| T-1 | {title} | Active |\n");
            preset(&plan, &State::at_task("T-1"), "").detail.unwrap()
        };
        assert_eq!((of("One. Two.").lead.as_str(), of("One. Two.").text.as_str()), ("One.", "One. Two."));
        assert_eq!((of("One").lead.as_str(), of("One").text.as_str()), ("One", ""));
    }

    #[test]
    fn statuses_are_spelled_as_the_board_spells_them() {
        for (said, is) in [("`done`", "Done"), ("completed", "Done"), ("BLOCKED", "Blocked"), ("Waiting", "Waiting"), ("superseded", "Superseded"), ("\u{5b8c}\u{4e86}", "Done"), ("Done + deployed", "Done + deployed")] {
            assert_eq!(canonical_status(said), is);
        }
        assert!(tree::is_done("Done + deployed") && tree::word("Done + deployed") == "Done");
    }

    #[test]
    fn every_preset_builds() {
        for (_, f) in Page::presets() {
            let _ = f();
        }
    }
}
