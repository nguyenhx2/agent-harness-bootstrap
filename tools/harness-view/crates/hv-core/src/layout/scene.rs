//! What the canvas draws, as plain data (ADR 0007, point 4): the nodes inside the viewport, the
//! lines batched into one path string per style, the words of the traced links, and the live
//! overlay. Two nodes with several edges between them get one line, with a head at each end an
//! edge points to, so nothing is drawn twice and no word is lost under another. A node linked the same
//! way to every node of a column gets one line to that column's heading. Shared by the Harness and Maps pages; `hv-app` maps it to Slint without deciding
//! anything.

use super::route::{arrow, cubic};
use super::{Frame, InEdge, GraphInput, Layout, Metrics, NODE_FONT_PX, NodeBox, Viewport, text_width, trace, visible};
use std::collections::{BTreeMap, BTreeSet};

/// Screen pixels around the viewport whose nodes are kept in the model, so a pan shows nodes
/// before the next visible set arrives.
pub const VISIBLE_MARGIN: f32 = 240.0;
/// More edges than this are many for the software renderer, which draws a frame with them in a
/// quarter of a second (ADR 0016): there they wait while the graph moves
/// (`ui/graph/canvas.slint`, `still-lines`), and the graph rests without them until the user asks
/// for them. Until 2.2.0 every renderer rested such a graph.
pub const MANY_LINES: usize = 150;

/// Whether a graph of `edges` edges shows only the lines of the node pointed at or selected.
/// `all` is what the user chose, if they did. Until they do every line is drawn, whatever the
/// number: the scene holds only the lines that cross the canvas. The one exception is the
/// `software` renderer with many lines.
pub fn quiet(edges: usize, all: Option<bool>, software: bool) -> bool {
    !all.unwrap_or(!(software && edges > MANY_LINES))
}

/// A label on a line in layout units: its font (`ui/graph/canvas.slint`), its padding, the room of
/// the arrow glyph, its height, and the gap to the node it sits beside.
const LABEL_FONT_PX: f32 = 11.0;
const LABEL_PAD: f32 = 12.0;
const LABEL_WAY: f32 = 11.0;
pub const LABEL_H: f32 = 15.0;
const LABEL_GAP: f32 = 4.0;

/// The edge styles, in drawing order: one `Path` element each.
pub const STYLES: [&str; 4] = ["off", "base", "dim", "lit"];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneNode {
    pub id: String,
    pub label: String,
    /// The full name when `label` is elided, else "".
    pub full: String,
    pub kind: String,
    /// The kind whose icon it carries: a folded card has that of the nodes in it.
    pub icon: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub badge: String,
    pub tone: String,
    pub disabled: bool,
    pub selected: bool,
    /// A trace is shown and this node is not part of it.
    pub dim: bool,
    /// Part of the shown trace.
    pub lit: bool,
    /// Matches the search.
    pub hit: bool,
}

/// All edges of one style as one path.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bucket {
    pub style: String,
    pub d: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EdgeLabel {
    /// The middle of the label.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text: String,
    /// Where the edge runs, when the two nodes have edges both ways: "left", "right", "up", "down".
    pub way: &'static str,
}

/// What `scene` draws besides the layout: what is selected and pointed at, the search hits, the
/// part on screen, the live states and the font.
#[derive(Debug, Clone, Default)]
pub struct Draw<'a> {
    pub selected: &'a str,
    pub hovered: &'a str,
    pub hits: BTreeSet<usize>,
    pub viewport: Viewport,
    pub live: &'a [LiveMark],
    pub metrics: Metrics,
    /// The columns that have a heading; a line can end at one (`Fan`).
    pub columns: &'a [Span],
    /// Only the lines of the node pointed at or selected (`quiet`).
    pub quiet: bool,
}

/// A node's live state (ADR 0005): in from the activity tracker by id, out with its box.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LiveMark {
    pub id: String,
    /// "running", "waiting", "blocked" or "done".
    pub state: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub nodes: Vec<SceneNode>,
    /// Always the four `STYLES`, in that order, some possibly empty.
    pub buckets: Vec<Bucket>,
    pub labels: Vec<EdgeLabel>,
    pub live: Vec<LiveMark>,
    pub frame: Frame,
    /// Nodes in the layout, and how many of them are in `nodes` (inside the viewport).
    pub total: usize,
    /// The lines of the pointed or selected node that end at a heading.
    pub fans: Vec<Fan>,
    /// Lines drawn, of every style.
    pub lines: usize,
}

