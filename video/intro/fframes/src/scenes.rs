//! The picture: one world, one camera, one harness. It opens on the key visual, a horse in a gold
//! harness. Light runs along the rein, leaves it as a circuit trace and draws a frame in the open
//! space the horse is facing. The camera flies in through that frame to where the spec is written,
//! comes back out to fit a team and its parts inside the frame, watches them work, and pulls back to
//! the horse. A move is never decoration: it takes the viewer from a question to where its answer is.
//!
//! Every moment is a beat of data/timing.<lang>.json (scripts/beats.json), never a typed second.

use crate::anim::{lerp_clamped, ramp};
use crate::app;
use crate::data::Timing;
use crate::space::{Cam, FLOOR, V3, floor, glow, glow_defs, hash, v};
use crate::strings::{Lang, Strings};
use crate::ui::*;
use std::fmt::Write as _;
use taffy::prelude::*;

// The colour grammar of video/README.md: a colour means one thing, never reassigned.
pub const BG: &str = "#070e20";
/// The dark of the key visual, so its edge cannot be seen.
const SEA: &str = "#09162f";
const NIGHT: &str = "#050a18";
pub const PANEL: &str = "#101a35";
pub const LINE: &str = "#33446e";
pub const TEXT: &str = "#F8F9FA";
pub const DIM: &str = "#b4bed4";
pub const GOLD: &str = "#E3B34C"; // the harness itself: the reins, the frame, the straps in it
pub const GREEN: &str = "#52B788"; // what is written into the repository, and what passes
pub const PURPLE: &str = "#9D4EDD"; // the AI model / agent
pub const PURPLE_TEXT: &str = "#c59bf0"; // the same, light enough to read
pub const RED: &str = "#E5383B"; // a command being refused
pub const BLUE: &str = "#A8DADC"; // the human

/// `#rrggbb` with a hex alpha suffix, as an rgba() the renderer reads.
pub fn alpha(hex: &str, aa: &str) -> String {
    let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
    let a = u8::from_str_radix(aa, 16).unwrap_or(255) as f32 / 255.0;
    format!("rgba({},{},{},{:.4})", p(1), p(3), p(5), a)
}

pub struct Cx<'a> {
    pub lang: Lang,
    pub tm: &'a Timing,
    pub s: &'static Strings,
}

impl Cx<'_> {
    fn b(&self, name: &str) -> f32 {
        self.tm.beat(name)
    }
    fn ja(&self) -> bool {
        self.lang == Lang::Ja
    }
}

fn smooth(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * k * (k * (k * 6.0 - 15.0) + 10.0)
}
fn between(t: f32, a: f32, b: f32) -> f32 {
    smooth((t - a) / (b - a).max(0.001))
}

// ---------------------------------------------------------------- the world

/// The key visual, docs/assets/hero/key-visual.jpg: its name as media, and its size in pixels.
pub const KEY_VISUAL: &str = "key-visual.jpg";
const IMG: (f32, f32) = (1536.0, 1024.0);
/// World units to one pixel of the key visual: at this size the frame, which the horse looks at,
/// is large enough to hold the whole team.
const S: f32 = 2.74;
/// The pixel of the key visual at which the centre of the frame, the world's origin, stands: the
/// open space ahead of the horse.
const FRAME_AT: (f32, f32) = (110.0, 375.0);
const FRAME: (f32, f32) = (1760.0, 820.0);
/// The spec is written further in, behind the frame.
const SPEC: V3 = v(0.0, 0.0, 2600.0);

/// A pixel of the key visual, in the world.
fn img(x: f32, y: f32) -> V3 {
    v((x - FRAME_AT.0) * S, (y - FRAME_AT.1) * S, 0.0)
}
/// A camera on the key visual: centred on a pixel, at `scale` screen pixels to one of its own.
fn on_horse(x: f32, y: f32, scale: f32) -> Cam {
    Cam::at(img(x, y), scale / S)
}

// The reins as they are drawn in the key visual, from the hand to the ring at the bit.
const REIN_UP: [(f32, f32); 9] = [
    (1226.0, 627.0),
    (1164.0, 625.0),
    (1098.0, 624.0),
    (1057.0, 655.0),
    (980.0, 656.0),
    (866.0, 649.0),
    (843.0, 629.0),
    (827.0, 628.0),
    (742.0, 611.0),
];
const REIN_LOW: [(f32, f32); 9] = [
    (1226.0, 639.0),
    (1146.0, 654.0),
    (1089.0, 701.0),
    (1035.0, 698.0),
    (930.0, 695.0),
    (870.0, 683.0),
    (806.0, 666.0),
    (762.0, 646.0),
    (728.0, 630.0),
];
/// What the rein becomes: a trace from the ring, under the muzzle, to the foot of the frame.
const TRACE: [(f32, f32); 6] = [
    (716.0, 637.0),
    (716.0, 694.0),
    (678.0, 732.0),
    (238.0, 732.0),
    (200.0, 694.0),
    (200.0, 525.0),
];

/// Where the work happens inside the frame.
const LANE: f32 = -40.0;
const MAIN: V3 = v(-590.0, LANE, 0.0);
const DIFF: V3 = v(-130.0, LANE, 0.0);
const REVIEWER: V3 = v(330.0, LANE, 0.0);
const HUMAN: V3 = v(705.0, LANE, 0.0);
const TILE_Y: f32 = 296.0;
const TILE_X: [f32; 4] = [-645.0, -215.0, 215.0, 645.0];
const TILE: (f32, f32) = (400.0, 116.0);
const PLATE_X: [f32; 3] = [-590.0, 0.0, 590.0];
const PLATE: (f32, f32) = (530.0, 118.0);
/// The lane a command of the agent's takes: over the work, under the hooks.
const COMMAND_Y: f32 = -254.0;

/// Where the camera is at second t: a list of places and when it is at each; between two it eases.
fn camera(cx: &Cx, t: f32) -> Cam {
    let b = |n: &str| cx.b(n);
    let from = |n: &str| cx.tm.scene(n).start;
    let at = |x: f32, y: f32| v(x, y, 0.0);
    let wide = on_horse(560.0, 486.0, 1.067);
    let keys: Vec<(f32, Cam)> = vec![
        (0.0, on_horse(800.0, 372.0, 1.72)),
        (b("rein"), on_horse(830.0, 440.0, 1.46)),
        (b("frame") + 0.5, wide),
        (from("spec") + 0.15, on_horse(530.0, 482.0, 1.075)),
        (
            from("spec") + 1.9,
            Cam::turned(SPEC.add(0.0, 46.0, 0.0), 0.94, 0.07, 0.05),
        ),
        (
            b("align") + 1.3,
            Cam::turned(SPEC.add(0.0, 58.0, 0.0), 0.99, -0.03, 0.03),
        ),
        (from("gap") - 0.1, Cam::at(SPEC.add(0.0, 60.0, 0.0), 1.02)),
        (b("empty") + 1.0, Cam::at(SPEC.add(0.0, 112.0, 0.0), 1.22)),
        (from("measure") - 0.1, Cam::at(SPEC.add(0.0, 114.0, 0.0), 1.28)),
        (from("measure") + 1.5, Cam::turned(at(-20.0, 66.0), 0.95, -0.07, 0.05)),
        (from("fit"), Cam::turned(at(20.0, 66.0), 0.96, 0.05, 0.04)),
        (b("code") + 1.2, Cam::turned(at(0.0, 60.0), 0.98, 0.0, 0.03)),
        (b("settle"), Cam::turned(at(0.0, 60.0), 1.01, 0.0, 0.02)),
        (b("rules"), Cam::turned(at(-30.0, 46.0), 0.93, -0.09, 0.05)),
        (b("board") + 1.0, Cam::turned(at(30.0, 46.0), 0.93, 0.07, 0.04)),
        (b("plan") + 0.9, Cam::at(at(0.0, 60.0), 0.97)),
        (b("approve"), Cam::at(at(0.0, 60.0), 1.01)),
        (b("approve") + 1.3, Cam::turned(at(0.0, 50.0), 0.93, 0.06, 0.04)),
        (from("inside") + 0.2, Cam::turned(at(0.0, 50.0), 0.93, 0.10, 0.05)),
        (from("guard") - 0.1, Cam::turned(at(0.0, 52.0), 0.95, -0.12, 0.05)),
        (b("module") + 0.4, Cam::turned(at(-250.0, 175.0), 1.34, -0.05, 0.04)),
        (b("launch") - 0.6, Cam::turned(at(-250.0, 175.0), 1.37, -0.04, 0.03)),
        (b("launch") + 0.25, Cam::turned(at(-110.0, -110.0), 1.22, 0.0, 0.0)),
        // The move to the review is over before its line starts: the caption must not lie on the tiles.
        (b("hit") + 2.0, Cam::turned(at(-95.0, -104.0), 1.26, 0.0, 0.0)),
        (b("read"), Cam::turned(at(100.0, 80.0), 1.33, 0.05, 0.03)),
        (b("passed") + 0.2, Cam::turned(at(190.0, 80.0), 1.33, 0.03, 0.03)),
        (b("merge"), Cam::turned(at(520.0, 62.0), 1.26, 0.0, 0.03)),
        (b("merge") + 1.1, Cam::turned(at(930.0, 5.0), 1.1, -0.08, 0.05)),
        (from("run") - 0.35, Cam::turned(at(940.0, 5.0), 1.11, -0.07, 0.05)),
        (b("graph") + 1.2, Cam::at(at(0.0, 52.0), 0.94)),
        (b("back"), Cam::at(at(0.0, 52.0), 0.89)),
        (b("back") + 2.5, wide),
        (from("end") - 0.1, on_horse(520.0, 482.0, 1.067)),
        (b("title") + 1.3, on_horse(318.0, 470.0, 1.067)),
        (cx.tm.total, on_horse(306.0, 470.0, 1.085)),
    ];
    let mut cam = keys[0].1;
    for w in keys.windows(2) {
        let ((ta, a), (tb, c)) = (w[0], w[1]);
        if t >= ta {
            cam = a.lerp(c, between(t, ta, tb.max(ta + 0.2)));
        }
        if t < tb {
            break;
        }
    }
    // The refused command is felt, not suffered: one small, quick knock.
    let since = t - b("hit");
    if (0.0..0.5).contains(&since) {
        cam.target.x += 9.0 * (-8.0 * since).exp() * (since * 58.0).cos();
    }
    cam
}

