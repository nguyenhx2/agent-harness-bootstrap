// Adapted from ccsk (MIT), src/graph.rs.
//
//! The line styles (ADR 0011): how an edge between two boxes is drawn. A line leaves and enters
//! through ports, points on a box's side with the way the line runs there; the style then draws
//! between the two ports. A line may pass behind other boxes, never over them: the canvas draws
//! nodes last.

use super::route::{P, anchor, arrow, bezier_at, cubic, f};
use super::{EdgePath, NodeBox, round1};
use std::fmt::Write;

/// How the lines are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum LineStyle {
    #[default]
    Curved,
    /// Straight runs and right angles.
    Elbow,
    /// Elbows with rounded corners.
    Rounded,
    /// One straight line from side to side.
    Straight,
}

impl LineStyle {
    pub const ALL: [LineStyle; 4] = [LineStyle::Curved, LineStyle::Elbow, LineStyle::Rounded, LineStyle::Straight];

    pub fn as_str(self) -> &'static str {
        match self {
            LineStyle::Curved => "curved",
            LineStyle::Elbow => "elbow",
            LineStyle::Rounded => "rounded",
            LineStyle::Straight => "straight",
        }
    }

    /// The style named `s`; the default for a name this version does not know.
    pub fn parse(s: &str) -> LineStyle {
        LineStyle::ALL.into_iter().find(|l| l.as_str() == s).unwrap_or_default()
    }
}

/// Which way a line goes between two boxes that sit apart both sideways and up and down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lean {
    /// Side to side: columns.
    Across,
    /// Bottom to top: rows.
    Down,
    /// Across the wider of the two gaps.
    Nearer,
}

/// A point on a box's side, and the way the line runs there.
#[derive(Debug, Clone, Copy)]
struct Port {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
}

impl Port {
    fn at(&self) -> P {
        (self.x, self.y)
    }
}

/// Corner radius of the rounded elbows.
const ROUND: f64 = 10.0;
/// How far a line runs straight out of a box before it turns back.
const STUB: f64 = 16.0;
/// The shortest handle of a curve.
const HANDLE: f64 = 24.0;

fn ports(a: &NodeBox, b: &NodeBox, lean: Lean) -> (Port, Port) {
    let (al, ar, at, ab) = (a.x as f64, (a.x + a.w) as f64, a.y as f64, (a.y + a.h) as f64);
    let (bl, br, bt, bb) = (b.x as f64, (b.x + b.w) as f64, b.y as f64, (b.y + b.h) as f64);
    let (acx, acy, bcx, bcy) = ((al + ar) / 2.0, (at + ab) / 2.0, (bl + br) / 2.0, (bt + bb) / 2.0);
    let hgap = (bl - ar).max(al - br);
    let vgap = (bt - ab).max(at - bb);
    let across = match lean {
        Lean::Across => true,
        Lean::Down => false,
        Lean::Nearer => hgap >= vgap,
    };
    if across {
        if hgap <= 0.0 {
            // One above the other: out of the right side and back into it.
            return (Port { x: ar, y: acy, dx: 1.0, dy: 0.0 }, Port { x: br, y: bcy, dx: -1.0, dy: 0.0 });
        }
        let d = if bcx >= acx { 1.0 } else { -1.0 };
        let (x1, x2) = if d > 0.0 { (ar, bl) } else { (al, br) };
        return (Port { x: x1, y: acy, dx: d, dy: 0.0 }, Port { x: x2, y: bcy, dx: d, dy: 0.0 });
    }
    if vgap <= 0.0 {
        // Side by side in a row: out of the bottom and back into it, clear of what sits between.
        return (Port { x: acx, y: ab, dx: 0.0, dy: 1.0 }, Port { x: bcx, y: bb, dx: 0.0, dy: -1.0 });
    }
    let d = if bcy >= acy { 1.0 } else { -1.0 };
    let (y1, y2) = if d > 0.0 { (ab, bt) } else { (at, bb) };
    (Port { x: acx, y: y1, dx: 0.0, dy: d }, Port { x: bcx, y: y2, dx: 0.0, dy: d })
}

/// The free strips between the columns (or the rows) of a picture, for the middle run of an elbow:
/// where each band of boxes with one centre starts and ends, in order.
pub struct Bands(Vec<(f64, f64)>);

impl Bands {
    pub fn new(nodes: &[NodeBox], lean: Lean) -> Bands {
        let mut by_centre: std::collections::BTreeMap<i64, (f64, f64)> = std::collections::BTreeMap::new();
        for b in nodes {
            let (c, lo, size) = if lean == Lean::Down { (b.cy(), b.y, b.h) } else { (b.cx(), b.x, b.w) };
            let band = by_centre.entry(c.round() as i64).or_insert((lo as f64, (lo + size) as f64));
            *band = (band.0.min(lo as f64), band.1.max((lo + size) as f64));
        }
        Bands(by_centre.into_values().collect())
    }

    /// The far side of the band that holds `at`.
    fn end_of(&self, at: f64) -> f64 {
        self.0.iter().find(|b| b.0 - 0.1 <= at && at <= b.1 + 0.1).map_or(at, |b| b.1)
    }

    /// The strip right before the band that holds `to`, as a line from `from` reaches it; the whole
    /// way when there is none (boxes the user dragged).
    fn before(&self, from: f64, to: f64) -> (f64, f64) {
        let Some(&(lo, hi)) = self.0.iter().find(|b| b.0 - 0.1 <= to && to <= b.1 + 0.1) else { return (from, to) };
        let (start, end) = if to > from {
            (self.0.iter().map(|b| b.1).filter(|&e| e <= lo).fold(from, f64::max), lo)
        } else {
            (self.0.iter().map(|b| b.0).filter(|&s| s >= hi).fold(from, f64::min), hi)
        };
        // Less than this and the turn has no room there.
        if (end - start).abs() >= 4.0 && (end > start) == (to > from) { (start, end) } else { (from, to) }
    }
}