/// The part of the layout on screen with `VISIBLE_MARGIN` around it (left, top, right, bottom);
/// `None` while the canvas is not measured. A line outside it costs as much as one inside.
fn window(vp: &Viewport) -> Option<[f32; 4]> {
    let known = vp.width > 0.0 && vp.height > 0.0 && vp.zoom > 0.0 && vp.zoom.is_finite();
    let pad = VISIBLE_MARGIN / vp.zoom;
    known.then(|| [vp.x - pad, vp.y - pad, vp.x + vp.width / vp.zoom + pad, vp.y + vp.height / vp.zoom + pad])
}

/// The span of one column in layout units and the nodes in it (indices of `GraphInput::nodes`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Span {
    pub x: f32,
    pub w: f32,
    pub nodes: Vec<usize>,
}

/// The traced node has the same edges with every other node of a column: one line to its heading.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fan {
    /// The place of the column in `Draw::columns`.
    pub column: usize,
    /// How many nodes, and the words of the edges to them.
    pub count: usize,
    pub words: String,
    /// Edges run from the traced node to the column, and back.
    pub out: bool,
    pub back: bool,
}

/// A column of fewer nodes than this is no crowd: each keeps its line.
const FAN_FROM: usize = 3;
/// How far beside a column the line to its heading runs up.
const FAN_GAP: f32 = 10.0;

/// The fans of node `k`, and the edges they stand for.
fn fans(input: &GraphInput, columns: &[Span], k: usize) -> (Vec<Fan>, BTreeSet<usize>) {
    let (mut out, mut held) = (Vec::new(), BTreeSet::new());
    for (column, span) in columns.iter().enumerate() {
        let others: BTreeSet<usize> = span.nodes.iter().copied().filter(|&i| i != k).collect();
        if others.len() < FAN_FROM {
            continue;
        }
        // By direction and type, in the order of the first edge: the ends reached and the edges.
        let mut sorts: Vec<(bool, &InEdge, BTreeSet<usize>, Vec<usize>)> = Vec::new();
        for (j, e) in input.edges.iter().enumerate() {
            let (leaves, end) = if e.from == k { (true, e.to) } else if e.to == k { (false, e.from) } else { continue };
            if !others.contains(&end) {
                continue;
            }
            match sorts.iter_mut().find(|s| s.0 == leaves && s.1.kind == e.kind && s.1.word == e.word) {
                Some(s) => {
                    s.2.insert(end);
                    s.3.push(j);
                }
                None => sorts.push((leaves, e, BTreeSet::from([end]), vec![j])),
            }
        }
        sorts.retain(|s| s.2 == others);
        if sorts.is_empty() {
            continue;
        }
        let mut words: Vec<&str> = Vec::new();
        for s in &sorts {
            if !s.1.word.is_empty() && !words.contains(&s.1.word.as_str()) {
                words.push(&s.1.word);
            }
        }
        out.push(Fan { column, count: others.len(), words: words.join(", "), out: sorts.iter().any(|s| s.0), back: sorts.iter().any(|s| !s.0) });
        held.extend(sorts.into_iter().flat_map(|s| s.3));
    }
    (out, held)
}

/// The line from the box `b` up to the heading of `span`, beside the column so it hides no node.
fn fan_line(b: &NodeBox, span: &Span, fan: &Fan) -> String {
    let own = b.cx() > span.x && b.cx() < span.x + span.w;
    let (start, end) = if own || span.x + span.w < b.cx() {
        (if own { b.x + b.w } else { b.x }, span.x + span.w + FAN_GAP)
    } else {
        (b.x + b.w, span.x - FAN_GAP)
    };
    let s = (start as f64, b.cy() as f64);
    let e = (end as f64, 0.0);
    let reach = if start <= end { 24.0 } else { -24.0 };
    let mut d = String::new();
    cubic(&mut d, s, (s.0 + reach, s.1), (e.0, s.1.min(60.0)), e);
    if fan.out {
        arrow(&mut d, (e.0, 10.0), e);
    }
    if fan.back {
        arrow(&mut d, (s.0 + reach, s.1), s);
    }
    d
}

/// Every edge between the same two nodes: their places in `GraphInput::edges`.
struct Link {
    a: usize,
    b: usize,
    edges: Vec<usize>,
}

/// The links of `input` in the order of their first edge.
fn links(input: &GraphInput) -> Vec<Link> {
    let mut at: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut out: Vec<Link> = Vec::new();
    for (j, e) in input.edges.iter().enumerate() {
        let k = *at.entry((e.from.min(e.to), e.from.max(e.to))).or_insert_with(|| {
            out.push(Link { a: e.from, b: e.to, edges: Vec::new() });
            out.len() - 1
        });
        out[k].edges.push(j);
    }
    out
}