/// How much of the key visual is there: whole at both ends of the story, gone while the camera is
/// inside the frame.
fn horse_seen(cx: &Cx, t: f32) -> f32 {
    let leave = cx.tm.scene("spec").start;
    (1.0 - between(t, leave + 0.35, leave + 1.25)).max(between(t, cx.b("back") + 0.1, cx.b("back") + 1.5))
}

/// 0 while something is only proposed, 1 once the person has approved it; the approval travels out
/// from the plan.
fn solid(cx: &Cx, t: f32, at: V3) -> f32 {
    ramp(t, cx.b("approve") + 0.15 + at.x.hypot(at.y) / 1500.0, 0.55)
}

// ---------------------------------------------------------------- lines of light

/// A polyline, measured along its length.
struct Path(Vec<(f32, f32)>);

impl Path {
    fn length(&self) -> f32 {
        self.0
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum()
    }
    /// The point a fraction k of the way along.
    fn at(&self, k: f32) -> (f32, f32) {
        let mut left = self.length() * k.clamp(0.0, 1.0);
        for w in self.0.windows(2) {
            let l = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
            if left <= l {
                let f = left / l.max(0.001);
                return (w[0].0 + (w[1].0 - w[0].0) * f, w[0].1 + (w[1].1 - w[0].1) * f);
            }
            left -= l;
        }
        *self.0.last().unwrap_or(&(0.0, 0.0))
    }
    /// SVG path data of the part between two fractions.
    fn part(&self, a: f32, b: f32) -> String {
        let (a, b) = (a.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
        if b - a < 0.0005 {
            return String::new();
        }
        let total = self.length();
        let p = self.at(a);
        let mut d = format!("M{:.1} {:.1}", p.0, p.1);
        let mut s = 0.0;
        for w in self.0.windows(2) {
            s += (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) / total;
            if s > a && s < b {
                let _ = write!(d, "L{:.1} {:.1}", w[1].0, w[1].1);
            }
        }
        let q = self.at(b);
        let _ = write!(d, "L{:.1} {:.1}", q.0, q.1);
        d
    }
}

/// A strap of the harness as light: the double gold line of the reins in the key visual.
fn strap(d: &str, w: f32, op: f32, slit: bool) -> String {
    if d.is_empty() || op <= 0.004 {
        return String::new();
    }
    let line = |sw: f32, c: &str, o: f32| {
        format!(
            "<path d=\"{d}\" fill=\"none\" stroke=\"{c}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"{:.3}\"/>",
            o * op
        )
    };
    let mut s = line(w * 4.6, GOLD, 0.07) + &line(w * 2.2, GOLD, 0.16) + &line(w, GOLD, 1.0);
    if slit {
        s += &line(w * 0.26, "#5b4212", 0.9);
    }
    s
}

/// A round junction of the strap, as on the reins.
fn junction(x: f32, y: f32, r: f32, op: f32) -> String {
    format!(
        "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{r:.1}\" fill=\"{NIGHT}\" stroke=\"{GOLD}\" stroke-width=\"{:.1}\" opacity=\"{op:.3}\"/>",
        r * 0.62
    )
}

/// The bright head of a run of light with its tail, on a path.
fn runner(path: &Path, k: f32, tail: f32, w: f32, op: f32) -> String {
    if !(0.0..=1.0 + tail).contains(&k) || op <= 0.004 {
        return String::new();
    }
    let mut s = String::new();
    for (f, o) in [(1.0, 0.25), (0.6, 0.5), (0.25, 1.0)] {
        let d = path.part((k - tail * f).max(0.0), k.min(1.0));
        if !d.is_empty() {
            let _ = write!(
                s,
                "<path d=\"{d}\" fill=\"none\" stroke=\"#fff3cf\" stroke-width=\"{w:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"{:.3}\"/>",
                o * op
            );
        }
    }
    if k <= 1.0 {
        let (x, y) = path.at(k);
        let _ = write!(
            s,
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{:.1}\" fill=\"url(#glow-{})\" opacity=\"{:.3}\"/><circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{:.1}\" fill=\"#ffffff\" opacity=\"{op:.3}\"/>",
            w * 11.0,
            &GOLD[1..],
            0.95 * op,
            w * 0.85
        );
    }
    s
}

fn map(points: &[(f32, f32)]) -> Path {
    Path(points.to_vec())
}

// ---------------------------------------------------------------- drawing in the world

struct Pen<'a> {
    cx: &'a Cx<'a>,
    cam: Cam,
    t: f32,
    out: String,
}

const X: V3 = v(1.0, 0.0, 0.0);
const Y: V3 = v(0.0, 1.0, 0.0);

impl Pen<'_> {
    /// A box-model drawing laid on a plane.
    fn on(&mut self, centre: V3, right: V3, down: V3, w: f32, h: f32, op: f32, el: &El) {
        if op <= 0.003 {
            return;
        }
        if let Some(m) = self.cam.plane(centre, right, down, w, h) {
            let body = render(el, w, h, &Tc::root(TEXT));
            let _ = write!(
                self.out,
                "<g transform=\"{m}\" opacity=\"{:.3}\">{body}</g>",
                op.min(1.0)
            );
        }
    }
    fn facing(&mut self, centre: V3, w: f32, h: f32, op: f32, el: &El) {
        self.on(centre, X, Y, w, h, op, el);
    }
    /// Raw SVG on a plane.
    fn raw(&mut self, centre: V3, right: V3, w: f32, h: f32, op: f32, body: &str) {
        if op > 0.003
            && let Some(m) = self.cam.plane(centre, right, Y, w, h)
        {
            let _ = write!(
                self.out,
                "<g transform=\"{m}\" opacity=\"{:.3}\">{body}</g>",
                op.min(1.0)
            );
        }
    }
    fn light(&mut self, p: V3, r: f32, color: &str, op: f32) {
        if let Some((x, y, k)) = self.cam.point(p) {
            glow(&mut self.out, x, y, r * k, color, op);
        }
    }
    /// A beam: a bright core in two soft sleeves.
    fn beam(&mut self, a: V3, b: V3, color: &str, w: f32, op: f32) {
        if op <= 0.004 {
            return;
        }
        if let (Some([x1, y1, x2, y2]), Some((_, _, k))) = (self.cam.line(a, b), self.cam.point(a.lerp(b, 0.5))) {
            for (sw, o) in [(7.0, 0.07), (3.0, 0.20), (1.0, 1.0)] {
                let _ = write!(
                    self.out,
                    "<path d=\"M{x1:.1} {y1:.1}L{x2:.1} {y2:.1}\" stroke=\"{color}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\" opacity=\"{:.3}\"/>",
                    w * sw * k,
                    o * op.min(1.0)
                );
            }
        }
    }
    /// A solid slab: a lit front face with a darker edge behind it, and its light on the floor.
    fn slab(&mut self, centre: V3, w: f32, h: f32, color: &str, op: f32, content: El) {
        if op <= 0.003 {
            return;
        }
        self.light(
            v(centre.x, centre.y, centre.z + 60.0),
            w.max(h) * 0.85,
            color,
            0.20 * op,
        );
        if let Some((x, y, k)) = self.cam.point(v(centre.x, FLOOR, centre.z)) {
            let _ = write!(
                self.out,
                "<ellipse cx=\"{x:.1}\" cy=\"{y:.1}\" rx=\"{:.1}\" ry=\"{:.1}\" fill=\"url(#glow-{})\" opacity=\"{:.3}\"/>",
                w * 0.75 * k,
                w * 0.09 * k,
                &color[1..],
                0.5 * op
            );
        }
        let edge = div()
            .w(w)
            .h(h)
            .radius(20.0)
            .bg("#0e1118")
            .border(2.0, &alpha(color, "66"));
        self.facing(centre.add(0.0, 0.0, 26.0), w, h, op, &edge);
        let face = content.w(w).h(h).radius(20.0).bg(PANEL).border(2.5, color);
        self.facing(centre, w, h, op, &face);
        // The light catches the top edge.
        let sheen = format!(
            "<rect x=\"22\" y=\"1.2\" width=\"{}\" height=\"2\" fill=\"url(#sheen)\"/>",
            w - 44.0
        );
        self.raw(centre, X, w, h, op * 0.9, &sheen);
    }
    /// A box-model drawing facing the viewer, `k` times its size.
    fn scaled(&mut self, centre: V3, k: f32, w: f32, h: f32, op: f32, el: &El) {
        self.on(centre, v(k, 0.0, 0.0), v(0.0, k, 0.0), w, h, op, el);
    }
    /// A part of the harness: a dashed outline while it is proposed, a slab once it is approved.
    fn part(&mut self, centre: V3, w: f32, h: f32, color: &str, solid: f32, op: f32, content: El) {
        if solid < 1.0 {
            let ghost = content
                .clone()
                .w(w)
                .h(h)
                .radius(20.0)
                .bg("rgba(10,20,44,0.94)")
                .border(3.0, &alpha(color, "b0"))
                .dashed();
            self.facing(centre, w, h, op * (1.0 - solid) * 0.9, &ghost);
        }
        if solid > 0.0 {
            self.slab(centre, w, h, color, op * solid, content);
            // It takes the light as it turns solid.
            self.light(centre, w * 0.8, color, 0.8 * op * solid * (1.0 - solid) * 4.0 * 0.5);
        }
    }
    /// Raw SVG in the pixels of the key visual.
    fn in_picture(&mut self, op: f32, body: &str) {
        let centre = img(IMG.0 / 2.0, IMG.1 / 2.0);
        if op > 0.003
            && let Some(m) = self.cam.plane(centre, v(S, 0.0, 0.0), v(0.0, S, 0.0), IMG.0, IMG.1)
        {
            let _ = write!(self.out, "<g transform=\"{m}\" opacity=\"{op:.3}\">{body}</g>");
        }
    }
    /// Raw SVG on the plane of the frame, in world units from its centre.
    fn in_frame(&mut self, op: f32, body: &str) {
        let body = format!(
            "<g transform=\"translate({} {})\">{body}</g>",
            FRAME.0 / 2.0,
            FRAME.1 / 2.0
        );
        self.raw(v(0.0, 0.0, 0.0), X, FRAME.0, FRAME.1, op, &body);
    }
}

fn centred() -> El {
    col().items(AlignItems::CENTER).justify(JustifyContent::CENTER)
}

