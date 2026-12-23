//! Deterministic scanner: reads a harnessed repo's .claude/ tree (plus docs/tasks
//! and .claude/state/code-graph.json when present) and emits the harness graph,
//! schema version 1. No timestamps, sorted keys, sorted nodes and edges, so two
//! scans of the same tree are byte-identical.
//!
//! It also reads the instruction files that sit OUTSIDE .claude/ - `AGENTS.md`,
//! `CLAUDE.md` and the per-tool equivalents listed in `instruction::FILES` -
//! because those are the contract the seats are told to obey, and a graph that
//! stopped at the .claude/ boundary showed every enforcement mechanism and none
//! of the thing being enforced.
//!
//! The scan is a sequence of per-kind collectors over one `Build` (agents, rules and commands,
//! review checklists, hooks and settings, scripts, modules, tasks, skills, instruction files, then the edges read
//! out of the files), each reading the disk through `files::Files`. `scan` starts from nothing;
//! `scan_with` reuses what a previous scan of the same repository read (issue #92), and gives
//! the same bytes as a clean scan whenever the watcher reported what changed.

mod agents;
mod board;
mod canon;
mod edges;
pub mod files;
mod hooks;
mod instructions;
mod rules;
mod skills;
mod tasks;
mod text;

pub use agents::{is_review_seat, spawn_targets};
pub use board::{board_dir, board_index, task_id, IndexRow, BOARD_STATES};
pub use canon::{scan_to_file, sort_keys_deep, to_canonical_json};
pub use files::Files;
pub use hooks::{agent_hook_regs, agent_hook_regs_with, hook_name_from_command, hook_regs, HookReg, TOOL_GATE_EVENTS};
pub(crate) use text::{as_list, frontmatter, strip_comment, unquote};
pub use text::{frontmatter_tree, skill_decl_value, slug_tokens};

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Everything the collectors share while one graph is built.
pub(crate) struct Build<'a> {
    pub fx: &'a Files,
    pub root: &'a Path,
    pub claude: PathBuf,
    pub nodes: BTreeMap<String, Value>,
    pub edges: Vec<(String, String, String, i64)>,
    /// "<kind>/<name>" keys listed in .claude/disabled.json.
    pub listed: BTreeSet<String>,
    /// Active seats, in roster order.
    pub agent_names: Vec<String>,
    /// Hook registrations in the active seats' frontmatter.
    pub agent_regs: Vec<HookReg>,
    pub gating_rules: Vec<String>,
    pub active_commands: Vec<String>,
    /// Hook name -> (representative file, disabled).
    pub hook_files: BTreeMap<String, (String, bool)>,
    pub settings: Option<Value>,
    pub module_names: Vec<String>,
    pub skill_names: BTreeSet<String>,
}

impl<'a> Build<'a> {
    /// A Build used only for its readers (no graph is collected into it).
    pub fn reader(fx: &'a Files) -> Build<'a> {
        Build {
            fx,
            root: fx.root(),
            claude: fx.root().join(".claude"),
            nodes: BTreeMap::new(),
            edges: Vec::new(),
            listed: BTreeSet::new(),
            agent_names: Vec::new(),
            agent_regs: Vec::new(),
            gating_rules: Vec::new(),
            active_commands: Vec::new(),
            hook_files: BTreeMap::new(),
            settings: None,
            module_names: Vec::new(),
            skill_names: BTreeSet::new(),
        }
    }

    /// A file's text, or "" when it cannot be read (`read_to_string(..).unwrap_or_default()`).
    pub fn text(&self, p: &Path) -> Arc<str> {
        self.fx.text(p).unwrap_or_else(|| Arc::from(""))
    }

    /// The text of `p` and its frontmatter, parsed once per version of the file.
    pub fn frontmatter(&self, p: &Path) -> (Arc<str>, Arc<BTreeMap<String, Value>>) {
        self.fx.parsed("frontmatter", p, text::frontmatter)
    }

    /// The frontmatter of `p` as a tree (`text::frontmatter_tree`), parsed once per version.
    pub fn frontmatter_tree(&self, p: &Path) -> Arc<serde_json::Map<String, Value>> {
        self.fx.parsed("tree", p, text::frontmatter_tree).1
    }

    /// The `.md` file stems in `dir` other than README, sorted.
    pub fn md_stems(&self, dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        for e in self.fx.list(dir).iter().flat_map(|l| l.iter()) {
            if e.path.extension().and_then(|x| x.to_str()) == Some("md") {
                if let Some(stem) = e.path.file_stem().and_then(|x| x.to_str()) {
                    if stem != "README" {
                        out.push(stem.to_string());
                    }
                }
            }
        }
        out.sort();
        out
    }
}

pub(crate) fn rel(_root: &Path, tail: &str) -> String {
    tail.replace('\\', "/")
}

/// "<kind>/<name>" keys listed in .claude/disabled.json - OR-ed into the
/// disabled flag for rules and hooks.
fn disabled_entries(b: &Build) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(txt) = b.fx.text(&b.claude.join("disabled.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&txt) {
            for e in v.get("disabled").and_then(|d| d.as_array()).cloned().unwrap_or_default() {
                if let (Some(k), Some(n)) = (e.get("kind").and_then(|x| x.as_str()), e.get("name").and_then(|x| x.as_str())) {
                    out.insert(format!("{k}/{n}"));
                }
            }
        }
    }
    out
}

