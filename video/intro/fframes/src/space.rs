//! One space for the whole clip: a perspective camera over a dark grid. Everything on screen is a
//! point, a line or a flat panel in it. Points and lines are projected exactly. A panel is drawn
//! with the affine map that matches the projection at the panel's own centre: SVG has no
//! perspective transform, and with a long lens the difference is under a few pixels, while text on
//! the panel stays real text.

use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub fn lerp(self, o: V3, k: f32) -> V3 {
        v(
            self.x + (o.x - self.x) * k,
            self.y + (o.y - self.y) * k,
            self.z + (o.z - self.z) * k,
        )
    }
    pub fn add(self, x: f32, y: f32, z: f32) -> V3 {
        v(self.x + x, self.y + y, self.z + z)
    }
}

/// x is right, y is down (as in SVG), z is away from the viewer. At `dist` from the target one unit
/// is one pixel times `zoom`.
#[derive(Clone, Copy, Debug)]
pub struct Cam {
    pub target: V3,
    /// Radians: yaw turns the view to the right, pitch looks down.
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub zoom: f32,
}

const DIST: f32 = 2400.0;
const NEAR: f32 = 160.0;
pub const CX: f32 = 960.0;
pub const CY: f32 = 540.0;

impl Cam {
    pub const fn at(target: V3, zoom: f32) -> Cam {
        Cam {
            target,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            zoom,
        }
    }
    pub const fn turned(target: V3, zoom: f32, yaw: f32, pitch: f32) -> Cam {
        Cam {
            target,
            yaw,
            pitch,
            roll: 0.0,
            zoom,
        }
    }
    pub fn lerp(self, o: Cam, k: f32) -> Cam {
        let m = |a: f32, b: f32| a + (b - a) * k;
        Cam {
            target: self.target.lerp(o.target, k),
            yaw: m(self.yaw, o.yaw),
            pitch: m(self.pitch, o.pitch),
            roll: m(self.roll, o.roll),
            // Zoom reads as distance, so it is even in proportion rather than in difference.
            zoom: (m(self.zoom.ln(), o.zoom.ln())).exp(),
        }
    }

    /// Camera coordinates: x and y before the lens, z the distance from the eye.
    fn eye(&self, p: V3) -> V3 {
        let (x, y, z) = (p.x - self.target.x, p.y - self.target.y, p.z - self.target.z);
        let (s, c) = self.yaw.sin_cos();
        let (x, z) = (x * c - z * s, x * s + z * c);
        let (s, c) = self.pitch.sin_cos();
        let (y, z) = (y * c + z * -s, y * s + z * c);
        let (s, c) = self.roll.sin_cos();
        v(x * c - y * s, x * s + y * c, z + DIST / self.zoom)
    }

    fn lens(e: V3) -> (f32, f32) {
        (CX + e.x * DIST / e.z, CY + e.y * DIST / e.z)
    }

    /// Screen position and scale of a point, or nothing when it is behind the eye.
    pub fn point(&self, p: V3) -> Option<(f32, f32, f32)> {
        let e = self.eye(p);
        (e.z > NEAR).then(|| {
            let (x, y) = Cam::lens(e);
            (x, y, DIST / e.z)
        })
    }

    /// A line, cut where it passes behind the eye.
    pub fn line(&self, a: V3, b: V3) -> Option<[f32; 4]> {
        let (mut a, mut b) = (self.eye(a), self.eye(b));
        if a.z <= NEAR && b.z <= NEAR {
            return None;
        }
        if a.z < NEAR {
            a = a.lerp(b, (NEAR + 1.0 - a.z) / (b.z - a.z));
        } else if b.z < NEAR {
            b = b.lerp(a, (NEAR + 1.0 - b.z) / (a.z - b.z));
        }
        let (x1, y1) = Cam::lens(a);
        let (x2, y2) = Cam::lens(b);
        Some([x1, y1, x2, y2])
    }

    /// The SVG transform that lays a w by h drawing on the plane through `centre` spanned by the
    /// directions `right` and `down`.
    pub fn plane(&self, centre: V3, right: V3, down: V3, w: f32, h: f32) -> Option<String> {
        // Through the middles of its four edges, so a long panel ends exactly where it should; when
        // one of them is behind the eye, the tangent at the centre has to do.
        let across = |d: V3, l: f32| -> Option<((f32, f32), (f32, f32))> {
            let s = |k: f32| self.point(centre.add(d.x * k, d.y * k, d.z * k));
            let (p, q, l) = match (s(-l / 2.0), s(l / 2.0)) {
                (Some(p), Some(q)) => (p, q, l),
                _ => (s(-0.5)?, s(0.5)?, 1.0),
            };
            Some((
                ((q.0 - p.0) / l, (q.1 - p.1) / l),
                ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0),
            ))
        };
        let ((a, b), mid) = across(right, w)?;
        let ((c, d), _) = across(down, h)?;
        let e = mid.0 - a * w / 2.0 - c * h / 2.0;
        let f = mid.1 - b * w / 2.0 - d * h / 2.0;
        Some(format!("matrix({a:.5} {b:.5} {c:.5} {d:.5} {e:.3} {f:.3})"))
    }
}

