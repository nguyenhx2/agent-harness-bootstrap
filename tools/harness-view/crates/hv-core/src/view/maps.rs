//! The Maps page (IMPLEMENTATION.md section 6, ADR 0007 point 7): the code graph, the docs graph
//! and the written harness graph file on the shared canvas. Each file is optional; a missing,
//! unreadable or stale one gets a notice with the command that rebuilds it, never an empty
//! canvas. A graph larger than `layout::CLUSTER_ABOVE` nodes opens folded by top-level folder,
//! and a folder opens on click.
//!
//! Reading the files and checking staleness cost a walk of the repository, so both are cached
//! per snapshot generation and file stamp; the layout is cached under the source, the opened
//! folders, the arrangement and the font metrics. A viewport change reuses everything.

use super::{Env, PageView, Placeholder};
use crate::graphs::{self, FileState, Loaded, Source};
use crate::i18n::{tr, trf};
use crate::layout::{self, Arrangement, CLUSTER_ABOVE, CLUSTER_PREFIX, Dir, GraphInput, How, Layout, LineStyle, Metrics, Scene};
use crate::snapshot::Snapshot;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;

pub enum Msg {
    /// "code", "docs" or "harness".
    SetSource(String),
    /// Select a node; a folder (cluster) node opens instead. "" clears.
    Select(String),
    Step(Dir),
    /// Fold an opened folder again.
    Collapse(String),
    CollapseAll,
    SetArrangement(String),
    /// "curved", "elbow", "rounded" or "straight" (saved for every graph).
    SetLines(String),
    Metrics(Metrics),
}

#[derive(Debug, Default)]
pub struct State {
    /// `None`: the first source whose file exists.
    pub source: Option<Source>,
    pub expanded: BTreeSet<String>,
    pub selected: String,
    /// The last node selected: the middle of a mind map, which stays when the selection goes.
    pub centre: String,
    pub arrangement: Arrangement,
    pub metrics: Metrics,
    /// Where the graph was left, for when its folder comes back on screen.
    pub look: super::Canvas,
    cache: Mutex<Cache>,
}

type Stamp = Option<(u64, SystemTime)>;
/// What a layout was made under: root, generation, source, file stamp, opened folders,
/// arrangement, line style, middle of the mind map, font metrics (as bits) and the UI language,
/// whose words the lines hold.
type LayoutKey = (PathBuf, u64, Source, Stamp, Vec<String>, (Arrangement, LineStyle, String), [u32; 4], &'static str);

#[derive(Debug, Default)]
struct Cache {
    /// Per source: what it was read under (root, generation, file stamp) and what was read.
    loads: BTreeMap<Source, ((PathBuf, u64, Stamp), Loaded)>,
    layout_key: Option<LayoutKey>,
    prepared: Option<Prepared>,
    /// The `fit_key` of the last view built: what the canvas shows.
    shown_fit: Option<u64>,
}

/// A source laid out: the input as drawn (folded or not), its layout, and the folders in it.
#[derive(Debug, Clone, Default)]
pub struct Prepared {
    pub input: GraphInput,
    pub layout: Layout,
    pub clustered: bool,
    /// Nodes and edges in the file, before folding.
    pub file_nodes: usize,
    pub file_edges: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    Empty,
    Normal,
    Error,
}

/// One source in the switcher, with the state of its file.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceRow {
    pub id: String,
    pub label: String,
    /// "missing", "broken", "stale" or "fresh".
    pub state: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub status: Status,
    pub message: String,
    pub sources: Vec<SourceRow>,
    pub source: String,
    /// The file shown, repository-relative.
    pub file: String,
    /// "missing", "broken", "stale" or "fresh".
    pub state: String,
    /// What the page says about the file; empty when it is fresh.
    pub notice_title: String,
    pub notice: String,
    /// The command that (re)builds the file.
    pub command: String,
    pub scene: Scene,
    pub file_nodes: usize,
    pub file_edges: usize,
    pub clustered: bool,
    pub expanded: Vec<String>,
    pub arrangement: Arrangement,
    pub lines: LineStyle,
    pub selected: String,
    pub selected_label: String,
    pub fit_key: u64,
    /// The viewport `scene` was made for, and the one asked for (`harness::View::viewport`).
    pub viewport: layout::Viewport,
    pub asked: layout::Viewport,
    pub diagnostics: Vec<String>,
}

