//! The detail pane of the Harness page (IMPLEMENTATION.md section 6, slice B1): the selected
//! node's facts, its file rendered (Markdown, JSON, YAML, or the raw text), links to its
//! neighbours, and which editors and toggles apply to it.
//!
//! The selection comes from the `Selection` global the Harness graph (A1) and the Assess page
//! write; the pane sends `Msg::Select` when it changes. A link in the file opens another file in
//! the pane when it stays inside the repository, or the browser when it is `http(s)://`; nothing
//! else is a link by the time it reaches the window (`markdown`).
//!
//! The file is read on the worker, once per selection and snapshot: the Harness page is rebuilt on
//! every pan and zoom of the graph, and the cache keeps that from re-reading the disk each frame.

use super::harness::{Backing, kind_label, node_label};
use super::{Env, PageView, Placeholder};
use crate::code::Code;
use crate::frontmatter::Field;
use crate::i18n::{tr, trf};
use crate::markdown::{self, LinkTarget};
use crate::model::{Graph, Node, NodeKind};
use crate::preview::{self, Preview};
use crate::snapshot::Snapshot;
use serde_json::Value;
use std::sync::{Arc, Mutex};

pub enum Msg {
    /// The selected node id; "" clears the selection.
    Select(String),
    /// Show the file's text as it is, or rendered.
    ShowRaw(bool),
    /// Print JSON with two spaces, or show it as the file has it.
    Tidy(bool),
    /// A link clicked in the rendered file: a web address or a repository path.
    OpenLink(String),
    /// Back from a linked file to the node's own file.
    Back,
}

#[derive(Debug, Default)]
pub struct State {
    pub node: String,
    pub raw: bool,
    pub tidy: bool,
    /// A file opened from a link, shown instead of the node's own.
    pub file: Option<String>,
    /// The last file read and what it gave.
    cache: Mutex<Option<(CacheKey, Preview)>>,
}