fn label(s: &str, size: f32, color: &str) -> El {
    text(s).size(size).weight(600).color(color).nowrap()
}

/// The project's mark beside its name. The mark is wide, so it is set by its height: a little over
/// the capitals, which is where the two look the same size.
fn lockup(cx: &Cx, size: f32, on: f32) -> El {
    row()
        .items(AlignItems::CENTER)
        .gap(size * 0.3)
        .kid(mark(size * 1.3, on))
        .kid(text(cx.s.title).size(size).weight(800).ls(-2.0).color(TEXT).nowrap())
}

/// A tick that draws itself.
fn tick(size: f32, k: f32, color: &str) -> El {
    svg(
        size,
        size,
        format!(
            "<circle cx=\"{0}\" cy=\"{0}\" r=\"{1}\" fill=\"{color}\" opacity=\"{2:.3}\"/><path d=\"M{3} {4}L{5} {6}L{7} {8}\" fill=\"none\" stroke=\"{BG}\" stroke-width=\"{9}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" stroke-dasharray=\"{10}\" stroke-dashoffset=\"{11:.2}\"/>",
            size / 2.0,
            size / 2.0 - 1.0,
            k,
            size * 0.28,
            size * 0.52,
            size * 0.44,
            size * 0.68,
            size * 0.73,
            size * 0.34,
            size * 0.10,
            size,
            size * (1.0 - k)
        ),
    )
}

fn seat(name: &str, does: &str, ic: &str, color: &str, size: f32) -> El {
    let tint = if color == PURPLE { PURPLE_TEXT } else { color };
    let mono = name.is_ascii() && name.chars().all(|c| c.is_ascii_lowercase());
    let n = label(name, size, TEXT);
    centred()
        .gap(4.0)
        .kid(icon(ic, size * 1.55, tint))
        .kid(if mono { n.mono() } else { n })
        .kid(text(does).size(size * 0.78).color(tint).nowrap())
}

// ---------------------------------------------------------------- the horse and the frame

/// The key visual and the light on its reins. It is a still picture: it is moved, cropped and lit,
/// never bent.
fn horse(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let seen = horse_seen(cx, t);
    if seen <= 0.0 {
        return;
    }
    let mut g = format!(
        "<image href=\"{}\" x=\"0\" y=\"0\" width=\"{}\" height=\"{}\"/><rect x=\"-4\" y=\"-4\" width=\"240\" height=\"{}\" fill=\"url(#shore)\"/>",
        KEY_VISUAL,
        IMG.0,
        IMG.1,
        IMG.1 + 8.0
    );
    let (up, low, trace) = (map(&REIN_UP), map(&REIN_LOW), trace_path(opened(cx, t)));
    let first = (t - cx.b("rein")) / (cx.b("frame") - 0.45 - cx.b("rein"));
    let ended = t > cx.b("back");
    // Air, moving past in the open space ahead of the horse: it is going somewhere.
    let run = between(t, cx.b("back") + 0.9, cx.b("back") + 2.4) * (1.0 - 0.6 * ramp(t, cx.b("title"), 1.0));
    if run > 0.0 {
        for n in 0..26u32 {
            let y = 30.0 + 940.0 * hash(n * 7 + 3);
            let speed = 300.0 + 420.0 * hash(n * 7 + 4);
            let x = -700.0 + (hash(n * 7 + 5) * 1300.0 + t * speed) % 1300.0;
            let l = 120.0 + 240.0 * hash(n * 7 + 6);
            // Gone before it reaches the horse.
            let edge = (1.0 - (x - 180.0) / 240.0).clamp(0.0, 1.0) * ((x + 700.0) / 200.0).clamp(0.0, 1.0);
            let c = ["#8FD0FF", GOLD, "#F4EFE4"][n as usize % 3];
            let _ = write!(
                g,
                "<path d=\"M{:.1} {y:.1}H{x:.1}\" stroke=\"{c}\" stroke-width=\"2.4\" stroke-linecap=\"round\" opacity=\"{:.3}\"/>",
                x - l,
                0.26 * run * edge
            );
        }
    }
    // The reins glow where the light has passed.
    let warm = if ended { 1.0 } else { first.clamp(0.0, 1.0) };
    if warm > 0.0 {
        for r in [&up, &low] {
            let _ = write!(
                g,
                "<path d=\"{}\" fill=\"none\" stroke=\"{GOLD}\" stroke-width=\"13\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"0.22\"/>",
                r.part(0.0, warm)
            );
        }
    }
    // The trace the rein becomes.
    let drawn = if ended {
        1.0
    } else {
        between(t, cx.b("frame") - 0.45, cx.b("frame") + 0.05)
    };
    g += &strap(&trace.part(0.0, drawn), 5.0, 1.0, true);
    if drawn > 0.35 {
        g += &junction(458.0, 732.0, 7.0, 1.0);
    }
    if (0.0..1.15).contains(&first) {
        let k = first.powf(1.3);
        g += &runner(&up, k, 0.22, 7.0, 1.0);
        g += &runner(&low, k, 0.22, 7.0, 1.0);
        let (x, y) = up.at(k);
        let _ = write!(
            g,
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"230\" fill=\"url(#glow-{})\" opacity=\"0.34\"/>",
            &GOLD[1..]
        );
    }
    if drawn > 0.0 && drawn < 1.0 {
        g += &runner(&trace, drawn, 0.3, 6.0, 1.0);
    }
    if ended {
        // It keeps running, from the hand to the frame.
        let k = ((t - cx.b("back") - 1.2) / 1.9).max(0.0) % 1.0;
        let on = between(t, cx.b("back") + 1.2, cx.b("back") + 1.8);
        for r in [&up, &low] {
            g += &runner(r, (k * 1.7).min(1.3), 0.25, 5.0, on);
        }
        g += &runner(&trace, k * 1.7 - 0.6, 0.3, 5.0, on);
    }
    p.in_picture(seen, &g);
}

/// How far the frame has opened, at the end, to hold the name.
fn opened(cx: &Cx, t: f32) -> f32 {
    between(t, cx.b("title") - 0.1, cx.b("title") + 1.2)
}
/// The trace, as far as the foot of the frame, which comes down to meet it as the frame opens.
fn trace_path(open: f32) -> Path {
    let mut points = TRACE.to_vec();
    let foot = FRAME.1 / 2.0 + (END_AT.1 + END_FRAME.1 / 2.0 - FRAME.1 / 2.0) * open;
    points[5].1 = FRAME_AT.1 + foot / S;
    Path(points)
}

/// The outline of the frame from where the trace meets its foot, both ways round, in world units
/// from its centre: right half, left half.
fn frame_paths(w: f32, h: f32, foot: f32) -> [Path; 2] {
    let (x, y, c) = (w / 2.0, h / 2.0, 74.0);
    [
        Path(vec![
            (foot, y),
            (x - c, y),
            (x, y - c),
            (x, c - y),
            (x - c, -y),
            (0.0, -y),
        ]),
        Path(vec![
            (foot, y),
            (c - x, y),
            (-x, y - c),
            (-x, c - y),
            (c - x, -y),
            (0.0, -y),
        ]),
    ]
}

fn harness_frame(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let spec = cx.tm.scene("spec").start;
    let measure = cx.tm.scene("measure").start;
    let drawn = between(t, cx.b("frame") - 0.05, cx.b("frame") + 1.15);
    // The camera flies through it to where the spec is written, and out again.
    let here = (1.0 - between(t, spec + 1.0, spec + 1.6)).max(between(t, measure + 0.7, measure + 1.4));
    if drawn <= 0.0 || here <= 0.0 {
        return;
    }
    // At the end it opens to hold the name.
    let open = opened(cx, t);
    let m = |a: f32, b: f32| a + (b - a) * open;
    let (w, h) = (m(FRAME.0, END_FRAME.0), m(FRAME.1, END_FRAME.1));
    let (ox, oy) = (m(0.0, END_AT.0), m(0.0, END_AT.1));
    let foot = (TRACE[5].0 - FRAME_AT.0) * S - ox;
    let set = if t < measure {
        1.0
    } else {
        solid(cx, t, v(0.0, FRAME.1 / 2.0, 0.0))
    };
    // Seen from the horse it is a third of the size, so its line is drawn heavier.
    let far = ((0.9 / p.cam.zoom).ln() / (0.9f32 / 0.39).ln()).clamp(0.0, 1.0);
    let mut g = String::new();
    let halves = frame_paths(w, h, foot);
    for path in &halves {
        let d = path.part(0.0, drawn);
        if set < 1.0 {
            let _ = write!(
                g,
                "<path d=\"{d}\" fill=\"none\" stroke=\"{GOLD}\" stroke-width=\"5\" stroke-dasharray=\"22 16\" stroke-linejoin=\"round\" opacity=\"{:.3}\"/>",
                0.62 * (1.0 - set)
            );
        }
        g += &strap(&d, 13.0 + 9.0 * far, set, far < 0.5);
        if drawn < 1.0 {
            g += &runner(path, drawn, 0.2, 13.0, 1.0);
        }
    }
    for (x, y, from) in [(foot, h / 2.0, 0.0), (w / 2.0, 0.0, 0.5), (-w / 2.0, 0.0, 0.6)] {
        g += &junction(x, y, 17.0, ramp(drawn, from, 0.1) * (0.35 + 0.65 * set));
    }
    // The approval, and after it the work, runs round it.
    let since = t - cx.b("approve") - 0.2;
    if since > 0.0 {
        let k = if since < 1.1 {
            since / 1.0
        } else {
            ((since - 1.1) / 4.2) % 1.25
        };
        for path in &halves {
            g += &runner(path, k, 0.16, 9.0, if since < 1.1 { 1.0 } else { 0.7 });
        }
    }
    let body = format!("<g transform=\"translate({ox:.1} {oy:.1})\">{g}</g>");
    p.in_frame(here, &body);
}

// ---------------------------------------------------------------- the spec

const PAGE: (f32, f32) = (1040.0, 612.0);

