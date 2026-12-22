//! Graph layout (ADR 0007): pure Rust, no Slint. Nodes with a kind and a measured size and edges
//! with a type go in; boxes and SVG path strings in logical pixels come out, for the Harness and
//! Maps pages to draw.
//!
//! Two arrangements, both deterministic - the same input gives the same picture to the last
//! decimal, so screenshots and the golden coordinates in `tests/golden/layout/` are stable:
//!
//! - `Flow`: layered columns (the 1.x story: instruction files, rules, hooks and settings,
//!   skills, agents, the merge-request gate, the human, commands, scripts and modules, tasks),
//!   ordered inside a column by barycentre sweeps, long columns wrapped into lanes.
//! - `Force`: a spring layout from a fixed seed and a fixed number of steps, then a pass that
//!   pushes overlapping boxes apart.
//!
//! Only `+ - * /` and `sqrt` touch a coordinate (never `sin`, `cos` or `atan2`, whose last bit
//! differs between C libraries), and every number is rounded to a tenth on the way out.

mod cluster;
mod flow;
mod force;
mod route;
mod scene;

pub use cluster::{CLUSTER_ABOVE, CLUSTER_PREFIX, Clustered, cluster};
pub use scene::{Bucket, EdgeLabel, LiveMark, STYLES, Scene, SceneNode, VISIBLE_MARGIN, scene};

use std::collections::{BTreeMap, BTreeSet};
use unicode_width::UnicodeWidthChar;

/// The part of the graph canvas on screen: `x`, `y` are the layout coordinates at the canvas's
/// top-left corner, `width` and `height` the canvas size in logical pixels, `zoom` the scale.
/// A width of zero means "not measured yet": everything counts as visible.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub zoom: f32,
}

/// The font as the page measured it (ADR 0007, point 3): the width of one Latin column, of one
/// capital letter, and of one wide (CJK) character at the node font, and the node height. The
/// page measures hidden probe texts and sends these; tests use the defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Width of one display column of Latin text other than capitals.
    pub cell: f32,
    /// Width of one capital letter (A to Z), wider than the rest: `CLAUDE.md` needs it.
    pub upper: f32,
    /// Width of one wide character (display width 2).
    pub wide: f32,
    pub node_height: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Metrics { cell: 7.0, upper: 7.0, wide: 12.0, node_height: 26.0 }
    }
}

/// Horizontal padding inside a node, both sides together, and 2 px for rounding.
pub const NODE_PAD: f32 = 22.0;
/// Room a badge takes besides its text: its own padding and the gap before it.
pub const BADGE_PAD: f32 = 14.0;
/// A badge is drawn at a smaller size than the label.
pub const BADGE_SCALE: f32 = 0.85;
/// The narrowest node.
pub const NODE_MIN_W: f32 = 60.0;
/// The longest label a node shows, in display columns; a longer one is elided and the full name
/// goes in the tooltip.
pub const LABEL_MAX_COLS: usize = 34;
/// The empty border around a layout.
pub const MARGIN: f32 = 20.0;

/// A node as the layout sees it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InNode {
    pub id: String,
    /// The kind, for colour and for the legend ("agent", "module", "cluster", ...).
    pub kind: String,
    /// The text on the node, already elided to `LABEL_MAX_COLS` (see `fit_label`).
    pub label: String,
    /// The badge text, or "" for none; it is part of the node's width.
    pub badge: String,
    /// The Flow column. `None` for every node of a graph means: derive layers from the edges.
    pub column: Option<u32>,
    /// Sort key inside a column, before the barycentre sweeps.
    pub order: String,
    /// True when the column order is meaningful as given (a task board by status) and the
    /// sweeps must not change it.
    pub fixed_order: bool,
    /// The cluster this node folds into when the graph is large (a top-level folder).
    pub group: String,
    /// The full name for the tooltip when `label` was elided, else "".
    pub full: String,
    /// How the badge is coloured (the page maps it to colours): "event", "block", "off", ...
    pub tone: String,
    /// Switched off: drawn greyed with the label struck through and an "off" badge.
    pub disabled: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct InEdge {
    pub from: usize,
    pub to: usize,
    pub kind: String,
    /// An end is disabled: drawn in the muted style.
    pub off: bool,
}

