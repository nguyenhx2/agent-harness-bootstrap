//! The master plan as data: tasks, phases, what waits for what, and what is wrong with it (ADR 0018).
//! Plans differ between repositories, so columns are found by name and nothing here refuses a plan:
//! what cannot be read as a dependency stays as the words it is.

use super::{canonical_status, Task};
use crate::i18n::{tr, trf};
use crate::markdown::{Block, Inline};
use crate::model::{Graph, Node, NodeKind};
use crate::table::natural_cmp;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// The most tasks one range (`011..015`) stands for.
const RANGE: u64 = 100;

const TASK: &[&str] = &["task", "task id", "タスク", "タスクid"];
const TITLE: &[&str] = &["title", "name", "summary", "タイトル", "件名", "名称", "タスク名", "内容"];
const OWNER: &[&str] = &["owner", "owners", "agent", "assignee", "担当", "担当者"];
const DEPS: &[&str] = &["deps", "dependencies", "depends on", "depends", "blocked by", "依存", "依存関係", "依存タスク", "前提"];
const PRIORITY: &[&str] = &["priority", "prio", "優先度"];
const PHASE: &[&str] = &["phase", "フェーズ", "段階"];
const MILESTONE: &[&str] = &["milestone", "マイルストーン"];
const STATUS: &[&str] = &["status", "state", "状態", "ステータス", "状況"];
const GOAL: &[&str] = &["goal", "目標", "目的", "ゴール", "title", "description", "exit criteria", "epic"];

/// Where the columns of an index are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    pub task: usize,
    /// A plan can leave the status to the task files.
    pub status: Option<usize>,
    pub title: Option<usize>,
    pub owner: Option<usize>,
    pub deps: Option<usize>,
    pub priority: Option<usize>,
    pub phase: Option<usize>,
}

fn column(header: &[Inline], names: &[&str]) -> Option<usize> {
    // The order of `names` is that of preference: "goal" before "title".
    let said: Vec<String> = header.iter().map(|h| h.plain.trim().trim_matches(['*', ':']).to_lowercase()).collect();
    names.iter().find_map(|n| said.iter().position(|h| h == n))
}

impl Columns {
    fn of(header: &[Inline]) -> Option<Columns> {
        let status = column(header, STATUS);
        let (mut task, mut title) = (column(header, TASK), column(header, TITLE));
        if let Some(id) = column(header, &["id"]) {
            // "ID, Task, Status": the task column is what it is called.
            match (task, title) {
                (Some(t), None) => (task, title) = (Some(id), Some(t)),
                (None, Some(_)) => task = Some(id),
                _ => {}
            }
        }
        let task = task?;
        let phase = column(header, PHASE).or_else(|| column(header, MILESTONE));
        let c = Columns { task, status, title, owner: column(header, OWNER), deps: column(header, DEPS), priority: column(header, PRIORITY), phase };
        // "Task, Why parked" is a remark about tasks and no index of them.
        (status.is_some() || title.is_some() && [c.owner, c.deps, c.priority, c.phase].iter().any(Option::is_some)).then_some(c)
    }
}

/// The indexes of tasks among the blocks of the plan: a block and its columns.
pub fn indexes(blocks: &[Block]) -> Vec<(usize, Columns)> {
    let columns = |b: &Block| if let Block::Table { header, .. } = b { Columns::of(header) } else { None };
    blocks.iter().enumerate().filter_map(|(i, b)| Some((i, columns(b)?))).collect()
}

/// The cells of a line of a table, or nothing when it is none.
fn cells(line: &str) -> Vec<Inline> {
    let t = line.trim();
    let Some(t) = t.strip_prefix('|') else { return Vec::new() };
    let t = t.strip_suffix('|').filter(|x| !x.ends_with('\\')).unwrap_or(t);
    // Two characters no plan has stand for an escaped bar.
    t.replace("\\|", "\u{1}\u{2}").split('|').map(|c| Inline { md: String::new(), plain: c.trim().to_string() }).collect()
}

fn is_rule(line: &str) -> bool {
    let c = cells(line);
    !c.is_empty() && c.iter().all(|c| c.plain.contains('-') && c.plain.chars().all(|x| matches!(x, '-' | ':')))
}

