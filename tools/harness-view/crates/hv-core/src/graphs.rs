//! The graph files the Maps page shows (ADR 0007, point 7), read into the layout input:
//!
//! | Source | File | Written by |
//! |---|---|---|
//! | `Code` | `.claude/state/code-graph.json` | `.claude/scripts/code-graph.py` (on demand) |
//! | `Docs` | `.claude/state/docs-graph.json` | `.claude/scripts/docs-graph.py` |
//! | `Harness` | `.claude/state/harness-graph.json` | `harness-view scan` and `watch` |
//!
//! harness-view is where these graphs are viewed (#54). Each file is optional: a missing one is a
//! state the page explains with the command that builds it, never an empty canvas. A file older
//! than what it describes is stale, and the page says so above the picture:
//!
//! - the harness graph file is stale when its bytes differ from a scan of the repository now
//!   (exact: the scan is what writes it);
//! - the code graph when a source file was changed after it was written;
//! - the docs graph when a Markdown file under `docs/` was.
//!
//! Every path is fixed under the repository root; nothing read from a file names another file to
//! open. Both readers accept the older shapes the scanner accepts (`files` as a count, an edge as
//! a `[from, to]` pair).

use crate::i18n::trf;
use crate::layout::{GraphInput, InEdge, InNode, fit_label};
use crate::model::Graph;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A graph file larger than this is refused rather than parsed.
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;
/// Paths are cut to this many columns on a node (the full path stays in the tooltip). Wider than
/// the Harness page's names: a path is read whole far more often than it is skimmed.
pub const PATH_MAX_COLS: usize = 56;
/// How many files the staleness check looks at before it gives up and calls the graph current.
pub const STALE_WALK_LIMIT: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub enum Source {
    #[default]
    Code,
    Docs,
    Harness,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Code, Source::Docs, Source::Harness];

    pub fn parse(s: &str) -> Option<Source> {
        match s {
            "code" => Some(Source::Code),
            "docs" => Some(Source::Docs),
            "harness" => Some(Source::Harness),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Source::Code => "code",
            Source::Docs => "docs",
            Source::Harness => "harness",
        }
    }

    /// The file, relative to the repository root.
    pub fn file(self) -> &'static str {
        match self {
            Source::Code => ".claude/state/code-graph.json",
            Source::Docs => ".claude/state/docs-graph.json",
            Source::Harness => ".claude/state/harness-graph.json",
        }
    }

    /// The command that builds the file, run from the repository root.
    pub fn command(self) -> &'static str {
        match self {
            Source::Code => "python .claude/scripts/code-graph.py",
            Source::Docs => "python .claude/scripts/docs-graph.py",
            Source::Harness => "harness-view scan",
        }
    }

    /// The script the command runs, when there is one in the repository.
    pub fn script(self) -> Option<&'static str> {
        match self {
            Source::Code => Some(".claude/scripts/code-graph.py"),
            Source::Docs => Some(".claude/scripts/docs-graph.py"),
            Source::Harness => None,
        }
    }
}

/// What the file is like now.
#[derive(Debug, Clone, PartialEq)]
pub enum FileState {
    Missing,
    /// It exists but cannot be used; why, in English for the log.
    Broken(String),
    /// Usable but older than what it describes: the newest changed path (repository-relative), or
    /// "" when only the content differs (the harness graph).
    Stale(String),
    Fresh,
}

/// One graph file read.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub source: Source,
    pub state: FileState,
    pub input: GraphInput,
}

