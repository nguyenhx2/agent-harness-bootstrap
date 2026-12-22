//! The harness as the tree of its files: a pure function from the nodes to the rows on screen. A
//! folder with one child is one row with it, folders come before files, and what has no file stands
//! in a group of its own at the end. The same rows, grouped by kind instead, come from `by_kind`.

use crate::i18n::tr;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// A folder that holds more rows than this starts closed.
pub const OPEN_UP_TO: usize = 30;
/// The key of the group for nodes with no file. No path starts with a colon.
pub const NO_FILE: &str = ":no-file";

/// A node as the tree sees it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Leaf {
    pub id: String,
    /// Repository-relative, with `/`; `None` for a node that is no file.
    pub path: Option<String>,
    pub label: String,
    pub kind: String,
    pub kind_label: String,
    pub badge: String,
    pub tone: String,
    pub disabled: bool,
    /// The place among its like where a name says less than it: a task board by state.
    pub order: Option<String>,
    /// Links to it and from it.
    pub links: (usize, usize),
}

/// One row on screen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeRow {
    pub depth: usize,
    pub folder: bool,
    pub expanded: bool,
    /// The folder's path, or the node's id.
    pub key: String,
    /// The file or folder name, with the folders that hold nothing else before it.
    pub name: String,
    /// The node's own name, when the file name does not say it.
    pub note: String,
    /// The whole path, or the name of a node with none.
    pub full: String,
    pub kind: String,
    pub kind_label: String,
    pub badge: String,
    pub tone: String,
    pub disabled: bool,
    /// The nodes under a folder that match.
    pub count: usize,
    pub links: (usize, usize),
    pub selected: bool,
    /// The row of the folder it is in; its own for a row at the top.
    pub parent: usize,
}

/// What the user opened and closed.
#[derive(Debug, Clone, Copy)]
pub struct Folds<'a> {
    pub collapsed: &'a BTreeSet<String>,
    pub expanded: &'a BTreeSet<String>,
}

impl Folds<'_> {
    fn open(&self, key: &str, rows: usize) -> bool {
        self.expanded.contains(key) || (!self.collapsed.contains(key) && rows <= OPEN_UP_TO)
    }
}

#[derive(Default)]
struct Dir<'a> {
    dirs: BTreeMap<&'a str, Dir<'a>>,
    files: Vec<(&'a str, &'a Leaf)>,
    /// Nodes below that match.
    count: usize,
}

fn parts(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect()
}

fn matches(l: &Leaf, q: &str) -> bool {
    q.is_empty() || [Some(&l.label), Some(&l.id), l.path.as_ref()].into_iter().flatten().any(|t| t.to_lowercase().contains(q))
}

fn by_name(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

fn leaves_order(a: &(&str, &Leaf), b: &(&str, &Leaf)) -> Ordering {
    match (&a.1.order, &b.1.order) {
        (Some(x), Some(y)) => x.cmp(y),
        (x, y) => x.is_some().cmp(&y.is_some()).then_with(|| by_name(a.0, b.0)),
    }
    .then_with(|| a.1.id.cmp(&b.1.id))
}

/// The label of `l` when the row `name` does not already say it.
fn note(l: &Leaf, name: &str) -> String {
    let said = l.label.trim_start_matches('/');
    let last = name.rsplit('/').next().unwrap_or(name);
    let stem = last.rsplit_once('.').map_or(last, |(s, _)| if s.is_empty() { last } else { s });
    let path = l.path.as_deref().unwrap_or("");
    let known = said == stem || said == last || path == said || path.ends_with(&format!("/{said}")) || name.split('/').any(|p| p == said);
    if known { String::new() } else { l.label.clone() }
}

struct Walk<'a> {
    q: &'a str,
    folds: Folds<'a>,
    selected: &'a str,
    rows: Vec<TreeRow>,
}