/// The requirement on its page. `line` is how far each of its lines has arrived.
fn page(cx: &Cx, t: f32) -> El {
    let s = cx.s;
    let line = |i: usize| ramp(t, cx.b("align") + 0.35 + 0.13 * i as f32, 0.45);
    let size = if cx.ja() { 38.0 } else { 40.0 };
    let rule = || div().h(2.0).bg("#2b3a5c");
    let clause = |i: usize| {
        row()
            .items(AlignItems::BASELINE)
            .gap(24.0)
            .op(line(i + 1))
            .kid(
                text(["Given", "when", "then"][i])
                    .mono()
                    .size(38.0)
                    .weight(600)
                    .color(GREEN)
                    .w(128.0)
                    .no_shrink()
                    .nowrap(),
            )
            .kid(text(s.criterion[i]).size(size).color(TEXT).nowrap())
    };
    let flagged = ramp(t, cx.b("flag") + 0.05, 0.3);
    let answered = ramp(t, cx.b("answer") + 0.55, 0.3);
    let typed = {
        let n = s.answer.chars().count() as f32;
        let k = lerp_clamped(t, cx.b("answer") + 0.05, cx.b("answer") + 0.6, 0.0, n);
        s.answer.chars().take(k as usize).collect::<String>()
    };
    let status = if answered > 0.5 {
        (s.resolved, BLUE)
    } else {
        (s.open, GOLD)
    };
    let mut field = row()
        .h(92.0)
        .no_shrink()
        .items(AlignItems::CENTER)
        .pad(0.0, 28.0)
        .radius(14.0)
        .kid(text(typed.clone()).size(size).weight(600).color(BLUE).nowrap());
    field = if typed.is_empty() {
        field.border(3.0, if flagged > 0.5 { GOLD } else { "#5a6a8c" }).dashed()
    } else {
        field.border(3.0, BLUE).bg("rgba(168,218,220,0.10)")
    };
    col()
        .w(PAGE.0)
        .h(PAGE.1)
        .pad(if cx.ja() { 28.0 } else { 38.0 }, 52.0)
        .gap(if cx.ja() { 18.0 } else { 20.0 })
        .radius(22.0)
        .bg(PANEL)
        .border(3.0, "#4b608f")
        .kid(
            row()
                .items(AlignItems::CENTER)
                .gap(26.0)
                .op(line(0))
                .kid(
                    text("FR-01")
                        .mono()
                        .size(42.0)
                        .weight(700)
                        .color(BG)
                        .pad(5.0, 20.0)
                        .radius(10.0)
                        .bg(GREEN)
                        .nowrap(),
                )
                .kid(label(s.requirement, 52.0, TEXT)),
        )
        .kid(rule())
        .kids((0..3).map(clause))
        .kid(rule())
        .kid(
            row()
                .items(AlignItems::CENTER)
                .gap(20.0)
                .op(line(4))
                .kid(text(s.question).size(size).color(TEXT).nowrap())
                .kid(
                    text("OI-01")
                        .mono()
                        .size(30.0)
                        .weight(700)
                        .color(status.1)
                        .ml_auto()
                        .op(flagged)
                        .nowrap(),
                ),
        )
        .kid(
            field.op(line(5)).relative().kid(
                text(status.0)
                    .size(34.0)
                    .weight(700)
                    .color(BG)
                    .pad(4.0, 20.0)
                    .radius(10.0)
                    .bg(status.1)
                    .ml_auto()
                    .op(flagged)
                    .nowrap(),
            ),
        )
}

/// Where the page is: written behind the frame, then carried out to be measured, then one of the
/// tiles the agents work on. Place, scale, presence.
fn page_pose(cx: &Cx, t: f32) -> (V3, f32, f32) {
    let out = between(
        t,
        cx.tm.scene("measure").start - 0.05,
        cx.tm.scene("measure").start + 1.35,
    );
    let down = between(t, cx.b("code") - 0.35, cx.b("code") + 0.6);
    let at = SPEC.lerp(SLOT, out).lerp(v(TILE_X[3], TILE_Y, 0.0), down);
    (
        at,
        (1.0 - 0.48 * out) * (1.0 - 0.68 * down),
        1.0 - between(down, 0.15, 0.7),
    )
}
const SLOT: V3 = v(-90.0, 16.0, 0.0);

fn spec(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let start = cx.tm.scene("spec").start;
    // Three sources, each its own shape and at its own angle.
    let names = ["meeting-notes.md", "old-policy.pdf", "interview.txt"];
    let icons = ["clipboard-document-list", "document-text", "chat-bubble-left-ellipsis"];
    let paper = ["#1b2747", "#2c3047", "#1d3145"];
    let place = [
        (v(-590.0, -40.0, -160.0), -0.13f32),
        (v(10.0, -84.0, 140.0), 0.05),
        (v(600.0, -20.0, -120.0), 0.12),
    ];
    let al = cx.b("align");
    let gather = between(t, al, al + 0.9);
    let bar = |i: usize, l: usize| {
        (
            -150.0 + 24.0 * (l % 2) as f32,
            -92.0 + 58.0 * l as f32,
            150.0 + 110.0 * hash((i * 9 + l) as u32 + 40),
        )
    };
    for i in 0..3 {
        let on = ramp(t, start + 0.95 + 0.16 * i as f32, 0.7);
        let (c, a) = place[i];
        let drift = (t * 0.7 + i as f32 * 2.0).sin() * 8.0;
        let c = SPEC
            .add(c.x, c.y + drift + 120.0 * (1.0 - on), c.z)
            .lerp(SPEC.add(c.x * 0.5, 0.0, 200.0), gather);
        let a = a * (1.0 - gather);
        let (sn, cs) = a.sin_cos();
        let mut lines = String::new();
        for l in 0..5 {
            let (x, y, w) = bar(i, l);
            let _ = write!(
                lines,
                "<rect x=\"{:.0}\" y=\"{:.0}\" width=\"{w:.0}\" height=\"16\" rx=\"8\" fill=\"#8fa3c9\" opacity=\"{:.3}\"/>",
                x + 215.0,
                y + 270.0,
                0.75 * (1.0 - gather)
            );
        }
        let sheet = div()
            .relative()
            .w(430.0)
            .h(540.0)
            .radius(18.0)
            .bg(paper[i])
            .border(3.0, ["#5d739f", "#a08a4a", "#4f8a96"][i])
            .kid(svg(430.0, 540.0, lines).abs(Some(0.0), None, None, Some(0.0)))
            .kid(
                col()
                    .pad(34.0, 34.0)
                    .gap(14.0)
                    .kid(icon(icons[i], 62.0, "#c9d6f2"))
                    .kid(text(names[i]).mono().size(36.0).weight(600).color(TEXT).nowrap()),
            );
        p.on(
            c,
            v(cs, sn, 0.0),
            v(-sn, cs, 0.0),
            430.0,
            540.0,
            on * (1.0 - between(t, al + 0.25, al + 0.85)),
            &sheet,
        );
    }
    // Their lines leave the sheets and fall into place, one under the other.
    for i in 0..3 {
        for l in 0..5 {
            let k = between(t, al + 0.05 * l as f32 + 0.04 * i as f32, al + 0.75 + 0.05 * l as f32);
            let fade = 1.0 - between(t, al + 0.75, al + 1.15);
            if k <= 0.0 || fade <= 0.0 {
                continue;
            }
            let (x, y, w) = bar(i, l);
            let from = SPEC.add(place[i].0.x + x, place[i].0.y + y, place[i].0.z - 10.0);
            let row_ = (l + i) % 5;
            let to = SPEC.add(-450.0 + 310.0 * i as f32, -190.0 + 72.0 * row_ as f32, -20.0);
            let a = from.lerp(to, k).add(0.0, -70.0 * (k * std::f32::consts::PI).sin(), 0.0);
            let c = if k > 0.7 { GREEN } else { "#9fb4dc" };
            if let (Some([x1, y1, x2, y2]), Some((_, _, z))) = (p.cam.line(a, a.add(w, 0.0, 0.0)), p.cam.point(a)) {
                let _ = write!(
                    p.out,
                    "<path d=\"M{x1:.1} {y1:.1}L{x2:.1} {y2:.1}\" stroke=\"{c}\" stroke-width=\"{:.1}\" stroke-linecap=\"round\" opacity=\"{fade:.3}\"/>",
                    16.0 * z
                );
            }
        }
    }
    let on = ramp(t, al + 0.45, 0.6);
    if on > 0.0 {
        let (at, k, op) = page_pose(cx, t);
        p.light(at.add(0.0, 0.0, 80.0), 900.0 * k, "#4b608f", 0.4 * on * op);
        let el = page(cx, t);
        p.scaled(at, k * (0.96 + 0.04 * on), PAGE.0, PAGE.1, on * op, &el);
    }
    // Read by a person and by an agent, the same page.
    let r = ramp(t, cx.b("readers"), 0.5) * (1.0 - ramp(t, cx.b("empty") - 0.1, 0.4));
    if r > 0.0 {
        for (x, color, ic, name) in [(-770.0, BLUE, "user", cx.s.people), (770.0, PURPLE, "cpu-chip", "AI")] {
            let c = SPEC.add(x, -20.0, -20.0);
            let edge = SPEC.add(if x < 0.0 { -524.0 } else { 524.0 }, -20.0, -20.0);
            p.beam(c, c.lerp(edge, r), color, 5.0, r);
            let tint = if color == PURPLE { PURPLE_TEXT } else { color };
            let el = centred()
                .w(210.0)
                .h(210.0)
                .circle()
                .bg(PANEL)
                .border(5.0, color)
                .kid(icon(ic, 92.0, tint))
                .kid(label(name, 40.0, TEXT));
            p.light(c, 260.0, color, 0.5 * r);
            p.scaled(c, 0.8 + 0.2 * r, 210.0, 210.0, r, &el);
        }
    }
    // The agent comes to the empty field, leaves it empty, and raises the question instead.
    let field = SPEC.add(-390.0, 190.0, -30.0);
    let come = between(t, cx.b("probe") - 0.7, cx.b("probe"));
    let away = between(t, cx.b("flag") - 0.55, cx.b("flag") + 0.05);
    let gone = ramp(t, cx.b("answer") - 0.5, 0.4);
    if come > 0.0 && gone < 1.0 {
        let c = field
            .add(420.0 * (1.0 - come), 190.0 * (1.0 - come), 0.0)
            .lerp(SPEC.add(560.0, 150.0, -30.0), away);
        p.light(c, 190.0, PURPLE, 0.75 * come * (1.0 - gone));
        let el = centred()
            .w(92.0)
            .h(92.0)
            .circle()
            .bg("#1b1030")
            .border(4.0, PURPLE)
            .kid(icon("cpu-chip", 54.0, PURPLE_TEXT));
        p.facing(c, 92.0, 92.0, come * (1.0 - gone), &el);
        let ping = (t - cx.b("flag")) / 0.7;
        if (0.0..1.0).contains(&ping) {
            let c = SPEC.add(420.0, 190.0, -30.0);
            p.light(c, 260.0, GOLD, 1.0 - ping);
        }
    }
    // A person answers it.
    let person = between(t, cx.b("answer") - 0.6, cx.b("answer"));
    if person > 0.0 && t < cx.tm.scene("measure").start + 0.6 {
        let op = person * (1.0 - ramp(t, cx.tm.scene("measure").start, 0.3));
        let c = SPEC.add(-610.0 - 130.0 * (1.0 - person), 190.0, -30.0);
        p.light(c, 230.0, BLUE, 0.7 * op);
        p.beam(c, SPEC.add(-470.0, 190.0, -30.0), BLUE, 5.0, op);
        let el = centred()
            .w(120.0)
            .h(120.0)
            .circle()
            .bg(PANEL)
            .border(5.0, BLUE)
            .kid(icon("user", 70.0, BLUE));
        p.facing(c, 120.0, 120.0, op, &el);
    }
}