/// What `layout` reads.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphInput {
    pub nodes: Vec<InNode>,
    pub edges: Vec<InEdge>,
}

impl GraphInput {
    /// Index of the node `id`.
    pub fn find(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Arrangement {
    #[default]
    Flow,
    Force,
}

impl Arrangement {
    pub fn parse(s: &str) -> Arrangement {
        if s == "force" { Arrangement::Force } else { Arrangement::Flow }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Arrangement::Flow => "flow",
            Arrangement::Force => "force",
        }
    }
}

/// A node's box: top-left corner and size, in layout coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NodeBox {
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// One edge: its SVG path (line and arrow head) and the point its label sits on.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgePath {
    pub d: String,
    pub label_x: f32,
    pub label_y: f32,
}

/// The result: `nodes[i]` is the box of `input.nodes[i]`, `edges[j]` the path of
/// `input.edges[j]`; `width` and `height` enclose everything, margin included.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub nodes: Vec<NodeBox>,
    pub edges: Vec<EdgePath>,
    pub width: f32,
    pub height: f32,
}

/// The letters whose width is far from the measured average, as a share of it: a name full of `m`
/// (`merge-manager`) must not be cut, one full of `i` must not carry an empty tail.
fn letter_scale(c: char) -> f32 {
    match c {
        'm' => 1.6,
        'w' => 1.35,
        'i' | 'j' | 'l' | '.' => 0.6,
        'f' | 'r' | 't' => 0.8,
        _ => 1.0,
    }
}

/// Width of `text` in display columns, wide characters counted by `m.wide`.
pub fn text_width(text: &str, m: &Metrics) -> f32 {
    let mut w = 0.0;
    for c in text.chars() {
        match c.width() {
            Some(2) => w += m.wide,
            Some(_) if c.is_ascii_uppercase() => w += m.upper,
            Some(n) => w += m.cell * letter_scale(c) * n as f32,
            None => {}
        }
    }
    w
}

/// `label` cut to `max` display columns with an ellipsis, and whether it was cut.
pub fn fit_label(label: &str, max: usize) -> (String, bool) {
    let cols: usize = label.chars().map(|c| c.width().unwrap_or(0)).sum();
    if cols <= max {
        return (label.to_string(), false);
    }
    let mut out = String::new();
    let mut used = 0;
    for c in label.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > max.saturating_sub(1) {
            break;
        }
        used += w;
        out.push(c);
    }
    out.push('\u{2026}');
    (out, true)
}

/// The width of a node with this label and badge.
pub fn node_width(n: &InNode, m: &Metrics) -> f32 {
    let badge = if n.badge.is_empty() { 0.0 } else { text_width(&n.badge, m) * BADGE_SCALE + BADGE_PAD };
    round1((text_width(&n.label, m) + NODE_PAD + badge).max(NODE_MIN_W))
}

/// `v` rounded to a tenth, the precision of every coordinate the layout gives out.
pub fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

