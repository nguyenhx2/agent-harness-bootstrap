//! The Harness page (IMPLEMENTATION.md section 6, ADR 0007 and 0011): the harness graph in one of
//! five arrangements and four line styles, kinds folded into one card each, a legend that filters by kind, search, the trace of the selected node, event and status
//! badges, disabled and drift marks, and the live overlay when activity is on.
//!
//! Badges follow 1.x (`crates/hv-cli/src/ui.js`, `nodeBadge`): a hook shows the event it fires
//! on (blocking ones in their own tone), an unregistered shared helper `LIB`, an unregistered
//! hook `OFF`; a task its board status or `DRIFT`; an agent the tier the routing table names it
//! in; an instruction file that carries the tier table `TIERS`. A disabled node shows `OFF` and a
//! struck-through label, never colour alone.
//!
//! The layout is the expensive part and depends only on the snapshot, the kind filter, the
//! arrangement, the font metrics and the dragged positions; it is cached in `State` under that key.
//! A selection, a search or a viewport change rebuilds the view from the cached layout.

use super::{Env, PageView, Placeholder};
use crate::config::{Config, RepoPrefs};
use crate::i18n::{tr, trf};
use crate::layout::{
    self, Arrangement, CLUSTER_PREFIX, Dir, GraphInput, How, InEdge, InNode, LABEL_MAX_COLS, Layout, LineStyle, LiveMark, Metrics,
    Scene, text_width,
};
use super::tree::{self, Folds, Leaf, TreeRow};
use crate::model::{EdgeType, Graph, NodeKind};
use crate::snapshot::Snapshot;
use crate::{paths, store};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub enum Msg {
    /// Select a node by id; "" clears the selection. A folded card opens instead.
    Select(String),
    /// Move the selection along an edge.
    Step(Dir),
    Search(String),
    /// Show or hide a kind (saved per repository).
    ShowKind(String, bool),
    /// An `Arrangement` by name (saved per repository).
    SetArrangement(String),
    /// A `LineStyle` by name (saved for every graph).
    SetLines(String),
    /// Every line at once, or only those of the node pointed at (saved for every graph).
    AllLines(bool),
    /// Fold the kinds of one column (`ColumnHead::col`), or open them (saved per repository).
    FoldColumn(u32, bool),
    /// Fold every kind into one card with a count, or open them all (saved per repository).
    FoldAll(bool),
    /// The list instead of the canvas.
    ShowList(bool),
    /// Group the list by "folder" or by "kind" (saved for every repository).
    GroupList(String),
    /// Open or close a group of the list by its `TreeRow::key` (saved per repository).
    OpenGroup(String, bool),
    /// The window is too narrow for three columns of a graph: the list is what opens.
    Narrow(bool),
    /// The font as the page measured it.
    Metrics(Metrics),
    /// A node was dragged: its new centre in layout coordinates (kept per repository).
    Moved { id: String, x: f32, y: f32 },
    /// Lay the graph out again: forget every position dragged in the current arrangement.
    Arrange,
}

#[derive(Debug, Default)]
pub struct State {
    pub selected: String,
    pub search: String,
    /// The node under the pointer: its edges are lit while nothing is selected.
    pub hovered: String,
    /// Kinds shown although the preferences hide them, because a node of theirs was asked for
    /// (a finding's "Show in the harness"). Not saved.
    pub revealed: BTreeSet<String>,
    /// The plain list or the graph, once the user chose; until then the list in a narrow window.
    pub list: Option<bool>,
    pub narrow: bool,
    /// The last node selected: the middle of a mind map, which stays when the selection goes.
    pub centre: String,
    pub metrics: Metrics,
    /// The page has sent its font: until then no position is worth keeping.
    measured: bool,
    /// How the page was left, for when its folder comes back on screen.
    pub look: super::HarnessLook,
    cache: Mutex<Cache>,
}

/// The layout and what it was built from.
#[derive(Debug, Default)]
struct Cache {
    key: Option<Key>,
    prepared: Option<Prepared>,
    /// Dragged centres by arrangement and node id, and the root they belong to. A place chosen in
    /// one picture means nothing in another, so each keeps its own.
    pinned: BTreeMap<String, Pins>,
    pinned_root: Option<PathBuf>,
    pinned_version: u64,
    /// Counts `Msg::Arrange`, so the view is fitted again.
    arranged: u64,
    /// The `fit_key` of the last view built: what the canvas shows (`Look::shown_fit`).
    shown_fit: Option<u64>,
}

type Pins = BTreeMap<String, (f32, f32)>;

#[derive(Debug, Clone, PartialEq)]
struct Key {
    generation: u64,
    /// The layout holds words of the UI language.
    lang: &'static str,
    root: PathBuf,
    arrangement: Arrangement,
    lines: LineStyle,
    centre: String,
    hidden: Vec<String>,
    folded: Vec<String>,
    metrics: [u32; 4],
    pinned_version: u64,
    rows: usize,
}

/// A layout ready to draw.
#[derive(Debug, Clone, Default)]
pub struct Prepared {
    /// Every node the filter leaves, folded or not: what the list and the search show.
    pub all: GraphInput,
    /// What is drawn: `all` with the folded kinds as one card each.
    pub input: GraphInput,
    pub layout: Layout,
    /// The ids of the nodes dragged in this arrangement.
    pub moved: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    /// No repository is open.
    Empty,
    Normal,
    Error,
}

/// One kind in the legend.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendRow {
    pub kind: String,
    pub label: String,
    pub count: usize,
    /// Not hidden by the filter.
    pub shown: bool,
    /// The repository has nodes of this kind; a kind it lacks is listed, but cannot be turned on.
    pub present: bool,
}

/// A node in the plain list and in the search results.
#[derive(Debug, Clone, PartialEq)]
pub struct ListRow {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub kind_label: String,
    pub badge: String,
    pub tone: String,
    pub disabled: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub status: Status,
    /// For Empty and Error: what to tell the user, in the UI language.
    pub message: String,
    pub scene: Scene,
    pub legend: Vec<LegendRow>,
    pub arrangement: Arrangement,
    pub lines: LineStyle,
    /// Only the lines of the node pointed at or selected are drawn.
    pub quiet: bool,
    /// Links of the drawn graph, drawn now or not.
    pub links: usize,
    /// The headings of an Organized picture, left to right; none in any other.
    pub columns: Vec<ColumnHead>,
    /// The box of the selected node as drawn (x, y, width, height), all 0 for none.
    pub selected_box: [f32; 4],
    /// Some kind is folded, and some kind of two nodes or more is not.
    pub can_expand: bool,
    pub can_collapse: bool,
    /// The nodes the filter leaves, inside a folded card or not.
    pub shown_nodes: usize,
    pub list_mode: bool,
    /// The rows of the list, grouped by folder or by kind; filled only in list mode.
    pub list: Vec<TreeRow>,
    /// Grouped by kind, not by folder.
    pub list_by_kind: bool,
    pub list_columns: ListColumns,
    pub search: String,
    /// The first `MAX_MATCHES` search results.
    pub matches: Vec<ListRow>,
    pub match_count: usize,
    pub selected: String,
    pub selected_label: String,
    /// The selection is a folded card, which has no details of its own.
    pub selected_folded: bool,
    /// Changes when the picture should be fitted to the canvas again (another repository,
    /// arrangement or filter), not on every rebuild.
    pub fit_key: u64,
    /// The viewport `scene` was made for: the one asked for, or the fitted one when `fit_key` is
    /// new to the canvas (`Look::shown_fit`).
    pub viewport: layout::Viewport,
    /// The viewport that was asked for, which the canvas knows its question by.
    pub asked: layout::Viewport,
    /// Nodes the filter hides.
    pub hidden_nodes: usize,
    /// Why the last rebuild failed, when the data shown is from the build before.
    pub diagnostics: Vec<String>,
}

/// How wide the columns of the list are, in units of the node font at zoom 1 (`NODE_FONT_PX`): the
/// longest name with its indent, kind and badge on any row.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ListColumns {
    pub name: f32,
    /// How deep the row with the longest name is.
    pub depth: usize,
    pub kind: f32,
    pub state: f32,
}

/// One level of the tree, in the same units: `ui/parts/filetree.slint` draws 16 px at a font of 14.
const LEVEL: f32 = 14.0;

fn list_columns(rows: &[TreeRow], m: &Metrics) -> ListColumns {
    let mut c = ListColumns::default();
    for r in rows {
        // The gap before the note, in a font a little smaller than the name's.
        let note = if r.note.is_empty() { 0.0 } else { 8.0 + text_width(&r.note, m) };
        let number = if r.folder { 8.0 + text_width(&r.count.to_string(), m) } else { 0.0 };
        let w = text_width(&r.name, m) + note + number;
        if w + LEVEL * r.depth as f32 > c.name + LEVEL * c.depth as f32 {
            (c.name, c.depth) = (w, r.depth);
        }
        if !r.folder {
            c.kind = c.kind.max(text_width(&r.kind_label, m));
            c.state = c.state.max(text_width(&r.badge, m));
        }
    }
    c
}

/// The nodes the filter leaves, as the list reads them.
fn leaves(all: &GraphInput, model: &Graph) -> Vec<Leaf> {
    let file: BTreeMap<&str, &str> = model.nodes.iter().filter_map(|n| Some((n.id.as_str(), n.file.as_deref()?))).collect();
    let ends: BTreeSet<(usize, usize)> = all.edges.iter().map(|e| (e.from, e.to)).collect();
    let mut links = vec![(0, 0); all.nodes.len()];
    for (from, to) in ends {
        links[from].1 += 1;
        links[to].0 += 1;
    }
    let leaf = |(n, links): (&InNode, (usize, usize))| Leaf {
        id: n.id.clone(),
        path: file.get(n.id.as_str()).map(|f| f.to_string()),
        label: if n.full.is_empty() { n.label.clone() } else { n.full.clone() },
        kind: n.kind.clone(),
        kind_label: kind_label(&n.kind),
        badge: n.badge.clone(),
        tone: n.tone.clone(),
        disabled: n.disabled,
        order: n.fixed_order.then(|| n.order.clone()),
        links,
    };
    all.nodes.iter().zip(links).map(leaf).collect()
}

/// The rows of the list of `leaves`.
fn list_rows(leaves: &[Leaf], by_kind: bool, query: &str, folds: Folds, selected: &str) -> Vec<TreeRow> {
    if !by_kind {
        return tree::by_folder(leaves, query, folds, selected);
    }
    let mut kinds: Vec<&str> = LEGEND_ORDER.to_vec();
    for l in leaves {
        if !kinds.contains(&l.kind.as_str()) {
            kinds.push(&l.kind);
        }
    }
    kinds.sort_by_key(|k| flow_column(k));
    let kinds: Vec<(String, String)> = kinds.into_iter().map(|k| (k.to_string(), kind_label(k))).collect();
    tree::by_kind(leaves, &kinds, query, folds, selected)
}

pub struct Page;

/// Search results listed under the search box.
pub const MAX_MATCHES: usize = 8;

/// The legend in the order it reads best (1.x `LEGEND_ORDER`): every kind this viewer knows, so
/// a repository without a board still shows that the concept exists.
pub const LEGEND_ORDER: [&str; 15] = [
    "instruction", "agent", "rule", "review", "command", "hook", "gate", "human", "settings", "script", "skill", "module",
    "task", "doc", "state",
];