/// The size and modification time of a file, to know when to read it again.
pub fn stamp(root: &Path, source: Source) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(root.join(source.file())).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Read `source` of the repository at `root`. `harness_now` is the canonical JSON of a scan of the
/// repository now, for the harness file's staleness (`Snapshot::graph_json`).
pub fn load(root: &Path, source: Source, harness_now: &str) -> Loaded {
    let path = root.join(source.file());
    let empty = |state| Loaded { source, state, input: GraphInput::default() };
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(_) => return empty(FileState::Missing),
    };
    if !meta.is_file() {
        return empty(FileState::Broken(trf("{} is not a regular file", &[&source.file()])));
    }
    if meta.len() > MAX_BYTES {
        return empty(FileState::Broken(trf("{} is larger than {} bytes", &[&source.file(), &MAX_BYTES])));
    }
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => return empty(FileState::Broken(format!("{}: {e}", source.file()))),
    };
    let v: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return empty(FileState::Broken(trf("{}: not JSON ({})", &[&source.file(), &e]))),
    };
    let input = match source {
        Source::Code => code_input(&v),
        Source::Docs => docs_input(&v),
        Source::Harness => harness_input(&v),
    };
    if input.nodes.is_empty() && !v.is_object() {
        return empty(FileState::Broken(trf("{}: not a graph", &[&source.file()])));
    }
    let written = meta.modified().ok();
    let state = match source {
        Source::Harness => {
            // The scan writes these exact bytes; CRLF from a checkout does not count as a change.
            let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            if harness_now.is_empty() || text == harness_now { FileState::Fresh } else { FileState::Stale(String::new()) }
        }
        Source::Code => newer(root, written, &|rel| is_source(rel)),
        Source::Docs => newer(root, written, &|rel| rel.starts_with("docs/") && rel.ends_with(".md")),
    };
    Loaded { source, state, input }
}

/// The top-level folder a path or module name belongs to: its first segment, or "" at the root.
pub fn top_folder(name: &str) -> String {
    match name.split_once('/') {
        Some((first, _)) => first.to_string(),
        None => String::new(),
    }
}

fn str_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// `[from, to]` or `{from, to, refs}`.
fn edge_ends(e: &Value) -> Option<(&str, &str, i64)> {
    if let Some(pair) = e.as_array() {
        return Some((pair.first()?.as_str()?, pair.get(1)?.as_str()?, 1));
    }
    Some((str_of(e, "from")?, str_of(e, "to")?, e.get("refs").and_then(Value::as_i64).unwrap_or(1)))
}

/// A node for `name`, drawn as `shown` (the name less a prefix every node shares).
fn node(id: String, kind: &str, name: &str, shown: &str, badge: String, group: String) -> InNode {
    let (label, cut) = fit_label(shown, PATH_MAX_COLS);
    InNode {
        order: name.to_string(),
        full: if cut || shown != name { name.to_string() } else { String::new() },
        id,
        kind: kind.to_string(),
        label,
        badge,
        column: None,
        fixed_order: false,
        group,
        tone: "count".into(),
        disabled: false,
    }
}

fn edges_between(v: &Value, at: &BTreeMap<String, usize>, kind: &str) -> Vec<InEdge> {
    let mut out = Vec::new();
    for e in v.get("edges").and_then(Value::as_array).into_iter().flatten() {
        let Some((from, to, _refs)) = edge_ends(e) else { continue };
        if let (Some(&a), Some(&b)) = (at.get(from), at.get(to)) {
            out.push(InEdge { from: a, to: b, kind: kind.to_string(), ..InEdge::default() });
        }
    }
    out
}

/// `code-graph.json`: one node per module, badged with its file count; an edge per cross-module
/// import. Grouped by the module's top-level folder.
pub fn code_input(v: &Value) -> GraphInput {
    let mut nodes = Vec::new();
    let mut at = BTreeMap::new();
    if let Some(mods) = v.get("modules").and_then(Value::as_object) {
        for (name, info) in mods {
            let files = info
                .get("files")
                .map(|x| x.as_array().map(|a| a.len() as i64).or_else(|| x.as_i64()).unwrap_or(0))
                .unwrap_or(0);
            at.insert(name.clone(), nodes.len());
            nodes.push(node(format!("mod:{name}"), "module", name, name, files.to_string(), top_folder(name)));
        }
    }
    let edges = edges_between(v, &at, "imports");
    GraphInput { nodes, edges }
}