// ---------------------------------------------------------------- the fitting

const MODULES: [&str; 3] = ["requests/", "approvals/", "web/"];

/// The measuring line's place, left to right.
fn ruler(cx: &Cx, t: f32) -> f32 {
    let (a, b) = (cx.b("scan"), cx.b("outline"));
    if t < b {
        -850.0 + 1080.0 * ((t - a) / (b - a)).clamp(0.0, 1.0)
    } else {
        230.0 + 620.0 * between(t, b - 0.35, b + 1.0)
    }
}

/// The repository's modules, and the tiles they become under the team, with the spec beside them.
fn modules(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let start = cx.tm.scene("measure").start;
    let line = ruler(cx, t);
    let down = between(t, cx.b("code") - 0.35, cx.b("code") + 0.6);
    let gone = team_gone(cx, t);
    for i in 0..4 {
        let on = if i < 3 {
            ramp(t, start + 0.75 + 0.12 * i as f32, 0.6)
        } else {
            between(down, 0.4, 0.95)
        } * gone;
        if on <= 0.0 {
            continue;
        }
        let tile = v(TILE_X[i], TILE_Y, 0.0);
        let from = v(-610.0, -150.0 + 176.0 * i as f32, 0.0);
        let c = if i < 3 { from.lerp(tile, down) } else { tile };
        let (w, h) = (TILE.0, if i < 3 { 152.0 + (TILE.1 - 152.0) * down } else { TILE.1 });
        let read = i < 3 && line > -560.0 + 40.0 * i as f32;
        // The module the work is in: its rules load, the others stay quiet.
        let load = ramp(t, cx.b("module") + 0.45, 0.4) * (1.0 - ramp(t, cx.b("graph"), 0.3));
        let mine = i == 1;
        let quiet = load * (1.0 - ramp(t, cx.b("launch") - 0.3, 0.6));
        let other = between(t, cx.b("research") - 0.1, cx.b("research") + 0.3)
            * (1.0 - between(t, cx.b("settle") - 0.1, cx.b("settle") + 0.3));
        // Out of the way while the hook is the only thing to look at.
        let aside = between(t, cx.b("launch") - 0.6, cx.b("launch") - 0.1)
            * (1.0 - between(t, cx.b("read") - 0.4, cx.b("read") + 0.4));
        let set = if i < 3 { solid(cx, t, tile) } else { 0.0 };
        let name = if i == 3 {
            "docs/specs/".to_string()
        } else if set > 0.5 {
            format!("{}CLAUDE.md", MODULES[i])
        } else {
            MODULES[i].to_string()
        };
        let long = line_width(Fam::Mono, 38.0, 600, &name) > w - 44.0;
        let mut el = col()
            .w(w)
            .h(h)
            .items(AlignItems::CENTER)
            .justify(JustifyContent::CENTER)
            .gap(8.0)
            .radius(16.0)
            .bg("#111c38")
            .border(3.0, if read || down > 0.0 || i == 3 { GREEN } else { "#4b608f" })
            .kid(
                text(name)
                    .mono()
                    .size(if long { 30.0 } else { 38.0 })
                    .weight(600)
                    .color(TEXT)
                    .nowrap(),
            );
        if mine && load > 0.0 {
            el = el.kid(
                row()
                    .items(AlignItems::CENTER)
                    .gap(12.0)
                    .op(load)
                    .kid(icon("document-check", 36.0, GREEN))
                    .kid(label(cx.s.loaded, 32.0, GREEN)),
            );
        } else if down < 1.0 && i < 3 {
            let bars: String = (0..2)
                .map(|l| {
                    format!(
                        "<rect x=\"{}\" y=\"{}\" width=\"{:.0}\" height=\"12\" rx=\"6\" fill=\"{}\" opacity=\"0.85\"/>",
                        26 * l,
                        l * 26,
                        150.0 + 120.0 * hash((i * 5 + l) as u32 + 9),
                        if read { GREEN } else { "#6f82ab" }
                    )
                })
                .collect();
            el = el.kid(svg(300.0, 40.0 * (1.0 - down), bars).op(1.0 - (down * 2.0).min(1.0)));
        }
        if mine {
            p.light(c.add(0.0, 0.0, 30.0), 420.0, GREEN, 0.75 * quiet);
        }
        p.facing(
            c,
            w,
            h,
            on * (1.0 - 0.7 * other) * (1.0 - aside) * if mine { 1.0 } else { 1.0 - 0.68 * quiet },
            &el,
        );
    }
    // What the two things on the table are.
    let named = ramp(t, start + 0.9, 0.5) * (1.0 - (down * 3.0).min(1.0));
    for (x, y, name) in [(-610.0, -290.0, cx.s.your_code), (SLOT.x, -240.0, cx.s.the_spec)] {
        p.facing(
            v(x, y, 0.0),
            420.0,
            60.0,
            named,
            &centred().w(420.0).h(60.0).kid(label(name, 44.0, DIM)),
        );
    }
}

/// The measuring line: it reads what is there and leaves the outline of a team behind it.
fn measure(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let x = ruler(cx, t);
    let on = ramp(t, cx.b("scan") - 0.2, 0.3) * (1.0 - ramp(t, cx.b("outline") + 1.0, 0.4));
    if on <= 0.0 {
        return;
    }
    let mut g = format!(
        "<rect x=\"{:.1}\" y=\"-345\" width=\"190\" height=\"690\" fill=\"url(#wake)\"/><rect x=\"{:.1}\" y=\"-352\" width=\"7\" height=\"704\" rx=\"3.5\" fill=\"{GOLD}\"/>",
        x - 190.0,
        x - 3.5
    );
    let mut at = -850.0;
    let mut n = 0;
    while at <= x {
        let l = if n % 5 == 0 { 30 } else { 15 };
        let _ = write!(g, "<path d=\"M{at} -352v{l}\" stroke=\"{GOLD}\" stroke-width=\"4\"/>");
        at += 34.0;
        n += 1;
    }
    p.light(v(x, 0.0, -10.0), 360.0, GOLD, 0.5 * on);
    p.in_frame(on, &g);
}