/// The column of a kind, left to right in the order the harness is read: who starts, what every
/// session is told, what it can be asked to do, who does it, what they reach for, what checks them,
/// then the code and the work items.
pub fn flow_column(kind: &str) -> u32 {
    match kind {
        "human" | "gate" => 0,
        "instruction" => 1,
        "rule" | "review" => 2,
        "command" => 3,
        "agent" => 4,
        "skill" => 5,
        "hook" | "settings" => 6,
        "script" => 7,
        "module" => 8,
        _ => 9,
    }
}

/// The heading of column `col`, which shows the kinds in `kinds`.
pub fn column_heading(col: u32, kinds: &[&str]) -> String {
    match col {
        0 => tr("You and the gate"),
        1 => tr("Instructions"),
        2 => tr("Rules"),
        3 => tr("Commands"),
        4 => tr("Agents"),
        5 => tr("Skills"),
        6 => tr("Hooks and settings"),
        7 => tr("Scripts"),
        8 => tr("Modules"),
        // The rest have little in common: each by its name.
        _ => kinds.iter().map(|k| if *k == "task" { tr("Tasks") } else { kind_label(k) }).collect::<Vec<_>>().join(", "),
    }
}

/// The heading over one column of the Organized arrangement.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ColumnHead {
    /// `flow_column` of its kinds.
    pub col: u32,
    /// The column's own span in layout units, and the one its heading may use: up to the middle of
    /// the gap on each side.
    pub x: f32,
    pub w: f32,
    pub left: f32,
    pub right: f32,
    /// The kinds it shows, the first one the kind whose icon it carries.
    pub kinds: Vec<String>,
    pub label: String,
    /// Its nodes, inside a folded card or not.
    pub count: usize,
    /// Every kind that can fold is folded; `foldable` is false when none can.
    pub folded: bool,
    pub foldable: bool,
    /// The pointed or selected node has a line to this heading, for every node under it.
    pub lit: bool,
    /// With a node selected, what that line says ("all 18: gates"), and which way it runs: "up" to
    /// the heading, "down" from it, "" both ways.
    pub fan: String,
    pub way: &'static str,
}

/// The headings over `l`, the drawn layout of `p`, when `how` draws columns of kinds.
fn column_heads(p: &Prepared, l: &Layout, how: How, folded: &BTreeSet<String>) -> Vec<ColumnHead> {
    if how.arrangement != Arrangement::Organized {
        return Vec::new();
    }
    let (closed, open) = folds(&p.all, folded);
    let mut out: Vec<ColumnHead> = Vec::new();
    for col in p.input.nodes.iter().filter_map(|n| n.column).collect::<BTreeSet<u32>>() {
        // A node dragged out of its column does not move the heading.
        let of = |all: bool| {
            let at = p.input.nodes.iter().zip(&l.nodes).filter(move |(n, _)| n.column == Some(col) && (all || !p.moved.contains(&n.id)));
            at.fold((f32::INFINITY, f32::NEG_INFINITY), |s, (_, b)| (s.0.min(b.x), s.1.max(b.x + b.w)))
        };
        let (x0, x1) = Some(of(false)).filter(|s| s.0.is_finite()).unwrap_or_else(|| of(true));
        let count = p.all.nodes.iter().filter(|n| n.column == Some(col)).count();
        let here = |k: &str| p.all.nodes.iter().any(|n| n.column == Some(col) && n.kind == k);
        let mut kinds: Vec<&str> = LEGEND_ORDER.iter().copied().filter(|k| here(k)).collect();
        for n in p.all.nodes.iter().filter(|n| n.column == Some(col)) {
            if !kinds.contains(&n.kind.as_str()) {
                kinds.push(&n.kind);
            }
        }
        // "You and the gate" starts with you.
        kinds.sort_by_key(|k| *k != "human");
        let can = |set: &BTreeSet<String>| kinds.iter().any(|k| set.contains(*k));
        out.push(ColumnHead {
            col,
            x: x0,
            w: x1 - x0,
            left: x0 - layout::MARGIN,
            right: x1 + layout::MARGIN,
            label: column_heading(col, &kinds),
            count,
            folded: can(&closed) && !can(&open),
            foldable: can(&closed) || can(&open),
            kinds: kinds.into_iter().map(String::from).collect(),
            ..ColumnHead::default()
        });
    }
    out.sort_by(|a, b| a.x.total_cmp(&b.x));
    for k in 1..out.len() {
        let mid = (out[k - 1].x + out[k - 1].w + out[k].x) / 2.0;
        out[k - 1].right = mid;
        out[k].left = mid;
    }
    out
}

/// The kinds drawn as one card: those the user folded, or, until they fold or open one, every kind
/// that needs more than two lanes of `rows`.
fn folded_kinds(p: &RepoPrefs, model: &Graph, rows: usize) -> BTreeSet<String> {
    if let Some(chosen) = p.folds() {
        return chosen.iter().cloned().collect();
    }
    let most = 2 * if rows == 0 { layout::MAX_ROWS } else { rows };
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for n in &model.nodes {
        *count.entry(n.kind.as_str()).or_default() += 1;
    }
    count.into_iter().filter(|(_, c)| *c > most).map(|(k, _)| k.to_string()).collect()
}

/// The name of a kind in the UI language.
pub fn kind_label(kind: &str) -> String {
    match kind {
        "instruction" => tr("instruction"),
        "agent" => tr("agent"),
        "rule" => tr("rule"),
        "review" => tr("checklist"),
        "command" => tr("command"),
        "hook" => tr("hook"),
        "gate" => tr("gate"),
        "human" => tr("human"),
        "settings" => tr("settings"),
        "script" => tr("script"),
        "skill" => tr("skill"),
        "module" => tr("module"),
        "task" => tr("task"),
        "doc" => tr("doc"),
        "state" => tr("state"),
        "cluster" => tr("folder"),
        other => other.to_string(),
    }
}

/// The label of node `id` as the page shows it. The scanner adds two anchors of its own to every
/// graph, `human` and `gate:merge-request`, with English labels (the scan output is byte-stable,
/// ADR 0003); the page shows them in the UI language. Every other label is the repository's.
pub fn node_label(id: &str, label: &str) -> String {
    match (id, label) {
        ("human", "Human") => tr("Human"),
        ("gate:merge-request", "Merge request") => tr("Merge request"),
        _ => label.to_string(),
    }
}

/// The name of an edge type in the UI language.
pub fn edge_label(edge: &str) -> String {
    match edge {
        "briefs" => tr("briefs"),
        "cites" => tr("cites"),
        "delegates" => tr("delegates"),
        "enforces" => tr("enforces"),
        "escalates" => tr("escalates"),
        "gates" => tr("gates"),
        "imports" => tr("imports"),
        "invokes" => tr("invokes"),
        "owns" => tr("owns"),
        "references" => tr("references"),
        "refers" => tr("refers"),
        "reviews" => tr("reviews"),
        "routes" => tr("routes"),
        "runs" => tr("runs"),
        "sources" => tr("sources"),
        "spawns" => tr("spawns"),
        "triggers" => tr("triggers"),
        "uses" => tr("uses"),
        other => other.to_string(),
    }
}

/// What an edge says about its two ends. The scanner finds that a file names another item and gives
/// the edge the verb that fits the two kinds, whether or not the one starts the other. So the verb is
/// kept only where something else backs it, and the rest say what is known: `from` names `to`.
///
/// `backed`: the source may start the target (a `spawns` edge between the two), or the target is a
/// helper that hooks load (`Backing`).
pub fn edge_phrase(edge: &str, from_kind: &str, backed: bool) -> String {
    let known = match edge {
        "invokes" => from_kind == "human",
        "delegates" => backed || from_kind == "command",
        "sources" => backed,
        _ => true,
    };
    if known { edge_label(edge) } else { tr("names") }
}

/// What backs the verb of an edge (`edge_phrase`), read from the whole graph once.
pub struct Backing<'a> {
    spawns: BTreeSet<(&'a str, &'a str)>,
    helpers: BTreeSet<&'a str>,
}

impl<'a> Backing<'a> {
    pub fn of(model: &'a Graph) -> Backing<'a> {
        Backing {
            spawns: model.edges.iter().filter(|e| e.ty == EdgeType::Spawns).map(|e| (e.from.as_str(), e.to.as_str())).collect(),
            helpers: model.nodes.iter().filter(|n| meta_bool(&n.meta, "library")).map(|n| n.id.as_str()).collect(),
        }
    }

    /// The word of the edge of type `edge` from `from`, a node of `from_kind`, to `to`.
    pub fn word(&self, edge: &str, from: &str, from_kind: &str, to: &str) -> String {
        let backed = if edge == "sources" { self.helpers.contains(to) } else { self.spawns.contains(&(from, to)) };
        edge_phrase(edge, from_kind, backed)
    }
}

/// The hook events with a short badge of their own (after 1.x `EVENT_BADGE`). The Key lists them.
pub const EVENT_BADGES: [(&str, &str); 13] = [
    ("PreToolUse", "PRE"),
    ("PostToolUse", "POST"),
    ("PostToolUseFailure", "FAIL"),
    ("PermissionRequest", "PERM"),
    ("UserPromptSubmit", "PROMPT"),
    ("SessionStart", "START"),
    ("SessionEnd", "END"),
    ("Stop", "STOP"),
    ("SubagentStart", "SUB START"),
    ("SubagentStop", "SUB STOP"),
    ("PreCompact", "COMPACT"),
    ("ConfigChange", "CONFIG"),
    ("Notification", "NOTIFY"),
];

/// Hook event to its short badge: a clear short form for the common events, the full name for any
/// other. Never a cut word.
pub fn event_badge(event: &str) -> String {
    EVENT_BADGES.iter().find(|(e, _)| *e == event).map_or_else(|| event.to_uppercase(), |(_, short)| short.to_string())
}

/// A board state as the colours know it (1.x `STATUS_ALIAS`): boards spell them differently.
pub fn status_key(s: &str) -> String {
    match s.to_lowercase().as_str() {
        "completed" | "done" => "Done".into(),
        "cancelled" | "canceled" => "Canceled".into(),
        "active" => "Active".into(),
        "pending" => "Pending".into(),
        "blocked" => "Blocked".into(),
        _ => s.to_string(),
    }
}

fn status_rank(s: &str) -> u8 {
    match status_key(s).as_str() {
        "Active" => 0,
        "Blocked" => 1,
        "Pending" => 2,
        "Done" => 3,
        "Canceled" => 4,
        _ => 9,
    }
}

fn meta_str<'a>(meta: &'a Value, k: &str) -> Option<&'a str> {
    meta.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Whether the board disagrees with itself about this task: the scanner writes the reasons, a list.
fn drifts(meta: &Value) -> bool {
    match meta.get("drift") {
        Some(Value::Array(why)) => !why.is_empty(),
        other => other.and_then(Value::as_bool).unwrap_or(false),
    }
}

fn meta_bool(meta: &Value, k: &str) -> bool {
    meta.get(k).and_then(Value::as_bool).unwrap_or(false)
}