pub struct Page;

fn state_word(s: &FileState) -> &'static str {
    match s {
        FileState::Missing => "missing",
        FileState::Broken(_) => "broken",
        FileState::Stale(_) => "stale",
        FileState::Fresh => "fresh",
    }
}

pub fn source_label(s: Source) -> String {
    match s {
        Source::Code => tr("Code graph"),
        Source::Docs => tr("Docs graph"),
        Source::Harness => tr("Harness graph file"),
    }
}

/// The notice for a file in `state`: a title and a sentence, both empty for a fresh file.
/// `has_script` is whether the repository has the script that builds it.
pub fn notice(source: Source, state: &FileState, has_script: bool) -> (String, String) {
    let file = source.file();
    match state {
        FileState::Fresh => (String::new(), String::new()),
        FileState::Missing => {
            let title = match source {
                Source::Code => tr("There is no code graph yet"),
                Source::Docs => tr("There is no docs graph yet"),
                Source::Harness => tr("The harness graph has not been written to a file"),
            };
            let text = match (source.script(), has_script) {
                (Some(script), false) => trf(
                    "This folder has neither {0} nor {1}, the script that builds it. Update the harness with Harness Bootstrap, then run the command below in this folder.",
                    &[&file, &script],
                ),
                _ => trf(
                    "This folder has no {}. Run the command below in this folder; the map appears here as soon as the file exists.",
                    &[&file],
                ),
            };
            (title, text)
        }
        FileState::Broken(why) => (
            trf("{} cannot be read", &[&file]),
            trf("{}. Build it again with the command below.", &[why]),
        ),
        FileState::Stale(path) => {
            let title = trf("{} is out of date", &[&file]);
            let text = if path.is_empty() {
                tr("The harness changed after this file was written, so the map below shows an older state. Write it again with the command below.")
            } else {
                trf("{} changed after this file was written, so the map below may be missing what changed. Build it again with the command below.", &[path])
            };
            (title, text)
        }
    }
}

/// Lay out `input` from `source`, folded when it is large.
pub fn prepare(input: &GraphInput, expanded: &BTreeSet<String>, how: How, m: &Metrics) -> Prepared {
    let clustered = input.nodes.len() > CLUSTER_ABOVE;
    let mut drawn = if clustered { layout::cluster(input, expanded).input } else { input.clone() };
    for e in drawn.edges.iter_mut() {
        e.word = super::harness::edge_label(&e.kind);
    }
    let layout = layout::layout(&drawn, how, m, &BTreeMap::new());
    Prepared { input: drawn, layout, clustered, file_nodes: input.nodes.len(), file_edges: input.edges.len() }
}

/// What a view needs besides the prepared layout.
pub struct Look<'a> {
    pub states: &'a [(Source, FileState)],
    pub source: Source,
    pub has_script: bool,
    pub expanded: &'a BTreeSet<String>,
    pub how: How<'a>,
    pub selected: &'a str,
    pub viewport: layout::Viewport,
    pub metrics: Metrics,
    pub root: &'a std::path::Path,
    /// `harness::Look::shown_fit`.
    pub shown_fit: Option<u64>,
}