/// The plan with the rows Markdown loses as rows again. A comment or an empty line between the rows
/// of an index ends the table for Markdown, and what follows is a paragraph full of bars; for the
/// `task.py` and `board-check.py` of the harness a line that starts with a task id is a row wherever it
/// stands. So such a line gets the heading of the index above it. `None` when nothing is lost.
pub fn mended(source: &str) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    let (mut out, mut index): (Vec<&str>, Option<(&str, &str, Columns)>) = (Vec::with_capacity(lines.len() + 3), None);
    let (mut fence, mut comment, mut in_table, mut lost) = (false, false, false, false);
    for (i, line) in lines.iter().enumerate() {
        fence ^= line.trim_start().starts_with("```");
        let quiet = fence || comment;
        if let Some(at) = line.rfind("<!--") {
            comment = !line[at..].contains("-->");
        } else if line.contains("-->") {
            comment = false;
        }
        let row = if quiet { Vec::new() } else { cells(line) };
        if row.is_empty() {
            in_table = false;
        } else if !in_table {
            if let Some(rule) = lines.get(i + 1).filter(|n| is_rule(n)) {
                in_table = true;
                if let Some(c) = Columns::of(&row).filter(|c| c.title.is_some() || index.is_none()) {
                    index = Some((*line, *rule, c));
                }
            } else if let Some((head, rule, _)) = index.filter(|x| row.get(x.2.task).is_some_and(|c| split_id(leading(&c.plain)).is_some())) {
                out.extend(["", head, rule]);
                (in_table, lost) = (true, true);
            }
        }
        out.push(line);
    }
    lost.then(|| out.join("\n"))
}

/// The first word of a cell: `TASK-065` of `TASK-065 (+068)`.
pub fn leading(cell: &str) -> &str {
    let cell = cell.trim();
    cell.split(|c: char| c.is_whitespace() || matches!(c, '(' | ',' | ';' | ':')).next().unwrap_or(cell)
}

/// An id as letters, number and what follows it: `TASK-048b` is `task-`, `48`, `b`.
fn split_id(id: &str) -> Option<(String, String, String)> {
    let at = id.find(|c: char| c.is_ascii_digit())?;
    let end = id[at..].find(|c: char| !c.is_ascii_digit()).map_or(id.len(), |i| at + i);
    let number = id[at..end].trim_start_matches('0');
    Some((id[..at].to_lowercase(), if number.is_empty() { "0".into() } else { number.into() }, id[end..].to_lowercase()))
}

/// The id in the name of a task file: `TASK-048b` of `TASK-048b-fix-login`. A letter after the number
/// is of the id when nothing but a hyphen follows it.
pub fn file_id(label: &str) -> String {
    let short = crate::scan::task_id(label);
    let mut rest = label.get(short.len()..).unwrap_or_default().chars();
    match (rest.next(), rest.next()) {
        (Some(c), None | Some('-' | '_')) if c.is_ascii_alphabetic() => format!("{short}{c}"),
        _ => short,
    }
}

/// The tasks of the plan, in its order.
pub fn tasks(blocks: &[Block]) -> Vec<Task> {
    let mut out: Vec<Task> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let all = indexes(blocks);
    // The tables with titles are the index. Another table with a Task and a Status column speaks of
    // tasks of the index ("what is live where") and is one itself only when there is no other.
    let titled = all.iter().any(|x| x.1.title.is_some());
    for (block, c) in all.iter().filter(|x| x.1.title.is_some() == titled) {
        let Block::Table { rows, .. } = &blocks[*block] else { continue };
        for r in rows {
            let cell = |i: Option<usize>| i.and_then(|i| r.get(i)).map(|v| v.plain.trim().to_string()).unwrap_or_default();
            let id = cell(Some(c.task));
            let name = leading(&id).to_lowercase();
            // `<first task>` is the example row of the template: `task.py` and `board-check.py` of the
            // harness do not count it either.
            if id.is_empty() || cell(c.title).starts_with('<') {
                continue;
            }
            let n = seen.entry(name).or_default();
            *n += 1;
            out.push(Task {
                key: if *n == 1 { id.clone() } else { format!("{id}#{n}") },
                id,
                title: cell(c.title),
                owner: cell(c.owner),
                phase: said(&cell(c.phase)),
                priority: said(&cell(c.priority)),
                deps: said(&cell(c.deps)),
                status: canonical_status(&cell(c.status)),
                ..Task::default()
            });
        }
    }
    out
}