/// Lay `input` out. `pinned` holds node centres the user dragged (by node id), which win over
/// the arrangement; edges are routed after them.
pub fn layout(input: &GraphInput, arrangement: Arrangement, m: &Metrics, pinned: &BTreeMap<String, (f32, f32)>) -> Layout {
    if input.nodes.is_empty() {
        return Layout { width: 2.0 * MARGIN, height: 2.0 * MARGIN, ..Layout::default() };
    }
    let widths: Vec<f32> = input.nodes.iter().map(|n| node_width(n, m)).collect();
    // Centres from the arrangement, in f64 while computing.
    let mut centres = match arrangement {
        Arrangement::Flow => flow::place(input, &widths, m),
        Arrangement::Force => force::place(input, &widths, m),
    };
    // Normalise: the top-left box corner at (MARGIN, MARGIN).
    let h = m.node_height as f64;
    let min_x = centres.iter().zip(&widths).map(|(c, w)| c.0 - *w as f64 / 2.0).fold(f64::INFINITY, f64::min);
    let min_y = centres.iter().map(|c| c.1 - h / 2.0).fold(f64::INFINITY, f64::min);
    for c in centres.iter_mut() {
        c.0 += MARGIN as f64 - min_x;
        c.1 += MARGIN as f64 - min_y;
    }
    for (i, n) in input.nodes.iter().enumerate() {
        if let Some(&(x, y)) = pinned.get(&n.id) {
            if x.is_finite() && y.is_finite() {
                centres[i] = (x as f64, y as f64);
            }
        }
    }
    let nodes: Vec<NodeBox> = centres
        .iter()
        .zip(&widths)
        .map(|(c, w)| NodeBox {
            x: round1((c.0 - *w as f64 / 2.0) as f32),
            y: round1((c.1 - h / 2.0) as f32),
            w: *w,
            h: m.node_height,
        })
        .collect();
    let edges = route::route(input, &nodes, arrangement);
    let width = nodes.iter().map(|b| b.x + b.w).fold(0.0, f32::max) + MARGIN;
    let height = nodes.iter().map(|b| b.y + b.h).fold(0.0, f32::max) + MARGIN;
    Layout { nodes, edges, width: round1(width), height: round1(height) }
}

/// The node label's font size at zoom 1, in logical pixels (`ui/graph/node.slint`).
pub const NODE_FONT_PX: f32 = 12.0;
/// The smallest a node label may be drawn at a fitted zoom; a fit that would go below keeps this
/// size and leaves the rest of the picture to a pan.
pub const LABEL_FLOOR_PX: f32 = 11.0;
/// The largest zoom a fit picks, so a handful of nodes does not fill the canvas with giant boxes.
pub const FIT_MAX_ZOOM: f32 = 1.6;
/// How far a Flow picture's rows may be spread apart to use a canvas taller than the picture.
/// Node boxes and text keep their size; only the gaps between rows grow (`spread`).
pub const MAX_SPREAD: f32 = 2.0;

/// The view transform that fits a layout to a canvas: `zoom` scales the layout, `pan_x` and
/// `pan_y` put its origin on the canvas, in logical pixels. `zoom_y` (at least `zoom`) is the
/// vertical scale the rows would need to fill the canvas height; `spread_for` turns it into a
/// spread of the layout itself, so the canvas only ever draws at one scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub zoom: f32,
    pub zoom_y: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

/// Fit a layout of `content_w` by `content_h` (layout units) to a canvas of `canvas_w` by
/// `canvas_h` (logical pixels). The zoom is the largest that shows the whole layout, capped at
/// [`FIT_MAX_ZOOM`] and never below the one that draws labels at [`LABEL_FLOOR_PX`]; below that
/// the picture overflows and the user pans. With `flow` (rows short and wide, read from the
/// left), `zoom_y` says how far a canvas taller than the picture could spread the rows, up to
/// [`MAX_SPREAD`] times the zoom, and a picture too wide starts at its left edge, where the flow
/// starts. Everything else is centred, overflowing or not. `None` until both sizes are known.
pub fn fit(content_w: f32, content_h: f32, canvas_w: f32, canvas_h: f32, flow: bool) -> Option<Fit> {
    let ok = |v: f32| v.is_finite() && v > 0.0;
    if !(ok(content_w) && ok(content_h) && ok(canvas_w) && ok(canvas_h)) {
        return None;
    }
    let floor = LABEL_FLOOR_PX / NODE_FONT_PX;
    let zoom = (canvas_w / content_w).min(canvas_h / content_h).clamp(floor, FIT_MAX_ZOOM);
    let zoom_y = if flow { (canvas_h / content_h).clamp(zoom, zoom * MAX_SPREAD) } else { zoom };
    let used_w = content_w * zoom;
    let pan_x = if flow && used_w > canvas_w { 0.0 } else { (canvas_w - used_w) / 2.0 };
    // Too tall, it starts at its top: centred, it would lose rows at both ends.
    let used_h = content_h * zoom;
    let pan_y = if flow && used_h > canvas_h { 0.0 } else { (canvas_h - used_h) / 2.0 };
    Some(Fit { zoom, zoom_y, pan_x, pan_y })
}

