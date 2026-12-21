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

/// The font as the page measured it (ADR 0007, point 3): the width of one Latin column and of
/// one wide (CJK) character at the node font, and the node height. The page measures two hidden
/// probe texts and sends these; tests use the defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Width of one display column of Latin text.
    pub cell: f32,
    /// Width of one wide character (display width 2).
    pub wide: f32,
    pub node_height: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Metrics { cell: 7.0, wide: 12.0, node_height: 28.0 }
    }
}

/// Horizontal padding inside a node, both sides together.
pub const NODE_PAD: f32 = 20.0;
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
pub const MARGIN: f32 = 40.0;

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

/// Width of `text` in display columns, wide characters counted by `m.wide`.
pub fn text_width(text: &str, m: &Metrics) -> f32 {
    let mut w = 0.0;
    for c in text.chars() {
        match c.width() {
            Some(2) => w += m.wide,
            Some(n) => w += m.cell * n as f32,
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

/// A traced selection: the node, its direct neighbours, and every edge between two of them, so
/// the picture also says how the neighbours relate to each other (as 1.x did).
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
        .filter(|(_, e)| nodes.contains(&e.from) && nodes.contains(&e.to))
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
