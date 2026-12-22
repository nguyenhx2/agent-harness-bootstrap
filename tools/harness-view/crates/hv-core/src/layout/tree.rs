// Adapted from ccsk (MIT), src/graph.rs.
//
//! The Hierarchical and Mind map arrangements (ADR 0011). Hierarchical: rows from the top down,
//! every node above those it leads to, a long row broken into lines. Mind map: one node in the
//! middle, what it is linked to on both sides, theirs further out. In both, nodes with no link to
//! the rest sit in rows underneath.

use super::flow::{layers, order_layers};
use super::{GraphInput, Metrics};
use std::collections::VecDeque;

type C = (f64, f64);

/// The widest line of a row, in layout units: about what a 1440 px window shows.
const LINE_W: f64 = 1240.0;
/// Between two nodes of a line, two lines of a row, two rows.
const NODE_GAP: f64 = 16.0;
const LINE_GAP: f64 = 12.0;
const ROW_GAP: f64 = 58.0;
/// Between a node of the mind map and what hangs off it, and between two of those.
const BRANCH_GAP: f64 = 60.0;
const STACK_GAP: f64 = 8.0;
/// End nodes of one branch stand in columns: at least this many in one before a second opens.
const LEAF_ROWS: usize = 10;

fn leaf_rows(count: usize) -> usize {
    ((4 * count) as f64).sqrt().ceil().max(LEAF_ROWS as f64) as usize
}

/// Every node of `ids` in centred lines no wider than `LINE_W`, from `y` down; the new bottom.
fn lines(ids: &[usize], widths: &[f32], h: f64, mut y: f64, out: &mut [C]) -> f64 {
    let mut at = 0;
    while at < ids.len() {
        let (mut end, mut w) = (at, -NODE_GAP);
        while end < ids.len() && (end == at || w + NODE_GAP + widths[ids[end]] as f64 <= LINE_W) {
            w += NODE_GAP + widths[ids[end]] as f64;
            end += 1;
        }
        let mut x = -w / 2.0;
        for &i in &ids[at..end] {
            out[i] = (x + widths[i] as f64 / 2.0, y + h / 2.0);
            x += widths[i] as f64 + NODE_GAP;
        }
        y += h + LINE_GAP;
        at = end;
    }
    y - LINE_GAP
}

/// Neighbours of every node in both directions, each once, in reading order.
fn links(input: &GraphInput) -> Vec<Vec<usize>> {
    let n = input.nodes.len();
    let mut out = vec![Vec::new(); n];
    for e in &input.edges {
        if e.from != e.to && e.from < n && e.to < n {
            out[e.from].push(e.to);
            out[e.to].push(e.from);
        }
    }
    for l in &mut out {
        l.sort_by(|&a, &b| reading(input, a, b));
        l.dedup();
    }
    out
}

/// The order nodes are listed in: by column, then as their kind sorts, then by id.
fn reading(input: &GraphInput, a: usize, b: usize) -> std::cmp::Ordering {
    let (p, q) = (&input.nodes[a], &input.nodes[b]);
    p.column.cmp(&q.column).then_with(|| p.order.cmp(&q.order)).then_with(|| p.id.cmp(&q.id))
}

pub fn hierarchical(input: &GraphInput, widths: &[f32], m: &Metrics) -> Vec<C> {
    let n = input.nodes.len();
    let h = m.node_height as f64;
    let mut layer = layers(input);
    // A node nothing leads to sits right above the first one it leads to, not at the very top.
    let mut first = vec![u32::MAX; n];
    let mut led = vec![false; n];
    let mut linked = vec![false; n];
    for e in input.edges.iter().filter(|e| e.from != e.to && e.from < n && e.to < n) {
        linked[e.from] = true;
        linked[e.to] = true;
        if layer[e.to] > layer[e.from] {
            first[e.from] = first[e.from].min(layer[e.to]);
            led[e.to] = true;
        }
    }
    for i in 0..n {
        if !led[i] && first[i] != u32::MAX {
            layer[i] = layer[i].max(first[i] - 1);
        }
    }
    let rows = layer.iter().copied().max().unwrap_or(0) as usize + 1;
    let mut order: Vec<Vec<usize>> = vec![Vec::new(); rows];
    let mut alone = Vec::new();
    for i in 0..n {
        if linked[i] { order[layer[i] as usize].push(i) } else { alone.push(i) }
    }
    order.retain(|r| !r.is_empty());
    for r in order.iter_mut().chain([&mut alone]) {
        r.sort_by(|&a, &b| reading(input, a, b));
    }
    order_layers(input, &mut order);
    let mut out = vec![(0.0, 0.0); n];
    let mut y = 0.0;
    for r in order.iter().chain([&alone]).filter(|r| !r.is_empty()) {
        y = lines(r, widths, h, y, &mut out) + ROW_GAP;
    }
    out
}

/// What hangs off one node on one side: branches one under the other, then the end nodes in a
/// grid.
#[derive(Default, Clone)]
struct Hung {
    branches: Vec<usize>,
    leaves: Vec<usize>,
}

struct Mind<'a> {
    widths: &'a [f32],
    h: f64,
    kids: Vec<Vec<usize>>,
    /// The size of each node with everything that hangs off it.
    size: Vec<C>,
}