impl Walk<'_> {
    fn leaf(&mut self, l: &Leaf, name: String, depth: usize, parent: Option<usize>) {
        self.rows.push(TreeRow {
            depth,
            key: l.id.clone(),
            note: note(l, &name),
            full: l.path.clone().unwrap_or_else(|| l.label.clone()),
            name,
            kind: l.kind.clone(),
            kind_label: l.kind_label.clone(),
            badge: l.badge.clone(),
            tone: l.tone.clone(),
            disabled: l.disabled,
            links: l.links,
            selected: l.id == self.selected,
            parent: parent.unwrap_or(self.rows.len()),
            ..TreeRow::default()
        });
    }

    /// The row of a group and whether what it holds follows.
    fn group(&mut self, row: TreeRow, rows: usize, parent: Option<usize>) -> bool {
        let expanded = !self.q.is_empty() || self.folds.open(&row.key, rows);
        self.rows.push(TreeRow { folder: true, expanded, parent: parent.unwrap_or(self.rows.len()), ..row });
        expanded
    }

    /// What `dir` holds, `path` being its own path and "" the root's.
    fn inside(&mut self, dir: &Dir, path: &str, depth: usize, parent: Option<usize>) {
        let mut dirs: Vec<(&&str, &Dir)> = dir.dirs.iter().filter(|(_, d)| d.count > 0).collect();
        dirs.sort_by(|a, b| by_name(a.0, b.0));
        for (name, d) in dirs {
            let (mut name, mut d) = (format!("{name}/"), d);
            let mut key = format!("{path}{name}");
            // A folder that holds one thing is one row with it.
            let only = loop {
                match (d.dirs.len(), d.files.as_slice()) {
                    (1, []) => {
                        let Some((n, below)) = d.dirs.iter().next() else { break None };
                        name.push_str(n);
                        name.push('/');
                        key.push_str(n);
                        key.push('/');
                        d = below;
                    }
                    (0, [one]) => break Some(*one),
                    _ => break None,
                }
            };
            if let Some((file, l)) = only {
                self.leaf(l, format!("{name}{file}"), depth, parent);
                continue;
            }
            let row = TreeRow { depth, full: key.clone(), key: key.clone(), name, count: d.count, ..TreeRow::default() };
            let at = self.rows.len();
            if self.group(row, d.dirs.len() + d.files.len(), parent) {
                self.inside(d, &key, depth + 1, Some(at));
            }
        }
        let mut files: Vec<&(&str, &Leaf)> = dir.files.iter().filter(|(_, l)| matches(l, self.q)).collect();
        files.sort_by(|a, b| leaves_order(a, b));
        for (name, l) in files {
            self.leaf(l, name.to_string(), depth, parent);
        }
    }
}

/// The rows of the tree of `leaves` that are on screen: all of an open folder, one of a closed. With
/// something to find, `query` leaves only the nodes whose name, id or path holds it, in open folders.
pub fn by_folder(leaves: &[Leaf], query: &str, folds: Folds, selected: &str) -> Vec<TreeRow> {
    let q = query.trim().to_lowercase();
    let mut root = Dir::default();
    let mut loose: Vec<&Leaf> = Vec::new();
    for l in leaves {
        let at = l.path.as_deref().map(parts).unwrap_or_default();
        let Some((file, dirs)) = at.split_last() else {
            loose.push(l);
            continue;
        };
        let hit = usize::from(matches(l, &q));
        let mut d = &mut root;
        d.count += hit;
        for p in dirs {
            d = d.dirs.entry(p).or_default();
            d.count += hit;
        }
        d.files.push((file, l));
    }
    let mut w = Walk { q: &q, folds, selected, rows: Vec::new() };
    w.inside(&root, "", 0, None);
    loose.retain(|l| matches(l, &q));
    if !loose.is_empty() {
        loose.sort_by(|a, b| leaves_order(&(&a.label, a), &(&b.label, b)));
        let name = tr("Not a file");
        let at = w.rows.len();
        // Few by nature, and last: open whatever their number.
        if w.group(TreeRow { key: NO_FILE.into(), full: name.clone(), name, count: loose.len(), ..TreeRow::default() }, 0, None) {
            loose.into_iter().for_each(|l| w.leaf(l, l.label.clone(), 1, Some(at)));
        }
    }
    w.rows
}

/// The same rows with one group per kind, in the order of `kinds` (a kind and its heading).
pub fn by_kind(leaves: &[Leaf], kinds: &[(String, String)], query: &str, folds: Folds, selected: &str) -> Vec<TreeRow> {
    let q = query.trim().to_lowercase();
    let mut w = Walk { q: &q, folds, selected, rows: Vec::new() };
    for (kind, heading) in kinds {
        let mut of: Vec<(&str, &Leaf)> = leaves.iter().filter(|l| l.kind == *kind && matches(l, &q)).map(|l| (l.label.trim_start_matches('/'), l)).collect();
        if of.is_empty() {
            continue;
        }
        of.sort_by(leaves_order);
        let at = w.rows.len();
        let row = TreeRow { key: kind_key(kind), name: heading.clone(), full: heading.clone(), kind: kind.clone(), count: of.len(), ..TreeRow::default() };
        if w.group(row, of.len(), None) {
            for (_, l) in of {
                w.leaf(l, l.label.clone(), 1, Some(at));
                // The name is the node's own here; the path is what a file name would have said.
                if let (Some(row), Some(p)) = (w.rows.last_mut(), &l.path) {
                    row.note = if *p == l.label { String::new() } else { p.clone() };
                }
            }
        }
    }
    w.rows
}

