//! The plan as the rows of a tree (ADR 0018): groups, their tasks, and under a task what it waits
//! for and what waits for it. A pure function from the plan to the rows on screen, all of one height,
//! so the window builds only those in view. The third level names tasks and does not open further:
//! tasks that wait for each other are no danger here.

use super::read::{leading, owners, phase_key, Dep, Plan, To};
use super::{status_label, Task, DRIFT, PROBLEMS, STATES};
use crate::i18n::{tr, trf};
use crate::table::{matches, natural_cmp};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    Phase,
    Status,
    Owner,
    Priority,
    None,
}

impl By {
    pub const ALL: [By; 5] = [By::Phase, By::Status, By::Owner, By::Priority, By::None];

    pub fn as_str(self) -> &'static str {
        match self {
            By::Phase => "phase",
            By::Status => "status",
            By::Owner => "owner",
            By::Priority => "priority",
            By::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<By> {
        By::ALL.into_iter().find(|b| b.as_str() == s)
    }

    pub fn index(self) -> i32 {
        By::ALL.iter().position(|b| *b == self).unwrap_or(0) as i32
    }

    pub fn from_index(i: i32) -> By {
        usize::try_from(i).ok().and_then(|i| By::ALL.get(i).copied()).unwrap_or_default()
    }

    /// The key of the group `value`.
    pub fn key(self, value: &str) -> String {
        format!("{}:{value}", self.as_str())
    }
}

/// The columns that sort the tasks of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Col {
    Task,
    Title,
    Status,
    Owner,
    Priority,
    Phase,
}

impl Col {
    pub const ALL: [Col; 6] = [Col::Task, Col::Title, Col::Status, Col::Owner, Col::Priority, Col::Phase];

    pub fn from_index(i: i32) -> Option<Col> {
        usize::try_from(i).ok().and_then(|i| Col::ALL.get(i).copied())
    }

    pub fn index(self) -> i32 {
        Col::ALL.iter().position(|c| *c == self).unwrap_or(0) as i32
    }

    const NAMES: [&str; 6] = ["task", "title", "status", "owner", "priority", "phase"];
}

/// A sort as the config keeps it: `owner`, and `-owner` backwards.
pub fn sort_text(sort: Option<(Col, bool)>) -> String {
    sort.map(|(c, back)| format!("{}{}", if back { "-" } else { "" }, Col::NAMES[c.index() as usize])).unwrap_or_default()
}

pub fn sort_of(text: &str) -> Option<(Col, bool)> {
    let name = text.strip_prefix('-').unwrap_or(text);
    Some((Col::from_index(Col::NAMES.iter().position(|n| *n == name)? as i32)?, name != text))
}

/// The mark for "all": in `open` everything is open but what is in `closed`, and the other way round.
pub const ALL: &str = "*";

/// What the user opened and closed.
#[derive(Debug, Clone, Copy)]
pub struct Folds<'a> {
    pub open: &'a BTreeSet<String>,
    pub closed: &'a BTreeSet<String>,
}

impl Folds<'_> {
    pub fn is_open(&self, key: &str, at_first: bool) -> bool {
        if self.open.contains(key) || self.closed.contains(key) {
            return self.open.contains(key);
        }
        self.open.contains(ALL) || (at_first && !self.closed.contains(ALL))
    }
}

/// What the user asks of the tree.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    pub by: By,
    pub search: &'a str,
    /// A status, `DRIFT`, `PROBLEMS`, or "" for all.
    pub filter: &'a str,
    /// The column and whether it runs backwards; `None`: what is worked on first.
    pub sort: Option<(Col, bool)>,
    pub folds: Folds<'a>,
    /// Groups closed while something is searched for: found rows open their group.
    pub shut: &'a BTreeSet<String>,
    /// The key of the task in the preview.
    pub selected: &'a str,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Group,
    Task,
    /// Something the task above waits for.
    Needs,
    /// Something that waits for the task above.
    Needed,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub kind: Kind,
    pub depth: usize,
    /// What opens and closes it: a group's key, or `task:` and the key of the task.
    pub key: String,
    /// The key of the task it stands for, or "".
    pub task: String,
    /// Where a dependency that is no task of the plan leads: a node, or "".
    pub node: String,
    pub name: String,
    pub title: String,
    pub status: String,
    pub status_label: String,
    pub owner: String,
    pub priority: String,
    pub phase: String,
    /// Of a group: finished, and all that count.
    pub done: usize,
    pub total: usize,
    /// Of a group: in it, and those the search and the filter leave.
    pub count: usize,
    pub found: usize,
    /// What is wrong or odd, in words.
    pub mark: String,
    /// `mark` is about a dependency, not only about a difference.
    pub problem: bool,
    pub can_open: bool,
    pub expanded: bool,
    pub selected: bool,
    /// The row it is under; its own at the top.
    pub parent: usize,
    /// The key of the group it is in, "" without groups.
    pub group: String,
    /// What its menu is asked for with, "" for none.
    pub menu: String,
}