/// The badge of a node and its tone: `(text, tone)`, or `None`. `tiers` is whether the node
/// carries a routing table.
pub fn badge(kind: &NodeKind, meta: &Value, disabled: bool, tiers: bool) -> Option<(String, String)> {
    if disabled {
        return Some((tr("OFF"), "off".into()));
    }
    match kind {
        NodeKind::Hook => {
            let Some(ev) = meta_str(meta, "event") else {
                // Unregistered but sourced by a hook that is: a shared helper, not switched off.
                if meta_bool(meta, "library") {
                    return Some((tr("LIB"), "lib".into()));
                }
                return Some((tr("OFF"), "off".into()));
            };
            let tone = if meta_bool(meta, "blocking") { "block" } else { "event" };
            Some((event_badge(ev), tone.into()))
        }
        NodeKind::Task => {
            let st = meta_str(meta, "status")?;
            // A board that disagrees with itself says so before anything else.
            if drifts(meta) {
                return Some((tr("DRIFT"), "drift".into()));
            }
            let key = status_key(st);
            if status_rank(&key) == 9 {
                return None;
            }
            Some((st.to_uppercase(), format!("board:{key}")))
        }
        NodeKind::Agent => {
            let t = meta_str(meta, "tier")?;
            if !matches!(t, "Direct" | "Standard" | "Guarded") {
                return None;
            }
            Some((t.to_uppercase(), format!("tier:{t}")))
        }
        NodeKind::Instruction if tiers => Some((tr("TIERS"), "tiers".into())),
        _ => None,
    }
}

/// What a node shows: a task its id alone (the full title is one click away), anything else its
/// label elided to `LABEL_MAX_COLS`. Returns the text and the full name when it was cut.
pub fn node_text(kind: &NodeKind, label: &str) -> (String, String) {
    if *kind == NodeKind::Task {
        let up = label.to_uppercase();
        if let Some(rest) = up.strip_prefix("TASK-") {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                return (format!("TASK-{digits}"), if label.len() > 5 + digits.len() { label.to_string() } else { String::new() });
            }
        }
    }
    let (text, cut) = layout::fit_label(label, LABEL_MAX_COLS);
    (text, if cut { label.to_string() } else { String::new() })
}

/// The layout input of the harness graph `v` (the scan's `Value`, with `model` its typed view)
/// with the kinds in `hidden` left out.
pub fn input_from(v: &Value, model: &Graph, hidden: &BTreeSet<String>) -> GraphInput {
    let tiers: BTreeSet<&str> = v
        .get("nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|n| n.get("tiers").and_then(Value::as_array).is_some_and(|a| !a.is_empty()))
        .filter_map(|n| n.get("id").and_then(Value::as_str))
        .collect();
    let mut nodes = Vec::new();
    let mut at: BTreeMap<&str, usize> = BTreeMap::new();
    for n in &model.nodes {
        let kind = n.kind.as_str();
        if hidden.contains(kind) || at.contains_key(n.id.as_str()) {
            continue;
        }
        let (label, full) = node_text(&n.kind, &node_label(&n.id, &n.label));
        let (badge, tone) = badge(&n.kind, &n.meta, n.disabled, tiers.contains(n.id.as_str())).unwrap_or_default();
        let is_task = n.kind == NodeKind::Task;
        let order = if is_task {
            format!("{}:{}", status_rank(meta_str(&n.meta, "status").unwrap_or("")), n.id)
        } else {
            n.id.clone()
        };
        at.insert(n.id.as_str(), nodes.len());
        nodes.push(InNode {
            id: n.id.clone(),
            kind: kind.to_string(),
            label,
            badge,
            column: Some(flow_column(kind)),
            order,
            fixed_order: is_task,
            group: kind.to_string(),
            full,
            tone,
            disabled: n.disabled,
        });
    }
    let backing = Backing::of(model);
    let mut edges = Vec::new();
    for e in v.get("edges").and_then(Value::as_array).into_iter().flatten() {
        let s = |k: &str| e.get(k).and_then(Value::as_str);
        let (Some(from), Some(to)) = (s("from"), s("to")) else { continue };
        let (Some(&a), Some(&b)) = (at.get(from), at.get(to)) else { continue };
        let kind = s("type").unwrap_or("");
        edges.push(InEdge {
            from: a,
            to: b,
            kind: kind.to_string(),
            word: backing.word(kind, from, &nodes[a].kind, to),
            off: nodes[a].disabled || nodes[b].disabled,
        });
    }
    GraphInput { nodes, edges }
}

/// The kinds in `folded` that have two nodes or more: one node alone is its own card.
fn folds(input: &GraphInput, folded: &BTreeSet<String>) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for n in &input.nodes {
        *count.entry(n.group.as_str()).or_default() += 1;
    }
    let many = count.into_iter().filter(|(_, c)| *c > 1).map(|(k, _)| k.to_string());
    many.partition(|k| folded.contains(k))
}

/// `all` with each folded kind drawn as one card: its colour and name, and how many it holds.
fn fold(all: &GraphInput, folded: &BTreeSet<String>) -> GraphInput {
    let (closed, _) = folds(all, folded);
    if closed.is_empty() {
        return all.clone();
    }
    let open: BTreeSet<String> = all.nodes.iter().map(|n| n.group.clone()).filter(|g| !closed.contains(g)).collect();
    let mut out = layout::cluster(all, &open).input;
    for n in out.nodes.iter_mut().filter(|n| n.id.starts_with(CLUSTER_PREFIX)) {
        n.kind = n.group.clone();
        n.label = kind_label(&n.group);
    }
    out
}

/// Lay out the harness graph.
pub fn prepare(
    v: &Value,
    model: &Graph,
    hidden: &BTreeSet<String>,
    folded: &BTreeSet<String>,
    how: How,
    metrics: &Metrics,
    pinned: &Pins,
) -> Prepared {
    let all = input_from(v, model, hidden);
    let input = fold(&all, folded);
    let layout = layout::layout(&input, how, metrics, pinned);
    let moved = input.nodes.iter().map(|n| &n.id).filter(|id| pinned.contains_key(*id)).cloned().collect();
    Prepared { all, input, layout, moved }
}

/// What a view needs besides the layout.
pub struct Look<'a> {
    pub model: &'a Graph,
    pub hidden: &'a BTreeSet<String>,
    pub folded: &'a BTreeSet<String>,
    pub how: How<'a>,
    pub selected: &'a str,
    pub search: &'a str,
    pub hovered: &'a str,
    pub list: bool,
    /// The list is grouped by kind, and which of its groups are closed or opened.
    pub by_kind: bool,
    pub folds: Folds<'a>,
    pub viewport: layout::Viewport,
    pub metrics: Metrics,
    /// `Config::graph_all_lines`.
    pub all_lines: Option<bool>,
    /// `Config::software_renderer`.
    pub software: bool,
    pub live: &'a [LiveMark],
    /// Identifies the repository, for `fit_key`.
    pub root: &'a Path,
    /// How often the user asked to lay the graph out again, for `fit_key`.
    pub arranged: u64,
    /// The `fit_key` of the picture the canvas shows now. Another one comes out of this view: the
    /// canvas will fit it, so the scene is made for the fitted viewport and not for `viewport`.
    /// `None`: the scene is made for `viewport` as it is.
    pub shown_fit: Option<u64>,
}

/// The view of a prepared layout.
pub fn render(p: &Prepared, look: &Look) -> View {
    let q = look.search.trim().to_lowercase();
    let mut hits = BTreeSet::new();
    let mut matches = Vec::new();
    let row = |i: usize, selected: &str| {
        let n = &p.all.nodes[i];
        let label = if n.full.is_empty() { n.label.clone() } else { n.full.clone() };
        ListRow {
            id: n.id.clone(),
            label,
            kind: n.kind.clone(),
            kind_label: kind_label(&n.kind),
            badge: n.badge.clone(),
            tone: n.tone.clone(),
            disabled: n.disabled,
            selected: n.id == selected,
        }
    };
    let mut match_count = 0;
    if !q.is_empty() {
        let at: BTreeMap<&str, usize> = p.input.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
        for (i, n) in p.all.nodes.iter().enumerate() {
            let full = if n.full.is_empty() { &n.label } else { &n.full };
            if full.to_lowercase().contains(&q) || n.id.to_lowercase().contains(&q) {
                match_count += 1;
                // A match inside a folded card marks the card.
                hits.extend(at.get(n.id.as_str()).or_else(|| at.get(format!("{CLUSTER_PREFIX}{}", n.group).as_str())));
                if matches.len() < MAX_MATCHES {
                    matches.push(row(i, look.selected));
                }
            }
        }
    }
    let selected = if p.input.find(look.selected).is_some() { look.selected } else { "" };
    // Organized is spread over the canvas; one too wide for it opens on whole columns.
    let (spread, r, widen) = layout::drawn(&p.input, &p.layout, look.how, &look.viewport);
    let quiet = layout::quiet(p.input.edges.len(), look.all_lines, look.software);
    let drawn = spread.as_ref().unwrap_or(&p.layout);
    let mut columns = column_heads(p, drawn, look.how, look.folded);
    let mut fit = format!("{}|{}|", look.root.display(), look.how.arrangement.as_str());
    for h in look.hidden {
        fit.push_str(h);
        fit.push(',');
    }
    fit.push_str(if p.input.nodes.is_empty() { "|0" } else { "|1" });
    let (closed, open) = folds(&p.all, look.folded);
    for k in &closed {
        fit.push_str(k);
        fit.push(',');
    }
    let centre = if look.how.arrangement == Arrangement::MindMap { look.how.centre } else { "" };
    fit.push_str(&format!("|{r}|{widen}|{centre}|{}", look.arranged));
    fit.push_str(&format!("|{}", look.how.rows));
    let fit_key = layout::fnv(&fit);
    let refit = look.shown_fit.is_some_and(|k| k != fit_key);
    let selected_box = p.input.find(selected).and_then(|i| drawn.nodes.get(i)).map_or([0.0; 4], |b| [b.x, b.y, b.w, b.h]);
    let viewport = refit.then(|| layout::fitted(drawn.frame(), &look.viewport, !columns.is_empty(), selected_box)).flatten().unwrap_or(look.viewport);
    let nodes_of = |col: u32| p.input.nodes.iter().enumerate().filter(|(_, n)| n.column == Some(col)).map(|(i, _)| i).collect();
    let spans: Vec<layout::Span> = columns.iter().map(|c| layout::Span { x: c.x, w: c.w, nodes: nodes_of(c.col) }).collect();
    let draw = layout::Draw { selected, columns: &spans, hovered: look.hovered, hits, viewport, live: look.live, metrics: look.metrics, quiet };
    let scene = layout::scene(&p.input, drawn, &draw);
    for f in &scene.fans {
        let c = &mut columns[f.column];
        c.lit = true;
        c.way = if f.out && f.back { "" } else if f.out { "up" } else { "down" };
        if !selected.is_empty() {
            c.fan = trf("all {0}: {1}", &[&f.count, &f.words]);
        }
    }
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for n in &look.model.nodes {
        *count.entry(n.kind.as_str()).or_default() += 1;
    }
    let mut kinds: Vec<&str> = LEGEND_ORDER.to_vec();
    kinds.extend(count.keys().filter(|k| !LEGEND_ORDER.contains(k)));
    let legend = kinds
        .iter()
        .map(|k| {
            let c = count.get(k).copied().unwrap_or(0);
            LegendRow { kind: k.to_string(), label: kind_label(k), count: c, shown: c > 0 && !look.hidden.contains(*k), present: c > 0 }
        })
        .collect();
    let hidden_nodes = look.model.nodes.iter().filter(|n| look.hidden.contains(n.kind.as_str())).count();
    let list = if look.list {
        list_rows(&leaves(&p.all, look.model), look.by_kind, look.search, look.folds, selected)
    } else {
        Vec::new()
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
        scene,
        legend,
        arrangement: look.how.arrangement,
        lines: look.how.lines,
        quiet,
        columns,
        selected_box,
        links: p.input.edges.len(),
        can_expand: !closed.is_empty(),
        can_collapse: !open.is_empty(),
        shown_nodes: p.all.nodes.len(),
        list_mode: look.list,
        list_columns: list_columns(&list, &look.metrics),
        list_by_kind: look.by_kind,
        list,
        search: look.search.to_string(),
        match_count,
        matches,
        selected: selected.to_string(),
        selected_label,
        selected_folded: selected.starts_with(CLUSTER_PREFIX),
        fit_key,
        viewport,
        asked: look.viewport,
        hidden_nodes,
        diagnostics: Vec::new(),
    }
}