/// The key of the group of `kind` in `by_kind`.
pub fn kind_key(kind: &str) -> String {
    format!(":{kind}")
}

/// Whether `key` is a group of `by_kind`, not of `by_folder`.
pub fn is_kind(key: &str) -> bool {
    key.starts_with(':') && key != NO_FILE
}

/// The keys of every group the node `id` is in, in both groupings: what must be open to see it.
pub fn holders(leaves: &[Leaf], id: &str) -> Vec<String> {
    let Some(l) = leaves.iter().find(|l| l.id == id) else { return Vec::new() };
    let mut out = vec![kind_key(&l.kind)];
    let at = l.path.as_deref().map(parts).unwrap_or_default();
    if at.is_empty() {
        out.push(NO_FILE.into());
    }
    for k in 1..at.len() {
        out.push(format!("{}/", at[..k].join("/")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(kind: &str, id: &str, path: &str) -> Leaf {
        let label = path.rsplit('/').next().unwrap_or("").rsplit_once('.').map_or("", |s| s.0);
        Leaf {
            id: format!("{kind}:{id}"),
            path: (!path.is_empty()).then(|| path.to_string()),
            label: if path.is_empty() { id.to_string() } else { label.to_string() },
            kind: kind.into(),
            kind_label: kind.into(),
            ..Leaf::default()
        }
    }

    /// Shaped like a real repository: 97 finished tasks, one skill per folder, two nodes with no file.
    fn sample() -> Vec<Leaf> {
        let mut v = vec![leaf("human", "Human", ""), leaf("gate", "merge-request", ""), leaf("settings", "settings", ".claude/settings.json")];
        v.extend(["AGENTS.md", "CLAUDE.md", "apps/web/CLAUDE.md", "apps/api/CLAUDE.md"].map(|p| Leaf { label: p.into(), ..leaf("instruction", p, p) }));
        for k in 0..23 {
            v.push(leaf("rule", &format!("r{k:02}"), &format!(".claude/rules/r{k:02}.md")));
        }
        v.push(leaf("rule", "graph-api", ".claude/rules/graph-api.md"));
        v.push(leaf("rule", "Zoning", ".claude/rules/Zoning.md"));
        for s in ["wrangler", "code-graph"] {
            v.push(Leaf { label: s.into(), ..leaf("skill", s, &format!(".claude/skills/{s}/SKILL.md")) });
        }
        v.push(Leaf { label: "lead".into(), ..leaf("agent", "lead", ".claude/agents/orchestrator.md") });
        v.push(Leaf { label: "/deploy".into(), ..leaf("command", "deploy", ".claude/commands/deploy.md") });
        for k in 0..97 {
            v.push(Leaf { order: Some(format!("3:{k:03}")), ..leaf("task", &format!("TASK-{k:03}"), &format!("docs/tasks/done/TASK-{k:03}.md")) });
        }
        v.push(Leaf { order: Some("0:b".into()), ..leaf("task", "TASK-200", "docs/tasks/active/TASK-200.md") });
        v.push(Leaf { order: Some("1:a".into()), ..leaf("task", "TASK-100", "docs/tasks/active/TASK-100.md") });
        v
    }

    fn none() -> BTreeSet<String> {
        BTreeSet::new()
    }

    fn tree(v: &[Leaf], q: &str) -> Vec<TreeRow> {
        by_folder(v, q, Folds { collapsed: &none(), expanded: &none() }, "")
    }

    fn shown(rows: &[TreeRow]) -> Vec<String> {
        rows.iter().map(|r| format!("{}{}{}", "  ".repeat(r.depth), r.name, if r.folder { format!(" {}{}", if r.expanded { "-" } else { "+" }, r.count) } else { String::new() })).collect()
    }

    #[test]
    fn the_tree_merges_chains_and_starts_a_large_folder_closed() {
        let v = sample();
        let rows = tree(&v, "");
        let got = shown(&rows);
        let has = |s: &str| got.iter().any(|r| r == s);
        // A folder with one file, and a folder with one folder, cost one row.
        for s in ["  api/CLAUDE.md", "    wrangler/SKILL.md", "  agents/orchestrator.md", "docs/tasks/ -99", "  done/ +97", "  active/ -2", "  rules/ -25", ".claude/ -30"] {
            assert!(has(s), "no {s:?} in {got:#?}");
        }
        assert!(!got.iter().any(|r| r.contains("TASK-001")), "the finished tasks start closed");
        // Folders first, then files; by name whatever the case; tasks by their board.
        let at = |s: &str| got.iter().position(|r| r == s).unwrap_or_else(|| panic!("no {s}"));
        assert!(at("docs/tasks/ -99") < at("AGENTS.md") && at("    graph-api.md") < at("    r00.md") && at("    r22.md") < at("    Zoning.md"));
        assert!(at("    TASK-200.md") < at("    TASK-100.md"));
        // What is no file comes last.
        assert_eq!(got[got.len() - 3..], ["Not a file -2", "  Human", "  merge-request"]);
        // The node's own name only where the file does not say it.
        let notes: Vec<_> = rows.iter().filter(|r| !r.note.is_empty()).map(|r| (r.name.as_str(), r.note.as_str())).collect();
        assert_eq!(notes, [("agents/orchestrator.md", "lead")]);
        // Every row names the row of its folder.
        for (k, r) in rows.iter().enumerate() {
            assert!(if r.depth == 0 { r.parent == k } else { rows[r.parent].folder && rows[r.parent].depth + 1 == r.depth && r.parent < k }, "{r:?}");
        }
    }

    #[test]
    fn a_folder_opens_and_closes_and_a_selected_node_can_be_reached() {
        let v = sample();
        let (collapsed, expanded) = (BTreeSet::from([".claude/".to_string()]), BTreeSet::from(["docs/tasks/done/".to_string()]));
        let rows = by_folder(&v, "", Folds { collapsed: &collapsed, expanded: &expanded }, "task:TASK-050");
        assert!(shown(&rows).contains(&".claude/ +30".to_string()) && !rows.iter().any(|r| r.kind == "rule"));
        assert_eq!(rows.iter().filter(|r| r.kind == "task").count(), 99);
        assert_eq!(rows.iter().filter(|r| r.selected).map(|r| r.key.as_str()).collect::<Vec<_>>(), ["task:TASK-050"]);
        let need: BTreeSet<String> = holders(&v, "task:TASK-050").into_iter().collect();
        assert!(need.contains("docs/tasks/done/") && need.contains(":task"));
        assert!(by_folder(&v, "", Folds { collapsed: &none(), expanded: &need }, "").iter().any(|r| r.key == "task:TASK-050"));
        assert!(holders(&v, "human:Human").contains(&NO_FILE.to_string()));
    }

    #[test]
    fn a_search_leaves_the_matches_in_open_folders() {
        let v = sample();
        // By name, by id and by path, whatever the case. Chains stay as they were.
        assert_eq!(shown(&tree(&v, " GRAPH ")), [".claude/ -2", "  rules/ -1", "    graph-api.md", "  skills/ -1", "    code-graph/SKILL.md"]);
        assert_eq!(tree(&v, "tasks/done").iter().filter(|r| !r.folder).count(), 97, "a search opens the closed folder");
        assert_eq!(shown(&tree(&v, "human")), ["Not a file -1", "  Human"]);
        assert!(tree(&v, "no such thing").is_empty());
    }

    #[test]
    fn a_hidden_kind_leaves_no_empty_folder() {
        let v: Vec<Leaf> = sample().into_iter().filter(|l| l.kind != "task").collect();
        assert!(!tree(&v, "").iter().any(|r| r.name.contains("docs") || r.name.contains("tasks")));
    }

    #[test]
    fn the_groups_by_kind_hold_every_node_once() {
        let v = sample();
        let kinds: Vec<(String, String)> = ["rule", "agent", "task", "doc"].map(|k| (k.to_string(), k.to_uppercase())).to_vec();
        let rows = by_kind(&v, &kinds, "", Folds { collapsed: &none(), expanded: &none() }, "");
        let groups: Vec<_> = rows.iter().filter(|r| r.folder).map(|r| (r.name.as_str(), r.count, r.expanded)).collect();
        assert_eq!(groups, [("RULE", 25, true), ("AGENT", 1, true), ("TASK", 99, false)]);
        let lead = rows.iter().find(|r| r.key == "agent:lead").unwrap();
        assert_eq!((lead.name.as_str(), lead.note.as_str()), ("lead", ".claude/agents/orchestrator.md"));
    }

    #[test]
    fn five_thousand_nodes_become_rows_at_once() {
        let v: Vec<Leaf> = (0..5000).map(|k| leaf("doc", &format!("d{k}"), &format!("docs/{}/{}/file-{k}.md", k % 60, k % 7))).collect();
        let t = std::time::Instant::now();
        let rows = tree(&v, "file");
        let took = t.elapsed();
        assert_eq!(rows.iter().filter(|r| !r.folder).count(), 5000);
        // About 5 ms in a release build; this is an unoptimised one on a busy machine.
        assert!(took.as_millis() < 500, "{took:?}");
    }
}