/// `text`, or nothing when it is a word for that.
pub fn said(text: &str) -> String {
    let t = text.trim().trim_matches(['"', '\'', '`']).trim();
    let none = ["-", "\u{2013}", "\u{2014}", "none", "n/a", "[]", "なし", "無し"];
    if none.contains(&t.to_lowercase().as_str()) { String::new() } else { t.to_string() }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Phase {
    /// What tells phases apart: `phase_key` of its name.
    pub key: String,
    /// As the plan writes it.
    pub name: String,
    pub goal: String,
    pub status: String,
}

/// `Phase 1`, `phase 1` and `1` are one phase.
pub fn phase_key(name: &str) -> String {
    let low = said(name).to_lowercase();
    ["phase", "フェーズ", "milestone"].iter().find_map(|p| low.strip_prefix(p)).map(|r| r.trim_start_matches([' ', '-', ':']).trim()).filter(|r| !r.is_empty()).unwrap_or(&low).to_string()
}

/// The table of phases: its block, the column of the phase, of its goal and of its status.
pub fn phase_tables(blocks: &[Block]) -> Vec<(usize, usize, Option<usize>, Option<usize>)> {
    let find = |names: &[&str]| -> Vec<_> {
        let tables = blocks.iter().enumerate().filter_map(|(i, b)| if let Block::Table { header, .. } = b { Some((i, header)) } else { None });
        tables
            .filter(|(_, h)| Columns::of(h).is_none())
            .filter_map(|(i, h)| {
                let (goal, status) = (column(h, GOAL), column(h, STATUS));
                column(h, names).filter(|_| goal.is_some() || status.is_some()).map(|p| (i, p, goal, status))
            })
            .collect()
    };
    let phases = find(PHASE);
    if phases.is_empty() { find(MILESTONE) } else { phases }
}

/// The phases of the plan in its order, then those only tasks name.
pub fn phases(blocks: &[Block], tasks: &mut [Task]) -> Vec<Phase> {
    let mut out: Vec<Phase> = Vec::new();
    for (block, phase, goal, status) in phase_tables(blocks) {
        let Block::Table { rows, .. } = &blocks[block] else { continue };
        for r in rows {
            let cell = |i: Option<usize>| i.and_then(|i| r.get(i)).map(|v| v.plain.trim().to_string()).unwrap_or_default();
            let name = cell(Some(phase));
            let key = phase_key(&name);
            if !key.is_empty() && !out.iter().any(|p| p.key == key) {
                let goal = Some(cell(goal)).filter(|g| !g.starts_with('<')).unwrap_or_default();
                out.push(Phase { key, name, goal, status: canonical_status(&said(&cell(status))) });
            }
        }
    }
    let mut more: Vec<Phase> = Vec::new();
    for t in tasks.iter_mut() {
        t.phase_key = phase_key(&t.phase);
        // "1 - Foundations" in a row, "1" in the table.
        let first = leading(&t.phase_key).to_string();
        if !out.iter().any(|p| p.key == t.phase_key) && out.iter().any(|p| p.key == first) {
            t.phase_key = first;
        }
        if !t.phase_key.is_empty() && !out.iter().chain(&more).any(|p| p.key == t.phase_key) {
            more.push(Phase { key: t.phase_key.clone(), name: t.phase.clone(), ..Phase::default() });
        }
    }
    more.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    out.extend(more);
    out
}

/// Where a dependency leads.
#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// A task, by its place in `Plan::tasks`.
    Task(usize),
    /// A task with a file and no row in the plan: its node.
    File(String),
    /// An id that is nowhere.
    Missing,
    /// No id at all ("reviewer pass").
    Words,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dep {
    /// An id as the plan spells it, or the words it stands in.
    pub text: String,
    pub to: To,
    /// Only the task file says so.
    pub file_only: bool,
}

/// The tasks by what a dependency may call them.
pub struct Names<'a> {
    exact: HashMap<String, usize>,
    numbers: HashMap<(String, String), Vec<(String, usize)>>,
    letters: BTreeSet<String>,
    nodes: HashMap<String, &'a Node>,
}