/// The longest text of each column over all tasks, so the columns stay while the tree scrolls.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Widest {
    pub id: String,
    pub status: String,
    pub owner: String,
    pub priority: String,
    pub phase: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tree {
    pub rows: Vec<Row>,
    pub widest: Widest,
    /// Tasks the search and the filter leave.
    pub matched: usize,
}

/// `Done`, and what a plan writes after it ("Done + deployed").
pub fn is_done(status: &str) -> bool {
    super::canonical_status(leading(status)) == "Done"
}

/// The word that gives a status its colour: `Done` of "Done + deployed".
pub fn word(status: &str) -> String {
    super::canonical_status(leading(status))
}

/// Not to be done any more: no part of what a phase has to finish.
pub fn is_void(status: &str) -> bool {
    matches!(super::canonical_status(leading(status)).as_str(), "Canceled" | "Superseded")
}

/// What is worked on or stuck comes first, what is finished last.
fn look(status: &str) -> usize {
    const FIRST: [&str; 4] = ["Active", "Blocked", "Pending", "Planned"];
    match FIRST.iter().position(|x| *x == status) {
        Some(i) => i,
        None if is_done(status) => 5,
        None if is_void(status) => 6,
        None => 4,
    }
}

pub fn task_key(key: &str) -> String {
    format!("task:{key}")
}

fn drift(t: &Task) -> String {
    if t.drift { trf("the task file says {}", &[&status_label(&t.file_status)]) } else { String::new() }
}

/// The words `t` is found by.
fn text_of(t: &Task) -> String {
    [t.id.as_str(), &t.title, &t.owner, &t.priority, &t.phase, &status_label(&t.status), &t.status, &drift(t), &t.problems.join("\n")].join("\n")
}

struct Group {
    value: String,
    name: String,
    goal: String,
    status: String,
    tasks: Vec<usize>,
}

fn groups(p: &Plan, by: By) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    if by == By::Phase {
        out.extend(p.phases.iter().map(|x| Group { value: x.key.clone(), name: phase_name(&x.name), goal: x.goal.clone(), status: x.status.clone(), tasks: Vec::new() }));
    }
    for (i, t) in p.tasks.iter().enumerate() {
        let of = match by {
            By::Phase => vec![t.phase_key.clone()],
            By::Status => vec![t.status.clone()],
            By::Priority => vec![t.priority.clone()],
            By::Owner => match owners(&t.owner) {
                none if none.is_empty() => vec![String::new()],
                all => all,
            },
            By::None => vec![String::new()],
        };
        for value in of {
            match out.iter_mut().find(|g| g.value == value) {
                Some(g) => g.tasks.push(i),
                None => {
                    let name = match (by, value.as_str()) {
                        (By::Phase, "") => tr("No phase"),
                        (By::Owner, "") => tr("No owner"),
                        (By::Priority, "") => tr("No priority"),
                        (By::Status, s) => status_label(s),
                        (_, v) => v.to_string(),
                    };
                    out.push(Group { value, name, goal: String::new(), status: String::new(), tasks: vec![i] });
                }
            }
        }
    }
    let none_last = |a: &Group, b: &Group| a.value.is_empty().cmp(&b.value.is_empty());
    match by {
        By::Phase => out.sort_by(none_last),
        By::Status => out.sort_by_key(|g| (look(&g.value), STATES.iter().position(|s| *s == g.value).unwrap_or(STATES.len()))),
        By::Owner | By::Priority => out.sort_by(|a, b| none_last(a, b).then_with(|| natural_cmp(&a.value, &b.value))),
        By::None => {}
    }
    out
}

