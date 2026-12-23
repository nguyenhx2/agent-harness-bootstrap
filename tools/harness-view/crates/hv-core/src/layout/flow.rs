//! The Flow arrangement: layered columns, ordered inside each column by barycentre sweeps, a
//! column longer than a lane wrapped into side-by-side lanes. Columns are placed by the width
//! they actually need, so a column of wide boxes never lands on its neighbour (the 1.x lesson).

use super::{GraphInput, Metrics};
use std::collections::BTreeMap;

/// Rows in one lane before a column wraps, while the canvas is not measured.
pub const MAX_ROWS: usize = 18;
/// Vertical gap between two nodes of a lane.
pub const ROW_GAP: f64 = 4.0;
/// Space between the lanes of one column.
pub const LANE_GAP: f64 = 18.0;
/// Space between two columns: room for the edges to bend.
pub const COLUMN_GAP: f64 = 40.0;
/// Barycentre sweeps (each one left to right, then right to left).
const SWEEPS: usize = 4;

/// The centre of every node, at most `rows` of them in one lane (0: `MAX_ROWS`). Columns that are
/// given have a heading each, so all their lanes start at the top under it; derived layers have
/// none and are centred on each other.
pub fn place(input: &GraphInput, widths: &[f32], m: &Metrics, rows: usize) -> Vec<(f64, f64)> {
    let rows = if rows == 0 { MAX_ROWS } else { rows };
    let titled = input.nodes.iter().any(|x| x.column.is_some());
    let n = input.nodes.len();
    let column = columns(input);
    // Columns in ascending order, each with its nodes in starting order.
    let mut cols: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, c) in column.iter().enumerate() {
        cols.entry(*c).or_default().push(i);
    }
    for list in cols.values_mut() {
        list.sort_by(|&a, &b| {
            let (na, nb) = (&input.nodes[a], &input.nodes[b]);
            na.order.cmp(&nb.order).then_with(|| na.id.cmp(&nb.id))
        });
    }
    let keys: Vec<u32> = cols.keys().copied().collect();
    let mut order: Vec<Vec<usize>> = keys.iter().map(|k| cols[k].clone()).collect();

    order_layers(input, &mut order);

    // Lanes and coordinates.
    let h = m.node_height as f64;
    let pitch = h + ROW_GAP;
    let lanes_of = |len: usize| len.div_ceil(rows).max(1);
    let tallest = order
        .iter()
        .map(|l| {
            let lanes = lanes_of(l.len());
            l.len().div_ceil(lanes)
        })
        .max()
        .unwrap_or(1);
    let full = tallest as f64 * pitch;
    let mut centres = vec![(0.0f64, 0.0f64); n];
    let mut cursor = 0.0f64;
    for list in &order {
        let lanes = lanes_of(list.len());
        // A heading reads down: fill the first lane, then the next.
        let per = if titled { rows } else { list.len().div_ceil(lanes) };
        let w_max = list.iter().map(|&i| widths[i] as f64).fold(0.0, f64::max);
        let lane_w = w_max + LANE_GAP;
        for (k, &i) in list.iter().enumerate() {
            let lane = k / per;
            let row = k % per;
            let in_lane = per.min(list.len() - lane * per);
            let top = if titled { 0.0 } else { (full - in_lane as f64 * pitch) / 2.0 };
            let cx = cursor + lane as f64 * lane_w + w_max / 2.0;
            let cy = top + row as f64 * pitch + h / 2.0;
            centres[i] = (cx, cy);
        }
        cursor += lanes as f64 * lane_w - LANE_GAP + COLUMN_GAP;
    }
    centres
}