pub fn render(p: &Prepared, look: &Look) -> View {
    let state = look.states.iter().find(|(s, _)| *s == look.source).map(|(_, st)| st.clone()).unwrap_or(FileState::Missing);
    let (notice_title, notice) = notice(look.source, &state, look.has_script);
    let sources = look
        .states
        .iter()
        .map(|(s, st)| SourceRow { id: s.as_str().into(), label: source_label(*s), state: state_word(st).into(), selected: *s == look.source })
        .collect();
    let usable = matches!(state, FileState::Fresh | FileState::Stale(_));
    let selected = if usable && p.input.find(look.selected).is_some() { look.selected } else { "" };
    // Organized spreads its rows over a canvas taller than the fitted picture.
    let (spread, r) = if usable {
        let (s, r, _) = layout::drawn(&p.input, &p.layout, look.how, &look.viewport);
        (s, r)
    } else {
        (None, 1.0)
    };
    let mut fit = format!("{}|{}|{}|", look.root.display(), look.source.as_str(), look.how.arrangement.as_str());
    for g in look.expanded {
        fit.push_str(g);
        fit.push(',');
    }
    fit.push_str(state_word(&state));
    fit.push_str(&format!("|{r}|{}", if look.how.arrangement == Arrangement::MindMap { look.how.centre } else { "" }));
    let fit_key = layout::fnv(&fit);
    let refit = usable && look.shown_fit.is_some_and(|k| k != fit_key);
    let viewport = refit.then(|| layout::fitted(spread.as_ref().unwrap_or(&p.layout).frame(), &look.viewport, false, [0.0; 4])).flatten().unwrap_or(look.viewport);
    let scene = if usable {
        let draw = layout::Draw { selected, viewport, metrics: look.metrics, ..layout::Draw::default() };
        let mut sc = layout::scene(&p.input, spread.as_ref().unwrap_or(&p.layout), &draw);
        // A folded card is a folder here, not a kind.
        for n in sc.nodes.iter_mut().filter(|n| n.kind == "cluster") {
            n.icon.clone_from(&n.kind);
        }
        sc
    } else {
        Scene::default()
    };
    let selected_label = p
        .input
        .find(selected)
        .map(|i| {
            let n = &p.input.nodes[i];
            if n.full.is_empty() { n.label.clone() } else { n.full.clone() }
        })
        .unwrap_or_default();
    View {
        status: Status::Normal,
        message: String::new(),
        sources,
        source: look.source.as_str().into(),
        file: look.source.file().into(),
        state: state_word(&state).into(),
        notice_title,
        notice,
        command: look.source.command().into(),
        scene,
        file_nodes: if usable { p.file_nodes } else { 0 },
        file_edges: if usable { p.file_edges } else { 0 },
        clustered: usable && p.clustered,
        expanded: look.expanded.iter().cloned().collect(),
        arrangement: look.how.arrangement,
        lines: look.how.lines,
        selected: selected.to_string(),
        selected_label,
        fit_key,
        viewport,
        asked: look.viewport,
        diagnostics: Vec::new(),
    }
}

impl State {
    /// Forget what was read and laid out; it is made again when shown.
    pub fn shed(&mut self) {
        let c = self.cache.get_mut().unwrap_or_else(|e| e.into_inner());
        *c = Cache { shown_fit: c.shown_fit, ..Cache::default() };
    }

    fn loads(&self, snap: &Snapshot) -> Vec<(Source, Loaded, Stamp)> {
        let mut c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        for s in Source::ALL {
            let stamp = graphs::stamp(&snap.root, s);
            let key = (snap.root.clone(), snap.generation, stamp);
            let hit = c.loads.get(&s).filter(|(k, _)| *k == key).map(|(_, l)| l.clone());
            let l = match hit {
                Some(l) => l,
                None => {
                    let l = graphs::load(&snap.root, s, &snap.graph_json);
                    c.loads.insert(s, (key, l.clone()));
                    l
                }
            };
            out.push((s, l, stamp));
        }
        out
    }

    /// The source shown: the chosen one, or the first whose file exists.
    fn current(&self, loads: &[(Source, Loaded, Stamp)]) -> Source {
        self.source
            .or_else(|| loads.iter().find(|(_, l, _)| l.state != FileState::Missing).map(|(s, _, _)| *s))
            .unwrap_or_default()
    }