impl Mind<'_> {
    /// The end nodes of `leaves` as columns, each with its width.
    fn grid<'l>(&self, leaves: &'l [usize]) -> Vec<(&'l [usize], f64)> {
        leaves.chunks(leaf_rows(leaves.len())).map(|c| (c, c.iter().map(|&i| self.widths[i] as f64).fold(0.0, f64::max))).collect()
    }

    fn hung(&self, ids: &[usize]) -> Hung {
        let (branches, leaves) = ids.iter().partition(|&&i| !self.kids[i].is_empty());
        Hung { branches, leaves }
    }

    fn measure(&self, s: &Hung) -> C {
        let grid = self.grid(&s.leaves);
        let gw = grid.iter().map(|g| g.1).sum::<f64>() + NODE_GAP * grid.len().saturating_sub(1) as f64;
        let gh = s.leaves.len().min(leaf_rows(s.leaves.len())) as f64 * (self.h + STACK_GAP);
        let w = s.branches.iter().map(|&i| self.size[i].0).fold(gw, f64::max);
        let tall = s.branches.iter().map(|&i| self.size[i].1 + STACK_GAP).sum::<f64>() + gh;
        (w, (tall - STACK_GAP).max(0.0))
    }

    /// Place `s` in the band whose middle is `cy`, from `edge` outwards (`d` 1 right, -1 left).
    fn put(&self, s: &Hung, edge: f64, cy: f64, d: f64, out: &mut [C], todo: &mut Vec<(usize, f64, f64, f64)>) {
        let mut y = cy - self.measure(s).1 / 2.0;
        for &i in &s.branches {
            todo.push((i, edge, y + self.size[i].1 / 2.0, d));
            y += self.size[i].1 + STACK_GAP;
        }
        let mut x = edge;
        for (col, w) in self.grid(&s.leaves) {
            for (k, &i) in col.iter().enumerate() {
                out[i] = (x + d * self.widths[i] as f64 / 2.0, y + k as f64 * (self.h + STACK_GAP) + self.h / 2.0);
            }
            x += d * (w + NODE_GAP);
        }
    }
}

/// The centres, and the point the picture is about: the middle node.
pub fn mind_map(input: &GraphInput, widths: &[f32], m: &Metrics, centre: &str) -> (Vec<C>, C) {
    let n = input.nodes.len();
    let near = links(input);
    let mut roots: Vec<usize> = (0..n).collect();
    // The asked node first, then the most linked of whatever is left.
    let asked = input.find(centre);
    roots.sort_by(|&a, &b| {
        (Some(b) == asked).cmp(&(Some(a) == asked)).then(near[b].len().cmp(&near[a].len())).then_with(|| reading(input, a, b))
    });
    let mut seen = vec![false; n];
    let mut t = Mind { widths, h: m.node_height as f64, kids: vec![Vec::new(); n], size: vec![(0.0, 0.0); n] };
    let mut trees: Vec<Vec<usize>> = Vec::new();
    for root in roots {
        if std::mem::replace(&mut seen[root], true) {
            continue;
        }
        let (mut order, mut queue) = (Vec::new(), VecDeque::from([root]));
        while let Some(u) = queue.pop_front() {
            order.push(u);
            for &v in &near[u] {
                if !std::mem::replace(&mut seen[v], true) {
                    t.kids[u].push(v);
                    queue.push_back(v);
                }
            }
        }
        for &i in order.iter().skip(1).rev() {
            let (w, tall) = t.measure(&t.hung(&t.kids[i]));
            let own = widths[i] as f64;
            t.size[i] = if w > 0.0 { (own + BRANCH_GAP + w, tall.max(t.h)) } else { (own, t.h) };
        }
        trees.push(order);
    }
    let mut out = vec![(0.0, 0.0); n];
    let mut bottom = 0.0f64;
    let mut single = Vec::new();
    for (k, order) in trees.iter().enumerate() {
        let root = order[0];
        if order.len() == 1 && k > 0 {
            single.push(root);
            continue;
        }
        // The largest branch first, each to the shorter side; then the end nodes, evenly.
        let all = t.hung(&t.kids[root]);
        let mut sides = [Hung::default(), Hung::default()];
        let mut big = all.branches;
        big.sort_by(|&a, &b| t.size[b].1.total_cmp(&t.size[a].1).then(a.cmp(&b)));
        for (list, leaf) in [(&big, false), (&all.leaves, true)] {
            for &i in list {
                let load = |s: &Hung| {
                    s.branches.iter().map(|&i| t.size[i].1 + STACK_GAP).sum::<f64>() + s.leaves.len() as f64 * (t.h + STACK_GAP) / 2.0
                };
                let s = usize::from(load(&sides[1]) < load(&sides[0]));
                if leaf { sides[s].leaves.push(i) } else { sides[s].branches.push(i) }
            }
        }
        let tall = t.measure(&sides[0]).1.max(t.measure(&sides[1]).1).max(t.h);
        let cy = if k == 0 { 0.0 } else { bottom + ROW_GAP + tall / 2.0 };
        out[root] = (0.0, cy);
        let mut todo = Vec::new();
        for (s, d) in sides.iter().zip([1.0, -1.0]) {
            t.put(s, d * (widths[root] as f64 / 2.0 + BRANCH_GAP), cy, d, &mut out, &mut todo);
        }
        while let Some((i, edge, y, d)) = todo.pop() {
            let w = widths[i] as f64;
            out[i] = (edge + d * w / 2.0, y);
            t.put(&t.hung(&t.kids[i]), edge + d * (w + BRANCH_GAP), y, d, &mut out, &mut todo);
        }
        bottom = cy + tall / 2.0;
    }
    single.sort_by(|&a, &b| reading(input, a, b));
    lines(&single, widths, t.h, bottom + ROW_GAP, &mut out);
    let middle = trees.first().map_or((0.0, 0.0), |o| out[o[0]]);
    (out, middle)
}