impl<'a> Names<'a> {
    pub fn of(tasks: &[Task], g: &'a Graph) -> Names<'a> {
        let (mut exact, mut numbers, mut letters) = (HashMap::new(), HashMap::<_, Vec<_>>::new(), BTreeSet::new());
        for (i, t) in tasks.iter().enumerate() {
            let id = leading(&t.id);
            exact.entry(id.to_lowercase()).or_insert(i);
            if let Some((l, n, rest)) = split_id(id) {
                letters.insert(l.clone());
                numbers.entry((n, rest)).or_default().push((l, i));
            }
        }
        let mut nodes = HashMap::new();
        for n in g.nodes.iter().filter(|n| n.kind == NodeKind::Task) {
            nodes.entry(file_id(&n.label).to_lowercase()).or_insert(n);
            nodes.entry(n.label.to_lowercase()).or_insert(n);
        }
        Names { exact, numbers, letters, nodes }
    }

    /// The task file of the row `id`.
    pub fn node(&self, id: &str) -> Option<&'a Node> {
        self.nodes.get(&leading(id).to_lowercase()).copied()
    }

    /// The task `word` names. A bare number is the task with that number; `near` are the letters of
    /// the task that says it, for a plan with more than one kind of id.
    pub fn task(&self, word: &str, near: &str) -> Option<usize> {
        if let Some(i) = self.exact.get(&word.to_lowercase()) {
            return Some(*i);
        }
        let (l, n, rest) = split_id(word)?;
        let like = self.numbers.get(&(n, rest))?;
        let bare = l.is_empty() || l == "#";
        let one = like.iter().find(|x| x.0 == if bare { near } else { &l });
        one.or_else(|| (bare && like.len() == 1).then(|| &like[0])).map(|x| x.1)
    }

    /// `word` as a dependency; `None` when it is no id of a task. `numbers`: a bare number is one.
    fn dep(&self, word: &str, near: &str, numbers: bool) -> Option<(String, To)> {
        if !numbers && word.trim_start_matches('#').starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        if let Some(i) = self.task(word, near) {
            return Some((word.to_string(), To::Task(i)));
        }
        let (l, _, rest) = split_id(word)?;
        let bare = l.is_empty() || l == "#";
        // `ADR-004` or `2nd` is no task of this plan; `TASK-999` is one that is not there.
        if rest.chars().count() > 1 || !(bare || self.letters.contains(&l)) {
            return None;
        }
        let full = if bare { format!("{near}{}", word.trim_start_matches('#')).to_lowercase() } else { word.to_lowercase() };
        Some(match self.nodes.get(&full) {
            Some(n) => (file_id(&n.label), To::File(n.id.clone())),
            None => (word.to_string(), To::Missing),
        })
    }

    /// The ends of `011..015`, `TASK-011..TASK-015` or `011-015`.
    fn range(&self, word: &str) -> Option<Vec<String>> {
        let (a, b) = word.split_once("...").or_else(|| word.split_once("..")).or_else(|| word.split_once(['~', '\u{301c}', '\u{2013}'])).or_else(|| {
            let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
            word.split_once('-').filter(|(a, b)| digits(a) && digits(b))
        })?;
        let at = a.find(|c: char| c.is_ascii_digit())?;
        let (letters, first) = a.split_at(at);
        let last = b.trim_start_matches(|c: char| !c.is_ascii_digit());
        let (from, to): (u64, u64) = (first.parse().ok()?, last.parse().ok()?);
        (from <= to && to - from < RANGE).then(|| (from..=to).map(|n| format!("{letters}{n:0w$}", w = first.len())).collect())
    }