/// Labels placed one after the other, each clear of every node and of those before it.
struct Labels<'a> {
    boxes: &'a [NodeBox],
    metrics: &'a Metrics,
    placed: Vec<EdgeLabel>,
    /// No label goes above this: the headings of the columns stand there.
    top: f32,
    /// How far from its first spot a label is tried: along the way out of the node and across it,
    /// nearest first.
    tries: Vec<(f32, f32)>,
}

impl<'a> Labels<'a> {
    fn new(boxes: &'a [NodeBox], metrics: &'a Metrics, top: f32) -> Labels<'a> {
        let mut tries: Vec<(f32, f32)> =
            (0..=60).flat_map(|a| (-10..=10).map(move |c| (a as f32 * 5.0, c as f32 * 6.0))).collect();
        let cost = |t: &(f32, f32)| t.0 + 1.5 * t.1.abs();
        tries.sort_by(|p, q| cost(p).total_cmp(&cost(q)));
        Labels { boxes, metrics, placed: Vec::new(), top, tries }
    }

    fn free(&self, x: f32, y: f32, w: f32) -> bool {
        let clear = |cx: f32, cy: f32, ow: f32, oh: f32| (x - cx).abs() >= (w + ow) / 2.0 || (y - cy).abs() >= (LABEL_H + oh) / 2.0;
        self.boxes.iter().all(|b| clear(b.cx(), b.cy(), b.w, b.h)) && self.placed.iter().all(|l| clear(l.x, l.y, l.w, l.h))
    }

    /// Put `text` beside the node `at`, where a line meets its border at `port`. `into` says which
    /// way the edge runs there; `both` that the two nodes have edges the other way as well.
    fn put(&mut self, text: String, at: &NodeBox, port: (f32, f32), into: bool, both: bool) {
        if text.is_empty() {
            return;
        }
        // The way out of the node through that side.
        let (dx, dy) = (port.0 - at.cx(), port.1 - at.cy());
        let n = if dx.abs() / at.w >= dy.abs() / at.h { (if dx >= 0.0 { 1.0 } else { -1.0 }, 0.0) } else { (0.0, if dy >= 0.0 { 1.0 } else { -1.0 }) };
        let w = text_width(&text, self.metrics) * LABEL_FONT_PX / NODE_FONT_PX + LABEL_PAD + if both { LABEL_WAY } else { 0.0 };
        let out = LABEL_GAP + if n.0 != 0.0 { w / 2.0 } else { LABEL_H / 2.0 };
        // With edges both ways, the two labels share the line: one above it, one below.
        let side = if both && n.0 != 0.0 { if into { -LABEL_H / 2.0 } else { LABEL_H / 2.0 } } else { 0.0 };
        let (x0, y0) = (port.0 + n.0 * out, port.1 + n.1 * out + side);
        let spot = |(a, c): (f32, f32)| (x0 + n.0 * a + n.1 * c, y0 + n.1 * a + n.0 * c);
        let found = self.tries.iter().map(|t| spot(*t)).find(|&(x, y)| y - LABEL_H / 2.0 >= self.top && self.free(x, y, w));
        // Nothing near is free: straight on, a label's width at a time. The picture ends somewhere.
        let (x, y) = found.unwrap_or_else(|| {
            (1..).map(|k| spot((300.0 + k as f32 * w, 0.0))).find(|&(x, y)| self.free(x, y, w)).unwrap_or((x0, y0))
        });
        let way = match (both, n.0 * if into { -1.0 } else { 1.0 }, n.1 * if into { -1.0 } else { 1.0 }) {
            (false, ..) => "",
            (_, x, _) if x < 0.0 => "left",
            (_, x, _) if x > 0.0 => "right",
            (_, _, y) if y < 0.0 => "up",
            _ => "down",
        };
        self.placed.push(EdgeLabel { x, y, w, h: LABEL_H, text, way });
    }
}

/// The words of `edges` that run from `from`, each once.
fn words(input: &GraphInput, link: &Link, from: usize) -> String {
    let mut out: Vec<&str> = Vec::new();
    for e in link.edges.iter().map(|&j| &input.edges[j]).filter(|e| e.from == from) {
        if !e.word.is_empty() && !out.contains(&e.word.as_str()) {
            out.push(&e.word);
        }
    }
    out.join(", ")
}