/// "Phase 1" for a phase the plan calls "1"; any other name as it is.
pub fn phase_name(name: &str) -> String {
    let short = name.chars().count() <= 3 && name.starts_with(|c: char| c.is_ascii_digit());
    if short { trf("Phase {}", &[&name]) } else { name.to_string() }
}

fn order(a: &Task, b: &Task, col: Col) -> Ordering {
    match col {
        Col::Task => natural_cmp(&a.id, &b.id),
        Col::Title => natural_cmp(&a.title, &b.title),
        Col::Status => look(&a.status).cmp(&look(&b.status)).then_with(|| natural_cmp(&a.status, &b.status)),
        // Nothing comes after everything.
        Col::Owner => a.owner.is_empty().cmp(&b.owner.is_empty()).then_with(|| natural_cmp(&a.owner, &b.owner)),
        Col::Priority => a.priority.is_empty().cmp(&b.priority.is_empty()).then_with(|| natural_cmp(&a.priority, &b.priority)),
        Col::Phase => a.phase_key.is_empty().cmp(&b.phase_key.is_empty()).then_with(|| natural_cmp(&a.phase_key, &b.phase_key)),
    }
}

/// The rows of `p` that are on screen.
pub fn tree(p: &Plan, ask: &Ask) -> Tree {
    let search = ask.search.trim();
    let narrowed = !search.is_empty() || !ask.filter.is_empty();
    let chosen = |t: &Task| match ask.filter {
        "" => true,
        DRIFT => t.drift,
        PROBLEMS => !t.problems.is_empty(),
        s => t.status == s,
    };
    let hit: Vec<bool> = p.tasks.iter().map(|t| matches(&text_of(t), search)).collect();
    let mut found = BTreeSet::new();
    let mut rows: Vec<Row> = Vec::new();
    for g in groups(p, ask.by) {
        // A phase found by its own words is found with all it holds.
        let whole = ask.by != By::None && !search.is_empty() && matches(&format!("{}\n{}", g.name, g.goal), search);
        let mut of: Vec<usize> = g.tasks.iter().copied().filter(|i| chosen(&p.tasks[*i]) && (whole || hit[*i])).collect();
        if narrowed && of.is_empty() && !(whole && ask.filter.is_empty()) {
            continue;
        }
        found.extend(of.iter().copied());
        of.sort_by(|a, b| {
            let (x, y) = (&p.tasks[*a], &p.tasks[*b]);
            let o = match ask.sort {
                None => look(&x.status).cmp(&look(&y.status)),
                Some((col, desc)) => if desc { order(x, y, col).reverse() } else { order(x, y, col) },
            };
            o.then_with(|| a.cmp(b))
        });
        let (mut depth, mut parent) = (0, None);
        if ask.by != By::None {
            let count = |f: &dyn Fn(&str) -> bool| g.tasks.iter().filter(|i| f(&p.tasks[**i].status)).count();
            let (done, void) = (count(&is_done), count(&is_void));
            let key = ask.by.key(&g.value);
            let left = done + void < g.tasks.len();
            let expanded = !of.is_empty() && if narrowed { !ask.shut.contains(&key) } else { ask.folds.is_open(&key, left) };
            parent = Some(rows.len());
            depth = 1;
            rows.push(Row {
                key,
                name: g.name,
                title: g.goal,
                status_label: if g.status.is_empty() { String::new() } else { status_label(&g.status) },
                status: g.status,
                done,
                total: g.tasks.len() - void,
                count: g.tasks.len(),
                found: of.len(),
                can_open: !of.is_empty(),
                expanded,
                parent: rows.len(),
                ..Row::default()
            });
            if !expanded {
                continue;
            }
        }
        let from = rows.len();
        for i in of {
            task_rows(p, i, depth, parent, ask, &mut rows);
        }
        if ask.by != By::None {
            rows[from..].iter_mut().for_each(|r| r.group = ask.by.key(&g.value));
        }
    }
    let longest = |f: &dyn Fn(&Task) -> String| p.tasks.iter().map(f).max_by_key(|s| UnicodeWidthStr::width(s.as_str())).unwrap_or_default();
    let widest = Widest {
        id: longest(&|t| t.id.clone()),
        status: longest(&|t| status_label(&t.status)),
        // Several owners may stand on several lines.
        owner: p.tasks.iter().flat_map(|t| t.owner.split_inclusive(['+', ',', '/', '&'])).map(str::trim).max_by_key(|s| UnicodeWidthStr::width(*s)).unwrap_or_default().to_string(),
        priority: longest(&|t| t.priority.clone()),
        phase: longest(&|t| t.phase.clone()),
    };
    Tree { rows, widest, matched: found.len() }
}