    /// How the graph is drawn: the line style is the one saved for every graph.
    fn how<'a>(&'a self, env: &Env) -> How<'a> {
        How { arrangement: self.arrangement, lines: LineStyle::parse(&env.config.graph_lines), centre: &self.centre, rows: 0 }
    }

    fn prepared(&self, snap: &Snapshot, loads: &[(Source, Loaded, Stamp)], source: Source, how: How) -> Prepared {
        let Some((_, loaded, stamp)) = loads.iter().find(|(s, _, _)| *s == source) else { return Prepared::default() };
        let key: LayoutKey = (
            snap.root.clone(),
            snap.generation,
            source,
            *stamp,
            self.expanded.iter().cloned().collect::<Vec<_>>(),
            (how.arrangement, how.lines, if how.arrangement == Arrangement::MindMap { how.centre.to_string() } else { String::new() }),
            [self.metrics.cell.to_bits(), self.metrics.upper.to_bits(), self.metrics.wide.to_bits(), self.metrics.node_height.to_bits()],
            crate::i18n::current(),
        );
        let mut c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.layout_key.as_ref() == Some(&key) {
            if let Some(p) = &c.prepared {
                return p.clone();
            }
        }
        let p = prepare(&loaded.input, &self.expanded, how, &self.metrics);
        c.layout_key = Some(key);
        c.prepared = Some(p.clone());
        p
    }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, snap: &Snapshot, env: &Env) {
        match msg {
            Msg::SetSource(s) => {
                if let Some(s) = Source::parse(&s) {
                    if state.source != Some(s) {
                        state.source = Some(s);
                        state.expanded.clear();
                        state.selected.clear();
                    }
                }
            }
            Msg::Select(id) => match id.strip_prefix(CLUSTER_PREFIX) {
                Some(group) => {
                    state.expanded.insert(group.to_string());
                    state.selected.clear();
                }
                None => {
                    if !id.is_empty() {
                        state.centre = id.clone();
                    }
                    state.selected = id;
                }
            },
            Msg::Step(dir) => {
                let loads = state.loads(snap);
                let source = state.current(&loads);
                let p = state.prepared(snap, &loads, source, state.how(env));
                let next = match p.input.find(&state.selected) {
                    Some(i) => layout::step(&p.input, &p.layout, i, dir),
                    None => (!p.input.nodes.is_empty()).then_some(0),
                };
                if let Some(n) = next.and_then(|i| p.input.nodes.get(i)) {
                    state.selected = n.id.clone();
                }
            }
            Msg::Collapse(g) => {
                state.expanded.remove(&g);
            }
            Msg::CollapseAll => state.expanded.clear(),
            Msg::SetArrangement(a) => state.arrangement = Arrangement::parse(&a),
            Msg::SetLines(l) => super::harness::save_lines(&l),
            Msg::Metrics(m) => {
                if m.cell.is_finite() && m.upper.is_finite() && m.wide.is_finite() && m.cell > 1.0 && m.upper > 1.0 && m.wide > 1.0 {
                    state.metrics = Metrics { node_height: state.metrics.node_height, ..m };
                }
            }
        }
    }

    fn build(snap: &Snapshot, state: &State, env: &Env) -> View {
        let loads = state.loads(snap);
        let source = state.current(&loads);
        let p = state.prepared(snap, &loads, source, state.how(env));
        let states: Vec<(Source, FileState)> = loads.iter().map(|(s, l, _)| (*s, l.state.clone())).collect();
        let has_script = source.script().is_none_or(|s| snap.root.join(s).is_file());
        let shown = state.cache.lock().unwrap_or_else(|e| e.into_inner()).shown_fit;
        let mut v = render(
            &p,
            &Look {
                states: &states,
                source,
                has_script,
                expanded: &state.expanded,
                how: state.how(env),
                selected: &state.selected,
                viewport: env.viewport,
                metrics: state.metrics,
                root: &snap.root,
                shown_fit: Some(shown.unwrap_or(0)),
            },
        );
        state.cache.lock().unwrap_or_else(|e| e.into_inner()).shown_fit = Some(v.fit_key);
        v.diagnostics = snap.diagnostics.clone();
        v
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View { status: Status::Loading, ..View::default() },
            Placeholder::NoRepository => View {
                status: Status::Empty,
                message: tr("Open a folder to see its code and docs maps."),
                ..View::default()
            },
            Placeholder::Failed(why) => View { status: Status::Error, message: why, ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", || preset(Source::Code, generated_code_graph(36, 6), FileState::Fresh, &[])),
            ("error", || Page::placeholder(Placeholder::Failed(tr("This folder has no .claude/ folder, so there is nothing to map.")))),
            ("missing", || preset(Source::Code, serde_json::Value::Null, FileState::Missing, &[])),
            ("no-script", || {
                let mut v = preset(Source::Docs, serde_json::Value::Null, FileState::Missing, &[]);
                let (t, n) = notice(Source::Docs, &FileState::Missing, false);
                v.notice_title = t;
                v.notice = n;
                v
            }),
            ("stale", || preset(Source::Code, generated_code_graph(36, 6), FileState::Stale("src/billing/invoice.ts".into()), &[])),
            ("broken", || {
                preset(Source::Code, serde_json::Value::Null, FileState::Broken(trf("{}: not JSON ({})", &[&".claude/state/code-graph.json", &"EOF while parsing a value at line 1 column 0"])), &[])
            }),
            ("clustered", || preset(Source::Code, generated_code_graph(600, 12), FileState::Fresh, &[])),
            ("expanded", || preset(Source::Code, generated_code_graph(600, 12), FileState::Fresh, &["packages"])),
            ("docs", || preset(Source::Docs, docs_sample(), FileState::Fresh, &[])),
            ("harness", || {
                let v = serde_json::from_str(FIXTURE).unwrap_or(serde_json::Value::Null);
                preset(Source::Harness, v, FileState::Stale(String::new()), &[])
            }),
        ]
    }
}