/// Order every layer of `order` by the mean place of its neighbours in the layers beside it, in
/// sweeps both ways, so fewer lines cross.
pub(super) fn order_layers(input: &GraphInput, order: &mut [Vec<usize>]) {
    let n = input.nodes.len();
    // Neighbours of each node, both directions, each pair once.
    let mut nbrs: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &input.edges {
        if e.from != e.to && e.from < n && e.to < n {
            nbrs[e.from].push(e.to);
            nbrs[e.to].push(e.from);
        }
    }
    let col_of: Vec<usize> = {
        let mut v = vec![0; n];
        for (ci, list) in order.iter().enumerate() {
            for &i in list {
                v[i] = ci;
            }
        }
        v
    };
    // Position of every node inside its column, as a fraction 0..1.
    let mut pos = vec![0.0f64; n];
    let refresh = |order: &[Vec<usize>], pos: &mut Vec<f64>| {
        for list in order {
            let len = list.len();
            for (r, &i) in list.iter().enumerate() {
                pos[i] = if len > 1 { r as f64 / (len - 1) as f64 } else { 0.5 };
            }
        }
    };
    refresh(order, &mut pos);
    for sweep in 0..SWEEPS * 2 {
        let forward = sweep % 2 == 0;
        let seq: Vec<usize> = if forward { (0..order.len()).collect() } else { (0..order.len()).rev().collect() };
        for ci in seq {
            let list = &order[ci];
            if list.len() < 2 || list.iter().all(|&i| input.nodes[i].fixed_order) {
                continue;
            }
            let mut keyed: Vec<(f64, usize, usize)> = list
                .iter()
                .enumerate()
                .map(|(r, &i)| {
                    let mut sum = 0.0;
                    let mut cnt = 0usize;
                    for &j in &nbrs[i] {
                        let cj = col_of[j];
                        if (forward && cj < ci) || (!forward && cj > ci) {
                            sum += pos[j];
                            cnt += 1;
                        }
                    }
                    let bary = if cnt > 0 { sum / cnt as f64 } else { pos[i] };
                    (bary, r, i)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            order[ci] = keyed.into_iter().map(|k| k.2).collect();
            let len = order[ci].len();
            for (r, &i) in order[ci].iter().enumerate() {
                pos[i] = if len > 1 { r as f64 / (len - 1) as f64 } else { 0.5 };
            }
        }
    }
}

/// The column of every node: as given, or, when no node has one, its layer by the longest path
/// from a source over the edges with cycles broken (a depth-first search in index order drops
/// the back edges).
fn columns(input: &GraphInput) -> Vec<u32> {
    if input.nodes.iter().any(|x| x.column.is_some()) {
        return input.nodes.iter().map(|x| x.column.unwrap_or(u32::MAX / 2)).collect();
    }
    layers(input)
}

/// The layer of every node by the longest path from a source, whatever columns the nodes have.
pub(super) fn layers(input: &GraphInput) -> Vec<u32> {
    let n = input.nodes.len();
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &input.edges {
        if e.from < n && e.to < n && e.from != e.to {
            out[e.from].push(e.to);
        }
    }
    for l in out.iter_mut() {
        l.sort_unstable();
        l.dedup();
    }
    // Iterative DFS: state 0 new, 1 on the stack, 2 done. Post-order gives a topological order of
    // the graph without its back edges.
    let mut state = vec![0u8; n];
    let mut post: Vec<usize> = Vec::with_capacity(n);
    let mut keep: Vec<Vec<usize>> = vec![Vec::new(); n];
    for s in 0..n {
        if state[s] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(s, 0)];
        state[s] = 1;
        while let Some(&(v, k)) = stack.last() {
            if k < out[v].len() {
                let w = out[v][k];
                if let Some(top) = stack.last_mut() {
                    top.1 += 1;
                }
                match state[w] {
                    0 => {
                        keep[v].push(w);
                        state[w] = 1;
                        stack.push((w, 0));
                    }
                    2 => keep[v].push(w),
                    _ => {} // a back edge: dropped
                }
            } else {
                state[v] = 2;
                post.push(v);
                stack.pop();
            }
        }
    }
    let mut layer = vec![0u32; n];
    for &v in post.iter().rev() {
        for &w in &keep[v] {
            layer[w] = layer[w].max(layer[v] + 1);
        }
    }
    // A long dependency chain would make a picture many columns wide and one node tall; squeeze
    // the layers into at most about the square root of the node count, keeping their order.
    let deepest = layer.iter().copied().max().unwrap_or(0);
    let most = (n as f64).sqrt().ceil().max(MIN_LAYERS as f64) as u32;
    if deepest >= most {
        for l in layer.iter_mut() {
            *l = (*l as u64 * (most as u64 - 1) / deepest as u64) as u32;
        }
    }
    layer
}

/// Derived layers are never squeezed below this many.
const MIN_LAYERS: u32 = 4;