    /// What `text` waits for, as the task `of` says it.
    pub fn deps(&self, text: &str, of: &str) -> Vec<(String, To)> {
        let near = split_id(leading(of)).map(|p| p.0).unwrap_or_default();
        let text = said(text.trim().trim_start_matches('[').trim_end_matches(']'));
        let mut out: Vec<(String, To)> = Vec::new();
        let mut add = |d: (String, To)| {
            if !out.contains(&d) && !out.iter().any(|x| x.1 == d.1 && matches!(d.1, To::Task(_) | To::File(_))) {
                out.push(d);
            }
        };
        for piece in text.split([',', ';', '+', '&', '\u{3001}', '\u{ff0c}', '\n']).map(|p| said(p)).filter(|p| !p.is_empty()) {
            if let Some(d) = self.dep(&piece, &near, true) {
                add(d);
                continue;
            }
            // "Phase 4 gate" and "3 days" name no task: a bare number counts only among numbers.
            let numbers = !piece.contains(char::is_alphabetic);
            let (mut ids, mut words) = (Vec::new(), false);
            for w in piece.split([' ', '/', '(', ')', '\u{3000}']).filter(|w| !w.is_empty()) {
                match self.range(w).filter(|_| numbers || w.starts_with(char::is_alphabetic)) {
                    Some(all) if self.task(w, &near).is_none() => ids.extend(all.iter().filter_map(|w| self.dep(w, &near, true))),
                    _ => match self.dep(w.trim_matches(['.', ':']), &near, numbers) {
                        Some(d) => ids.push(d),
                        None => words |= !w.eq_ignore_ascii_case("and"),
                    },
                }
            }
            match (ids.len(), words) {
                (1, true) => add((piece, ids.remove(0).1)),
                (0, _) => add((piece, To::Words)),
                (_, words) => {
                    ids.into_iter().for_each(&mut add);
                    if words {
                        add((piece, To::Words));
                    }
                }
            }
        }
        out
    }
}

/// The owners a cell names: `a+b`, `a, b`, `a & b`.
pub fn owners(text: &str) -> Vec<String> {
    let text = said(text.trim().trim_start_matches('[').trim_end_matches(']')).replace(" and ", "+");
    let mut out: Vec<String> = Vec::new();
    for o in text.split(['+', ',', ';', '&', '/', '\u{3001}', '\u{ff0c}']).map(str::trim).filter(|o| !o.is_empty()) {
        if !out.iter().any(|x| x == o) {
            out.push(o.to_string());
        }
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub tasks: Vec<Task>,
    pub phases: Vec<Phase>,
    /// What each task waits for, and which tasks wait for it.
    pub needs: Vec<Vec<Dep>>,
    pub needed: Vec<Vec<usize>>,
    /// The plan lists no task: these are the task files.
    pub from_files: bool,
}

/// The plan written in `blocks`, with the task files of `g`.
pub fn plan(blocks: &[Block], g: &Graph) -> Plan {
    let mut tasks = tasks(blocks);
    let from_files = tasks.is_empty();
    if from_files {
        tasks = of_files(g);
    }
    let phases = phases(blocks, &mut tasks);
    let names = Names::of(&tasks, g);
    for t in tasks.iter_mut() {
        if let Some(n) = names.node(&t.id) {
            t.node = n.id.clone();
            t.file_status = meta(n, "status").map(canonical_status).unwrap_or_default();
            if t.status.is_empty() {
                t.status = t.file_status.clone();
            }
            t.drift = !t.file_status.is_empty() && t.file_status != t.status;
        }
    }
    let mut needs = Vec::with_capacity(tasks.len());
    for t in &tasks {
        let dep = |file_only| move |(text, to)| Dep { text, to, file_only };
        let mut of: Vec<Dep> = names.deps(&t.deps, &t.id).into_iter().map(dep(false)).collect();
        if let Some(more) = names.node(&t.id).and_then(|n| meta(n, "deps")) {
            for d in names.deps(more, &t.id).into_iter().map(dep(!from_files)) {
                let same = |x: &Dep| x.to == d.to && (matches!(d.to, To::Task(_) | To::File(_)) || x.text == d.text);
                if !of.iter().any(same) {
                    of.push(d);
                }
            }
        }
        needs.push(of);
    }
    let mut needed = vec![Vec::new(); tasks.len()];
    for (i, of) in needs.iter().enumerate() {
        for d in of {
            if let To::Task(to) = d.to
                && !needed[to].contains(&i)
            {
                needed[to].push(i);
            }
        }
    }
    let mut p = Plan { tasks, phases, needs, needed, from_files };
    p.mark();
    p
}

pub fn meta<'a>(n: &'a Node, key: &str) -> Option<&'a str> {
    n.meta.get(key).and_then(Value::as_str)
}

fn of_files(g: &Graph) -> Vec<Task> {
    let mut out: Vec<Task> = Vec::new();
    for n in g.nodes.iter().filter(|n| n.kind == NodeKind::Task && n.file.is_some()) {
        let id = file_id(&n.label);
        let of = |k: &str| meta(n, k).map(said).unwrap_or_default();
        // Titles in the files start with the id.
        let title = of("title");
        let title = title.strip_prefix(id.as_str()).map(|t| t.trim_start_matches([':', '-', ' ']).to_string()).filter(|t| !t.is_empty()).unwrap_or(title);
        let status = canonical_status(&of("status"));
        out.push(Task { key: n.label.clone(), id, title, owner: of("owner"), phase: of("phase"), priority: of("priority"), deps: of("deps"), status, ..Task::default() });
    }
    out.sort_by(|a, b| natural_cmp(&a.key, &b.key));
    out
}