const FIXTURE: &str = include_str!("../../../../tests/golden/fixture/graph.json");

fn preset(source: Source, file: serde_json::Value, state: FileState, expanded: &[&str]) -> View {
    let input = match source {
        Source::Code => graphs::code_input(&file),
        Source::Docs => graphs::docs_input(&file),
        Source::Harness => graphs::harness_input(&file),
    };
    let expanded: BTreeSet<String> = expanded.iter().map(|s| s.to_string()).collect();
    let p = prepare(&input, &expanded, How::default(), &Metrics::default());
    let states: Vec<(Source, FileState)> = Source::ALL
        .iter()
        .map(|s| (*s, if *s == source { state.clone() } else if *s == Source::Harness { FileState::Fresh } else { FileState::Missing }))
        .collect();
    render(
        &p,
        &Look {
            states: &states,
            source,
            has_script: true,
            expanded: &expanded,
            how: How::default(),
            selected: "",
            viewport: layout::Viewport::default(),
            metrics: Metrics::default(),
            root: std::path::Path::new("/home/user/work/example-repo"),
            shown_fit: None,
        },
    )
}

/// A code graph of `modules` modules spread over `folders` top-level folders, each importing a
/// few others: preset and test data, never read from the machine.
pub fn generated_code_graph(modules: usize, folders: usize) -> serde_json::Value {
    use serde_json::json;
    const TOPS: [&str; 12] = ["packages", "apps", "services", "libs", "tools", "scripts", "infra", "docs", "web", "api", "cli", "shared"];
    let name = |i: usize| format!("{}/m{:03}", TOPS[i % folders.clamp(1, TOPS.len())], i);
    let mut mods = serde_json::Map::new();
    for i in 0..modules {
        mods.insert(name(i), json!({"files": (i * 7) % 23 + 1, "owner": "-"}));
    }
    let mut edges = Vec::new();
    for i in 0..modules {
        for k in [1usize, 5, 11] {
            let j = (i * 3 + k) % modules;
            if j != i {
                edges.push(json!({"from": name(i), "to": name(j), "refs": k}));
            }
        }
    }
    json!({"modules": mods, "edges": edges})
}