/// The live overlay from the activity snapshot (ADR 0005): which seats are running now. The
/// activity model arrives with slice C3; until then there is nothing to mark, and the `live`
/// preset shows what the overlay looks like.
fn live_marks(_env: &Env) -> Vec<LiveMark> {
    Vec::new()
}

fn prefs(env: &Env, root: &Path) -> RepoPrefs {
    env.config.repo(root)
}

fn hidden_of(p: &RepoPrefs, state: &State) -> BTreeSet<String> {
    p.hidden_kinds.iter().filter(|k| !state.revealed.contains(*k)).cloned().collect()
}

fn pinned_file(root: &Path) -> PathBuf {
    paths::data_dir().join("layout").join(format!("{}.json", paths::root_id(root)))
}

impl Cache {
    /// Load the dragged positions of `root` once.
    fn load_pinned(&mut self, root: &Path) {
        if self.pinned_root.as_deref() == Some(root) {
            return;
        }
        self.pinned = store::read_json(&pinned_file(root)).unwrap_or_default();
        self.pinned_root = Some(root.to_path_buf());
        self.pinned_version += 1;
    }

    /// Keep every node of `l` where it is in `arrangement`.
    fn pin_all(&mut self, input: &GraphInput, l: &Layout, arrangement: Arrangement) {
        let pins = self.pinned.entry(arrangement.as_str().to_string()).or_default();
        for (n, b) in input.nodes.iter().zip(&l.nodes) {
            // A place already kept is not rounded again: a tenth more at every drop would add up.
            pins.entry(n.id.clone()).or_insert((layout::round1(b.cx()), layout::round1(b.cy())));
        }
        self.pinned_version += 1;
    }

    fn save_pinned(&self, root: &Path) {
        let path = pinned_file(root);
        let result = if self.pinned.is_empty() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(anyhow::Error::new(e)),
                _ => Ok(()),
            }
        } else {
            serde_json::to_vec(&self.pinned).map_err(anyhow::Error::new).and_then(|b| store::write_cache(&path, &b))
        };
        if let Err(e) = result {
            crate::log::warn(format!("layout positions {}: {e}", path.display()));
        }
    }
}

/// Save the line style of every graph.
pub(super) fn save_lines(name: &str) {
    let name = LineStyle::parse(name).as_str().to_string();
    if let Err(e) = Config::update(|c| c.graph_lines = name) {
        crate::log::warn(format!("save preferences: {e}"));
    }
}

/// Save a change to this repository's preferences.
pub(crate) fn save_prefs(root: &Path, f: impl FnOnce(&mut RepoPrefs)) {
    if root.as_os_str().is_empty() {
        return;
    }
    let id = paths::root_id(root);
    let r = Config::update(|c| {
        let p = c.repos.entry(id).or_insert_with(|| RepoPrefs { path: root.to_path_buf(), ..RepoPrefs::default() });
        f(p);
    });
    if let Err(e) = r {
        crate::log::warn(format!("save preferences: {e}"));
    }
}

impl State {
    /// Forget what can be made again: the layout, and the dragged places, which are on disk.
    pub fn shed(&mut self) {
        let c = self.cache.get_mut().unwrap_or_else(|e| e.into_inner());
        *c = Cache { arranged: c.arranged, pinned_version: c.pinned_version, shown_fit: c.shown_fit, ..Cache::default() };
    }

    fn how<'a>(&'a self, p: &RepoPrefs, env: &Env) -> How<'a> {
        let arrangement = Arrangement::parse(&p.arrangement);
        let rows = if arrangement == Arrangement::Organized { layout::rows_for(&env.viewport, &self.metrics) } else { 0 };
        How { arrangement, lines: LineStyle::parse(&env.config.graph_lines), centre: &self.centre, rows }
    }

    /// The kinds drawn as one card now, chosen or by their number.
    fn folded(&self, snap: &Snapshot, env: &Env) -> BTreeSet<String> {
        let p = prefs(env, &snap.root);
        folded_kinds(&p, &snap.model, self.how(&p, env).rows)
    }

    /// Open the groups that hide the selected node from the list, if the list is what shows.
    fn reveal(&self, snap: &Snapshot, env: &Env) {
        if self.selected.is_empty() || !self.list.unwrap_or(self.narrow) {
            return;
        }
        let p = prefs(env, &snap.root);
        let all = input_from(&snap.graph, &snap.model, &hidden_of(&p, self));
        let leaves = leaves(&all, &snap.model);
        let folds = Folds { collapsed: &p.collapsed_folders, expanded: &p.expanded_folders };
        for by_kind in [false, true] {
            if list_rows(&leaves, by_kind, "", folds, &self.selected).iter().any(|r| r.selected) {
                continue;
            }
            let keys = tree::holders(&leaves, &self.selected).into_iter().filter(|k| (tree::is_kind(k)) == by_kind);
            save_prefs(&snap.root, |p| {
                for k in keys {
                    p.collapsed_folders.remove(&k);
                    p.expanded_folders.insert(k);
                }
            });
        }
    }

    /// The prepared layout for `snap` under the current preferences, built or from the cache.
    fn prepared(&self, snap: &Snapshot, env: &Env) -> Prepared {
        let p = prefs(env, &snap.root);
        let hidden = hidden_of(&p, self);
        let how = self.how(&p, env);
        let folded = folded_kinds(&p, &snap.model, how.rows);
        let mut c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        c.load_pinned(&snap.root);
        let key = |c: &Cache| Key {
            generation: snap.generation,
            lang: crate::i18n::current(),
            root: snap.root.clone(),
            arrangement: how.arrangement,
            lines: how.lines,
            centre: if how.arrangement == Arrangement::MindMap { how.centre.to_string() } else { String::new() },
            hidden: hidden.iter().cloned().collect(),
            folded: folded.iter().cloned().collect(),
            metrics: [self.metrics.cell.to_bits(), self.metrics.upper.to_bits(), self.metrics.wide.to_bits(), self.metrics.node_height.to_bits()],
            pinned_version: c.pinned_version,
            rows: how.rows,
        };
        if c.key.as_ref() == Some(&key(&c)) {
            if let Some(p) = &c.prepared {
                return p.clone();
            }
        }
        let none = Pins::new();
        let pins = c.pinned.get(how.arrangement.as_str()).unwrap_or(&none);
        let p = prepare(&snap.graph, &snap.model, &hidden, &folded, how, &self.metrics, pins);
        // In a Free picture a new node keeps the place it was first given, like every other.
        if how.arrangement == Arrangement::Free && self.measured && p.input.nodes.iter().any(|n| !pins.contains_key(&n.id)) {
            c.pin_all(&p.input, &p.layout, how.arrangement);
            c.save_pinned(&snap.root);
        }
        c.key = Some(key(&c));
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
            Msg::Select(id) => {
                let kind = match id.strip_prefix(CLUSTER_PREFIX) {
                    Some(k) => Some(k.to_string()),
                    None => snap.model.nodes.iter().find(|n| n.id == id).map(|n| n.kind.as_str().to_string()),
                };
                let mut folded = state.folded(snap, env);
                if kind.is_some_and(|k| folded.remove(&k)) {
                    save_prefs(&snap.root, |p| p.set_folds(folded));
                }
                if id.starts_with(CLUSTER_PREFIX) {
                    if state.selected == id {
                        state.selected.clear();
                    }
                    return;
                }
                if let Some(n) = snap.model.nodes.iter().find(|n| n.id == id) {
                    let kind = n.kind.as_str();
                    if hidden_of(&prefs(env, &snap.root), state).contains(kind) {
                        state.revealed.insert(kind.to_string());
                    }
                }
                if !id.is_empty() {
                    state.centre = id.clone();
                }
                state.selected = id;
                state.reveal(snap, env);
            }
            Msg::Step(dir) => {
                let p = state.prepared(snap, env);
                let from = p.input.find(&state.selected);
                let next = match from {
                    Some(i) => layout::step(&p.input, &p.layout, i, dir),
                    // Nothing selected yet: the first node of the picture.
                    None => (!p.input.nodes.is_empty()).then_some(0),
                };
                if let Some(n) = next.and_then(|i| p.input.nodes.get(i)) {
                    state.selected = n.id.clone();
                }
            }
            Msg::Search(q) => state.search = q,
            Msg::ShowKind(kind, on) => {
                state.revealed.remove(&kind);
                save_prefs(&snap.root, |p| {
                    p.hidden_kinds.retain(|k| *k != kind);
                    if !on {
                        p.hidden_kinds.push(kind);
                        p.hidden_kinds.sort();
                    }
                });
            }
            Msg::SetArrangement(a) => {
                let a = Arrangement::parse(&a);
                if a == Arrangement::Free {
                    // The first Free picture is the one on screen; later ones are where they were left.
                    let p = state.prepared(snap, env);
                    let (spread, ..) = layout::drawn(&p.input, &p.layout, state.how(&prefs(env, &snap.root), env), &env.viewport);
                    let mut c = state.cache.lock().unwrap_or_else(|e| e.into_inner());
                    if c.pinned.get(a.as_str()).is_none_or(BTreeMap::is_empty) && !snap.root.as_os_str().is_empty() {
                        c.pin_all(&p.input, spread.as_ref().unwrap_or(&p.layout), a);
                        c.save_pinned(&snap.root);
                    }
                }
                save_prefs(&snap.root, |p| p.arrangement = a.as_str().to_string());
            }
            Msg::SetLines(l) => save_lines(&l),
            Msg::AllLines(on) => {
                if let Err(e) = Config::update(|c| c.graph_all_lines = Some(on)) {
                    crate::log::warn(format!("save preferences: {e}"));
                }
            }
            Msg::FoldAll(on) => {
                let kinds: BTreeSet<String> = snap.model.nodes.iter().map(|n| n.kind.as_str().to_string()).collect();
                save_prefs(&snap.root, |p| p.set_folds(if on { kinds } else { BTreeSet::new() }));
                if on {
                    state.selected.clear();
                }
            }
            Msg::FoldColumn(col, on) => {
                let mut folded = state.folded(snap, env);
                for k in snap.model.nodes.iter().map(|n| n.kind.as_str()).filter(|k| flow_column(k) == col) {
                    if on {
                        folded.insert(k.to_string());
                    } else {
                        folded.remove(k);
                    }
                }
                save_prefs(&snap.root, |p| p.set_folds(folded));
                let gone = |n: &crate::model::Node| n.id == state.selected && flow_column(n.kind.as_str()) == col;
                if on && snap.model.nodes.iter().any(gone) {
                    state.selected.clear();
                }
            }
            Msg::ShowList(on) => {
                state.list = Some(on);
                state.reveal(snap, env);
            }
            Msg::GroupList(by) => {
                let by = if by == "kind" { "kind" } else { "folder" };
                if let Err(e) = Config::update(|c| c.list_by = by.into()) {
                    crate::log::warn(format!("save preferences: {e}"));
                }
            }
            Msg::OpenGroup(key, open) => save_prefs(&snap.root, |p| {
                let (into, from) = if open { (&mut p.expanded_folders, &mut p.collapsed_folders) } else { (&mut p.collapsed_folders, &mut p.expanded_folders) };
                from.remove(&key);
                into.insert(key);
            }),
            Msg::Narrow(on) => state.narrow = on,
            Msg::Metrics(m) => {
                if m.cell.is_finite() && m.upper.is_finite() && m.wide.is_finite() && m.cell > 1.0 && m.upper > 1.0 && m.wide > 1.0 {
                    state.metrics = Metrics { node_height: state.metrics.node_height, ..m };
                    state.measured = true;
                }
            }
            Msg::Moved { id, x, y } => {
                if snap.root.as_os_str().is_empty() || !x.is_finite() || !y.is_finite() {
                    return;
                }
                // The drop is on the picture as drawn, perhaps with its rows spread and its gaps widened.
                let p = state.prepared(snap, env);
                let prefs = prefs(env, &snap.root);
                let how = state.how(&prefs, env);
                let (_, r, widen) = layout::drawn(&p.input, &p.layout, how, &env.viewport);
                let x = layout::unspread_x(x, &p.layout, widen);
                let y = layout::unspread_y(y, state.metrics.node_height, r);
                let mut c = state.cache.lock().unwrap_or_else(|e| e.into_inner());
                c.load_pinned(&snap.root);
                if how.arrangement == Arrangement::Free {
                    c.pin_all(&p.input, &p.layout, how.arrangement);
                }
                let pins = c.pinned.entry(how.arrangement.as_str().to_string()).or_default();
                pins.insert(id, (layout::round1(x), layout::round1(y)));
                c.pinned_version += 1;
                c.save_pinned(&snap.root);
            }
            Msg::Arrange => {
                if snap.root.as_os_str().is_empty() {
                    return;
                }
                let a = Arrangement::parse(&prefs(env, &snap.root).arrangement);
                let mut c = state.cache.lock().unwrap_or_else(|e| e.into_inner());
                c.load_pinned(&snap.root);
                c.pinned.remove(a.as_str());
                c.pinned_version += 1;
                c.arranged += 1;
                c.save_pinned(&snap.root);
            }
        }
    }

    fn build(snap: &Snapshot, state: &State, env: &Env) -> View {
        let p = state.prepared(snap, env);
        let prefs = prefs(env, &snap.root);
        let hidden = hidden_of(&prefs, state);
        let folded = state.folded(snap, env);
        let live = live_marks(env);
        let (arranged, shown) = {
            let c = state.cache.lock().unwrap_or_else(|e| e.into_inner());
            (c.arranged, c.shown_fit)
        };
        let look = Look {
            model: &snap.model,
            hidden: &hidden,
            folded: &folded,
            how: state.how(&prefs, env),
            selected: &state.selected,
            search: &state.search,
            hovered: &state.hovered,
            list: state.list.unwrap_or(state.narrow),
            by_kind: env.config.list_by == "kind",
            folds: Folds { collapsed: &prefs.collapsed_folders, expanded: &prefs.expanded_folders },
            viewport: env.viewport,
            metrics: state.metrics,
            all_lines: env.config.graph_all_lines,
            software: env.config.software_renderer(),
            live: &live,
            root: &snap.root,
            arranged,
            // Nothing built yet: no key is 0, so the first picture is made for its fitted view.
            shown_fit: Some(shown.unwrap_or(0)),
        };
        let mut v = render(&p, &look);
        state.cache.lock().unwrap_or_else(|e| e.into_inner()).shown_fit = Some(v.fit_key);
        v.diagnostics = snap.diagnostics.clone();
        v
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View { status: Status::Loading, ..View::default() },
            Placeholder::NoRepository => View {
                status: Status::Empty,
                message: tr("Open a folder to see its harness as a graph."),
                ..View::default()
            },
            Placeholder::Failed(why) => View { status: Status::Error, message: why, ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", || preset(FIXTURE, &PresetOpts::default())),
            ("error", || {
                Page::placeholder(Placeholder::Failed(tr("This folder has no .claude/ folder, so there is no harness to draw.")))
            }),
            ("hierarchical", || preset(FIXTURE, &PresetOpts { arrangement: Arrangement::Hierarchical, ..PresetOpts::default() })),
            ("mind-map", || {
                preset(FIXTURE, &PresetOpts { arrangement: Arrangement::MindMap, selected: "agent:orchestrator", ..PresetOpts::default() })
            }),
            ("folded", || preset(FIXTURE, &PresetOpts { folded: true, ..PresetOpts::default() })),
            ("graph", || preset(FIXTURE, &PresetOpts { arrangement: Arrangement::Graph, ..PresetOpts::default() })),
            ("trace", || preset(FIXTURE, &PresetOpts { selected: "agent:orchestrator", ..PresetOpts::default() })),
            // The node of the detail pane's own "normal" preset, so the two show the same node.
            ("selected", || preset(FIXTURE, &PresetOpts { selected: "agent:app-dev", ..PresetOpts::default() })),
            ("search", || preset(FIXTURE, &PresetOpts { search: "review", ..PresetOpts::default() })),
            ("list", || preset(FIXTURE, &PresetOpts { list: true, selected: "hook:protect-secrets", ..PresetOpts::default() })),
            ("tree", || preset(&large_graph().to_string(), &PresetOpts { list: true, selected: "skill:load-testing", ..PresetOpts::default() })),
            ("tree-kind", || preset(&large_graph().to_string(), &PresetOpts { list: true, by_kind: true, selected: "skill:load-testing", ..PresetOpts::default() })),
            ("filtered", || preset(FIXTURE, &PresetOpts { hidden: &["instruction", "module", "script"], ..PresetOpts::default() })),
            ("hidden-all", || preset(FIXTURE, &PresetOpts { hidden: &LEGEND_ORDER, ..PresetOpts::default() })),
            ("kit", || preset(KIT_FIXTURE, &PresetOpts::default())),
            ("badges", || preset(&badges_graph().to_string(), &PresetOpts::default())),
            ("quiet", || preset(&large_graph().to_string(), &PresetOpts { viewport: LARGE_VIEW, all_lines: Some(false), ..PresetOpts::default() })),
            ("quiet-selected", || preset(&large_graph().to_string(), &PresetOpts { selected: "agent:orchestrator", viewport: LARGE_VIEW, all_lines: Some(false), ..PresetOpts::default() })),
            ("large", || preset(&large_graph().to_string(), &PresetOpts { viewport: LARGE_VIEW, ..PresetOpts::default() })),
            ("live", || {
                let live = [
                    LiveMark { id: "agent:orchestrator".into(), state: "running".into(), ..LiveMark::default() },
                    LiveMark { id: "agent:code-reviewer".into(), state: "waiting".into(), ..LiveMark::default() },
                    LiveMark { id: "hook:protect-secrets".into(), state: "blocked".into(), ..LiveMark::default() },
                ];
                preset(FIXTURE, &PresetOpts { live: &live, ..PresetOpts::default() })
            }),
            ("stale", || {
                let mut v = preset(FIXTURE, &PresetOpts::default());
                v.diagnostics = vec![tr("The last rebuild failed; this is the graph from before it.")];
                v
            }),
        ]
    }
}