impl Plan {
    pub fn at(&self, key: &str) -> Option<usize> {
        self.tasks.iter().position(|t| t.key == key)
    }

    /// Say at each task what is wrong with it.
    fn mark(&mut self) {
        let mut problems: Vec<Vec<String>> = vec![Vec::new(); self.tasks.len()];
        for ring in self.cycles() {
            let names: Vec<&str> = ring.iter().map(|i| self.tasks[*i].id.as_str()).collect();
            let why = if let [one] = names[..] { trf("{} waits for itself.", &[&one]) } else { trf("These tasks wait for each other: {}", &[&names.join(", ")]) };
            ring.iter().for_each(|i| problems[*i].push(why.clone()));
        }
        for (i, of) in self.needs.iter().enumerate() {
            let gone: Vec<&str> = of.iter().filter(|d| d.to == To::Missing).map(|d| d.text.as_str()).collect();
            if !gone.is_empty() {
                problems[i].push(trf("It waits for a task that is not there: {}", &[&gone.join(", ")]));
            }
            if self.tasks[i].key != self.tasks[i].id && !self.from_files {
                problems[i].push(tr("The plan has this id more than once."));
            }
        }
        for (t, p) in self.tasks.iter_mut().zip(problems) {
            t.problems = p;
        }
    }