impl State {
    /// Forget the file read; it is read again when shown.
    pub fn shed(&mut self) {
        *self.cache.get_mut().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// What a cached preview was read for: the root, the snapshot generation and the path.
type CacheKey = (String, u64, String);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    /// No repository is open.
    Empty,
    /// A repository is open and nothing is selected.
    Unselected,
    Normal,
    Error,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fact {
    pub label: String,
    pub value: String,
    /// A path, an id or a command: drawn in the monospace font.
    pub mono: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Neighbour {
    pub id: String,
    pub label: String,
    pub kind: String,
    /// The edge type in the UI language.
    pub edge: String,
    /// True for an edge from the selected node, false for one into it.
    pub outgoing: bool,
}

/// What the file area shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Shown {
    #[default]
    None,
    Markdown { frontmatter: Vec<Field>, blocks: Vec<markdown::Block> },
    /// A text in its colours, with line numbers.
    Code(Arc<Code>),
    /// Why there is nothing to show (too large, binary, refused, missing), in the UI language.
    Note(String),
}

/// The editors and the toggle that apply to the selected node (slice B2 opens them).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Actions {
    /// Some(true): the node is disabled and can be enabled; Some(false): it can be disabled.
    pub toggle: Option<bool>,
    pub steps: bool,
    pub roster: bool,
    pub instruction: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub status: Status,
    pub message: String,
    pub id: String,
    pub kind: String,
    /// The kind's name in the UI language.
    pub kind_label: String,
    pub label: String,
    pub disabled: bool,
    /// The repository path shown, the node's file or a linked one; "" when the node has none.
    pub file: String,
    /// The file is one opened from a link, and Back returns to the node's own.
    pub followed: bool,
    pub facts: Vec<Fact>,
    pub neighbours: Vec<Neighbour>,
    pub shown: Shown,
    pub raw: bool,
    /// The raw toggle means something: the file renders differently from its text.
    pub can_raw: bool,
    /// The file is JSON printed with two spaces: the line numbers count the lines shown.
    pub tidy: bool,
    pub can_tidy: bool,
    pub actions: Actions,
}

pub struct Page;

/// A meta value as one line: strings as they are, lists joined, anything nested as compact JSON.
fn meta_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) if a.iter().all(|x| !x.is_array() && !x.is_object()) => {
            a.iter().map(meta_text).collect::<Vec<_>>().join(", ")
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn facts(n: &Node) -> Vec<Fact> {
    let mut out = vec![
        Fact { label: tr("Kind"), value: kind_label(n.kind.as_str()), mono: false },
        Fact { label: tr("Id"), value: n.id.clone(), mono: true },
    ];
    if let Some(f) = &n.file {
        out.push(Fact { label: tr("File"), value: f.clone(), mono: true });
    }
    if n.disabled {
        out.push(Fact { label: tr("State"), value: tr("disabled"), mono: false });
    }
    if let Some(m) = n.meta.as_object() {
        for (k, v) in m {
            let value = meta_text(v);
            if !value.is_empty() {
                // The key is the scanner's own field name, shown as it is written in the file.
                out.push(Fact { label: k.clone(), value, mono: matches!(v, Value::Array(_)) && k == "tools" });
            }
        }
    }
    out
}

fn neighbours(g: &Graph, id: &str) -> Vec<Neighbour> {
    let mut out: Vec<Neighbour> = Vec::new();
    let backing = Backing::of(g);
    let kind_of = |id: &str| g.node(id).map(|n| n.kind.as_str().to_string()).unwrap_or_default();
    for e in &g.edges {
        let (other, outgoing) = if e.from == id {
            (&e.to, true)
        } else if e.to == id {
            (&e.from, false)
        } else {
            continue;
        };
        let (label, kind) = g
            .node(other)
            .map(|n| (node_label(&n.id, &n.label), n.kind.as_str().to_string()))
            .unwrap_or_else(|| (other.clone(), String::new()));
        let edge = match &e.ty {
            crate::model::EdgeType::Other(s) => s.clone(),
            t => backing.word(&format!("{t:?}").to_lowercase(), &e.from, &kind_of(&e.from), &e.to),
        };
        out.push(Neighbour { id: other.clone(), label, kind, edge, outgoing });
    }
    // Outgoing first, then by edge type and name, so the list reads the same every time.
    out.sort_by(|a, b| (!a.outgoing, &a.edge, &a.label).cmp(&(!b.outgoing, &b.edge, &b.label)));
    out
}

/// What can be done to `n` from its pane and from its menu.
pub(crate) fn actions(n: &Node) -> Actions {
    let in_dir = |dir: &str| n.file.as_deref().is_some_and(|f| f.starts_with(&format!(".claude/{dir}/")) || f.starts_with(&format!(".claude/disabled/{dir}/")));
    let toggleable = match n.kind {
        NodeKind::Rule => in_dir("rules"),
        NodeKind::Command => in_dir("commands"),
        NodeKind::Agent => in_dir("agents"),
        // A sourced library is not registered anywhere, so there is nothing to switch off.
        NodeKind::Hook => in_dir("hooks") && n.meta.get("library").and_then(Value::as_bool) != Some(true),
        _ => false,
    };
    Actions {
        toggle: toggleable.then_some(n.disabled),
        steps: n.kind == NodeKind::Command && !n.disabled && in_dir("commands"),
        roster: n.kind == NodeKind::Agent && !n.disabled && in_dir("agents"),
        instruction: matches!(n.kind, NodeKind::Instruction | NodeKind::Settings) && n.file.is_some(),
    }
}

/// What the file area shows for `p`.
pub fn shown(p: &Preview, raw: bool, tidy: bool) -> Shown {
    match p {
        Preview::Markdown { frontmatter, blocks, .. } if !raw => {
            Shown::Markdown { frontmatter: frontmatter.clone(), blocks: blocks.clone() }
        }
        Preview::Json { tidy: t, .. } if tidy => Shown::Code(t.clone()),
        Preview::Markdown { code, .. } | Preview::Json { code, .. } | Preview::Text { code } => Shown::Code(code.clone()),
        Preview::Binary { bytes } => Shown::Note(trf("This is a binary file ({} bytes); it is not shown.", &[bytes])),
        Preview::TooLarge { bytes } => Shown::Note(trf(
            "This file is {} KB, over the {} KB the preview reads. Open it in an editor.",
            &[&bytes.div_ceil(1024), &(preview::CAP / 1024)],
        )),
        Preview::Refused(_) => Shown::Note(tr(
            "This file is outside what the preview may read: .claude/, docs/, .agent-base/ and the instruction files.",
        )),
        Preview::Missing(path) => Shown::Note(trf("{} is not there.", &[path])),
    }
}

/// The view of node `id` in `g`, with its file's preview `p` (None: the node has no file).
pub fn from_parts(g: &Graph, state: &State, p: Option<&Preview>) -> View {
    let Some(n) = g.node(&state.node) else {
        return View {
            status: Status::Unselected,
            message: if state.node.is_empty() {
                tr("Select a node in the graph to see its details here.")
            } else {
                trf("{} is no longer in the harness.", &[&state.node])
            },
            ..View::default()
        };
    };
    let shown = p.map(|p| shown(p, state.raw, state.tidy)).unwrap_or_default();
    let can_tidy = matches!(p, Some(Preview::Json { .. }));
    View {
        status: Status::Normal,
        message: String::new(),
        id: n.id.clone(),
        kind: n.kind.as_str().to_string(),
        kind_label: kind_label(n.kind.as_str()),
        label: node_label(&n.id, &n.label),
        disabled: n.disabled,
        file: state.file.clone().or_else(|| n.file.clone()).unwrap_or_default(),
        followed: state.file.is_some(),
        facts: facts(n),
        neighbours: neighbours(g, &n.id),
        shown,
        raw: state.raw,
        can_raw: matches!(p, Some(Preview::Markdown { .. })),
        tidy: state.tidy && can_tidy,
        can_tidy,
        actions: actions(n),
    }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, snap: &Snapshot, _env: &Env) {
        match msg {
            Msg::Select(id) => {
                if id != state.node {
                    state.node = id;
                    state.file = None;
                }
            }
            Msg::ShowRaw(on) => state.raw = on,
            Msg::Tidy(on) => state.tidy = on,
            Msg::Back => state.file = None,
            Msg::OpenLink(href) => {
                let base = state
                    .file
                    .clone()
                    .or_else(|| snap.model.node(&state.node).and_then(|n| n.file.clone()))
                    .unwrap_or_default();
                // The link arrives as this module's own Markdown wrote it: a web address, or a
                // path already resolved against the file. Checked again either way.
                match markdown::link_target("", &href).or_else(|| markdown::link_target(&base, &href)) {
                    Some(LinkTarget::Web(url)) => markdown::open_web(&url),
                    Some(LinkTarget::File(rel)) => {
                        state.file = Some(rel);
                        state.raw = false;
                    }
                    None => {}
                }
            }
        }
    }

    fn build(snap: &Snapshot, state: &State, _env: &Env) -> View {
        let file = state.file.clone().or_else(|| snap.model.node(&state.node).and_then(|n| n.file.clone()));
        let p = file.map(|rel| {
            let key = (snap.root.display().to_string(), snap.generation, rel.clone());
            let mut cache = state.cache.lock().unwrap_or_else(|p| p.into_inner());
            match cache.as_ref() {
                Some((k, p)) if *k == key => p.clone(),
                _ => {
                    let p = preview::read(&snap.root, &rel);
                    *cache = Some((key, p.clone()));
                    p
                }
            }
        });
        from_parts(&snap.model, state, p.as_ref())
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View { status: Status::Loading, ..View::default() },
            Placeholder::NoRepository => View {
                status: Status::Empty,
                message: tr("Open a folder to see the details of its harness."),
                ..View::default()
            },
            Placeholder::Failed(why) => View { status: Status::Error, message: why, ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", || preset_node("agent:app-dev", APP_DEV, false)),
            ("error", || {
                Page::placeholder(Placeholder::Failed(tr("This folder has no .claude/ folder, so there is no harness to show.")))
            }),
            ("unselected", || from_parts(&preset_graph(), &State::default(), None)),
            ("raw", || preset_node("agent:app-dev", APP_DEV, true)),
            ("command", || preset_node("cmd:deploy", DEPLOY, false)),
            ("json", || preset_node("settings", SETTINGS, false)),
            ("json-tidy", || {
                let state = State { node: "settings".into(), tidy: true, ..State::default() };
                let line = SETTINGS.1.lines().map(str::trim).collect::<String>();
                from_parts(&preset_graph(), &state, Some(&preview::from_bytes(SETTINGS.0, line.into_bytes())))
            }),
            ("instruction", || preset_node("instr:agents", AGENTS, false)),
            ("too-large", || {
                let g = preset_graph();
                let state = State { node: "rule:testing".into(), ..State::default() };
                from_parts(&g, &state, Some(&Preview::TooLarge { bytes: 3 * 1024 * 1024 }))
            }),
        ]
    }
}