type Seat = (&'static str, &'static str, &'static str);

/// The seats each purpose gets by default (harness-bootstrap/reference/roster.md, the purpose table).
fn seats(cx: &Cx, purpose: usize) -> Vec<Seat> {
    let s = cx.s;
    let main = (s.main_session.0, s.main_session.1, "command-line");
    let reviewer = ("reviewer", s.read_only, "eye");
    let researcher = ("researcher", s.researcher, "magnifying-glass");
    let checker = ("checker", s.read_only, "document-check");
    let strategist = ("strategist", s.strategist, "scale");
    let writer = ("writer", s.writer, "document-text");
    match purpose {
        0 => vec![main, reviewer],
        1 => vec![researcher, checker],
        2 => vec![strategist, researcher, checker],
        _ => vec![writer, checker],
    }
}

fn seat_x(n: usize, i: usize) -> f32 {
    if n == 2 {
        [-270.0, 270.0, 270.0][i]
    } else {
        [-520.0, 0.0, 520.0][i]
    }
}
const SEAT: (f32, f32) = (450.0, 226.0);

/// The outline of the team, changing with what the project is for.
fn fit(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let order = [
        (cx.b("code"), 0usize),
        (cx.b("research"), 1),
        (cx.b("strategy"), 2),
        (cx.b("docs"), 3),
        (cx.b("settle"), 0),
    ];
    let step = order.iter().rposition(|&(at, _)| t >= at).unwrap_or(0);
    let (since, purpose) = order[step];
    let before = if step == 0 { 0 } else { order[step - 1].1 };
    let now = seats(cx, purpose);
    // The first outline is the one the measuring line drew.
    let moved = between(t, cx.b("code") - 0.35, cx.b("code") + 0.6);
    for (i, &(name, does, ic)) in now.iter().enumerate() {
        // Every team appears in its own places: a card that slid to them would cross another.
        let c = v(seat_x(now.len(), i), -10.0, 0.0);
        let first = v(585.0, -128.0 + 262.0 * i as f32, 0.0);
        let c = first.lerp(c, moved);
        let shown = if step == 0 {
            ramp(t, cx.b("outline") + 0.25 + 0.2 * i as f32, 0.5)
        } else if now.len() == seats(cx, before).len() && name == seats(cx, before)[i].0 {
            1.0
        } else {
            ramp(t, since + 0.03, 0.22)
        };
        let size = if name.is_ascii() { 46.0 } else { 44.0 };
        p.part(
            c,
            SEAT.0,
            SEAT.1,
            PURPLE,
            0.0,
            shown,
            seat(name, does, ic, PURPLE, size),
        );
        if step > 0 {
            p.light(c, 330.0, PURPLE, 0.45 * (1.0 - ramp(t, since, 0.6)));
        }
    }
    let tabs = ramp(t, cx.b("code") + 0.05, 0.4);
    let el = row()
        .w(1600.0)
        .h(120.0)
        .items(AlignItems::CENTER)
        .justify(JustifyContent::CENTER)
        .gap(34.0)
        .kids(cx.s.purposes.iter().enumerate().map(|(i, name)| {
            let on = i == purpose;
            col()
                .items(AlignItems::CENTER)
                .gap(8.0)
                .pad(0.0, 18.0)
                .kid(
                    text(*name)
                        .size(62.0)
                        .weight(700)
                        .color(if on { TEXT } else { "#6b7ca3" })
                        .nowrap(),
                )
                .kid(
                    div()
                        .w(96.0)
                        .h(7.0)
                        .radius(3.5)
                        .bg(if on { GOLD } else { "rgba(0,0,0,0)" }),
                )
        }));
    p.facing(v(0.0, -262.0, 0.0), 1600.0, 120.0, tabs, &el);
}

// ---------------------------------------------------------------- the harness at work

/// How much of what is inside the frame is there: it makes room for the app's own picture of the
/// harness, comes back for the last look, and leaves the frame to the name.
fn team_gone(cx: &Cx, t: f32) -> f32 {
    let app = app_seen(cx, t);
    (1.0 - app) * (1.0 - ramp(t, cx.b("title") - 0.3, 0.45))
}
fn app_seen(cx: &Cx, t: f32) -> f32 {
    between(t, cx.b("graph") + 0.15, cx.b("graph") + 0.75) * (1.0 - between(t, cx.b("back") + 0.1, cx.b("back") + 0.8))
}

/// The straps inside the frame, from the parts to the seats: in frame units.
fn straps() -> [Path; 6] {
    [
        // rules to the main session
        map(&[(PLATE_X[0], -351.0), (PLATE_X[0], LANE - 113.0)]),
        // the hooks hang over the lane every command takes
        map(&[(0.0, -351.0), (0.0, COMMAND_Y - 60.0)]),
        // the board to the person
        map(&[
            (PLATE_X[2], -351.0),
            (PLATE_X[2], -270.0),
            (HUMAN.x, -200.0),
            (HUMAN.x, LANE - 113.0),
        ]),
        // the work: main session, reviewer, person
        map(&[(MAIN.x + 200.0, LANE), (REVIEWER.x - 180.0, LANE)]),
        map(&[(REVIEWER.x + 180.0, LANE), (HUMAN.x - 135.0, LANE)]),
        // the main session to the module it works in
        map(&[
            (MAIN.x, LANE + 113.0),
            (MAIN.x, 142.0),
            (MAIN.x + 40.0, 182.0),
            (TILE_X[1] - 40.0, 182.0),
            (TILE_X[1], 210.0),
            (TILE_X[1], TILE_Y - TILE.1 / 2.0),
        ]),
    ]
}

fn harness(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let gone = team_gone(cx, t);
    let ended = ramp(t, cx.b("title") - 0.3, 0.45);
    let enter = between(t, cx.tm.scene("parts").start - 0.1, cx.tm.scene("parts").start + 0.9);
    // Straps first: they lie under the parts.
    let paths = straps();
    let wired = between(t, cx.b("board") + 0.3, cx.b("board") + 1.1);
    let set = solid(cx, t, v(0.0, 200.0, 0.0));
    let mut g = String::new();
    for path in &paths {
        let d = path.part(0.0, wired);
        if set < 1.0 && !d.is_empty() {
            let _ = write!(
                g,
                "<path d=\"{d}\" fill=\"none\" stroke=\"{GOLD}\" stroke-width=\"4\" stroke-dasharray=\"14 12\" opacity=\"{:.3}\"/>",
                0.45 * (1.0 - set)
            );
        }
        g += &strap(&d, 7.0, set, false);
    }
    // Work running through them, from the first moment it may.
    if t > cx.b("work") {
        let s = t - cx.b("work");
        let calm = 1.0 - 0.75 * ramp(t, cx.b("read") - 0.2, 0.6) * (1.0 - ramp(t, cx.b("back"), 0.6));
        for (i, (path, every, off)) in [
            (&paths[2], 2.6, 0.0),
            (&paths[0], 2.6, 0.7),
            (&paths[5], 1.9, 0.9),
            (&paths[3], 2.2, 1.3),
            (&paths[4], 2.2, 2.0),
            (&paths[1], 3.4, 0.4),
        ]
        .into_iter()
        .enumerate()
        {
            let s = s - off;
            if s > 0.0 {
                let k = (s % every) / 0.95;
                let o = if i == 2 || i == 1 { 1.0 } else { calm };
                g += &runner(path, k, 0.35, 7.0, o);
            }
        }
        // The rules of one module, on their way to it.
        let k = (t - cx.b("module")) / 0.5;
        g += &runner(&paths[5], k, 0.5, 12.0, 1.0);
    }
    p.in_frame(gone, &g);

    // The parts, clicked into the top of the frame.
    let icons = ["document-text", "shield-check", "list-bullet"];
    let where_ = [".claude/rules/", ".claude/hooks/", "docs/tasks/master-plan.md"];
    for i in 0..3 {
        let at = cx.b(["rules", "hooks", "board"][i]);
        let k = ramp(t, at - 0.28, 0.42);
        if k <= 0.0 || ended >= 1.0 {
            continue;
        }
        let home = v(PLATE_X[i], -FRAME.1 / 2.0, -12.0);
        let c = home.add(0.0, -330.0 * (1.0 - k), 0.0);
        // The hook that refuses shows it, and only then is anything red.
        let hot = if i == 1 {
            ramp(t, cx.b("hit"), 0.08) * (1.0 - between(t, cx.b("hit") + 1.5, cx.b("hit") + 2.0))
        } else {
            0.0
        };
        let color = if hot > 0.5 { RED } else { GREEN };
        let content = row()
            .items(AlignItems::CENTER)
            .justify(JustifyContent::CENTER)
            .gap(22.0)
            .kid(icon(icons[i], 66.0, color).no_shrink())
            .kid(
                col().kid(label(cx.s.parts[i], 44.0, TEXT)).kid(
                    text(where_[i])
                        .mono()
                        .size(if i == 2 { 25.0 } else { 30.0 })
                        .color(DIM)
                        .nowrap(),
                ),
            );
        p.part(
            c,
            PLATE.0,
            PLATE.1,
            color,
            solid(cx, t, home),
            k * (1.0 - ended),
            content,
        );
        let click = (t - at) / 0.5;
        if (0.0..1.0).contains(&click) {
            p.light(home, 420.0, GOLD, 0.9 * (1.0 - click));
        }
    }

    // The seats.
    let seat_at = |i: usize| v(seat_x(2, i), -10.0, 0.0).lerp([MAIN, REVIEWER][i], enter);
    for i in 0..2 {
        let (name, does, ic) = seats(cx, 0)[i];
        let c = seat_at(i);
        let w = SEAT.0 + ([400.0, 360.0][i] - SEAT.0) * enter;
        let busy = if i == 1 {
            ramp(t, cx.b("read"), 0.4) * (1.0 - ramp(t, cx.b("merge"), 0.5))
        } else {
            0.0
        };
        p.light(c, 420.0, PURPLE, 0.45 * busy * gone);
        let mut el = seat(name, does, ic, PURPLE, if name.is_ascii() { 44.0 } else { 42.0 }).relative();
        if i == 1 {
            let ok = ramp(t, cx.b("passed"), 0.35) * (1.0 - ramp(t, cx.b("graph"), 0.3));
            el = el.kid(
                tick(62.0, ok, GREEN)
                    .abs(Some(18.0), Some(18.0), None, None)
                    .op(ok.min(1.0)),
            );
        }
        p.part(c, w, SEAT.1, PURPLE, solid(cx, t, c), gone, el);
    }
    // The person is not a part of the harness, so is never an outline.
    let person = ramp(t, cx.b("plan") + 0.1, 0.6);
    if person > 0.0 {
        p.slab(
            HUMAN.add(160.0 * (1.0 - person), 0.0, 0.0),
            270.0,
            SEAT.1,
            BLUE,
            person * gone,
            seat(cx.s.you, cx.s.you_decide, "user", BLUE, 44.0),
        );
    }
}

/// Tall enough for every file the approval lets the harness write: the plan leaves none out.
const PLAN_H: f32 = 750.0;

/// The plan, and the one press that lets it be written.
fn plan(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let shown = ramp(t, cx.b("plan"), 0.6) * (1.0 - between(t, cx.b("approve") + 0.35, cx.b("approve") + 0.85));
    if shown <= 0.0 {
        return;
    }
    let _ = write!(
        p.out,
        "<rect width=\"1920\" height=\"1080\" fill=\"{NIGHT}\" opacity=\"{:.3}\"/>",
        0.55 * shown
    );
    let ok = t >= cx.b("approve");
    let press = if (0.0..0.2).contains(&(t - cx.b("approve"))) {
        0.95
    } else {
        1.0
    };
    let mut card = col()
        .w(760.0)
        .h(PLAN_H)
        .pad(if cx.ja() { 24.0 } else { 28.0 }, 46.0)
        .gap(if cx.ja() { 8.0 } else { 12.0 })
        .kid(label(cx.s.plan, 54.0, TEXT));
    for (i, path) in [
        "reviewer",
        ".claude/rules/",
        ".claude/hooks/",
        "docs/tasks/master-plan.md",
        "requests/CLAUDE.md",
        "approvals/CLAUDE.md",
        "web/CLAUDE.md",
    ]
    .iter()
    .enumerate()
    {
        card = card.kid(
            row()
                .gap(20.0)
                .items(AlignItems::CENTER)
                .enter(t, cx.b("plan") + 0.3 + 0.11 * i as f32, 0.35, 14.0)
                .kid(text("+").mono().size(40.0).weight(700).color(GREEN))
                .kid(text(*path).mono().size(38.0).color(TEXT).nowrap()),
        );
    }
    // Offered, never assumed.
    card = card.kid(
        row()
            .gap(18.0)
            .items(AlignItems::CENTER)
            .enter(t, cx.b("plan") + 1.2, 0.35, 14.0)
            .kid(div().w(34.0).h(34.0).radius(7.0).border(3.5, DIM).no_shrink())
            .kid(text(cx.s.team_pack).size(38.0).color(DIM).nowrap())
            .kid(
                text(cx.s.optional)
                    .size(30.0)
                    .color(DIM)
                    .pad(3.0, 16.0)
                    .radius(9.0)
                    .border(2.0, "#4b608f")
                    .nowrap(),
            ),
    );
    card = card.kid(
        row()
            .mt_auto()
            .h(92.0)
            .no_shrink()
            .items(AlignItems::CENTER)
            .justify(JustifyContent::CENTER)
            .gap(18.0)
            .radius(16.0)
            .bg(if ok { BLUE } else { "rgba(168,218,220,0.14)" })
            .border(3.0, BLUE)
            .pct_scale(0.0, press)
            .kid(icon(
                if ok { "check-circle" } else { "user" },
                52.0,
                if ok { BG } else { BLUE },
            ))
            .kid(label(
                if ok { cx.s.approved } else { cx.s.approve },
                48.0,
                if ok { BG } else { BLUE },
            )),
    );
    let c = v(-90.0, -12.0 + 50.0 * (1.0 - ramp(t, cx.b("plan"), 0.6)), -240.0);
    p.slab(c, 760.0, PLAN_H, BLUE, shown, card);
    let since = t - cx.b("approve");
    if since > 0.0 {
        p.light(
            c.add(0.0, 270.0, -10.0),
            700.0,
            BLUE,
            0.9 * (1.0 - ramp(since, 0.0, 0.9)),
        );
    }
}

/// The approval as it travels out over the parts it lets be written.
fn approval(p: &mut Pen) {
    let since = p.t - p.cx.b("approve") - 0.12;
    if !(0.0..1.1).contains(&since) {
        return;
    }
    let k = since / 1.1;
    let body: String = [0.0f32, 0.1]
        .iter()
        .map(|d| {
            format!(
                "<ellipse cx=\"0\" cy=\"0\" rx=\"{:.1}\" ry=\"{:.1}\" fill=\"none\" stroke=\"{BLUE}\" stroke-width=\"{:.1}\" opacity=\"{:.3}\"/>",
                1500.0 * (k - d).max(0.0),
                1000.0 * (k - d).max(0.0),
                10.0 * (1.0 - k) + 2.0,
                0.7 * (1.0 - k)
            )
        })
        .collect();
    p.in_frame(1.0, &body);
}

// With --force last the settings.json deny rule, a literal prefix, does not match: this is exactly
// the push that only the hook stops (README.md, the layers table).
const COMMAND: &str = "git push origin main --force";

/// The command that is refused: a side lane, one short knock, while the work below goes on.
fn refused(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let (hit, launch) = (cx.b("hit"), cx.b("launch"));
    let out = between(t, hit + 1.5, hit + 2.0);
    if t < launch || out >= 1.0 {
        return;
    }
    let here = 1.0 - out;
    let w = line_width(Fam::Mono, 42.0, 600, COMMAND).ceil() + 60.0;
    let k = ((t - launch) / (hit - launch)).clamp(0.0, 1.0);
    let since = t - hit;
    let stop = -26.0;
    let right = if since < 0.0 {
        stop - 90.0 * (1.0 - k * k)
    } else {
        stop - 26.0 * ramp(t, hit, 0.35)
    };
    let struck = ramp(t, hit, 0.1);
    let c = v(right - w / 2.0, COMMAND_Y, -20.0);
    let el = centred()
        .w(w)
        .h(92.0)
        .radius(16.0)
        .bg("#1b1030")
        .border(4.0, if since >= 0.0 { RED } else { PURPLE })
        .kid(text(COMMAND).mono().size(42.0).weight(600).color(TEXT).nowrap());
    p.facing(
        c,
        w,
        92.0,
        ramp(t, launch, 0.25) * here * (1.0 - 0.45 * ramp(t, hit + 0.5, 0.6)),
        &el,
    );
    if since < 0.0 {
        return;
    }
    // What comes down from the hooks.
    let flash = (-5.0 * since).exp();
    p.light(
        v(0.0, COMMAND_Y, -30.0),
        300.0 + 260.0 * flash,
        RED,
        (0.3 + 0.7 * flash) * here,
    );
    let mut g = format!(
        "<rect x=\"-11\" y=\"-351\" width=\"22\" height=\"{:.1}\" rx=\"9\" fill=\"{RED}\"/>",
        160.0 * struck
    );
    let ring = since / 0.55;
    if ring < 1.0 {
        let _ = write!(
            g,
            "<circle cx=\"0\" cy=\"{COMMAND_Y}\" r=\"{:.1}\" fill=\"none\" stroke=\"#ffb3b5\" stroke-width=\"{:.1}\" opacity=\"{:.3}\"/>",
            20.0 + 150.0 * ramp(ring, 0.0, 1.0),
            9.0 * (1.0 - ring) + 1.0,
            1.0 - ring
        );
    }
    p.in_frame(here, &g);
    let stamp = ramp(t, hit + 0.06, 0.25);
    let el = col()
        .w(560.0)
        .h(150.0)
        .justify(JustifyContent::CENTER)
        .gap(2.0)
        .kid(
            text(cx.s.blocked)
                .size(66.0)
                .lh(1.1)
                .weight(800)
                .ls(3.0)
                .color("#ff5a5d")
                .nowrap(),
        )
        .kid(text("guard-destructive.sh").mono().size(34.0).color("#ffb3b5").nowrap());
    p.scaled(
        v(320.0, COMMAND_Y + 2.0, -20.0),
        1.12 - 0.12 * stamp,
        560.0,
        150.0,
        stamp * here,
        &el,
    );
}

const DIFF_LINES: [(&str, bool); 4] = [
    ("def reject(req, reason):", false),
    ("  if not reason:", true),
    ("    raise ReasonRequired()", true),
    ("  req.status = \"Rejected\"", false),
];

/// The change: read line by line without a mark being made on it, then merged by a person.
fn change(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let on = between(t, cx.b("read") - 0.35, cx.b("read") + 0.35);
    let gone = 1.0 - ramp(t, cx.b("graph") - 0.05, 0.4);
    if on <= 0.0 || gone <= 0.0 {
        return;
    }
    let merged = cx.b("merge");
    // main, outside the frame: the way out is open once a person opens it.
    let far = between(t, cx.b("passed") + 0.1, merged) * gone;
    const TIP: (f32, f32) = (1480.0, -215.0);
    if far > 0.0 {
        let tip = v(TIP.0 - 100.0, TIP.1, 0.0);
        p.beam(v(960.0, TIP.1, 0.0), tip, GREEN, 6.0, 0.8 * far);
        p.facing(
            v(1165.0, TIP.1 - 95.0, 0.0),
            300.0,
            90.0,
            far,
            &centred()
                .w(300.0)
                .h(90.0)
                .kid(text("main").mono().size(64.0).weight(700).color(GREEN)),
        );
    }
    let go = between(t, merged + 0.12, merged + 1.0);
    let arrived = ramp(t, merged + 0.92, 0.4);
    if go > 0.0 {
        let way = map(&[
            (HUMAN.x + 135.0, LANE),
            (1190.0, LANE),
            (1190.0 + LANE - TIP.1, TIP.1),
            TIP,
        ]);
        let g = strap(&way.part(0.0, go), 9.0, 1.0, false) + &runner(&way, go, 0.4, 13.0, 1.0 - arrived);
        p.in_frame(gone, &g);
        // The change lands, and the whole of main lights up: this is the bright moment of the story.
        if arrived > 0.0 {
            let from = v(TIP.0, TIP.1, 0.0);
            p.beam(from, from.lerp(v(960.0, TIP.1, 0.0), arrived), GOLD, 11.0, gone);
        }
        p.light(
            v(TIP.0, TIP.1, 0.0),
            1100.0 * arrived.max(0.01),
            GOLD,
            0.85 * arrived * (1.0 - 0.6 * ramp(t, merged + 1.2, 0.9)) * gone,
        );
    }
    for (x, new) in [(1060.0, false), (1270.0, false), (TIP.0, true)] {
        let o = if new { arrived } else { far };
        p.raw(
            v(x, TIP.1, -4.0),
            X,
            120.0,
            120.0,
            o * gone,
            &format!(
                "<circle cx=\"60\" cy=\"60\" r=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"8\"/>",
                if new { 50 } else { 24 },
                if new { GOLD } else { BG },
                if new { "#fff3cf" } else { GREEN }
            ),
        );
    }
    // The diff.
    let done = ramp(t, cx.b("passed"), 0.35);
    let sweep = ((t - cx.b("read") - 0.35) / (cx.b("passed") - cx.b("read") - 0.45)).clamp(0.0, 1.0);
    let mut el = col().w(490.0).h(300.0).pad(20.0, 22.0).gap(8.0).kid(
        row()
            .items(AlignItems::CENTER)
            .gap(16.0)
            .mb(6.0)
            .kid(
                text("FR-01")
                    .mono()
                    .size(28.0)
                    .weight(700)
                    .color(BG)
                    .pad(3.0, 13.0)
                    .radius(8.0)
                    .bg(GREEN)
                    .nowrap(),
            )
            .kid(text("approvals/reject.py").mono().size(26.0).color(DIM).nowrap()),
    );
    for (i, (line, new)) in DIFF_LINES.into_iter().enumerate() {
        let lit = sweep * 4.4 > i as f32;
        el = el.kid(
            row()
                .h(45.0)
                .items(AlignItems::CENTER)
                .radius(8.0)
                .pad(0.0, 10.0)
                .bg(if new { "rgba(82,183,136,0.20)" } else { "rgba(0,0,0,0)" })
                .kid(
                    text(format!("{}{line}", if new { "+" } else { "\u{a0}" }).replace(' ', "\u{a0}"))
                        .mono()
                        .size(26.0)
                        .color(if lit { TEXT } else { "#8794b3" })
                        .nowrap(),
                ),
        );
    }
    let c = MAIN.lerp(DIFF, on).add(0.0, 0.0, -30.0);
    let op = on * gone;
    p.slab(c, 490.0, 300.0, if done > 0.5 { GREEN } else { PURPLE }, op, el);
    if sweep > 0.0 && sweep < 1.0 {
        let y = -80.0 + 215.0 * sweep;
        let a = c.add(-236.0, y, -8.0);
        p.beam(a, c.add(236.0, y, -8.0), PURPLE_TEXT, 4.0, op);
        p.beam(
            c.add(240.0, y, -8.0),
            REVIEWER.add(-176.0, 0.0, -8.0),
            PURPLE_TEXT,
            3.0,
            0.7 * op,
        );
    }
    // The press that merges.
    let ask = between(t, cx.b("passed") + 0.15, cx.b("passed") + 0.6);
    let pressed = t >= merged;
    let scale = if (0.0..0.2).contains(&(t - merged)) { 0.95 } else { 1.0 };
    let el = row()
        .w(290.0)
        .h(88.0)
        .items(AlignItems::CENTER)
        .justify(JustifyContent::CENTER)
        .gap(14.0)
        .radius(16.0)
        .bg(if pressed { BLUE } else { "#17304a" })
        .border(4.0, BLUE)
        .kid(icon(
            if pressed { "check-circle" } else { "arrows-right-left" },
            44.0,
            if pressed { BG } else { BLUE },
        ))
        .kid(label(
            if pressed { cx.s.merged } else { cx.s.merge },
            40.0,
            if pressed { BG } else { BLUE },
        ));
    let b = HUMAN.add(0.0, 168.0, -40.0);
    p.light(
        b,
        380.0,
        BLUE,
        (0.25 + 0.75 * (-3.0 * (t - merged).abs()).exp()) * ask * gone,
    );
    p.scaled(b, scale, 290.0, 88.0, ask * gone, &el);
}

/// The harness as the desktop app draws it, for a moment, inside the frame.
fn app_window(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let on = app_seen(cx, t);
    if on > 0.0 {
        let page = app::harness(&cx.s.app, t, 1390.0, 660.0, cx.b("graph") + 0.4);
        p.scaled(v(0.0, 28.0, -10.0), 1.08, 1390.0, 660.0, on, &page);
    }
}

// ---------------------------------------------------------------- the end card

/// The frame opened out around the name: its size, and its centre, in world units.
const END_FRAME: (f32, f32) = (2560.0, 1240.0);
const END_AT: (f32, f32) = (-430.0, 70.0);

fn end(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let named = ramp(t, cx.b("title") + 0.7, 0.7);
    if named <= 0.0 {
        return;
    }
    let cmd = |i: usize, s: &str| {
        text(s)
            .mono()
            .size(41.0)
            .weight(600)
            .color(TEXT)
            .pad(14.0, 24.0)
            .radius(14.0)
            .bg("#142347")
            .border(3.0, GOLD)
            .nowrap()
            .enter(t, cx.b("commands") + 0.16 * i as f32, 0.45, 18.0)
    };
    let (w, h) = (1000.0, 470.0);
    let el = centred()
        .w(w)
        .h(h)
        .gap(34.0)
        .kid(lockup(cx, 61.0, ramp(t, cx.b("title") + 1.1, 0.45)))
        .kid(
            row()
                .gap(26.0)
                .kid(cmd(0, "/spec-builder"))
                .kid(cmd(1, "/harness-bootstrap")),
        )
        .kid(
            text(cx.s.url)
                .mono()
                .size(29.0)
                .color("#b9c8e8")
                .nowrap()
                .op(ramp(t, cx.b("commands") + 0.5, 0.5)),
        );
    let k = S / 1.067;
    p.scaled(
        v(END_AT.0, END_AT.1 + 24.0 * (1.0 - named) * k, -4.0),
        k,
        w,
        h,
        named,
        &el,
    );
}

// ---------------------------------------------------------------- the frame

/// Everything the picture needs once per frame: the lights and the gradients.
fn defs() -> String {
    glow_defs(&[GREEN, PURPLE, RED, BLUE, GOLD, PURPLE_TEXT, "#4b608f", "#9fb4dc"])
        + &format!(
            "<defs><linearGradient id=\"sheen\"><stop offset=\"0\" stop-color=\"#fff\" stop-opacity=\"0\"/><stop offset=\"0.3\" stop-color=\"#fff\" stop-opacity=\"0.65\"/><stop offset=\"1\" stop-color=\"#fff\" stop-opacity=\"0\"/></linearGradient><linearGradient id=\"shore\"><stop offset=\"0\" stop-color=\"{SEA}\"/><stop offset=\"0.1\" stop-color=\"{SEA}\"/><stop offset=\"1\" stop-color=\"{SEA}\" stop-opacity=\"0\"/></linearGradient><linearGradient id=\"wake\"><stop offset=\"0\" stop-color=\"{GOLD}\" stop-opacity=\"0\"/><stop offset=\"1\" stop-color=\"{GOLD}\" stop-opacity=\"0.26\"/></linearGradient><radialGradient id=\"vig\" cx=\"0.5\" cy=\"0.45\" r=\"0.75\"><stop offset=\"0.55\" stop-color=\"#000\" stop-opacity=\"0\"/><stop offset=\"1\" stop-color=\"#000\" stop-opacity=\"0.5\"/></radialGradient></defs>"
        )
}

/// The frame at second t: the world, then what is laid over it.
pub fn frame(cx: &Cx, t: f32) -> String {
    let cam = camera(cx, t);
    let mut p = Pen {
        cx,
        cam,
        t,
        out: defs(),
    };
    let from = |id: &str| cx.tm.scene(id).start;
    let picture = horse_seen(cx, t);
    let _ = write!(
        p.out,
        "<rect width=\"1920\" height=\"1080\" fill=\"{BG}\"/><rect width=\"1920\" height=\"1080\" fill=\"{SEA}\" opacity=\"{picture:.3}\"/>"
    );
    // Work moves over the floor once there is a harness for it to move in.
    let flow = if t < cx.b("approve") + 0.6 { 0.15 } else { 0.7 };
    floor(&mut p.out, &cam, t, LINE, GOLD, 1.0 - picture, flow);
    horse(&mut p);
    if t > from("spec") + 0.8 && t < cx.b("code") + 0.8 {
        if t < from("measure") + 0.6 {
            spec(&mut p);
            harness_frame(&mut p);
        } else {
            harness_frame(&mut p);
            modules(&mut p);
            spec(&mut p);
            measure(&mut p);
        }
    } else {
        harness_frame(&mut p);
        if t > from("measure") {
            modules(&mut p);
        }
    }
    if t > cx.b("outline") && t < from("parts") - 0.1 {
        fit(&mut p);
    }
    if t >= from("parts") - 0.1 && t < cx.b("title") + 0.3 {
        harness(&mut p);
        refused(&mut p);
        change(&mut p);
        app_window(&mut p);
        approval(&mut p);
        plan(&mut p);
    }
    if t > cx.b("title") {
        end(&mut p);
    }
    let _ = write!(
        p.out,
        "<rect width=\"1920\" height=\"1080\" fill=\"url(#vig)\" opacity=\"{:.3}\"/>",
        1.0 - 0.75 * picture
    );
    if let Some(c) = captions(cx, t) {
        p.out += &render(
            &div().relative().w(1920.0).h(1080.0).kid(c),
            1920.0,
            1080.0,
            &Tc::root(TEXT),
        );
    }
    p.out
}

fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x9FFF | 0xFF00..=0xFFEF)
}
fn wwidth(s: &str) -> f32 {
    s.chars().map(|c| if is_wide(c) { 1.0 } else { 0.55 }).sum()
}