    /// The rings of tasks that wait for each other (Tarjan), with a stack of its own: a chain as long
    /// as the plan is no problem.
    fn cycles(&self) -> Vec<Vec<usize>> {
        const NEW: usize = usize::MAX;
        let n = self.tasks.len();
        let next = |i: usize, k: usize| self.needs[i].iter().filter_map(|d| if let To::Task(t) = d.to { Some(t) } else { None }).nth(k);
        let (mut index, mut low, mut on) = (vec![NEW; n], vec![0; n], vec![false; n]);
        let (mut count, mut stack, mut out) = (0, Vec::new(), Vec::new());
        for start in 0..n {
            if index[start] != NEW {
                continue;
            }
            let mut work = vec![(start, 0)];
            while let Some((i, k)) = work.pop() {
                if k == 0 {
                    (index[i], low[i], on[i]) = (count, count, true);
                    count += 1;
                    stack.push(i);
                }
                if let Some(to) = next(i, k) {
                    work.push((i, k + 1));
                    if index[to] == NEW {
                        work.push((to, 0));
                    } else if on[to] {
                        low[i] = low[i].min(index[to]);
                    }
                    continue;
                }
                if let Some((up, _)) = work.last() {
                    low[*up] = low[*up].min(low[i]);
                }
                if low[i] == index[i] {
                    let from = stack.iter().rposition(|x| *x == i).unwrap_or(0);
                    let mut ring = stack.split_off(from);
                    ring.iter().for_each(|x| on[*x] = false);
                    ring.sort_unstable();
                    if ring.len() > 1 || self.needs[i].iter().any(|d| d.to == To::Task(i)) {
                        out.push(ring);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse_at;
    use serde_json::json;

    fn plan_of(rows: &str) -> Plan {
        plan(&parse_at("p.md", &format!("| Task | Title | Deps | Status |\n|---|---|---|---|\n{rows}")), &Graph::default())
    }

    /// What a task that says `deps` waits for, among the tasks 1 to 15, 048 and 048b.
    fn deps(deps: &str) -> Vec<String> {
        let mut rows: String = (1..=15).map(|n| format!("| TASK-{n:03} | t | - | Active |\n")).collect();
        rows += &format!("| TASK-048 | t | - | Done |\n| TASK-048b | t | - | Done |\n| TASK-100 | t | {deps} | Active |\n");
        let p = plan_of(&rows);
        let i = p.at("TASK-100").unwrap();
        p.needs[i].iter().map(|d| match &d.to {
            To::Task(t) if p.tasks[*t].id == d.text => d.text.clone(),
            To::Task(t) => format!("{} = {}", d.text, p.tasks[*t].id),
            To::File(_) => format!("{} (file)", d.text),
            To::Missing => format!("{} (missing)", d.text),
            To::Words => format!("{} (words)", d.text),
        }).collect()
    }

    #[test]
    fn a_dependency_is_read_in_the_ways_plans_write_it() {
        for (said, is) in [
            ("-", vec![]),
            ("none", vec![]),
            ("TASK-003, TASK-004", vec!["TASK-003", "TASK-004"]),
            ("003,4", vec!["003 = TASK-003", "4 = TASK-004"]),
            ("TASK-011..TASK-013", vec!["TASK-011", "TASK-012", "TASK-013"]),
            ("011-012", vec!["011 = TASK-011", "012 = TASK-012"]),
            ("TASK-009 contract", vec!["TASK-009 contract = TASK-009"]),
            ("reviewer pass", vec!["reviewer pass (words)"]),
            ("TASK-404", vec!["TASK-404 (missing)"]),
            ("404", vec!["404 (missing)"]),
            ("ADR-004", vec!["ADR-004 (words)"]),
            ("TASK-048b", vec!["TASK-048b"]),
            ("48b", vec!["48b = TASK-048b"]),
            // A number among words is a number.
            ("after the Phase 4 gate", vec!["after the Phase 4 gate (words)"]),
            ("3 days of soak", vec!["3 days of soak (words)"]),
            ("PR #115", vec!["PR #115 (words)"]),
            ("step 2", vec!["step 2 (words)"]),
            ("1-2 days", vec!["1-2 days (words)"]),
        ] {
            assert_eq!(deps(said), is, "{said}");
        }
    }

    #[test]
    fn rings_are_found_and_a_chain_as_long_as_the_plan_is_none() {
        let rings = |rows: &str| {
            let p = plan_of(rows);
            p.cycles().iter().map(|r| r.iter().map(|i| p.tasks[*i].id.clone()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>()
        };
        assert_eq!(rings("| T-1 | a | T-2 | x |\n| T-2 | a | T-3 | x |\n| T-3 | a | T-2, T-4 | x |\n| T-4 | a | T-4 | x |\n"), ["T-4", "T-2 T-3"]);
        assert!(rings("| T-1 | a | T-2,T-3 | x |\n| T-2 | a | T-3 | x |\n| T-3 | a | - | x |\n").is_empty());
        let chain: String = (1..5000).map(|n| format!("| T-{n} | a | T-{} | x |\n", n + 1)).collect();
        assert_eq!(rings(&chain), Vec::<String>::new());
    }

    #[test]
    fn an_id_that_is_there_twice_and_one_with_a_letter_are_tasks_of_their_own() {
        let p = plan_of("| T-1 | a | - | x |\n| T-1 | b | - | x |\n");
        assert_eq!(p.tasks.iter().map(|t| (t.key.as_str(), t.problems.len())).collect::<Vec<_>>(), [("T-1", 0), ("T-1#2", 1)]);
        let g = Graph::from_value(&json!({"nodes": [
            {"id": "task:b", "type": "task", "label": "TASK-048b-later", "file": "docs/tasks/TASK-048b-later.md", "meta": {"status": "Active"}},
            {"id": "task:a", "type": "task", "label": "TASK-048-first", "file": "docs/tasks/TASK-048-first.md", "meta": {"status": "Done"}}
        ], "edges": []}));
        let b = parse_at("p.md", "| Task | Title | Status |\n|---|---|---|\n| TASK-048 | a | Done |\n| TASK-048b | b | Active |\n");
        let p = plan(&b, &g);
        assert_eq!(p.tasks.iter().map(|t| (t.node.as_str(), t.drift)).collect::<Vec<_>>(), [("task:a", false), ("task:b", false)]);
        assert_eq!((file_id("TASK-048bis-x").as_str(), file_id("notes").as_str()), ("TASK-048", "notes"));
    }

    #[test]
    fn nothing_changes_in_a_plan_that_loses_nothing() {
        for same in [include_str!("../../../tests/plan-fixture/plain.md"), "# a\n\n| TASK-1 | no index above |\n", "| Task | Title | Status |\n|---|---|---|\n\n```\n| TASK-1 | code | x |\n```\n"] {
            assert_eq!(mended(same), None, "{same}");
        }
    }
}
