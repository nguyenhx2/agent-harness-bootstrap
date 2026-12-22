//! What the canvas draws, as plain data (ADR 0007, point 4): the nodes inside the viewport, the
//! edges batched into one path string per style, the labels of traced edges, and the live
//! overlay. Shared by the Harness and Maps pages; `hv-app` maps it to Slint without deciding
//! anything.

use super::{GraphInput, Layout, Viewport, trace, visible};
use std::collections::{BTreeMap, BTreeSet};

/// Screen pixels around the viewport whose nodes are kept in the model, so a pan shows nodes
/// before the next visible set arrives.
pub const VISIBLE_MARGIN: f32 = 240.0;

/// An edge label's size in layout units: per character, padding, height.
const LABEL_CHAR: f32 = 6.0;
const LABEL_PAD: f32 = 10.0;
const LABEL_H: f32 = 16.0;

/// The edge styles, in drawing order: one `Path` element each.
pub const STYLES: [&str; 4] = ["off", "base", "dim", "lit"];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneNode {
    pub id: String,
    pub label: String,
    /// The full name when `label` is elided, else "".
    pub full: String,
    pub kind: String,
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
    pub x: f32,
    pub y: f32,
    pub text: String,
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
    pub width: f32,
    pub height: f32,
    /// Nodes in the layout, and how many of them are in `nodes` (inside the viewport).
    pub total: usize,
}

/// The scene of `l` (the layout of `input`) with `selected` traced, `hits` marked and only the
/// nodes near the viewport listed. With nothing selected, the edges of the `hovered` node are lit
/// and nothing is dimmed: a look, not a choice.
pub fn scene(input: &GraphInput, l: &Layout, selected: &str, hovered: &str, hits: &BTreeSet<usize>, vp: &Viewport, live: &[LiveMark]) -> Scene {
    let t = if selected.is_empty() { Default::default() } else { trace(input, selected) };
    let traced = !t.is_empty();
    let hover = if traced || hovered.is_empty() { None } else { input.find(hovered) };
    let mut nodes = Vec::new();
    for i in visible(l, vp, VISIBLE_MARGIN) {
        let (Some(n), Some(b)) = (input.nodes.get(i), l.nodes.get(i)) else { continue };
        nodes.push(SceneNode {
            id: n.id.clone(),
            label: n.label.clone(),
            full: n.full.clone(),
            kind: n.kind.clone(),
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
            badge: n.badge.clone(),
            tone: n.tone.clone(),
            disabled: n.disabled,
            selected: n.id == selected,
            dim: traced && !t.nodes.contains(&i),
            lit: traced && t.nodes.contains(&i),
            hit: hits.contains(&i),
        });
    }
    let mut paths: BTreeMap<&str, String> = STYLES.iter().map(|s| (*s, String::new())).collect();
    let mut labels = Vec::new();
    for (j, (e, p)) in input.edges.iter().zip(&l.edges).enumerate() {
        if p.d.is_empty() {
            continue;
        }
        let style = if traced {
            if t.edges.contains(&j) { "lit" } else { "dim" }
        } else if hover.is_some_and(|h| e.from == h || e.to == h) {
            "lit"
        } else if e.off {
            "off"
        } else {
            "base"
        };
        if traced && style == "lit" && !e.kind.is_empty() {
            // Drawn at the zoom, so a clash in layout units is a clash on screen: a label that
            // would cover one already placed is dropped (1.x did the same).
            let w = e.kind.chars().count() as f32 * LABEL_CHAR + LABEL_PAD;
            let clash = labels.iter().any(|l: &EdgeLabel| {
                let lw = l.text.chars().count() as f32 * LABEL_CHAR + LABEL_PAD;
                (l.x - p.label_x).abs() < (lw + w) / 2.0 && (l.y - p.label_y).abs() < LABEL_H
            });
            if !clash {
                labels.push(EdgeLabel { x: p.label_x, y: p.label_y, text: e.kind.clone() });
            }
        }
        if let Some(s) = paths.get_mut(style) {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(&p.d);
        }
    }
    let buckets = STYLES
        .iter()
        .map(|s| Bucket { style: s.to_string(), d: paths.remove(s).unwrap_or_default() })
        .collect();
    let index: BTreeMap<&str, usize> = input.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let live = live
        .iter()
        .filter_map(|m| {
            let b = l.nodes.get(*index.get(m.id.as_str())?)?;
            Some(LiveMark { id: m.id.clone(), state: m.state.clone(), x: b.x, y: b.y, w: b.w, h: b.h })
        })
        .collect();
    Scene { nodes, buckets, labels, live, width: l.width, height: l.height, total: l.nodes.len() }
}