/// English: at most two balanced lines, split at a space.
pub fn wrap_en(text_: &str) -> Vec<String> {
    if text_.chars().count() <= 46 {
        return vec![text_.to_string()];
    }
    let words: Vec<&str> = text_.split(' ').collect();
    let mut best = vec![text_.to_string()];
    let mut best_diff = usize::MAX;
    for i in 1..words.len() {
        let a = words[..i].join(" ");
        let b = words[i..].join(" ");
        let diff = (a.chars().count() as i64 - b.chars().count() as i64).unsigned_abs() as usize;
        if diff < best_diff {
            best = vec![a, b];
            best_diff = diff;
        }
    }
    best
}

/// Japanese: no spaces to split at, so break after a comma, a stop or a closing quote (or at a
/// space before a Latin word) where the two halves come out most even; inside a Latin word never.
pub fn wrap_ja(text_: &str, single: f32, max: f32) -> Vec<String> {
    let chars: Vec<char> = text_.chars().collect();
    if wwidth(text_) <= single {
        return vec![text_.to_string()];
    }
    let mut best: i64 = -1;
    let mut best_w = f32::INFINITY;
    for i in 1..chars.len() {
        let prev = chars[i - 1];
        // A space breaks only before a Latin word ("AI-DLC は"), never before a particle ("AI が").
        let ok = "、。」）".contains(prev) || (prev == ' ' && chars[i].is_ascii_alphabetic()) || chars[i] == '「';
        if !ok {
            continue;
        }
        let a: String = chars[..i].iter().collect();
        let b: String = chars[i..].iter().collect();
        let w = wwidth(&a).max(wwidth(&b));
        if w < best_w {
            best_w = w;
            best = i as i64;
        }
    }
    let latin = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    if best < 0 || best_w > max {
        // No good stop: split at the middle, but outside any Latin run.
        let mut i = chars.len() / 2;
        while i < chars.len() - 1 && latin(chars[i]) && latin(chars[i - 1]) {
            i += 1;
        }
        best = i as i64;
    }
    let a: String = chars[..best as usize].iter().collect();
    let b: String = chars[best as usize..].iter().collect();
    vec![a.trim().to_string(), b.trim().to_string()]
}