/// `docs-graph.json`: one node per document (drawn without the shared `docs/`), badged with how many
/// IDs it defines; an edge from a document to the one that defines an ID it mentions. Grouped by the folder under `docs/`.
pub fn docs_input(v: &Value) -> GraphInput {
    let mut defines: BTreeMap<&str, usize> = BTreeMap::new();
    for info in v.get("ids").and_then(Value::as_object).into_iter().flat_map(|m| m.values()) {
        if let Some(d) = str_of(info, "defined_in") {
            *defines.entry(d).or_default() += 1;
        }
    }
    let mut nodes = Vec::new();
    let mut at = BTreeMap::new();
    for d in v.get("docs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        if at.contains_key(d) {
            continue;
        }
        let n = defines.get(d).copied().unwrap_or(0);
        let rest = d.strip_prefix("docs/").unwrap_or(d);
        let group = match top_folder(rest).as_str() {
            "" => "docs".to_string(),
            g => format!("docs/{g}"),
        };
        at.insert(d.to_string(), nodes.len());
        nodes.push(node(format!("doc:{d}"), "doc", d, rest, if n > 0 { n.to_string() } else { String::new() }, group));
    }
    let edges = edges_between(v, &at, "cites");
    GraphInput { nodes, edges }
}

/// `harness-graph.json`: the harness graph as the file holds it, laid out like the Harness page.
pub fn harness_input(v: &Value) -> GraphInput {
    let g = Graph::from_value(v);
    crate::view::harness::input_from(v, &g, &Default::default())
}

fn is_source(rel: &str) -> bool {
    const EXTS: [&str; 13] = [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py", ".go", ".java", ".cs", ".rb", ".php", ".rs"];
    EXTS.iter().any(|e| rel.ends_with(e))
}

/// The folders `code-graph.py` skips; the staleness walk skips them too.
const SKIP_DIRS: [&str; 16] = [
    ".git", "node_modules", "dist", "build", "vendor", "target", ".venv", "venv", "__pycache__", ".claude", ".cursor", ".codex",
    "coverage", ".next", "out", ".agent-base",
];

/// Stale when a file `wanted` was modified after `written`: the newest such file is named.
fn newer(root: &Path, written: Option<SystemTime>, wanted: &dyn Fn(&str) -> bool) -> FileState {
    let Some(written) = written else { return FileState::Fresh };
    let mut newest: Option<(SystemTime, String)> = None;
    let mut seen = 0usize;
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            seen += 1;
            if seen > STALE_WALK_LIMIT {
                return newest.map(|(_, p)| FileState::Stale(p)).unwrap_or(FileState::Fresh);
            }
            // Links are not followed: the walk stays inside the repository.
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(e.path());
                }
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            let Ok(rel) = e.path().strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")) else { continue };
            if !wanted(&rel) {
                continue;
            }
            let Some(t) = e.metadata().ok().and_then(|m| m.modified().ok()) else { continue };
            if t > written && newest.as_ref().is_none_or(|(nt, _)| t > *nt) {
                newest = Some((t, rel));
            }
        }
    }
    newest.map(|(_, p)| FileState::Stale(p)).unwrap_or(FileState::Fresh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_code_graph_reads_both_shapes_and_groups_by_top_folder() {
        let v = json!({"modules": {"src/app": {"files": ["a.ts", "b.ts"], "owner": "app-dev"}, "src/lib": {"files": 2}, "scripts": {"files": []}},
                       "edges": [["src/app", "src/lib"], {"from": "scripts", "to": "src/lib", "refs": 3}, {"from": "x", "to": "y"}]});
        let i = code_input(&v);
        assert_eq!(i.nodes.len(), 3);
        assert_eq!(i.edges.len(), 2);
        let app = &i.nodes[i.find("mod:src/app").unwrap()];
        assert_eq!((app.badge.as_str(), app.group.as_str(), app.kind.as_str()), ("2", "src", "module"));
        assert_eq!(i.nodes[i.find("mod:scripts").unwrap()].group, "");
        assert_eq!(code_input(&json!("nonsense")), GraphInput::default());
    }

    #[test]
    fn the_docs_graph_counts_what_each_document_defines() {
        let v = json!({"docs": ["docs/specs/a.md", "docs/specs/b.md", "docs/README.md"],
                       "ids": {"FR-01": {"defined_in": "docs/specs/a.md", "mentioned_in": ["docs/specs/a.md", "docs/specs/b.md"]}},
                       "edges": [{"from": "docs/specs/b.md", "to": "docs/specs/a.md", "refs": 1}]});
        let i = docs_input(&v);
        assert_eq!(i.nodes.len(), 3);
        assert_eq!(i.edges.len(), 1);
        assert_eq!(i.nodes[0].badge, "1");
        assert_eq!(i.nodes[0].group, "docs/specs");
        assert_eq!(i.nodes[2].group, "docs");
    }
}
