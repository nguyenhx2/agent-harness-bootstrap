//! The Force arrangement: the 1.x spring layout (point repulsion, springs along the edges),
//! started from seeded positions and run for a fixed number of steps, then a pass that pushes
//! overlapping boxes apart along their shorter escape direction. A node's start depends only on
//! its own id, so adding a node does not reshuffle the others.

use super::{GraphInput, Metrics, Rng, fnv};

/// Steps of the spring simulation for a graph up to `FULL_STEPS_UP_TO` nodes.
pub const STEPS: usize = 200;
const FULL_STEPS_UP_TO: usize = 400;
const MIN_STEPS: usize = 20;
/// Passes of the overlap removal, at most.
pub const SEPARATE_PASSES: usize = 400;
const REPULSION: f64 = 2600.0;
const SPRING_LENGTH: f64 = 130.0;
const SPRING: f64 = 0.015;
const SEED: u64 = 0x6876_2d6c_6179_6f75; // "hv-layou"

pub fn place(input: &GraphInput, widths: &[f32], m: &Metrics) -> Vec<(f64, f64)> {
    let n = input.nodes.len();
    // The field grows with the node count, so density stays about the same.
    let side = 200.0 + 60.0 * (n as f64).sqrt() * 2.0;
    let mut x = vec![0.0f64; n];
    let mut y = vec![0.0f64; n];
    for (i, node) in input.nodes.iter().enumerate() {
        let mut r = Rng::new(SEED ^ fnv(&node.id));
        x[i] = r.unit() * side;
        y[i] = r.unit() * side;
    }
    let edges: Vec<(usize, usize)> =
        input.edges.iter().filter(|e| e.from < n && e.to < n && e.from != e.to).map(|e| (e.from, e.to)).collect();
    // Fewer steps on a large graph: the pair loop is quadratic. Still a fixed number.
    let steps = if n <= FULL_STEPS_UP_TO {
        STEPS
    } else {
        let f = FULL_STEPS_UP_TO as f64 / n as f64;
        ((STEPS as f64 * f * f) as usize).max(MIN_STEPS)
    };
    for _ in 0..steps {
        for a in 0..n {
            for b in a + 1..n {
                let dx = x[b] - x[a];
                let dy = y[b] - y[a];
                let d2 = dx * dx + dy * dy + 0.01;
                let d = d2.sqrt();
                let rep = REPULSION / d2;
                let fx = dx / d * rep;
                let fy = dy / d * rep;
                x[a] -= fx;
                y[a] -= fy;
                x[b] += fx;
                y[b] += fy;
            }
        }
        for &(a, b) in &edges {
            let dx = x[b] - x[a];
            let dy = y[b] - y[a];
            let d = (dx * dx + dy * dy).sqrt() + 0.01;
            let f = (d - SPRING_LENGTH) * SPRING;
            let fx = dx / d * f;
            let fy = dy / d * f;
            x[a] += fx;
            y[a] += fy;
            x[b] -= fx;
            y[b] -= fy;
        }
        for i in 0..n {
            x[i] = x[i].clamp(0.0, side);
            y[i] = y[i].clamp(0.0, side);
        }
    }
    separate(&mut x, &mut y, widths, m);
    x.into_iter().zip(y).collect()
}

/// Push overlapping boxes apart: the repulsion above treats a node as a point, but a node is a
/// box and labels make them wide.
fn separate(x: &mut [f64], y: &mut [f64], widths: &[f32], m: &Metrics) {
    let n = x.len();
    let pad = 8.0;
    let hh = m.node_height as f64 + pad;
    for _ in 0..SEPARATE_PASSES {
        let mut moved = false;
        for i in 0..n {
            for j in i + 1..n {
                let hw = (widths[i] as f64 + widths[j] as f64) / 2.0 + pad;
                let dx = x[j] - x[i];
                let dy = y[j] - y[i];
                let ox = hw - dx.abs();
                let oy = hh - dy.abs();
                if ox <= 0.0 || oy <= 0.0 {
                    continue;
                }
                moved = true;
                if ox < oy {
                    let s = if dx < 0.0 { -1.0 } else { 1.0 } * ox / 2.0;
                    x[i] -= s;
                    x[j] += s;
                } else {
                    let s = if dy < 0.0 { -1.0 } else { 1.0 } * oy / 2.0;
                    y[i] -= s;
                    y[j] += s;
                }
            }
        }
        if !moved {
            break;
        }
    }
}