/// How far to spread the rows of the Flow layout `l` on the canvas of `vp` (1 when the canvas is
/// not measured or not taller than the fitted picture). Depends on the canvas size only, never on
/// pan or zoom, and comes in steps of 0.1 so a resize by a pixel does not lay the rows out again.
pub fn spread_for(l: &Layout, vp: &Viewport) -> f32 {
    match fit(l.width, l.height, vp.width, vp.height, true) {
        Some(f) => ((f.zoom_y / f.zoom * 10.0).floor() / 10.0).clamp(1.0, MAX_SPREAD),
        None => 1.0,
    }
}

/// The most a gap between two columns grows (`widen_for`).
pub const MAX_WIDEN: f32 = 140.0;

/// The middle of every empty vertical strip between the boxes of `l`, left to right: where the
/// picture can be cut without cutting a node.
pub fn breaks(l: &Layout) -> Vec<f32> {
    let mut spans: Vec<(f32, f32)> = l.nodes.iter().map(|b| (b.x, b.x + b.w)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut end = f32::NEG_INFINITY;
    for (a, b) in spans {
        if end.is_finite() && a - end > 1.0 {
            out.push((a + end) / 2.0);
        }
        end = end.max(b);
    }
    out
}

/// How much wider the gaps between the columns of the Flow layout `l` become on the canvas of
/// `vp`. A picture too wide for the canvas at a readable zoom starts at its left edge; the gaps
/// grow just enough for the canvas to end between two columns, so it opens on whole columns
/// instead of on halves of nodes. 0 when the picture fits or the canvas is not measured.
pub fn widen_for(l: &Layout, vp: &Viewport) -> f32 {
    let Some(f) = fit(l.width, l.height, vp.width, vp.height, true) else { return 0.0 };
    let room = vp.width / f.zoom;
    if l.width <= room + 1.0 {
        return 0.0;
    }
    let shown: Vec<f32> = breaks(l).into_iter().filter(|b| *b <= room).collect();
    match shown.last() {
        Some(b) => ((room - b) / (shown.len() as f32 - 0.5)).floor().clamp(0.0, MAX_WIDEN),
        None => 0.0,
    }
}

/// `l` with its rows `r` times as far apart, measured from the top margin, and every gap between
/// two columns `widen` wider: boxes keep their size, edges are routed again. Dragged positions are
/// part of `l`, so they spread with the rest.
pub fn spread(input: &GraphInput, l: &Layout, arrangement: Arrangement, r: f32, widen: f32) -> Layout {
    let cuts = breaks(l);
    let nodes: Vec<NodeBox> = l
        .nodes
        .iter()
        .map(|b| NodeBox {
            x: round1(b.x + widen * cuts.iter().filter(|c| **c < b.x).count() as f32),
            y: round1(MARGIN + (b.y - MARGIN) * r),
            ..*b
        })
        .collect();
    let edges = route::route(input, &nodes, arrangement);
    let height = nodes.iter().map(|b| b.y + b.h).fold(0.0, f32::max) + MARGIN;
    Layout { nodes, edges, width: round1(l.width + widen * cuts.len() as f32), height: round1(height) }
}

/// The layout-space centre y of a box of height `h` whose centre is at `y` in a layout spread by
/// `r`: where a node dropped on the spread picture belongs in the layout.
pub fn unspread_y(y: f32, h: f32, r: f32) -> f32 {
    MARGIN + (y - h / 2.0 - MARGIN) / r + h / 2.0
}

/// The layout-space x of a point at `x` in `l` widened by `widen`: `unspread_y` for the columns.
pub fn unspread_x(x: f32, l: &Layout, widen: f32) -> f32 {
    let left = breaks(l).iter().enumerate().filter(|(i, c)| **c + widen * (*i as f32 + 0.5) < x).count();
    x - widen * left as f32
}

/// The nodes whose box meets the viewport widened by `margin` screen pixels on every side, in
/// index order. Everything when the viewport has not been measured.
pub fn visible(l: &Layout, vp: &Viewport, margin: f32) -> Vec<usize> {
    if vp.width <= 0.0 || vp.height <= 0.0 || vp.zoom <= 0.0 || !vp.zoom.is_finite() {
        return (0..l.nodes.len()).collect();
    }
    let pad = margin / vp.zoom;
    let (x0, y0) = (vp.x - pad, vp.y - pad);
    let (x1, y1) = (vp.x + vp.width / vp.zoom + pad, vp.y + vp.height / vp.zoom + pad);
    l.nodes
        .iter()
        .enumerate()
        .filter(|(_, b)| b.x + b.w >= x0 && b.x <= x1 && b.y + b.h >= y0 && b.y <= y1)
        .map(|(i, _)| i)
        .collect()
}

/// A traced selection: the node, its direct neighbours, and the edges that touch the node. Edges
/// between two neighbours stay faint: around a hub they are most of the graph.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trace {
    pub nodes: BTreeSet<usize>,
    pub edges: BTreeSet<usize>,
}