fn docs_sample() -> serde_json::Value {
    serde_json::json!({
        "docs": ["docs/specs/overview.md", "docs/specs/billing.md", "docs/requirements/functional.md", "docs/requirements/non-functional.md",
                 "docs/architecture/adr-001-storage.md", "docs/tasks/master-plan.md", "docs/context/business-rules.md"],
        "ids": {
            "FR-01": {"defined_in": "docs/requirements/functional.md", "mentioned_in": ["docs/requirements/functional.md", "docs/specs/billing.md", "docs/tasks/master-plan.md"]},
            "FR-02": {"defined_in": "docs/requirements/functional.md", "mentioned_in": ["docs/requirements/functional.md", "docs/specs/overview.md"]},
            "NFR-SEC-01": {"defined_in": "docs/requirements/non-functional.md", "mentioned_in": ["docs/requirements/non-functional.md", "docs/architecture/adr-001-storage.md"]},
            "BR-03": {"defined_in": "docs/context/business-rules.md", "mentioned_in": ["docs/context/business-rules.md", "docs/specs/billing.md"]},
            "ADR-001": {"defined_in": "docs/architecture/adr-001-storage.md", "mentioned_in": ["docs/architecture/adr-001-storage.md", "docs/tasks/master-plan.md"]}
        },
        "edges": [
            {"from": "docs/specs/billing.md", "to": "docs/requirements/functional.md", "refs": 1},
            {"from": "docs/specs/billing.md", "to": "docs/context/business-rules.md", "refs": 1},
            {"from": "docs/specs/overview.md", "to": "docs/requirements/functional.md", "refs": 1},
            {"from": "docs/tasks/master-plan.md", "to": "docs/requirements/functional.md", "refs": 1},
            {"from": "docs/tasks/master-plan.md", "to": "docs/architecture/adr-001-storage.md", "refs": 1},
            {"from": "docs/architecture/adr-001-storage.md", "to": "docs/requirements/non-functional.md", "refs": 1}
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::snapshot::SnapshotService;
    use crate::testkit::Sandbox;
    use std::sync::Arc;

    fn env() -> Env {
        Env::new(Arc::new(Config::load()))
    }

    /// Slice A2 acceptance: both graph files of a fixture render; a missing or stale file gives
    /// the notice, not an empty canvas; a generated large graph opens clustered and expands.
    #[test]
    fn both_graph_files_render_and_a_missing_or_stale_one_gives_the_notice() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        // The fixture has a code graph but no docs graph and no harness graph file.
        let svc = SnapshotService::open(&root).unwrap();
        let snap = svc.current();
        let mut st = State::default();
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.source, "code", "the first file that exists is shown");
        assert!(v.state == "fresh" || v.state == "stale", "{}", v.state);
        assert_eq!(v.scene.total, 2);
        assert_eq!(v.scene.nodes.len(), 2);

        // The docs graph is missing: a notice with the command, and no canvas.
        Page::update(&mut st, Msg::SetSource("docs".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.state, "missing");
        assert!(v.scene.nodes.is_empty());
        assert!(!v.notice_title.is_empty() && !v.notice.is_empty());
        assert_eq!(v.command, "python .claude/scripts/docs-graph.py");

        // Write a docs graph: it renders.
        std::fs::write(
            root.join(".claude/state/docs-graph.json"),
            serde_json::to_string(&docs_sample()).unwrap(),
        )
        .unwrap();
        let v = Page::build(&snap, &st, &env());
        assert!(v.state == "fresh" || v.state == "stale");
        assert_eq!(v.scene.total, 7);

        // A source file newer than the code graph makes it stale, and the page names the file.
        Page::update(&mut st, Msg::SetSource("code".into()), &snap, &env());
        let cg = root.join(".claude/state/code-graph.json");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(&cg).unwrap().set_modified(old).unwrap();
        std::fs::create_dir_all(root.join("src/app")).unwrap();
        std::fs::write(root.join("src/app/new.ts"), "export const x = 1;\n").unwrap();
        let mut svc = svc;
        let snap = svc.rebuild(&[]).unwrap();
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.state, "stale");
        assert!(v.notice.contains("src/app/new.ts"), "{}", v.notice);
        assert_eq!(v.scene.total, 2, "a stale map is still drawn under its notice");

        // The harness graph file: missing, then written by the scanner (fresh), then stale after
        // the harness changes.
        Page::update(&mut st, Msg::SetSource("harness".into()), &snap, &env());
        assert_eq!(Page::build(&snap, &st, &env()).state, "missing");
        crate::scan::scan_to_file(&root, None).unwrap();
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.state, "fresh");
        assert_eq!(v.scene.total, snap.model.nodes.len());
        std::fs::write(root.join(".claude/rules/new-rule.md"), "# New rule\n").unwrap();
        let snap = svc.rebuild(&[]).unwrap();
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.state, "stale");
        assert!(!v.notice.is_empty());

        // A broken file says so instead of drawing nothing.
        std::fs::write(&cg, "{ not json").unwrap();
        Page::update(&mut st, Msg::SetSource("code".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.state, "broken");
        assert!(v.scene.nodes.is_empty() && !v.notice.is_empty());
    }

    #[test]
    fn a_large_generated_graph_opens_clustered_and_a_folder_expands() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        std::fs::write(root.join(".claude/state/code-graph.json"), generated_code_graph(800, 10).to_string()).unwrap();
        let svc = SnapshotService::open(&root).unwrap();
        let snap = svc.current();
        let mut st = State::default();
        let v = Page::build(&snap, &st, &env());
        assert!(v.clustered);
        assert_eq!(v.file_nodes, 800);
        assert_eq!(v.scene.total, 10, "one node per top-level folder");
        assert!(v.scene.nodes.iter().all(|n| n.kind == "cluster"));
        let packages = v.scene.nodes.iter().find(|n| n.id == "cluster:packages").unwrap();
        assert_eq!(packages.badge, "80");

        // A click on a folder opens it.
        Page::update(&mut st, Msg::Select("cluster:packages".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.expanded, vec!["packages".to_string()]);
        assert_eq!(v.scene.total, 9 + 80);
        assert!(v.scene.nodes.iter().any(|n| n.id == "mod:packages/m000"));
        assert!(v.selected.is_empty());
        // A member can be selected and traced.
        Page::update(&mut st, Msg::Select("mod:packages/m000".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.selected, "mod:packages/m000");
        assert!(v.scene.nodes.iter().any(|n| n.lit));
        Page::update(&mut st, Msg::Collapse("packages".into()), &snap, &env());
        assert_eq!(Page::build(&snap, &st, &env()).scene.total, 10);
    }

    #[test]
    fn presets_render_without_the_machine() {
        for (name, f) in Page::presets() {
            let v = f();
            match *name {
                "loading" => assert_eq!(v.status, Status::Loading),
                "empty" => assert_eq!(v.status, Status::Empty),
                "error" => assert_eq!(v.status, Status::Error),
                "missing" | "broken" | "no-script" => {
                    assert!(v.scene.nodes.is_empty() && !v.notice.is_empty(), "{name}")
                }
                "stale" | "harness" => assert!(!v.scene.nodes.is_empty() && !v.notice.is_empty(), "{name}"),
                _ => assert!(!v.scene.nodes.is_empty() && v.notice.is_empty(), "{name}"),
            }
        }
    }
}
