//! The Free arrangement (ADR 0011): every node stays where the user left it. A node with no place
//! yet goes to the nearest free spot beside a node it is linked to, and moves nothing.

use super::{CLUSTER_PREFIX, GraphInput, Metrics, flow};
use std::collections::BTreeMap;

const GAP: f64 = 10.0;
/// Rings of spots tried round an anchor before the node goes under the picture.
const RINGS: i32 = 8;
const LINE_W: f64 = 1240.0;

pub fn place(input: &GraphInput, widths: &[f32], m: &Metrics, pinned: &BTreeMap<String, (f32, f32)>) -> Vec<(f64, f64)> {
    let pin = |id: &str| pinned.get(id).filter(|p| p.0.is_finite() && p.1.is_finite()).map(|p| (p.0 as f64, p.1 as f64));
    let mut at: Vec<Option<(f64, f64)>> = input.nodes.iter().map(|n| pin(&n.id)).collect();
    if at.iter().all(Option::is_none) {
        return flow::place(input, widths, m, 0);
    }
    let h = m.node_height as f64;
    let free = |at: &[Option<(f64, f64)>], i: usize, c: (f64, f64)| {
        at.iter().enumerate().all(|(j, p)| {
            p.is_none_or(|p| (p.0 - c.0).abs() >= (widths[i] + widths[j]) as f64 / 2.0 + GAP || (p.1 - c.1).abs() >= h + GAP)
        })
    };
    let mut rest = Vec::new();
    for i in (0..at.len()).filter(|&i| at[i].is_none()).collect::<Vec<_>>() {
        let n = &input.nodes[i];
        // Beside the closed card it was in, or beside a node it is linked to.
        let linked = input.edges.iter().find_map(|e| match (e.from == i, e.to == i) {
            (true, false) => at.get(e.to).copied().flatten(),
            (false, true) => at.get(e.from).copied().flatten(),
            _ => None,
        });
        let Some(a) = pin(&format!("{CLUSTER_PREFIX}{}", n.group)).or(linked) else {
            rest.push(i);
            continue;
        };
        let (sx, sy) = (widths[i] as f64 / 2.0 + GAP, h + GAP);
        let spot = (0..=RINGS).find_map(|r| {
            let mut ring: Vec<(f64, f64)> = (-r..=r)
                .flat_map(|u| (-r..=r).map(move |v| (u, v)))
                .filter(|(u, v)| u.abs().max(v.abs()) == r)
                .map(|(u, v)| (a.0 + u as f64 * sx, a.1 + v as f64 * sy))
                .collect();
            let d = |c: &(f64, f64)| (c.0 - a.0) * (c.0 - a.0) + (c.1 - a.1) * (c.1 - a.1);
            ring.sort_by(|p, q| d(p).total_cmp(&d(q)));
            ring.into_iter().find(|&c| free(&at, i, c))
        });
        match spot {
            Some(c) => at[i] = Some(c),
            None => rest.push(i),
        }
    }
    let left = at.iter().zip(widths).filter_map(|(p, w)| p.map(|p| p.0 - *w as f64 / 2.0)).fold(f64::INFINITY, f64::min);
    let mut y = at.iter().flatten().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max) + 2.0 * (h + GAP);
    let mut x = left;
    for i in rest {
        let w = widths[i] as f64;
        if x > left && x + w > left + LINE_W {
            x = left;
            y += h + GAP;
        }
        at[i] = Some((x + w / 2.0, y));
        x += w + GAP;
    }
    at.into_iter().map(Option::unwrap_or_default).collect()
}