/// The golden graphs of the two fixtures: preset data that never reads the machine.
const FIXTURE: &str = include_str!("../../../../tests/golden/fixture/graph.json");
const KIT_FIXTURE: &str = include_str!("../../../../tests/golden/kit-fixture/graph.json");

#[derive(Default)]
struct PresetOpts<'a> {
    arrangement: Arrangement,
    selected: &'a str,
    search: &'a str,
    list: bool,
    by_kind: bool,
    hidden: &'a [&'a str],
    folded: bool,
    live: &'a [LiveMark],
    viewport: layout::Viewport,
    /// `Config::graph_all_lines`.
    all_lines: Option<bool>,
}

fn preset(json: &str, o: &PresetOpts) -> View {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    let model = Graph::from_value(&v);
    let hidden: BTreeSet<String> = o.hidden.iter().map(|s| s.to_string()).collect();
    let folded: BTreeSet<String> = model.nodes.iter().filter(|_| o.folded).map(|n| n.kind.as_str().to_string()).collect();
    let how = How { arrangement: o.arrangement, centre: o.selected, rows: layout::rows_for(&o.viewport, &Metrics::default()), ..How::default() };
    let p = prepare(&v, &model, &hidden, &folded, how, &Metrics::default(), &Pins::new());
    let root = Path::new("/home/user/work/example-repo");
    render(
        &p,
        &Look {
            model: &model,
            hidden: &hidden,
            folded: &folded,
            how,
            selected: o.selected,
            search: o.search,
            hovered: "",
            list: o.list,
            by_kind: o.by_kind,
            folds: Folds { collapsed: &BTreeSet::new(), expanded: &BTreeSet::new() },
            viewport: o.viewport,
            metrics: Metrics::default(),
            all_lines: o.all_lines,
            software: false,
            live: o.live,
            root,
            arranged: 0,
            shown_fit: None,
        },
    )
}

/// A graph with every kind of the legend and every badge and mark 1.x draws: each hook event,
/// a blocking hook, a shared helper, an unregistered hook, each board state and a drifting task,
/// each tier, an instruction file with a tier table, a disabled rule and a kind from the future.
pub fn badges_graph() -> Value {
    use serde_json::json;
    let mut nodes = vec![
        json!({"id": "instr:agents", "type": "instruction", "label": "AGENTS.md", "tiers": [{"tier": "Direct"}]}),
        json!({"id": "instr:claude", "type": "instruction", "label": "CLAUDE.md"}),
        json!({"id": "agent:orchestrator", "type": "agent", "label": "orchestrator", "meta": {"tier": "Guarded"}}),
        json!({"id": "agent:backend-dev", "type": "agent", "label": "backend-dev", "meta": {"tier": "Standard"}}),
        json!({"id": "agent:docs-writer", "type": "agent", "label": "docs-writer", "meta": {"tier": "Direct"}}),
        json!({"id": "agent:code-reviewer", "type": "agent", "label": "code-reviewer"}),
        json!({"id": "rule:testing", "type": "rule", "label": "testing"}),
        json!({"id": "rule:legacy", "type": "rule", "label": "legacy", "disabled": true}),
        json!({"id": "review:security-review", "type": "review", "label": "security-review"}),
        json!({"id": "cmd:deploy", "type": "command", "label": "/deploy"}),
        json!({"id": "gate:merge-request", "type": "gate", "label": "Merge request"}),
        json!({"id": "human", "type": "human", "label": "Human"}),
        json!({"id": "settings", "type": "settings", "label": "settings.json"}),
        json!({"id": "script:check-env", "type": "script", "label": "check-env.sh"}),
        json!({"id": "skill:graphify", "type": "skill", "label": "graphify-policy"}),
        json!({"id": "mod:src/app", "type": "module", "label": "src/app"}),
        json!({"id": "doc:spec", "type": "doc", "label": "docs/specs/spec.md"}),
        json!({"id": "state:board", "type": "state", "label": "board.json"}),
        json!({"id": "future:x", "type": "from-the-future", "label": "a kind this viewer does not know"}),
        json!({"id": "hook:_lib", "type": "hook", "label": "_lib", "meta": {"library": true}}),
        json!({"id": "hook:parked", "type": "hook", "label": "parked-hook"}),
        json!({"id": "hook:protect-secrets", "type": "hook", "label": "protect-secrets", "meta": {"event": "PreToolUse", "blocking": true}}),
        json!({"id": "hook:off-switch", "type": "hook", "label": "disabled-hook", "disabled": true, "meta": {"event": "PostToolUse"}}),
    ];
    for ev in [
        "PreToolUse", "PostToolUse", "PostToolUseFailure", "PermissionRequest", "UserPromptSubmit", "SessionStart", "SessionEnd",
        "Stop", "SubagentStart", "SubagentStop", "PreCompact", "Notification", "SomethingNew",
    ] {
        nodes.push(json!({"id": format!("hook:on-{ev}"), "type": "hook", "label": format!("on-{ev}"), "meta": {"event": ev}}));
    }
    for (i, st) in ["active", "Blocked", "pending", "completed", "canceled"].iter().enumerate() {
        nodes.push(json!({"id": format!("task:TASK-0{}", i + 1), "type": "task", "label": format!("TASK-0{}-{st}", i + 1), "meta": {"status": st}}));
    }
    nodes.push(json!({"id": "task:TASK-09", "type": "task", "label": "TASK-09-drifting", "meta": {"status": "active", "drift": ["no row in TASKS.md"]}}));
    let edges = json!([
        {"from": "instr:agents", "to": "agent:orchestrator", "type": "routes"},
        {"from": "rule:testing", "to": "agent:backend-dev", "type": "cites"},
        {"from": "rule:legacy", "to": "agent:backend-dev", "type": "cites"},
        {"from": "agent:orchestrator", "to": "agent:backend-dev", "type": "delegates"},
        {"from": "agent:orchestrator", "to": "agent:code-reviewer", "type": "delegates"},
        {"from": "agent:code-reviewer", "to": "gate:merge-request", "type": "reviews"},
        {"from": "gate:merge-request", "to": "human", "type": "escalates"},
        {"from": "human", "to": "cmd:deploy", "type": "invokes"},
        {"from": "hook:protect-secrets", "to": "settings", "type": "triggers"},
        {"from": "agent:backend-dev", "to": "mod:src/app", "type": "owns"},
        {"from": "agent:docs-writer", "to": "skill:graphify", "type": "uses"}
    ]);
    json!({"version": 1, "nodes": nodes, "edges": edges})
}

