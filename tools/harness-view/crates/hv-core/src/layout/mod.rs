//! Graph layout (ADR 0007): pure Rust, no Slint. Nodes with a kind and a measured size and edges
//! with a type go in; boxes and SVG path strings in logical pixels come out, for the Harness and
//! Maps pages to draw.
//!
//! Five arrangements (ADR 0011), all deterministic - the same input gives the same picture to the
//! last decimal, so screenshots and the golden coordinates in `tests/golden/layout/` are stable:
//!
//! - `Organized`: layered columns (the 1.x story: instruction files, rules, hooks and settings,
//!   skills, agents, the merge-request gate, the human, commands, scripts and modules, tasks),
//!   ordered inside a column by barycentre sweeps, long columns wrapped into lanes.
//! - `Hierarchical`: rows from the top down, every node above those it leads to.
//! - `MindMap`: one node in the middle, what it is linked to on both sides.
//! - `Graph`: a spring layout from a fixed seed and a fixed number of steps, then a pass that
//!   pushes overlapping boxes apart.
//! - `Free`: every node where the user left it.
//!
//! The lines between the boxes come in four styles (`LineStyle`), whatever the arrangement.
//!
//! Only `+ - * /` and `sqrt` touch a coordinate (never `sin`, `cos` or `atan2`, whose last bit
//! differs between C libraries), and every number is rounded to a tenth on the way out.

mod cluster;
mod flow;
mod force;
mod free;
mod line;
mod route;
mod scene;
mod tree;

pub use cluster::{CLUSTER_ABOVE, CLUSTER_PREFIX, Clustered, cluster};
pub use flow::MAX_ROWS;
pub use line::LineStyle;
pub use scene::{Bucket, Draw, EdgeLabel, Fan, LiveMark, MANY_LINES, STYLES, Scene, SceneNode, Span, VISIBLE_MARGIN, quiet, scene};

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
pub const NODE_PAD: f32 = 18.0;
/// The icon before the label and the gap after it.
pub const ICON_W: f32 = 18.0;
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
/// The border over and under an Organized picture: its rows use the height of the canvas.
pub const ROW_MARGIN: f32 = 6.0;
/// The fewest and the most rows of one lane, whatever the canvas.
pub const ROWS: (usize, usize) = (8, 40);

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
    /// What the line says when it is traced, in the UI language; "" says nothing.
    pub word: String,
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
    Organized,
    Hierarchical,
    MindMap,
    Graph,
    Free,
}

/// How a graph is laid out: the arrangement, the line style, and the node a mind map puts in the
/// middle ("" for the most linked one).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct How<'a> {
    pub arrangement: Arrangement,
    pub lines: LineStyle,
    pub centre: &'a str,
    /// Rows in one lane of an Organized column (`rows_for`); 0 while the canvas is not measured.
    pub rows: usize,
}

impl From<Arrangement> for How<'_> {
    fn from(arrangement: Arrangement) -> Self {
        How { arrangement, ..How::default() }
    }
}

impl Arrangement {
    pub const ALL: [Arrangement; 5] =
        [Arrangement::Organized, Arrangement::Hierarchical, Arrangement::MindMap, Arrangement::Graph, Arrangement::Free];

    /// The arrangement named `s`; the default for a name this version does not know.
    pub fn parse(s: &str) -> Arrangement {
        Arrangement::ALL.into_iter().find(|a| a.as_str() == s).unwrap_or_default()
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Arrangement::Organized => "organized",
            Arrangement::Hierarchical => "hierarchical",
            Arrangement::MindMap => "mind-map",
            Arrangement::Graph => "graph",
            Arrangement::Free => "free",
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

/// One edge: its SVG path (line and arrow head), the head the same line has at its start when an
/// edge runs the other way too, and the points on the two borders it joins.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EdgePath {
    pub d: String,
    pub back: String,
    pub start: (f32, f32),
    pub end: (f32, f32),
    /// The rectangle the line stays in: left, top, right, bottom.
    pub area: [f32; 4],
}

/// The result: `nodes[i]` is the box of `input.nodes[i]`, `edges[j]` the path of
/// `input.edges[j]`; `width` and `height` enclose everything, margin included.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub nodes: Vec<NodeBox>,
    pub edges: Vec<EdgePath>,
    pub width: f32,
    pub height: f32,
    /// The top-left corner of the picture: (0, 0), or further out once a node was dragged there.
    pub origin: (f32, f32),
    /// The point a view of a picture larger than its canvas opens on (`fit`): where the columns
    /// or the rows start, the middle of a mind map, the middle of the picture otherwise.
    pub focus: (f32, f32),
}

