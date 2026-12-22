//! Edge geometry as SVG path strings. Lines stop at the box boundary, so the arrow head is never
//! hidden under the target (1.x lesson); the head follows the real tangent at the end. A curved
//! edge of Organized leaves and enters through the side faces as a cubic curve; of Graph it is a
//! gentle quadratic bow between the two box boundaries, so two edges near each other stay apart.
//! Every other arrangement and line style is drawn by `line`.

use super::line::{Bands, Lean, LineStyle, line};
use super::{Arrangement, EdgePath, GraphInput, NodeBox, round1};
use std::fmt::Write;

const ARROW_LEN: f64 = 8.0;
const ARROW_HALF: f64 = 3.5;
/// How far a curve between two nodes of the same column bulges out.
const SAME_COLUMN_BULGE: f64 = 48.0;

pub fn route(input: &GraphInput, nodes: &[NodeBox], arrangement: Arrangement, lines: LineStyle) -> Vec<EdgePath> {
    let lean = match arrangement {
        Arrangement::Organized | Arrangement::MindMap => Lean::Across,
        Arrangement::Hierarchical => Lean::Down,
        Arrangement::Graph | Arrangement::Free => Lean::Nearer,
    };
    // A mind map and the two free pictures have no columns or rows that run through.
    let bands = Bands::new(if matches!(arrangement, Arrangement::Organized | Arrangement::Hierarchical) { nodes } else { &[] }, lean);
    input
        .edges
        .iter()
        .map(|e| match (nodes.get(e.from), nodes.get(e.to)) {
            (Some(a), Some(b)) if e.from != e.to => match (arrangement, lines) {
                (Arrangement::Organized, LineStyle::Curved) => flow_edge(a, b),
                (Arrangement::Graph, LineStyle::Curved) => force_edge(a, b),
                _ => line(a, b, lines, lean, (e.from % 7) as f64 / 3.0 - 1.0, &bands),
            },
            (Some(a), Some(_)) => self_loop(a),
            _ => EdgePath::default(),
        })
        .collect()
}

pub(super) type P = (f64, f64);

/// The edge drawn by `d` from `s` to `e`, whose line leaves `s` towards `next`.
pub(super) fn edge(d: String, s: P, next: P, e: P) -> EdgePath {
    let mut back = String::new();
    arrow(&mut back, next, s);
    // Every number of a path is an x or a y in turn, and a curve stays inside its control points.
    let mut area = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for (k, v) in d.split_whitespace().filter_map(|t| t.parse::<f32>().ok()).enumerate() {
        area[k % 2] = area[k % 2].min(v);
        area[k % 2 + 2] = area[k % 2 + 2].max(v);
    }
    let at = |p: P| (round1(p.0 as f32), round1(p.1 as f32));
    EdgePath { d, back, start: at(s), end: at(e), area }
}

fn centre(b: &NodeBox) -> P {
    (b.x as f64 + b.w as f64 / 2.0, b.y as f64 + b.h as f64 / 2.0)
}

fn flow_edge(a: &NodeBox, b: &NodeBox) -> EdgePath {
    let (ca, cb) = (centre(a), centre(b));
    let (aw, bw) = (a.w as f64 / 2.0, b.w as f64 / 2.0);
    let mut d = String::new();
    if (cb.0 - ca.0).abs() < 1.0 {
        // Same column: out of the right face and back in, bulging to the right.
        let s = (ca.0 + aw, ca.1);
        let e = (cb.0 + bw, cb.1);
        let bulge = SAME_COLUMN_BULGE + (cb.1 - ca.1).abs() * 0.1;
        let c1 = (s.0 + bulge, s.1);
        let c2 = (e.0 + bulge, e.1);
        cubic(&mut d, s, c1, c2, e);
        arrow(&mut d, c2, e);
        return edge(d, s, c1, e);
    }
    let right = cb.0 >= ca.0;
    let s = (if right { ca.0 + aw } else { ca.0 - aw }, ca.1);
    let e = (if right { cb.0 - bw } else { cb.0 + bw }, cb.1);
    let mx = (s.0 + e.0) / 2.0;
    let c1 = (mx, s.1);
    let c2 = (mx, e.1);
    cubic(&mut d, s, c1, c2, e);
    arrow(&mut d, c2, e);
    edge(d, s, c1, e)
}

fn force_edge(a: &NodeBox, b: &NodeBox) -> EdgePath {
    let (ca, cb) = (centre(a), centre(b));
    let s = anchor(ca, a, cb);
    let e = anchor(cb, b, ca);
    let (dx, dy) = (e.0 - s.0, e.1 - s.1);
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let bow = (len * 0.12).min(40.0);
    let c = ((s.0 + e.0) / 2.0 - dy / len * bow, (s.1 + e.1) / 2.0 + dx / len * bow);
    let mut d = String::new();
    let _ = write!(d, "M {} {} Q {} {} {} {} ", f(s.0), f(s.1), f(c.0), f(c.1), f(e.0), f(e.1));
    arrow(&mut d, c, e);
    edge(d, s, c, e)
}

fn self_loop(a: &NodeBox) -> EdgePath {
    let c = centre(a);
    let s = (c.0 + a.w as f64 / 2.0, c.1 - 4.0);
    let e = (c.0 + a.w as f64 / 2.0, c.1 + 4.0);
    let c1 = (s.0 + 30.0, s.1 - 24.0);
    let c2 = (e.0 + 30.0, e.1 + 24.0);
    let mut d = String::new();
    cubic(&mut d, s, c1, c2, e);
    arrow(&mut d, c2, e);
    edge(d, s, c1, e)
}

/// The point on the box `b` (centre `c`) in the direction of `t`.
pub(super) fn anchor(c: P, b: &NodeBox, t: P) -> P {
    let (dx, dy) = (t.0 - c.0, t.1 - c.1);
    if dx == 0.0 && dy == 0.0 {
        return c;
    }
    let hw = b.w as f64 / 2.0;
    let hh = b.h as f64 / 2.0;
    let sx = if dx != 0.0 { hw / dx.abs() } else { f64::INFINITY };
    let sy = if dy != 0.0 { hh / dy.abs() } else { f64::INFINITY };
    let s = sx.min(sy);
    (c.0 + dx * s, c.1 + dy * s)
}

pub(super) fn cubic(d: &mut String, s: P, c1: P, c2: P, e: P) {
    let _ = write!(d, "M {} {} C {} {} {} {} {} {} ", f(s.0), f(s.1), f(c1.0), f(c1.1), f(c2.0), f(c2.1), f(e.0), f(e.1));
}

/// An open arrow head at `e`, pointing from `from` towards `e`.
pub(super) fn arrow(d: &mut String, from: P, e: P) {
    let (dx, dy) = (e.0 - from.0, e.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = if len > 1e-6 { (dx / len, dy / len) } else { (1.0, 0.0) };
    let bx = e.0 - ux * ARROW_LEN;
    let by = e.1 - uy * ARROW_LEN;
    let (px, py) = (-uy * ARROW_HALF, ux * ARROW_HALF);
    let _ = write!(d, "M {} {} L {} {} L {} {}", f(bx + px), f(by + py), f(e.0), f(e.1), f(bx - px), f(by - py));
}

/// A coordinate with one decimal, never "-0.0".
pub(super) fn f(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r:.1}")
}