impl Trace {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// The trace of node `id`; empty when there is no such node.
pub fn trace(input: &GraphInput, id: &str) -> Trace {
    let Some(at) = input.find(id) else { return Trace::default() };
    let mut nodes = BTreeSet::from([at]);
    for e in &input.edges {
        if e.from == at {
            nodes.insert(e.to);
        } else if e.to == at {
            nodes.insert(e.from);
        }
    }
    let edges = input
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.from == at || e.to == at)
        .map(|(i, _)| i)
        .collect();
    Trace { nodes, edges }
}

/// A direction for keyboard moves along edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub fn parse(s: &str) -> Option<Dir> {
        match s {
            "left" => Some(Dir::Left),
            "right" => Some(Dir::Right),
            "up" => Some(Dir::Up),
            "down" => Some(Dir::Down),
            _ => None,
        }
    }
}

/// From node `from`, the neighbour (along an edge, either direction) that lies most nearly in
/// direction `dir`: the nearest one inside the 90-degree cone of that direction. `None` when no
/// neighbour lies that way.
pub fn step(input: &GraphInput, l: &Layout, from: usize, dir: Dir) -> Option<usize> {
    let a = l.nodes.get(from)?;
    let mut best: Option<(f32, usize)> = None;
    for e in &input.edges {
        let other = if e.from == from {
            e.to
        } else if e.to == from {
            e.from
        } else {
            continue;
        };
        if other == from {
            continue;
        }
        let Some(b) = l.nodes.get(other) else { continue };
        let (dx, dy) = (b.cx() - a.cx(), b.cy() - a.cy());
        let (along, across) = match dir {
            Dir::Right => (dx, dy),
            Dir::Left => (-dx, dy),
            Dir::Down => (dy, dx),
            Dir::Up => (-dy, dx),
        };
        if along <= 0.0 || across.abs() > along {
            continue;
        }
        let d = along * along + across * across;
        if best.is_none_or(|(bd, bi)| d < bd || (d == bd && other < bi)) {
            best = Some((d, other));
        }
    }
    best.map(|(_, i)| i)
}

/// A small deterministic random source (splitmix64), for the Force arrangement's start.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// In [0, 1).
    pub(crate) fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// FNV-1a of a string: a seed per node id, so adding a node does not move every other one.
pub(crate) fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests;