/// What `fit` needs to know of a layout: the rectangle it takes and the point it opens on.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub focus: (f32, f32),
}

impl Layout {
    pub fn frame(&self) -> Frame {
        Frame { x: self.origin.0, y: self.origin.1, w: self.width, h: self.height, focus: self.focus }
    }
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
    round1((text_width(&n.label, m) + ICON_W + NODE_PAD + badge).max(NODE_MIN_W))
}

/// `v` rounded to a tenth, the precision of every coordinate the layout gives out.
pub fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

/// Lay `input` out. `pinned` holds node centres the user dragged (by node id), which win over
/// the arrangement; edges are routed after them.
pub fn layout<'a>(input: &GraphInput, how: impl Into<How<'a>>, m: &Metrics, pinned: &BTreeMap<String, (f32, f32)>) -> Layout {
    let How { arrangement, lines, centre, rows } = how.into();
    if input.nodes.is_empty() {
        return Layout { width: 2.0 * MARGIN, height: 2.0 * MARGIN, ..Layout::default() };
    }
    let widths: Vec<f32> = input.nodes.iter().map(|n| node_width(n, m)).collect();
    // Centres from the arrangement, in f64 while computing.
    let mut middle = None;
    let mut centres = match arrangement {
        Arrangement::Organized => flow::place(input, &widths, m, rows),
        Arrangement::Hierarchical => tree::hierarchical(input, &widths, m),
        Arrangement::MindMap => {
            let (centres, at) = tree::mind_map(input, &widths, m, centre);
            middle = Some(at);
            centres
        }
        Arrangement::Graph => force::place(input, &widths, m),
        Arrangement::Free => free::place(input, &widths, m, pinned),
    };
    let top = if matches!(arrangement, Arrangement::Organized | Arrangement::Free) { ROW_MARGIN } else { MARGIN };
    // Normalise: the top-left box corner at (MARGIN, top).
    let h = m.node_height as f64;
    let min_x = centres.iter().zip(&widths).map(|(c, w)| c.0 - *w as f64 / 2.0).fold(f64::INFINITY, f64::min);
    let min_y = centres.iter().map(|c| c.1 - h / 2.0).fold(f64::INFINITY, f64::min);
    // Except a Free picture: that would shift every node when the first one is dragged.
    let keep = arrangement == Arrangement::Free && input.nodes.iter().any(|n| pinned.contains_key(&n.id));
    let (dx, dy) = if keep { (0.0, 0.0) } else { (MARGIN as f64 - min_x, top as f64 - min_y) };
    for c in centres.iter_mut().chain(middle.as_mut()) {
        c.0 += dx;
        c.1 += dy;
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
    let edges = route::route(input, &nodes, arrangement, lines);
    // The origin only ever moves out: (0, 0) unless a node lies beyond it.
    let out = |min: f32, margin: f32| round1((min - margin).min(0.0));
    let origin = (out(nodes.iter().map(|b| b.x).fold(f32::INFINITY, f32::min), MARGIN), out(nodes.iter().map(|b| b.y).fold(f32::INFINITY, f32::min), top));
    let width = nodes.iter().map(|b| b.x + b.w).fold(0.0, f32::max) + MARGIN - origin.0;
    let height = nodes.iter().map(|b| b.y + b.h).fold(0.0, f32::max) + top - origin.1;
    let focus = match (arrangement, middle) {
        (_, Some(at)) => (at.0 as f32, at.1 as f32),
        (Arrangement::Organized | Arrangement::Free, _) => origin,
        (Arrangement::Hierarchical, _) => (width / 2.0, 0.0),
        _ => (width / 2.0, height / 2.0),
    };
    Layout { nodes, edges, width: round1(width), height: round1(height), origin, focus }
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

/// Fit the layout in `frame` (layout units) to a canvas of `canvas_w` by
/// `canvas_h` (logical pixels). The zoom is the largest that shows the whole layout, capped at
/// [`FIT_MAX_ZOOM`] and never below the one that draws labels at [`LABEL_FLOOR_PX`]; below that
/// the picture overflows and the user pans. `zoom_y` says how far a canvas taller than an
/// Organized picture could spread its rows, up to [`MAX_SPREAD`] times the zoom. A picture that
/// fits is centred; one that does not opens on `focus` (`Layout::focus`), with no empty room past
/// an end of it. `None` until both sizes are known.
pub fn fit(frame: Frame, canvas_w: f32, canvas_h: f32) -> Option<Fit> {
    let (content_w, content_h) = (frame.w, frame.h);
    let ok = |v: f32| v.is_finite() && v > 0.0;
    if !(ok(content_w) && ok(content_h) && ok(canvas_w) && ok(canvas_h)) {
        return None;
    }
    let floor = LABEL_FLOOR_PX / NODE_FONT_PX;
    let zoom = (canvas_w / content_w).min(canvas_h / content_h).clamp(floor, FIT_MAX_ZOOM);
    let zoom_y = (canvas_h / content_h).clamp(zoom, zoom * MAX_SPREAD);
    let pan = |canvas: f32, content: f32, start: f32, at: f32| {
        let over = content * zoom - canvas;
        let inside = if over > 0.0 { (canvas / 2.0 - (at - start) * zoom).clamp(-over, 0.0) } else { -over / 2.0 };
        inside - start * zoom
    };
    let pan_x = pan(canvas_w, content_w, frame.x, frame.focus.0);
    let pan_y = pan(canvas_h, content_h, frame.y, frame.focus.1);
    Some(Fit { zoom, zoom_y, pan_x, pan_y })
}

/// What the canvas shows once it has fitted `frame` to the size of `vp`: `fit` as a viewport, the
/// way `ui/graph/canvas.slint` applies it (under headings the columns start at the top). The
/// worker builds a picture that will be fitted for this viewport, so the nodes and lines it sends
/// are the ones of the fitted view and the canvas has nothing to ask for (ADR 0016). `None` until
/// the canvas is measured.
///
/// `selected` is the box of the selected node, `[x, y, w, h]` with no width when there is none:
/// after a fit the canvas pans just enough to bring it on screen (`reveal` in `canvas.slint`), and
/// so does this. Without it a selection at the far end of a picture wider than the canvas got the
/// nodes of the other end.
pub fn fitted(frame: Frame, vp: &Viewport, headed: bool, selected: [f32; 4]) -> Option<Viewport> {
    let f = fit(frame, vp.width, vp.height)?;
    let (mut pan_x, mut pan_y) = (f.pan_x, if headed { f.pan_y.min(-frame.y * f.zoom) } else { f.pan_y });
    let [x, y, w, h] = selected;
    if w > 0.0 {
        // The edges the canvas keeps clear, in pixels: 8 at the sides, 6 above and below.
        let near = |pan: f32, from: f32, len: f32, room: f32, clear: f32| {
            let (before, after) = (pan + from * f.zoom - clear, pan + (from + len) * f.zoom + clear - room);
            if before < 0.0 {
                pan - before
            } else if after > 0.0 {
                pan - after.min(before)
            } else {
                pan
            }
        };
        pan_x = near(pan_x, x, w, vp.width, 8.0);
        pan_y = near(pan_y, y, h, vp.height, 6.0);
    }
    Some(Viewport { x: -pan_x / f.zoom, y: -pan_y / f.zoom, width: vp.width, height: vp.height, zoom: f.zoom })
}

/// How many rows of nodes the canvas of `vp` shows at the smallest zoom a fit picks: the length of
/// a lane, so a column wraps only when the screen ends. 0 while the canvas is not measured.
pub fn rows_for(vp: &Viewport, m: &Metrics) -> usize {
    if vp.height.is_nan() || vp.height <= 0.0 {
        return 0;
    }
    let room = vp.height as f64 / (LABEL_FLOOR_PX / NODE_FONT_PX) as f64 - 2.0 * ROW_MARGIN as f64 + flow::ROW_GAP;
    ((room / (m.node_height as f64 + flow::ROW_GAP) + 1e-6) as usize).clamp(ROWS.0, ROWS.1)
}

/// How far to spread the rows of the Flow layout `l` on the canvas of `vp` (1 when the canvas is
/// not measured or not taller than the fitted picture). Depends on the canvas size only, never on
/// pan or zoom, and comes in steps of 0.1 so a resize by a pixel does not lay the rows out again.
pub fn spread_for(l: &Layout, vp: &Viewport) -> f32 {
    match fit(l.frame(), vp.width, vp.height) {
        Some(f) => ((f.zoom_y / f.zoom * 10.0).floor() / 10.0).clamp(1.0, MAX_SPREAD),
        None => 1.0,
    }
}

/// The most a gap between two columns grows (`widen_for`).
pub const MAX_WIDEN: f32 = 140.0;
/// The most it shrinks, when that brings the whole picture or one more whole column on screen.
pub const MAX_SQUEEZE: f32 = 10.0;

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
/// instead of on halves of nodes. When a little less than the usual gaps shows the whole picture,
/// or one column more, they shrink instead (a value below 0). 0 when the picture fits or the canvas
/// is not measured.
pub fn widen_for(l: &Layout, vp: &Viewport) -> f32 {
    let Some(f) = fit(l.frame(), vp.width, vp.height) else { return 0.0 };
    let room = vp.width / f.zoom;
    if l.width <= room + 1.0 {
        return 0.0;
    }
    let cuts = breaks(l);
    let squeezed = |over: f32, gaps: f32| Some((-over / gaps).floor()).filter(|w| gaps > 0.0 && *w >= -MAX_SQUEEZE);
    if let Some(w) = squeezed(l.width - room, cuts.len() as f32) {
        return w;
    }
    let shown: Vec<f32> = cuts.iter().copied().filter(|b| *b <= room).collect();
    if let Some(w) = cuts.get(shown.len()).and_then(|next| squeezed(next - room, shown.len() as f32 + 0.5)) {
        return w;
    }
    match shown.last() {
        Some(b) => ((room - b) / (shown.len() as f32 - 0.5)).floor().clamp(0.0, MAX_WIDEN),
        None => 0.0,
    }
}

/// `l` with its rows `r` times as far apart, measured from the top margin, and every gap between
/// two columns `widen` wider: boxes keep their size, edges are routed again. Dragged positions are
/// part of `l`, so they spread with the rest.
pub fn spread(input: &GraphInput, l: &Layout, lines: LineStyle, r: f32, widen: f32) -> Layout {
    let cuts = breaks(l);
    let nodes: Vec<NodeBox> = l
        .nodes
        .iter()
        .map(|b| NodeBox {
            x: round1(b.x + widen * cuts.iter().filter(|c| **c < b.x).count() as f32),
            y: round1(ROW_MARGIN + (b.y - ROW_MARGIN) * r),
            ..*b
        })
        .collect();
    let edges = route::route(input, &nodes, Arrangement::Organized, lines);
    let height = nodes.iter().map(|b| b.y + b.h).fold(0.0, f32::max) + ROW_MARGIN;
    Layout { nodes, edges, width: round1(l.width + widen * cuts.len() as f32), height: round1(height), origin: l.origin, focus: l.focus }
}

/// `l` as the page draws it on the canvas of `vp`: an Organized picture with its rows spread and
/// its gaps widened for that canvas, any other as it is. With it, the spread and the widening.
pub fn drawn(input: &GraphInput, l: &Layout, how: How, vp: &Viewport) -> (Option<Layout>, f32, f32) {
    if how.arrangement != Arrangement::Organized {
        return (None, 1.0, 0.0);
    }
    let (r, widen) = (spread_for(l, vp), widen_for(l, vp));
    ((r > 1.0 || widen != 0.0).then(|| spread(input, l, how.lines, r, widen)), r, widen)
}

/// The layout-space centre y of a box of height `h` whose centre is at `y` in a layout spread by
/// `r`: where a node dropped on the spread picture belongs in the layout.
pub fn unspread_y(y: f32, h: f32, r: f32) -> f32 {
    ROW_MARGIN + (y - h / 2.0 - ROW_MARGIN) / r + h / 2.0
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