pub fn captions(cx: &Cx, t: f32) -> Option<El> {
    // A line the voice does not speak yet holds its place with no words (scripts/build-timing.mjs).
    let c = cx
        .tm
        .cues
        .iter()
        .find(|c| t >= c.start && t < c.out && !c.text.is_empty())?;
    let k = ramp(t, c.start, 0.15).min(lerp_clamped(t, c.out - 0.12, c.out, 1.0, 0.0));
    // One line whenever the row has the room; two only when it has not.
    let size = if cx.ja() { 44.0 } else { 46.0 };
    let lines = if line_width(Fam::Sans, size, 500, &c.text) <= 1800.0 {
        vec![c.text.clone()]
    } else if cx.ja() {
        wrap_ja(&c.text, 31.0, 36.0)
    } else {
        wrap_en(&c.text)
    };
    Some(
        fill()
            .justify(JustifyContent::FLEX_END)
            .items(AlignItems::CENTER)
            .pad4(0.0, 0.0, 56.0, 0.0)
            .kid(
                div()
                    .op(k)
                    .bg("rgba(8,9,12,0.85)")
                    .radius(14.0)
                    .pad(12.0, 34.0)
                    .max_w(1880.0)
                    .center()
                    .size(size)
                    .lh(1.32)
                    .weight(500)
                    .color(TEXT)
                    .kids(lines.into_iter().map(|l| text(l).nowrap())),
            ),
    )
}

/// The project's mark, small, in the top left corner of a still.
pub fn corner_mark() -> String {
    let el = mark(112.0, 1.0).abs(Some(56.0), None, None, Some(64.0));
    render(
        &div().relative().w(1920.0).h(1080.0).kid(el),
        1920.0,
        1080.0,
        &Tc::root(TEXT),
    )
}