/// A harness as large as real ones get: 97 nodes and 511 edges, with a seat that starts every
/// other, rules that name most seats and a person who starts every command.
pub fn large_graph() -> Value {
    use serde_json::json;
    const KINDS: [(&str, &str, &[&str]); 9] = [
        ("instruction", "instr", &["AGENTS.md", "CLAUDE.md", "docs/CLAUDE.md", "apps/web/CLAUDE.md", "apps/api/CLAUDE.md", "apps/admin/CLAUDE.md", "packages/ui/CLAUDE.md", "packages/core/CLAUDE.md", "packages/email/CLAUDE.md", "packages/search/CLAUDE.md"]),
        ("rule", "rule", &["overview", "accessibility", "api-design", "branching", "caching", "code-review", "code-style", "commit-messages", "data-privacy", "database", "dependencies", "design-tokens", "documentation", "error-handling", "feature-flags", "human-in-the-loop", "localisation", "model-policy", "observability", "performance", "release-process", "security", "testing"]),
        ("command", "cmd", &["/audit-access", "/bootstrap-service", "/check-links", "/deploy", "/describe-change", "/estimate", "/fix-build", "/generate-types", "/handover", "/investigate", "/migrate-database", "/new-feature", "/plan", "/release-notes", "/review-changes", "/run-benchmarks", "/start-task", "/status", "/triage", "/update-docs"]),
        ("agent", "agent", &["orchestrator", "accessibility-dev", "api-dev", "architect", "code-reviewer", "data-engineer", "debugger", "designer", "devops", "docs-writer", "frontend-dev", "performance-dev", "planner", "qa-tester", "release-manager", "researcher", "security-reviewer", "translator"]),
        ("skill", "skill", &["accessibility-audit", "api-guidelines", "browser-testing", "component-library", "database-migrations", "deploy-preview", "find-examples", "load-testing", "observability-setup", "secure-defaults", "typed-forms", "writing-style"]),
        ("hook", "hook", &["block-main-commit", "check-message", "format-on-save", "guard-scope", "guard-secrets", "guard-spawn", "log-session", "refresh-maps", "remind-docs", "run-linters", "stale-maps"]),
        ("settings", "settings", &["settings.json"]),
        ("gate", "gate", &["Merge request"]),
        ("human", "human", &["Human"]),
    ];
    let (mut nodes, mut ids) = (Vec::new(), BTreeMap::new());
    for (kind, prefix, names) in KINDS {
        let of: Vec<String> = names.iter().map(|n| format!("{prefix}:{}", n.trim_start_matches('/'))).collect();
        for (k, (name, id)) in names.iter().zip(&of).enumerate() {
            let event = ["PreToolUse", "PostToolUse", "SubagentStop"][k % 3];
            let meta = match (kind, *name) {
                ("agent", "orchestrator") => json!({"tier": "Guarded"}),
                ("hook", _) => json!({"event": event, "blocking": k % 3 == 0}),
                _ => json!({}),
            };
            let bare = name.trim_start_matches('/');
            let file = match kind {
                "instruction" => json!(name),
                "skill" => json!(format!(".claude/skills/{name}/SKILL.md")),
                "settings" => json!(".claude/settings.json"),
                "hook" => json!(format!(".claude/hooks/{name}.sh")),
                "gate" | "human" => Value::Null,
                _ => json!(format!(".claude/{kind}s/{bare}.md")),
            };
            nodes.push(json!({"id": id, "type": kind, "label": name, "file": file, "meta": meta}));
        }
        ids.insert(kind, of);
    }
    let mut edges = Vec::new();
    let mut add = |from: &str, to: &str, ty: &str| edges.push(json!({"from": from, "to": to, "type": ty}));
    let (agents, commands) = (&ids["agent"], &ids["command"]);
    for a in &agents[1..] {
        add(&agents[0], a, "spawns");
        add(&agents[0], a, "delegates");
    }
    commands.iter().for_each(|c| add("human:Human", c, "invokes"));
    agents.iter().for_each(|a| add("rule:human-in-the-loop", a, "gates"));
    ids["hook"].iter().for_each(|h| add(h, "settings:settings.json", "triggers"));
    add("agent:code-reviewer", "gate:Merge request", "reviews");
    add("gate:Merge request", "human:Human", "escalates");
    // The rest are mentions, spread evenly: each source names every third or fourth target.
    let mentions = [("instruction", "rule", 3, "routes"), ("command", "agent", 3, "delegates"), ("agent", "skill", 3, "uses"), ("rule", "agent", 5, "cites"), ("agent", "command", 7, "invokes"), ("instruction", "agent", 4, "routes"), ("rule", "hook", 5, "enforces"), ("instruction", "command", 5, "invokes")];
    for (from, to, every, ty) in mentions {
        for (a, x) in ids[from].iter().enumerate() {
            ids[to].iter().enumerate().filter(|(b, _)| (a + b) % every == 0).for_each(|(_, y)| add(x, y, ty));
        }
    }
    edges.truncate(LARGE_EDGES);
    json!({"version": 1, "nodes": nodes, "edges": edges})
}
const LARGE_EDGES: usize = 511;
/// The canvas of a window of 1440 x 900, for the presets of that graph; a zoom that culls nothing.
const LARGE_VIEW: layout::Viewport = layout::Viewport { x: 0.0, y: 0.0, width: 1270.0, height: 561.0, zoom: 0.15 };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::SnapshotService;
    use crate::testkit::Sandbox;
    use std::sync::Arc;

    fn env() -> Env {
        Env::new(Arc::new(Config::load()))
    }

    #[test]
    fn a_fixture_builds_traces_filters_and_remembers_per_repository() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let svc = SnapshotService::open(&root).unwrap();
        let snap = svc.current();
        let mut st = State::default();
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.status, Status::Normal);
        // Modules, scripts and tasks start hidden (the 1.x default).
        let off = |n: &&crate::model::Node| crate::config::HIDDEN_AT_FIRST.contains(&n.kind.as_str());
        assert!(v.hidden_nodes > 0);
        assert_eq!(v.hidden_nodes, snap.model.nodes.iter().filter(off).count());
        assert_eq!(v.scene.total, snap.model.nodes.len() - v.hidden_nodes);
        // Asking for one of them, as a finding does, shows its kind without saving that.
        Page::update(&mut st, Msg::Select("task:TASK-01".into()), &snap, &env());
        assert_eq!(Page::build(&snap, &st, &env()).selected, "task:TASK-01");
        assert!(env().config.repo(&snap.root).hidden_kinds.contains(&"task".to_string()));
        for k in crate::config::HIDDEN_AT_FIRST {
            Page::update(&mut st, Msg::ShowKind(k.into(), true), &snap, &env());
        }
        Page::update(&mut st, Msg::Select(String::new()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.scene.total, snap.model.nodes.len());
        assert_eq!(v.scene.nodes.len(), v.scene.total, "an unmeasured viewport shows everything");
        assert_eq!(v.arrangement, Arrangement::Organized);

        // Select: the trace lights the node and its neighbours.
        Page::update(&mut st, Msg::Select("agent:orchestrator".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.selected, "agent:orchestrator");
        assert_eq!(v.selected_label, "orchestrator");
        assert!(v.scene.nodes.iter().any(|n| n.lit) && v.scene.nodes.iter().any(|n| n.dim));
        // A selection that is not in the graph shows no trace.
        Page::update(&mut st, Msg::Select("agent:gone".into()), &snap, &env());
        assert_eq!(Page::build(&snap, &st, &env()).selected, "");

        // Hide a kind: saved for this repository, gone from the picture, the fit follows.
        let before = Page::build(&snap, &st, &env());
        Page::update(&mut st, Msg::ShowKind("instruction".into(), false), &snap, &env());
        let e = env();
        assert_eq!(e.config.repo(&snap.root).hidden_kinds, vec!["instruction".to_string()]);
        let v = Page::build(&snap, &st, &e);
        assert!(v.scene.nodes.iter().all(|n| n.kind != "instruction"));
        assert!(v.legend.iter().any(|l| l.kind == "instruction" && l.present && !l.shown));
        assert_eq!(v.hidden_nodes, 9);
        assert_ne!(v.fit_key, before.fit_key);
        Page::update(&mut st, Msg::ShowKind("instruction".into(), true), &snap, &env());
        assert!(env().config.repo(&snap.root).hidden_kinds.is_empty());

        // The arrangement is remembered too.
        Page::update(&mut st, Msg::SetArrangement("graph".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.arrangement, Arrangement::Graph);
        Page::update(&mut st, Msg::SetArrangement("organized".into()), &snap, &env());

        // Search marks hits and lists them.
        Page::update(&mut st, Msg::Search("REVIEW".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.match_count, 2);
        assert_eq!(v.scene.nodes.iter().filter(|n| n.hit).count(), 2);

        // A small viewport keeps only the nodes near it.
        let mut e = env();
        e.viewport = layout::Viewport { x: 0.0, y: 0.0, width: 200.0, height: 150.0, zoom: 1.0 };
        let v = Page::build(&snap, &st, &e);
        assert!(v.scene.nodes.len() < v.scene.total, "{} of {}", v.scene.nodes.len(), v.scene.total);
    }

    /// The verb stays only where something backs it; a mention is called a mention.
    #[test]
    fn an_edge_says_no_more_than_is_known() {
        for from in ["instruction", "rule", "agent", "command", "skill", "hook"] {
            assert_eq!(edge_phrase("invokes", from, false), "names", "{from} starts no command");
        }
        assert_eq!(edge_phrase("invokes", "human", false), "invokes");
        assert_eq!(edge_phrase("delegates", "agent", false), "names");
        assert_eq!(edge_phrase("delegates", "agent", true), "delegates");
        assert_eq!(edge_phrase("delegates", "command", false), "delegates");
        assert_eq!((edge_phrase("sources", "hook", false), edge_phrase("sources", "hook", true)), ("names".into(), "sources".into()));
        assert_eq!(edge_phrase("gates", "rule", false), "gates");
        // Read from a graph: a spawns edge backs the delegates edge beside it, a helper its loaders.
        let v = serde_json::json!({"nodes": [
            {"id": "agent:lead", "type": "agent", "label": "lead"}, {"id": "agent:dev", "type": "agent", "label": "dev"},
            {"id": "hook:a", "type": "hook", "label": "a"}, {"id": "hook:_lib", "type": "hook", "label": "_lib", "meta": {"library": true}}],
            "edges": [{"from": "agent:lead", "to": "agent:dev", "type": "spawns"}, {"from": "agent:lead", "to": "agent:dev", "type": "delegates"},
            {"from": "agent:dev", "to": "agent:lead", "type": "delegates"}, {"from": "hook:a", "to": "hook:_lib", "type": "sources"},
            {"from": "hook:_lib", "to": "hook:a", "type": "sources"}]});
        let words: Vec<String> = input_from(&v, &Graph::from_value(&v), &BTreeSet::new()).edges.into_iter().map(|e| e.word).collect();
        assert_eq!(words, ["spawns", "delegates", "names", "sources", "names"]);
    }

    /// Every column has one heading, over it, with the number of its nodes; the headings share the
    /// width and never overlap.
    #[test]
    fn every_column_has_one_heading_that_counts_its_nodes() {
        for (json, folded) in [(FIXTURE.to_string(), false), (KIT_FIXTURE.to_string(), false), (badges_graph().to_string(), false), (FIXTURE.to_string(), true)] {
            let v = preset(&json, &PresetOpts { folded, ..PresetOpts::default() });
            let model = Graph::from_value(&serde_json::from_str(&json).unwrap());
            let mut want: BTreeMap<u32, usize> = BTreeMap::new();
            for n in &model.nodes {
                *want.entry(flow_column(n.kind.as_str())).or_default() += 1;
            }
            assert_eq!(v.columns.iter().map(|c| (c.col, c.count)).collect::<Vec<_>>(), want.into_iter().collect::<Vec<_>>());
            for c in &v.columns {
                assert!(!c.label.is_empty() && !c.kinds.is_empty());
                let mine = v.scene.nodes.iter().filter(|n| flow_column(&n.kind) == c.col);
                assert!(mine.clone().count() > 0 && mine.clone().all(|n| n.x >= c.x - 0.1 && n.x + n.w <= c.x + c.w + 0.1), "{}", c.label);
                assert_eq!(c.folded, folded && c.foldable, "{}", c.label);
            }
            assert!(v.columns.windows(2).all(|w| w[0].right <= w[1].left + 0.01 && w[0].x + w[0].w < w[1].x));
        }
        let other = preset(FIXTURE, &PresetOpts { arrangement: Arrangement::Graph, ..PresetOpts::default() });
        assert!(other.columns.is_empty(), "only columns have headings");
    }

    /// Until the user folds or opens something, a kind too long for two lanes is one card; what they
    /// choose then stays, an empty choice included.
    #[test]
    fn a_kind_of_more_than_two_lanes_starts_folded_until_the_user_chooses() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let mut snap = SnapshotService::open(&root).unwrap().current().as_ref().clone();
        let v = large_graph();
        snap.model = Graph::from_value(&v).into();
        snap.graph = v.into();
        let mut e = env();
        e.viewport = layout::Viewport { x: 0.0, y: 0.0, width: 1270.0, height: 270.0, zoom: 1.0 };
        let mut st = State::default();
        let folded = |st: &State, h: f32| -> Vec<String> {
            let mut e = env();
            e.viewport = layout::Viewport { height: h, width: 1270.0, zoom: 1.0, ..Default::default() };
            Page::build(&snap, st, &e).columns.iter().filter(|c| c.folded).map(|c| c.kinds[0].clone()).collect()
        };
        // 270 px show 9 rows: 23 rules and 20 commands need three lanes, 18 agents two.
        assert_eq!(folded(&st, 270.0), ["rule", "command"]);
        assert!(folded(&st, 561.0).is_empty());
        Page::update(&mut st, Msg::FoldColumn(flow_column("rule"), false), &snap, &e);
        assert_eq!(folded(&st, 270.0), ["command"], "opening one keeps the other as it was");
        assert_eq!(folded(&st, 561.0), ["command"], "a choice no longer follows the window");
        Page::update(&mut st, Msg::Select("cluster:command".into()), &snap, &env());
        assert!(folded(&st, 270.0).is_empty(), "an empty choice is a choice");
        st.selected = "agent:planner".into();
        Page::update(&mut st, Msg::FoldColumn(flow_column("agent"), true), &snap, &env());
        assert_eq!((folded(&st, 561.0), st.selected.as_str()), (vec!["agent".to_string()], ""));
    }

    /// A picture the canvas will fit is built for its fitted view, so one answer is enough for a
    /// change of size and the canvas has nothing left to ask for (ADR 0016). A view the user moved
    /// is built as it was asked for.
    #[test]
    fn a_picture_that_will_be_fitted_is_built_for_its_fitted_view() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let mut snap = SnapshotService::open(&root).unwrap().current().as_ref().clone();
        let v = large_graph();
        snap.model = Graph::from_value(&v).into();
        snap.graph = v.into();
        let st = State::default();
        let mut e = env();
        let small = layout::Viewport { x: 0.0, y: 0.0, width: 1270.0, height: 561.0, zoom: 1.0 };
        e.viewport = small;
        let first = Page::build(&snap, &st, &e);
        assert_eq!(Some(first.viewport), layout::fitted(first.scene.frame, &small, !first.columns.is_empty(), [0.0; 4]), "the first picture");
        // Moved by the user: the same picture, where they look.
        e.viewport = layout::Viewport { x: 400.0, zoom: 2.0, ..small };
        let moved = Page::build(&snap, &st, &e);
        assert_eq!((moved.fit_key, moved.viewport), (first.fit_key, e.viewport));
        assert!(moved.scene.nodes.len() < first.scene.nodes.len(), "{} nodes", moved.scene.nodes.len());
        // Maximised: other rows, so another picture, and the place the canvas asked with is stale.
        e.viewport = layout::Viewport { width: 2540.0, height: 1150.0, ..e.viewport };
        let big = Page::build(&snap, &st, &e);
        assert_ne!(big.fit_key, first.fit_key);
        assert_eq!(Some(big.viewport), layout::fitted(big.scene.frame, &e.viewport, !big.columns.is_empty(), [0.0; 4]));
        assert_ne!(big.viewport, e.viewport);
        // What the canvas would ask for after its own fit is what it already has.
        e.viewport = big.viewport;
        let again = Page::build(&snap, &st, &e);
        assert_eq!((again.viewport, &again.scene.nodes, &again.scene.buckets), (big.viewport, &big.scene.nodes, &big.scene.buckets));
        assert_eq!(again.asked, e.viewport, "a view says what was asked for");
    }

    /// After a fit the canvas pans to the selected node, so a picture that will be fitted is built
    /// for that place: a selection at the far end of a picture wider than its canvas is in it.
    #[test]
    fn a_fitted_picture_is_built_where_the_selection_is() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let mut snap = SnapshotService::open(&root).unwrap().current().as_ref().clone();
        let v = large_graph();
        snap.model = Graph::from_value(&v).into();
        snap.graph = v.into();
        let mut e = env();
        e.viewport = layout::Viewport { x: 0.0, y: 0.0, width: 700.0, height: 561.0, zoom: 1.0 };
        let plain = Page::build(&snap, &State::default(), &e);
        // Every node the plain fit leaves out, selected in turn.
        let out: Vec<String> = snap.model.nodes.iter().map(|n| n.id.clone()).filter(|id| !plain.scene.nodes.iter().any(|p| &p.id == id)).collect();
        assert!(out.len() > 10, "the picture fits its canvas: {} nodes are left out", out.len());
        let mut moved = 0;
        for id in out {
            let st = State { selected: id.clone(), ..State::default() };
            let shown = Page::build(&snap, &st, &e);
            if shown.selected != id {
                // In a folded kind: its card is not this node.
                continue;
            }
            assert!(shown.scene.nodes.iter().any(|n| n.id == id), "{id} is selected and not in its own picture");
            let [x, _, w, _] = shown.selected_box;
            let vp = shown.viewport;
            assert!(x >= vp.x && x + w <= vp.x + vp.width / vp.zoom, "{id} at {x} is not in the view from {} to {}", vp.x, vp.x + vp.width / vp.zoom);
            assert_eq!(Some(vp), layout::fitted(shown.scene.frame, &e.viewport, !shown.columns.is_empty(), shown.selected_box));
            moved += (vp != plain.viewport) as usize;
        }
        assert!(moved > 5, "only {moved} selections moved the view");
    }

    /// The list and the graph show the same selection: choosing a node in one opens the folders it is
    /// in in the other, and what the user opens and closes is kept.
    #[test]
    fn the_list_follows_the_selection_and_keeps_its_folders() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let snap = SnapshotService::open(&root).unwrap().current();
        let mut st = State::default();
        let rows = |st: &State| Page::build(&snap, st, &env()).list;
        assert!(rows(&st).is_empty(), "no list is built for the graph");
        Page::update(&mut st, Msg::ShowList(true), &snap, &env());
        let folder = rows(&st).into_iter().find(|r| r.folder && r.expanded && r.key.contains("hooks/")).expect("the hooks folder");
        let hook = rows(&st).into_iter().find(|r| r.kind == "hook" && r.key == "hook:protect-secrets").expect("a hook");
        assert!(hook.depth == folder.depth + 1 && hook.links.0 + hook.links.1 > 0);
        Page::update(&mut st, Msg::OpenGroup(folder.key.clone(), false), &snap, &env());
        let closed = rows(&State { list: Some(true), ..State::default() });
        assert!(closed.iter().any(|r| r.key == folder.key && !r.expanded) && !closed.iter().any(|r| r.key == hook.key), "not kept");
        Page::update(&mut st, Msg::ShowList(false), &snap, &env());
        Page::update(&mut st, Msg::Select(hook.key.clone()), &snap, &env());
        Page::update(&mut st, Msg::ShowList(true), &snap, &env());
        assert!(rows(&st).iter().any(|r| r.key == hook.key && r.selected), "the selected node is not shown");
        Page::update(&mut st, Msg::GroupList("kind".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert!(v.list_by_kind && v.list.iter().any(|r| r.folder && r.kind == "hook" && r.expanded));
        assert!(v.list_columns.name > 0.0 && v.list_columns.kind > 0.0);
        // The search leaves the rows that match, and the legend's filter holds here too.
        Page::update(&mut st, Msg::Search("protect".into()), &snap, &env());
        assert!(rows(&st).iter().all(|r| r.folder || r.key.contains("protect")));
        Page::update(&mut st, Msg::Search(String::new()), &snap, &env());
        Page::update(&mut st, Msg::ShowKind("hook".into(), false), &snap, &env());
        assert!(!rows(&st).iter().any(|r| r.kind == "hook"));
    }

    #[test]
    fn a_narrow_window_opens_the_list_until_the_user_chooses() {
        let _sb = Sandbox::new();
        let snap = Snapshot::empty();
        let mut st = State::default();
        let list = |st: &State| Page::build(&snap, st, &env()).list_mode;
        assert!(!list(&st));
        Page::update(&mut st, Msg::Narrow(true), &snap, &env());
        assert!(list(&st));
        Page::update(&mut st, Msg::ShowList(false), &snap, &env());
        assert!(!list(&st), "the graph is one click away");
        Page::update(&mut st, Msg::Narrow(false), &snap, &env());
        Page::update(&mut st, Msg::ShowList(true), &snap, &env());
        assert!(list(&st));
    }

    #[test]
    fn a_dragged_node_keeps_its_place_across_a_restart_until_reset() {
        let sb = Sandbox::new();
        let root = sb.repo("kit-fixture");
        let svc = SnapshotService::open(&root).unwrap();
        let snap = svc.current();
        let mut st = State::default();
        Page::update(&mut st, Msg::Moved { id: "human".into(), x: 2000.0, y: 1500.0 }, &snap, &env());
        let file = sb.home.join("layout").join(format!("{}.json", paths::root_id(&snap.root)));
        assert!(file.is_file(), "the position was not kept");
        // A new state, as after a restart, reads it back.
        let fresh = State::default();
        let v = Page::build(&snap, &fresh, &env());
        let h = v.scene.nodes.iter().find(|n| n.id == "human").unwrap();
        assert_eq!((h.x + h.w / 2.0, h.y + h.h / 2.0), (2000.0, 1500.0));
        let mut fresh = fresh;
        Page::update(&mut fresh, Msg::Arrange, &snap, &env());
        assert!(!file.exists());
        let v = Page::build(&snap, &fresh, &env());
        let h = v.scene.nodes.iter().find(|n| n.id == "human").unwrap();
        assert_ne!((h.x + h.w / 2.0, h.y + h.h / 2.0), (2000.0, 1500.0));
    }

    #[test]
    fn arrow_keys_walk_the_edges() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let svc = SnapshotService::open(&root).unwrap();
        let snap = svc.current();
        let mut st = State::default();
        Page::update(&mut st, Msg::Step(Dir::Right), &snap, &env());
        assert!(!st.selected.is_empty(), "a first arrow press selects a node");
        // One node stands over the other in the first column.
        st.selected = "gate:merge-request".into();
        Page::update(&mut st, Msg::Step(Dir::Down), &snap, &env());
        assert_eq!(st.selected, "human");
        Page::update(&mut st, Msg::Step(Dir::Up), &snap, &env());
        assert_eq!(st.selected, "gate:merge-request");
    }

    /// Every 1.x legend type, badge and mark has a preset to look at (slice A1 acceptance).
    #[test]
    fn presets_cover_every_kind_badge_and_mark() {
        let v = (Page::presets().iter().find(|(n, _)| *n == "badges").unwrap().1)();
        let kinds: BTreeSet<&str> = v.scene.nodes.iter().map(|n| n.kind.as_str()).collect();
        for k in LEGEND_ORDER {
            assert!(kinds.contains(k), "no {k} node in the badges preset");
        }
        assert!(kinds.contains("from-the-future"));
        let tones: BTreeSet<&str> = v.scene.nodes.iter().map(|n| n.tone.as_str()).collect();
        for t in [
            "event", "block", "off", "lib", "drift", "tiers", "tier:Direct", "tier:Standard", "tier:Guarded", "board:Active",
            "board:Blocked", "board:Pending", "board:Done", "board:Canceled",
        ] {
            assert!(tones.contains(t), "no badge of tone {t}");
        }
        let badges: BTreeSet<&str> = v.scene.nodes.iter().map(|n| n.badge.as_str()).collect();
        for b in ["PRE", "POST", "FAIL", "PERM", "PROMPT", "START", "END", "STOP", "SUB START", "SUB STOP", "COMPACT", "NOTIFY", "SOMETHINGNEW", "LIB", "OFF", "DRIFT", "TIERS"] {
            assert!(badges.contains(b), "no {b} badge");
        }
        assert!(v.scene.nodes.iter().any(|n| n.disabled && n.badge == "OFF" && n.kind == "rule"));
        for (name, f) in Page::presets() {
            let v = f();
            if !["loading", "empty", "error"].contains(name) {
                assert_eq!(v.status, Status::Normal, "{name}");
            }
        }
        let live = (Page::presets().iter().find(|(n, _)| *n == "live").unwrap().1)();
        assert_eq!(live.scene.live.len(), 3);
    }

    #[test]
    fn a_folded_kind_is_one_card_until_it_is_opened() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let snap = SnapshotService::open(&root).unwrap().current();
        let mut st = State::default();
        let all = Page::build(&snap, &st, &env());
        assert!(all.can_collapse && !all.can_expand);
        Page::update(&mut st, Msg::FoldAll(true), &snap, &env());
        let v = Page::build(&snap, &State::default(), &env());
        assert!(v.can_expand && !v.can_collapse, "a second fold would do nothing, so it is not offered");
        assert_eq!(v.shown_nodes, all.shown_nodes, "folding hides no node");
        assert_ne!(v.fit_key, all.fit_key);
        // One card per kind, with its count and colour; a kind with one node keeps that node.
        for l in v.legend.iter().filter(|l| l.shown) {
            let cards: Vec<_> = v.scene.nodes.iter().filter(|n| n.kind == l.kind).collect();
            assert_eq!(cards.len(), 1, "{}", l.kind);
            if l.count > 1 {
                assert_eq!((cards[0].badge.clone(), cards[0].label.clone()), (l.count.to_string(), l.label.clone()));
            }
        }
        assert!(v.scene.nodes.iter().any(|n| n.id == "human"));
        // A click on a card opens it and selects nothing.
        Page::update(&mut st, Msg::Select("cluster:agent".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert!(v.selected.is_empty() && v.scene.nodes.iter().any(|n| n.id == "agent:orchestrator"));
        assert!(v.scene.nodes.iter().any(|n| n.id == "cluster:hook"), "the other cards stay folded");
        // The search finds a node inside a card and marks the card; choosing it opens the card.
        Page::update(&mut st, Msg::Search("protect-secrets".into()), &snap, &env());
        let v = Page::build(&snap, &st, &env());
        assert_eq!(v.matches[0].id, "hook:protect-secrets");
        assert!(v.scene.nodes.iter().any(|n| n.id == "cluster:hook" && n.hit));
        Page::update(&mut st, Msg::Select("hook:protect-secrets".into()), &snap, &env());
        assert_eq!(Page::build(&snap, &st, &env()).selected, "hook:protect-secrets");
        Page::update(&mut st, Msg::FoldAll(false), &snap, &env());
        assert!(!Page::build(&snap, &st, &env()).can_expand);
    }

    #[test]
    fn the_line_style_is_saved_and_moves_nothing() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let snap = SnapshotService::open(&root).unwrap().current();
        let mut st = State::default();
        let before = Page::build(&snap, &st, &env());
        Page::update(&mut st, Msg::SetLines("elbow".into()), &snap, &env());
        let v = Page::build(&snap, &State::default(), &env());
        assert_eq!(v.lines, LineStyle::Elbow);
        assert_eq!((&v.scene.nodes, v.fit_key), (&before.scene.nodes, before.fit_key));
        assert_ne!(v.scene.buckets, before.scene.buckets);
    }

    #[test]
    fn each_arrangement_keeps_its_own_places_and_free_keeps_them_all() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let snap = SnapshotService::open(&root).unwrap().current();
        let mut st = State::default();
        let mut e = env();
        e.viewport = layout::Viewport { x: 0.0, y: 0.0, width: 2400.0, height: 1400.0, zoom: 1.0 };
        let place = |st: &State, id: &str| {
            let mut now = env();
            now.viewport = e.viewport;
            let v = Page::build(&snap, st, &now);
            let n = v.scene.nodes.iter().find(|n| n.id == id).unwrap_or_else(|| panic!("no {id}")).clone();
            (n.x, n.y)
        };
        let seen: Vec<(String, (f32, f32))> = Page::build(&snap, &st, &e).scene.nodes.iter().map(|n| (n.id.clone(), (n.x, n.y))).collect();
        // The first Free picture is the one that was on screen, spread rows included.
        Page::update(&mut st, Msg::SetArrangement("free".into()), &snap, &e);
        for (id, at) in &seen {
            let now = place(&st, id);
            assert!((now.0 - at.0).abs() < 0.2 && (now.1 - at.1).abs() < 0.2, "{id} moved from {at:?} to {now:?}");
        }
        let w = |id: &str| Page::build(&snap, &st, &e).scene.nodes.iter().find(|n| n.id == id).unwrap().w;
        let human = (-150.0 - w("human") / 2.0, 90.0 - 13.0);
        let mut e2 = env();
        e2.viewport = e.viewport;
        Page::update(&mut st, Msg::Moved { id: "human".into(), x: -150.0, y: 90.0 }, &snap, &e2);
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.2 && (a.1 - b.1).abs() < 0.2;
        assert!(near(place(&st, "human"), human));
        let (now, was) = (place(&st, "agent:orchestrator"), seen.iter().find(|s| s.0 == "agent:orchestrator").unwrap().1);
        assert!(near(now, was), "a drop moved another node: {was:?} to {now:?}");
        // Another arrangement does not know that place; coming back, it is still there.
        Page::update(&mut st, Msg::SetArrangement("mind-map".into()), &snap, &e2);
        assert!(!near(place(&st, "human"), human));
        Page::update(&mut st, Msg::SetArrangement("free".into()), &snap, &env());
        assert!(near(place(&State::default(), "human"), human));
        // Arrange again: the columns, and a new fit.
        let fit = Page::build(&snap, &st, &env()).fit_key;
        Page::update(&mut st, Msg::Arrange, &snap, &env());
        assert!(place(&st, "human").0 > 0.0);
        assert_ne!(Page::build(&snap, &st, &env()).fit_key, fit);
    }

    #[test]
    fn a_node_that_joins_a_free_picture_keeps_the_place_it_was_given() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let snap = SnapshotService::open(&root).unwrap().current();
        let mut st = State::default();
        Page::update(&mut st, Msg::Metrics(Metrics { cell: 7.0, ..Metrics::default() }), &snap, &env());
        Page::update(&mut st, Msg::SetArrangement("free".into()), &snap, &env());
        let scripts = |st: &State| -> Vec<(String, f32, f32)> {
            let v = Page::build(&snap, st, &env());
            v.scene.nodes.iter().filter(|n| n.kind == "script").map(|n| (n.id.clone(), n.x, n.y)).collect()
        };
        assert!(scripts(&st).is_empty());
        Page::update(&mut st, Msg::ShowKind("script".into(), true), &snap, &env());
        let given = scripts(&st);
        assert!(!given.is_empty());
        // What they were placed beside goes away: they stay.
        for kind in ["hook", "command", "rule", "agent"] {
            Page::update(&mut st, Msg::ShowKind(kind.into(), false), &snap, &env());
        }
        assert_eq!(scripts(&st), given);
    }

    #[test]
    fn a_mind_map_follows_the_selection_and_stays_when_it_is_cleared() {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let snap = SnapshotService::open(&root).unwrap().current();
        let mut st = State::default();
        Page::update(&mut st, Msg::SetArrangement("mind-map".into()), &snap, &env());
        let middle = |st: &State| {
            let v = Page::build(&snap, st, &env());
            let f = v.scene.frame.focus;
            v.scene.nodes.iter().find(|n| (n.x + n.w / 2.0 - f.0).abs() < 0.2 && (n.y + n.h / 2.0 - f.1).abs() < 0.2).map(|n| n.id.clone())
        };
        for id in ["agent:orchestrator", "human"] {
            Page::update(&mut st, Msg::Select(id.into()), &snap, &env());
            assert_eq!(middle(&st).as_deref(), Some(id));
        }
        Page::update(&mut st, Msg::Select(String::new()), &snap, &env());
        assert_eq!(middle(&st).as_deref(), Some("human"));
    }
}