/// Fixture data for the presets: the golden graph and fixture files, compiled in.
const GRAPH: &str = include_str!("../../../../tests/golden/fixture/graph.json");
const APP_DEV: (&str, &str) = (".claude/agents/app-dev.md", include_str!("../../../../tests/fixture/.claude/agents/app-dev.md"));
const DEPLOY: (&str, &str) = (".claude/commands/deploy.md", include_str!("../../../../tests/fixture/.claude/commands/deploy.md"));
const SETTINGS: (&str, &str) = (".claude/settings.json", include_str!("../../../../tests/fixture/.claude/settings.json"));
const AGENTS: (&str, &str) = ("AGENTS.md", include_str!("../../../../tests/fixture/AGENTS.md"));

fn preset_graph() -> Graph {
    Graph::from_value(&serde_json::from_str(GRAPH).unwrap_or(Value::Null))
}

fn preset_node(id: &str, (rel, text): (&str, &str), raw: bool) -> View {
    let g = preset_graph();
    let state = State { node: id.into(), raw, ..State::default() };
    let p = preview::from_bytes(rel, text.as_bytes().to_vec());
    from_parts(&g, &state, Some(&p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::SnapshotService;
    use crate::testkit::Sandbox;
    use std::sync::Arc;

    #[test]
    fn a_selected_agent_shows_facts_neighbours_its_file_and_its_editors() {
        let v = preset_node("agent:app-dev", APP_DEV, false);
        assert_eq!(v.status, Status::Normal);
        assert!(v.facts.iter().any(|f| f.label == "model"), "{:?}", v.facts);
        // The file names the reviewer, and nothing says that this seat may start it.
        assert!(v.neighbours.iter().any(|n| n.id == "agent:code-reviewer" && n.outgoing && n.edge == "names"));
        let deploy = preset_node("cmd:deploy", DEPLOY, false);
        assert!(deploy.neighbours.iter().any(|n| n.id == "agent:code-reviewer" && n.outgoing && n.edge == "delegates"));
        assert!(v.neighbours.iter().any(|n| n.id == "agent:orchestrator" && !n.outgoing && n.edge == "spawns"));
        assert!(matches!(v.shown, Shown::Markdown { .. }));
        assert!(v.can_raw);
        assert_eq!(v.actions, Actions { toggle: Some(false), steps: false, roster: true, instruction: false });
        let raw = preset_node("agent:app-dev", APP_DEV, true);
        assert!(matches!(raw.shown, Shown::Code(ref c) if c.text().starts_with("---")));
        // JSON is shown as it is on disk until it is asked for in a tidy form.
        let json = preset_node("settings", SETTINGS, false);
        assert!(json.can_tidy && !json.tidy && !json.can_raw);
        assert!(matches!(json.shown, Shown::Code(ref c) if c.text() == SETTINGS.1));
        let tidy = Page::presets().iter().find(|p| p.0 == "json-tidy").unwrap().1();
        assert!(tidy.tidy && matches!(tidy.shown, Shown::Code(ref c) if c.len() > 5));
    }

    #[test]
    fn every_preset_builds() {
        for (name, f) in Page::presets() {
            let v = f();
            if *name == "normal" {
                assert_eq!(v.status, Status::Normal);
            }
        }
    }

    #[test]
    fn selection_links_and_the_cache_follow_the_worker_messages() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let svc = SnapshotService::open(&root).unwrap();
        let snap = svc.current();
        let env = Env::new(Arc::new(crate::config::Config::default()));
        let mut st = State::default();
        Page::update(&mut st, Msg::Select("instr:claude".into()), &snap, &env);
        let v = Page::build(&snap, &st, &env);
        assert_eq!(v.file, "CLAUDE.md");
        // a link to the file it imports opens in the pane; a script link does not
        Page::update(&mut st, Msg::OpenLink("AGENTS.md".into()), &snap, &env);
        let v = Page::build(&snap, &st, &env);
        assert_eq!((v.file.as_str(), v.followed), ("AGENTS.md", true));
        Page::update(&mut st, Msg::OpenLink("javascript:alert(1)".into()), &snap, &env);
        assert_eq!(st.file.as_deref(), Some("AGENTS.md"));
        Page::update(&mut st, Msg::Back, &snap, &env);
        assert_eq!(Page::build(&snap, &st, &env).file, "CLAUDE.md");
        // the cache answers a rebuild of the same generation without the disk
        std::fs::remove_file(root.join("CLAUDE.md")).unwrap();
        assert!(matches!(Page::build(&snap, &st, &env).shown, Shown::Markdown { .. }));
        // a node that left the graph says so
        Page::update(&mut st, Msg::Select("agent:gone".into()), &snap, &env);
        assert_eq!(Page::build(&snap, &st, &env).status, Status::Unselected);
    }
}