/// The light every colour gives off: a soft disc, drawn from a gradient shared by the whole frame.
/// No filter is used anywhere; a blur per frame would cost more than the rest of the picture.
pub fn glow(out: &mut String, x: f32, y: f32, r: f32, color: &str, opacity: f32) {
    if opacity > 0.004 && r > 0.5 && x > -r && x < 1920.0 + r && y > -r && y < 1080.0 + r {
        let _ = write!(
            out,
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{r:.1}\" fill=\"url(#glow-{})\" opacity=\"{:.3}\"/>",
            &color[1..],
            opacity.min(1.0)
        );
    }
}

pub fn glow_defs(colors: &[&str]) -> String {
    let mut s = String::from("<defs>");
    for c in colors {
        let _ = write!(
            s,
            "<radialGradient id=\"glow-{}\"><stop offset=\"0\" stop-color=\"{c}\" stop-opacity=\"0.85\"/><stop offset=\"0.18\" stop-color=\"{c}\" stop-opacity=\"0.42\"/><stop offset=\"0.45\" stop-color=\"{c}\" stop-opacity=\"0.13\"/><stop offset=\"1\" stop-color=\"{c}\" stop-opacity=\"0\"/></radialGradient>",
            &c[1..]
        );
    }
    s + "</defs>"
}

/// A repeatable 0..1 for the n-th thing of a kind: the clip must draw the same frame every time.
pub fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae35);
    x ^= x >> 16;
    (x & 0xff_ffff) as f32 / 16_777_216.0
}

pub const FLOOR: f32 = 420.0;
const CELL: f32 = 160.0;

/// The floor grid under everything, fading with distance, and the data that runs along its lines.
/// `flow` is how strongly data is moving (0 to 1); the lines themselves never move, only the camera.
pub fn floor(out: &mut String, cam: &Cam, t: f32, line: &str, data: &str, strength: f32, flow: f32) {
    if strength <= 0.01 {
        return;
    }
    let x0 = (cam.target.x / CELL).round() * CELL;
    let z0 = (cam.target.z / CELL).round() * CELL;
    // Four bands of opacity stand in for fog: nearer is brighter.
    const BANDS: usize = 5;
    const REACH: f32 = 3600.0;
    let mut paths = vec![String::new(); BANDS];
    let mut seg = |a: V3, b: V3| {
        let m = a.lerp(b, 0.5);
        let d = ((m.x - cam.target.x).powi(2) * 0.45 + (m.z - cam.target.z).powi(2)).sqrt() / REACH;
        let band = (d * BANDS as f32) as usize;
        if band < BANDS
            && let Some([x1, y1, x2, y2]) = cam.line(a, b)
            && x1.max(x2) > 0.0
            && x1.min(x2) < 1920.0
            && y1.max(y2) > 0.0
            && y1.min(y2) < 1080.0
        {
            let _ = write!(paths[band], "M{x1:.1} {y1:.1}L{x2:.1} {y2:.1}");
        }
    };
    const N: i32 = 24;
    const STEP: i32 = 4;
    for i in -N..=N {
        let mut k = -N;
        while k < N {
            let (a, b) = (k as f32 * CELL, (k + STEP) as f32 * CELL);
            let o = i as f32 * CELL;
            seg(v(x0 + o, FLOOR, z0 + a), v(x0 + o, FLOOR, z0 + b));
            seg(v(x0 + a, FLOOR, z0 + o), v(x0 + b, FLOOR, z0 + o));
            k += STEP;
        }
    }
    for (i, p) in paths.iter().enumerate() {
        if !p.is_empty() {
            let o = strength * 0.62 * (1.0 - i as f32 / BANDS as f32).powf(1.5);
            let _ = write!(
                out,
                "<path d=\"{p}\" stroke=\"{line}\" stroke-width=\"1.4\" fill=\"none\" opacity=\"{o:.3}\"/>"
            );
        }
    }
    if flow <= 0.01 {
        return;
    }
    // Data: short bright runs along the lines, each with its own lane, speed and phase.
    for n in 0..34u32 {
        let lane = (hash(n * 5 + 1) * 30.0 - 15.0).round() * CELL;
        let speed = 500.0 + 900.0 * hash(n * 5 + 2);
        let span = 5200.0;
        let run = (hash(n * 5 + 3) * span + t * speed) % span - span * 0.4;
        let len = 120.0 + 200.0 * hash(n * 5 + 4);
        let (a, b) = if n % 3 == 0 {
            (v(x0 + run - len, FLOOR, z0 + lane), v(x0 + run, FLOOR, z0 + lane))
        } else {
            (v(x0 + lane, FLOOR, z0 + run - len), v(x0 + lane, FLOOR, z0 + run))
        };
        let far = ((b.x - cam.target.x).abs() + (b.z - cam.target.z).abs()) / REACH;
        let o = flow * (1.0 - far).clamp(0.0, 1.0) * 0.8;
        if o > 0.02
            && let Some([x1, y1, x2, y2]) = cam.line(a, b)
        {
            let _ = write!(
                out,
                "<path d=\"M{x1:.1} {y1:.1}L{x2:.1} {y2:.1}\" stroke=\"{data}\" stroke-width=\"2.6\" stroke-linecap=\"round\" opacity=\"{o:.3}\"/>"
            );
            glow(out, x2, y2, 16.0, data, o * 0.7);
        }
    }
}