/// The edge from `a` to `b` in `style`. `lane` (-1 to 1) moves the middle run of an elbow, so the
/// lines of several nodes in one gap do not all share one trunk; `bands` is where it may run.
pub fn line(a: &NodeBox, b: &NodeBox, style: LineStyle, lean: Lean, lane: f64, bands: &Bands) -> EdgePath {
    let mut d = String::new();
    let mid = if style == LineStyle::Straight {
        let (ca, cb) = ((a.cx() as f64, a.cy() as f64), (b.cx() as f64, b.cy() as f64));
        let (s, e) = (anchor(ca, a, cb), anchor(cb, b, ca));
        let _ = write!(d, "M {} {} L {} {} ", f(s.0), f(s.1), f(e.0), f(e.1));
        arrow(&mut d, s, e);
        ((s.0 + e.0) / 2.0, (s.1 + e.1) / 2.0)
    } else {
        let (p, q) = ports(a, b, lean);
        let from = (q.x - q.dx, q.y - q.dy);
        if style == LineStyle::Curved {
            let far = ((q.x - p.x).abs() + (q.y - p.y).abs()) * 0.1;
            let reach = |dx: f64, dy: f64| (((q.x - p.x) * dx + (q.y - p.y) * dy).abs() / 2.0).max(HANDLE + far);
            let (k1, k2) = (reach(p.dx, p.dy), reach(q.dx, q.dy));
            let c1 = (p.x + p.dx * k1, p.y + p.dy * k1);
            let c2 = (q.x - q.dx * k2, q.y - q.dy * k2);
            cubic(&mut d, p.at(), c1, c2, q.at());
            arrow(&mut d, from, q.at());
            bezier_at(p.at(), c1, c2, q.at(), 0.5)
        } else {
            let pts = tidy(elbow(p, q, lane, bands));
            polyline(&mut d, &pts, if style == LineStyle::Rounded { ROUND } else { 0.0 });
            arrow(&mut d, from, q.at());
            halfway(&pts)
        }
    };
    EdgePath { d, label_x: round1(mid.0 as f32), label_y: round1(mid.1 as f32) }
}

/// Right-angled corners from `p` to `q`, leaving and entering along their directions.
fn elbow(p: Port, q: Port, lane: f64, bands: &Bands) -> Vec<P> {
    let (s, e) = (p.at(), q.at());
    // The lane never takes a turn out of the gap it runs in.
    let turn = |from: f64, to: f64| {
        let (from, to) = bands.before(from, to);
        (from + to) / 2.0 + lane * ((to - from).abs() / 2.0 - 6.0).clamp(0.0, 14.0)
    };
    if p.dx != 0.0 {
        if p.dx == q.dx {
            let mx = turn(s.0, e.0);
            return vec![s, (mx, s.1), (mx, e.1), e];
        }
        let x = bands.end_of(s.0.max(e.0)) + STUB + (lane + 1.0) * 6.0;
        return vec![s, (x, s.1), (x, e.1), e];
    }
    if p.dy == q.dy {
        let my = turn(s.1, e.1);
        return vec![s, (s.0, my), (e.0, my), e];
    }
    let y = s.1.max(e.1) + STUB * 0.6 + (lane + 1.0) * 3.0;
    vec![s, (s.0, y), (e.0, y), e]
}

/// The points without repeats and without the middle of three on one line.
fn tidy(pts: Vec<P>) -> Vec<P> {
    let same = |a: f64, b: f64| (a - b).abs() < 0.05;
    let mut out: Vec<P> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last().is_some_and(|q| same(q.0, p.0) && same(q.1, p.1)) {
            continue;
        }
        if let [.., a, b] = out[..] {
            if (same(a.0, b.0) && same(b.0, p.0)) || (same(a.1, b.1) && same(b.1, p.1)) {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

/// M and L through the points; with a radius, each corner a quadratic curve that keeps to half of
/// each side it joins.
fn polyline(d: &mut String, pts: &[P], radius: f64) {
    let _ = write!(d, "M {} {} ", f(pts[0].0), f(pts[0].1));
    for i in 1..pts.len() {
        let c = pts[i];
        if radius > 0.0 && i + 1 < pts.len() {
            let (a, b) = (pts[i - 1], pts[i + 1]);
            // Every run is horizontal or vertical, so one of the two differences is 0.
            let (la, lb) = ((a.0 - c.0).abs() + (a.1 - c.1).abs(), (b.0 - c.0).abs() + (b.1 - c.1).abs());
            let r = radius.min(la / 2.0).min(lb / 2.0);
            if r >= 1.0 {
                let toward = |t: P, l: f64| (c.0 + (t.0 - c.0) / l * r, c.1 + (t.1 - c.1) / l * r);
                let (i, o) = (toward(a, la), toward(b, lb));
                let _ = write!(d, "L {} {} Q {} {} {} {} ", f(i.0), f(i.1), f(c.0), f(c.1), f(o.0), f(o.1));
                continue;
            }
        }
        let _ = write!(d, "L {} {} ", f(c.0), f(c.1));
    }
}

/// The point half way along the line through `pts`.
fn halfway(pts: &[P]) -> P {
    let seg = |w: &[P]| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs();
    let mut left = pts.windows(2).map(seg).sum::<f64>() / 2.0;
    for w in pts.windows(2) {
        let l = seg(w);
        if l >= left && l > 0.0 {
            let t = left / l;
            return (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
        }
        left -= l;
    }
    pts[pts.len() - 1]
}