/// The scene of `l` (the layout of `input`) with the selected node traced, the hits marked and only
/// the nodes near the viewport listed. With nothing selected, the lines of the node under the
/// pointer are lit and nothing is dimmed: a look, not a choice.
pub fn scene(input: &GraphInput, l: &Layout, d: &Draw) -> Scene {
    let t = if d.selected.is_empty() { Default::default() } else { trace(input, d.selected) };
    let traced = !t.is_empty();
    let at = input.find(if traced { d.selected } else { d.hovered });
    // The ends of the lit lines, so the eye finds them.
    let near = if traced { t.nodes.clone() } else { trace(input, d.hovered).nodes };
    let (fans, held) = at.map(|k| fans(input, d.columns, k)).unwrap_or_default();
    // The nodes of a fan with no line of their own are neither lit nor dimmed: the heading is.
    let crowd: BTreeSet<usize> = near
        .iter()
        .copied()
        .filter(|&i| Some(i) != at && !input.edges.iter().enumerate().any(|(j, e)| !held.contains(&j) && at.is_some_and(|k| (e.from, e.to) == (k, i) || (e.from, e.to) == (i, k))))
        .collect();
    let mut nodes = Vec::new();
    for i in visible(l, &d.viewport, VISIBLE_MARGIN) {
        let (Some(n), Some(b)) = (input.nodes.get(i), l.nodes.get(i)) else { continue };
        nodes.push(SceneNode {
            id: n.id.clone(),
            label: n.label.clone(),
            full: n.full.clone(),
            kind: n.kind.clone(),
            icon: if n.kind == "cluster" { n.group.clone() } else { n.kind.clone() },
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
            badge: n.badge.clone(),
            tone: n.tone.clone(),
            disabled: n.disabled,
            selected: n.id == d.selected,
            dim: traced && !t.nodes.contains(&i),
            lit: near.contains(&i) && !crowd.contains(&i),
            hit: d.hits.contains(&i),
        });
    }
    let mut paths: BTreeMap<&str, String> = STYLES.iter().map(|s| (*s, String::new())).collect();
    let mut labels = Labels::new(&l.nodes, &d.metrics, if d.columns.is_empty() { f32::NEG_INFINITY } else { l.origin.1 });
    let mut lines = 0;
    let shown = window(&d.viewport);
    for mut link in links(input) {
        // What a fan says is not said again.
        link.edges.retain(|j| !held.contains(j));
        let Some(&first) = link.edges.first() else { continue };
        (link.a, link.b) = (input.edges[first].from, input.edges[first].to);
        let p = &l.edges[first];
        if p.d.is_empty() {
            continue;
        }
        let touches = at.is_some_and(|k| link.a == k || link.b == k);
        let style = if touches {
            "lit"
        } else if traced {
            "dim"
        } else if link.edges.iter().all(|&j| input.edges[j].off) {
            "off"
        } else {
            "base"
        };
        let labelled = traced && touches;
        let seen = shown.is_none_or(|w| p.area[0] <= w[2] && p.area[2] >= w[0] && p.area[1] <= w[3] && p.area[3] >= w[1]);
        let returns = link.a != link.b && link.edges.iter().any(|&j| input.edges[j].from == link.b);
        if let Some(s) = paths.get_mut(style).filter(|_| seen && (touches || !d.quiet)) {
            lines += 1;
            for part in [Some(&p.d), returns.then_some(&p.back)].into_iter().flatten() {
                if !s.is_empty() {
                    s.push(' ');
                }
                s.push_str(part);
            }
        }
        if let (true, Some(k)) = (labelled, at) {
            let (other, port) = if link.a == k { (link.b, p.end) } else { (link.a, p.start) };
            let (into, out) = (words(input, &link, k), if other == k { String::new() } else { words(input, &link, other) });
            let both = !into.is_empty() && !out.is_empty();
            labels.put(into, &l.nodes[other], port, true, both);
            labels.put(out, &l.nodes[other], port, false, both);
        }
    }
    if let (Some(lit), Some(b)) = (paths.get_mut("lit"), at.and_then(|k| l.nodes.get(k))) {
        for fan in &fans {
            lines += 1;
            if !lit.is_empty() {
                lit.push(' ');
            }
            lit.push_str(&fan_line(b, &d.columns[fan.column], fan));
        }
    }
    let buckets = STYLES
        .iter()
        .map(|s| Bucket { style: s.to_string(), d: paths.remove(s).unwrap_or_default() })
        .collect();
    let index: BTreeMap<&str, usize> = input.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let live = d
        .live
        .iter()
        .filter_map(|m| {
            let b = l.nodes.get(*index.get(m.id.as_str())?)?;
            Some(LiveMark { id: m.id.clone(), state: m.state.clone(), x: b.x, y: b.y, w: b.w, h: b.h })
        })
        .collect();
    Scene { nodes, buckets, labels: labels.placed, live, frame: l.frame(), total: l.nodes.len(), lines, fans }
}