/// The files a clean scan is known to read, read up front by the worker pool. Once per cache:
/// after that, the watcher says what to read again.
fn prefetch(fx: &Files) {
    if fx.primed() {
        return;
    }
    let root = fx.root();
    let claude = root.join(".claude");
    let mut want: Vec<PathBuf> = Vec::new();
    for sub in ["agents", "rules", "review", "commands", "hooks"] {
        for dir in [claude.join(sub), claude.join("disabled").join(sub)] {
            for e in fx.list(&dir).iter().flat_map(|l| l.iter()) {
                if e.is_file {
                    want.push(e.path.clone());
                }
            }
        }
    }
    for e in fx.list(&claude.join("skills")).iter().flat_map(|l| l.iter()) {
        if e.is_dir {
            want.push(e.path.join("SKILL.md"));
        }
    }
    for f in ["settings.json", "disabled.json", "state/code-graph.json"] {
        want.push(claude.join(f));
    }
    let mut stack = vec![root.join("docs").join("tasks")];
    while let Some(d) = stack.pop() {
        for e in fx.list(&d).iter().flat_map(|l| l.iter()) {
            if e.is_dir {
                stack.push(e.path.clone());
            } else if e.name.as_deref().is_some_and(|n| n.starts_with("TASK-") && n.ends_with(".md")) {
                want.push(e.path.clone());
            }
        }
    }
    for (_, _, relpath) in fx.found().iter() {
        want.push(root.join(relpath));
    }
    fx.prefetch(want);
    fx.prime();
}

/// Scan `root` from nothing.
pub fn scan(root: &Path) -> Value {
    scan_with(&Files::new(root))
}

/// Scan the repository `fx` reads, reusing what it already holds.
pub fn scan_with(fx: &Files) -> Value {
    prefetch(fx);
    let root = fx.root();
    let mut b = Build {
        fx,
        root,
        claude: root.join(".claude"),
        nodes: BTreeMap::new(),
        edges: Vec::new(),
        listed: BTreeSet::new(),
        agent_names: Vec::new(),
        agent_regs: Vec::new(),
        gating_rules: Vec::new(),
        active_commands: Vec::new(),
        hook_files: BTreeMap::new(),
        settings: None,
        module_names: Vec::new(),
        skill_names: BTreeSet::new(),
    };
    b.listed = disabled_entries(&b);

    agents::collect(&mut b);
    rules::collect(&mut b);
    rules::collect_reviews(&mut b);
    hooks::collect(&mut b);
    rules::collect_scripts(&mut b);

    // --- synthetic flow anchors ---
    b.nodes.insert(
        "gate:merge-request".into(),
        json!({"id": "gate:merge-request", "type": "gate", "label": "Merge request",
               "disabled": false, "synthetic": true}),
    );
    b.nodes.insert(
        "human".into(),
        json!({"id": "human", "type": "human", "label": "Human",
               "disabled": false, "synthetic": true}),
    );

    tasks::collect_modules(&mut b);
    tasks::collect(&mut b);

    // --- relationship edges over the collected nodes ---
    for rule_id in &b.gating_rules {
        for agent in &b.agent_names {
            b.edges.push((rule_id.clone(), format!("agent:{agent}"), "gates".into(), 0));
        }
    }
    skills::collect(&mut b);
    instructions::collect(&mut b);
    edges::content_edges(&mut b);
    edges::collect(&mut b);

    let mut edges = std::mem::take(&mut b.edges);
    edges.sort();
    edges.dedup();

    let node_list: Vec<Value> = std::mem::take(&mut b.nodes).into_values().collect();
    let edge_list: Vec<Value> = edges
        .into_iter()
        .map(|(f, t, ty, refs)| {
            // Sized up front: thousands of these are built on every scan.
            let mut e = serde_json::Map::with_capacity(4);
            e.insert("from".into(), Value::String(f));
            e.insert("to".into(), Value::String(t));
            e.insert("type".into(), Value::String(ty));
            if refs > 0 {
                e.insert("refs".into(), json!(refs));
            }
            Value::Object(e)
        })
        .collect();
    json!({"version": 1, "nodes": node_list, "edges": edge_list})
}