fn task_row(t: &Task) -> Row {
    let marks: Vec<String> = t.problems.iter().cloned().chain(Some(drift(t)).filter(|d| !d.is_empty())).collect();
    Row {
        task: t.key.clone(),
        menu: t.menu_key(),
        name: t.id.clone(),
        title: t.title.clone(),
        status: t.status.clone(),
        status_label: status_label(&t.status),
        owner: t.owner.clone(),
        priority: t.priority.clone(),
        phase: t.phase.clone(),
        mark: marks.join("\n"),
        problem: !t.problems.is_empty(),
        ..Row::default()
    }
}

fn task_rows(p: &Plan, i: usize, depth: usize, parent: Option<usize>, ask: &Ask, rows: &mut Vec<Row>) {
    let t = &p.tasks[i];
    let key = task_key(&t.key);
    let can_open = !p.needs[i].is_empty() || !p.needed[i].is_empty();
    let expanded = can_open && ask.folds.is_open(&key, false);
    let at = rows.len();
    rows.push(Row { kind: Kind::Task, depth, key: key.clone(), can_open, expanded, selected: t.key == ask.selected, parent: parent.unwrap_or(at), ..task_row(t) });
    if !expanded {
        return;
    }
    for (n, d) in p.needs[i].iter().enumerate() {
        rows.push(Row { kind: Kind::Needs, depth: depth + 1, key: format!("{key}>{n}"), parent: at, ..dep_row(p, d) });
    }
    for n in &p.needed[i] {
        rows.push(Row { kind: Kind::Needed, depth: depth + 1, key: format!("{key}<{n}"), parent: at, ..task_row(&p.tasks[*n]) });
    }
}

fn dep_row(p: &Plan, d: &Dep) -> Row {
    let mut r = match &d.to {
        To::Task(i) => task_row(&p.tasks[*i]),
        To::File(node) => Row { node: node.clone(), menu: node.clone(), name: d.text.clone(), title: tr("It has a file and no row in the plan."), ..Row::default() },
        To::Missing => Row { name: d.text.clone(), title: tr("There is no such task."), problem: true, mark: tr("There is no such task."), ..Row::default() },
        To::Words => Row { name: d.text.clone(), ..Row::default() },
    };
    if let To::Task(i) = d.to
        && !leading(&p.tasks[i].id).eq_ignore_ascii_case(&d.text)
        && d.text.contains(' ')
    {
        // "TASK-009 contract": the words count.
        r.name = d.text.clone();
    }
    if d.file_only {
        r.mark = [r.mark, tr("Only the task file says so.")].into_iter().filter(|m| !m.is_empty()).collect::<Vec<_>>().join("\n");
    }
    r
}

/// The groups the task `key` is in, by every grouping: what must be open to see it.
pub fn holders(p: &Plan, key: &str) -> Vec<String> {
    let Some(t) = p.at(key).map(|i| &p.tasks[i]) else { return Vec::new() };
    let mut out = vec![By::Phase.key(&t.phase_key), By::Status.key(&t.status), By::Priority.key(&t.priority)];
    match owners(&t.owner) {
        none if none.is_empty() => out.push(By::Owner.key("")),
        all => out.extend(all.iter().map(|o| By::Owner.key(o))),
    }
    out
}

/// The key of the group of the phase called `name`.
pub fn phase_group(name: &str) -> String {
    By::Phase.key(&phase_key(name))
}
