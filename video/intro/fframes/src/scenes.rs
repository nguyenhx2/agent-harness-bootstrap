//! The picture: one world, one camera, seven places in it. An agent's command flies at `main`; it
//! goes straight through the prompt and stops dead at the hook. The camera then travels on: to where
//! the hook came from, to who does the work, into the app, and back out to how to start. A move is
//! never decoration: it takes the viewer from a question to where its answer is.
//!
//! Every moment is a beat of data/timing.<lang>.json (scripts/beats.json), never a typed second.

use crate::anim::{lerp_clamped, ramp};
use crate::app;
use crate::data::{Figures, Timing, WorkItem};
use crate::space::{Cam, FLOOR, V3, floor, glow, glow_defs, hash, v};
use crate::strings::{Lang, Strings};
use crate::ui::*;
use std::fmt::Write as _;
use taffy::prelude::*;

// The colour grammar of video/README.md: a colour means one thing in every clip, never reassigned.
pub const BG: &str = "#0b0d12";
pub const PANEL: &str = "#161922";
pub const LINE: &str = "#3a4256";
pub const TEXT: &str = "#F8F9FA";
pub const DIM: &str = "#a9b0bd";
pub const GREEN: &str = "#52B788"; // deterministic / the harness / control
pub const PURPLE: &str = "#9D4EDD"; // the AI model / agent
pub const PURPLE_TEXT: &str = "#c59bf0"; // the same, light enough to read
pub const RED: &str = "#E5383B"; // guardrail / a blocked action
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
    pub f: &'a Figures,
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

const GATE: V3 = v(0.0, -60.0, 0.0);
const PROMPT: V3 = v(-1900.0, -60.0, 0.0);
const BUILD: V3 = v(4200.0, 0.0, 0.0);
const WORK: V3 = v(8600.0, 0.0, 0.0);
const APP: V3 = v(13000.0, -90.0, 0.0);
const START: V3 = v(17400.0, 0.0, 0.0);

const APP_W: f32 = 1170.0;
const APP_H: f32 = 650.0;
const APP_SCALE: f32 = 1.5;

/// The command's right end over time: it is thrown at the gate and stops there.
fn command_x(cx: &Cx, t: f32) -> f32 {
    let hit = cx.b("hit");
    if t < hit {
        GATE.x - 26.0 - 2900.0 * (hit - t)
    } else {
        // Thrown back a little by the impact.
        GATE.x - 26.0 - 74.0 * ramp(t, hit, 0.5)
    }
}

fn node_world(cx: &Cx, i: usize) -> V3 {
    let (x, y) = app::node_at(&cx.s.app, APP_W, i);
    APP.add((x - APP_W / 2.0) * APP_SCALE, (y - APP_H / 2.0) * APP_SCALE, 0.0)
}

/// The camera at the gate, on the opening's own clock: beside the command, running with it, then
/// held in front of what stopped it. The end of the story runs it again.
fn gate_camera(cx: &Cx, t: f32) -> Cam {
    let (hit, reveal) = (cx.b("hit"), cx.b("reveal"));
    if t < hit {
        let k = t / hit;
        return Cam {
            target: v(command_x(cx, t) - 590.0, -110.0, 0.0),
            yaw: 0.62 - 0.12 * k,
            pitch: 0.05 + 0.03 * k,
            roll: -0.05 * (1.0 - k),
            zoom: 0.90,
        };
    }
    let mut cam = Cam::turned(v(-616.0, -110.0, 0.0), 0.90, 0.50, 0.08).lerp(
        Cam::turned(v(-600.0, -110.0, 0.0), 0.94, 0.46, 0.09),
        between(t, hit, reveal),
    );
    // The blow: a few decaying shakes.
    let since = t - hit;
    if since < 0.7 {
        let k = (-6.5 * since).exp();
        cam.target.x += 34.0 * k * (since * 61.0).cos();
        cam.target.y += 20.0 * k * (since * 73.0).sin();
        cam.roll += 0.022 * k * (since * 55.0).sin();
        cam.zoom *= 1.0 + 0.10 * k;
    }
    cam
}

/// Where the camera is at second t: a list of places and when it is at each; between two it eases.
fn camera(cx: &Cx, t: f32) -> Cam {
    let b = |n: &str| cx.b(n);
    let hit = b("hit");
    if t < b("reveal") {
        return gate_camera(cx, t);
    }
    let guard = node_world(cx, app::GUARD);
    let graph = APP.add(
        app::nav_offset(&cx.s.app) * APP_SCALE,
        if cx.ja() { 118.0 } else { 146.0 },
        0.0,
    );
    let near = if cx.ja() { 100.0 } else { 84.0 };
    let from_gate = cx.tm.scene("start").start;
    let replay = |since: f32| gate_camera(cx, (hit + since).clamp(0.0, b("reveal")));
    let keys: Vec<(f32, Cam)> = vec![
        (b("reveal"), Cam::turned(v(-600.0, -110.0, 0.0), 0.94, 0.46, 0.09)),
        (b("reveal") + 1.7, Cam::turned(v(-1330.0, 10.0, 0.0), 0.86, 0.94, 0.10)),
        (b("hook") - 0.2, Cam::turned(v(-1290.0, 10.0, 0.0), 0.89, 0.90, 0.10)),
        (b("hook") + 1.1, Cam::turned(v(-30.0, -150.0, 0.0), 1.34, 1.02, 0.04)),
        (
            cx.tm.scene("build").start - 0.1,
            Cam::turned(v(-30.0, -150.0, 0.0), 1.42, 1.10, 0.04),
        ),
        (
            b("title") + 0.9,
            Cam::turned(BUILD.add(0.0, 30.0, 0.0), 0.86, -0.24, 0.10),
        ),
        (
            b("scan") + 0.5,
            Cam::turned(BUILD.add(-70.0, 20.0, 0.0), 0.96, -0.14, 0.05),
        ),
        (
            b("approve"),
            Cam::turned(BUILD.add(-60.0, 20.0, 0.0), 0.98, -0.08, 0.04),
        ),
        (
            cx.tm.scene("work").start,
            Cam::turned(BUILD.add(20.0, 26.0, 0.0), 0.97, 0.06, 0.03),
        ),
        (
            b("main") + 0.5,
            Cam::turned(WORK.add(-560.0, 30.0, 0.0), 1.30, 0.24, 0.08),
        ),
        (
            b("review") - 0.1,
            Cam::turned(WORK.add(-500.0, 30.0, 0.0), 1.32, 0.18, 0.08),
        ),
        (
            b("review") + 0.9,
            Cam::turned(WORK.add(30.0, 14.0, 0.0), 1.03, 0.06, 0.07),
        ),
        (b("merge"), Cam::turned(WORK.add(40.0, 14.0, 0.0), 1.05, 0.0, 0.07)),
        (
            b("merge") + 1.1,
            Cam::turned(WORK.add(40.0, 10.0, 0.0), 1.02, -0.10, 0.09),
        ),
        (
            cx.tm.scene("graph").start,
            Cam::turned(WORK.add(50.0, 10.0, 0.0), 1.04, -0.12, 0.09),
        ),
        (b("node") + 0.75, Cam::turned(guard.add(0.0, 50.0, 0.0), 2.5, 0.0, 0.0)),
        (b("light") + 0.2, Cam::turned(guard.lerp(graph, 0.1), 2.35, 0.0, 0.0)),
        (b("light") + 1.5, Cam::at(graph, 1.09)),
        (b("select") - 0.5, Cam::at(graph, 1.10)),
        // Then in on the hook, with what triggers it on one side and the rule it holds on the other.
        (b("select") + 0.6, Cam::at(guard.add(0.0, near, 0.0), 1.98)),
        (
            cx.tm.scene("score").start - 0.1,
            Cam::at(guard.add(0.0, near, 0.0), 2.04),
        ),
        (b("assess") + 0.8, Cam::at(APP.add(0.0, 62.0, 0.0), 0.95)),
        (b("assess") + 1.0, Cam::at(APP.add(0.0, 62.0, 0.0), 0.96)),
        (
            b("finding") - 0.35,
            Cam::at(APP.add(app::nav_offset(&cx.s.app) * APP_SCALE, -24.0, 0.0), 1.36),
        ),
        (b("finding") + 0.5, Cam::at(APP.add(0.0, 74.0, 0.0), 1.02)),
        (b("offer") + 0.0, Cam::at(APP.add(0.0, 74.0, 0.0), 1.05)),
        (cx.tm.scene("again").start - 0.1, Cam::at(APP.add(0.0, 74.0, 0.0), 1.07)),
        // Back the way we came, past everything the story built, to the gate.
        (b("strike") - 1.25, replay(-1.25)),
        (from_gate, replay(from_gate - b("strike"))),
        (b("term") + 1.0, Cam::turned(START.add(0.0, 40.0, 0.0), 0.97, 0.0, 0.04)),
        (cx.tm.total, Cam::turned(START.add(0.0, 40.0, 0.0), 1.03, 0.0, 0.03)),
    ];
    if t > b("strike") - 1.25 && t < from_gate {
        return replay(t - b("strike"));
    }
    let mut cam = keys[0].1;
    for w in keys.windows(2) {
        let ((ta, a), (tb, c)) = (w[0], w[1]);
        if t >= ta {
            cam = a.lerp(c, between(t, ta, tb));
        }
        if t < tb {
            break;
        }
    }
    cam
}

// ---------------------------------------------------------------- drawing in it

struct Pen<'a> {
    cx: &'a Cx<'a>,
    cam: Cam,
    t: f32,
    out: String,
}

const X: V3 = v(1.0, 0.0, 0.0);
const Y: V3 = v(0.0, 1.0, 0.0);
/// Along the command's path planes stand across it, read from the side the command comes from.
const ACROSS: V3 = v(0.0, 0.0, -1.0);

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

// ---------------------------------------------------------------- 1. the stop

// With --force last the settings.json deny rule, a literal prefix, does not match: this is exactly
// the push that only the hook stops (README.md, the layers table).
const COMMAND: &str = "git push origin main --force";

fn stop(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let hit = cx.b("hit");
    let since = t - hit;
    let struck = ramp(t, hit, 0.12);

    // main, on the far side: the branch the push was for, untouched.
    let main_at = |i: f32| v(330.0 + i * 170.0, GATE.y, 0.0);
    let far = 1.0 - between(t, cx.b("hook") - 0.2, cx.b("hook") + 0.6);
    p.beam(main_at(0.0), main_at(4.0), GREEN, 5.0, 0.75 * far);
    for i in 0..5 {
        let c = main_at(i as f32);
        p.light(c, 60.0, GREEN, 0.7 * far);
        p.raw(
            c,
            X,
            44.0,
            44.0,
            far,
            &format!("<circle cx=\"22\" cy=\"22\" r=\"17\" fill=\"{BG}\" stroke=\"{GREEN}\" stroke-width=\"6\"/>"),
        );
    }
    p.facing(
        main_at(2.0).add(0.0, -92.0, 0.0),
        300.0,
        90.0,
        far,
        &centred()
            .w(300.0)
            .h(90.0)
            .kid(text("main").mono().size(64.0).weight(600).color(GREEN)),
    );

    // The prompt that said no: a sheet of light the command went straight through.
    let seen = ramp(t, cx.b("reveal") + 0.2, 0.9).max(0.25 * (t < hit) as u8 as f32);
    let passed = ramp(t, cx.b("pass"), 0.8);
    if seen > 0.0 {
        let (w, h) = (1120.0, 640.0);
        p.light(PROMPT, 620.0, BLUE, 0.16 * seen);
        // The trail goes in one side and comes out of the other.
        let rings: String = [0.0f32, 0.28, 0.56]
            .iter()
            .map(|d| {
                let k = ((passed - d) / 0.44).clamp(0.0, 1.0);
                format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{:.1}\" fill=\"none\" stroke=\"{PURPLE_TEXT}\" stroke-width=\"4\" opacity=\"{:.3}\"/>",
                    w / 2.0,
                    h / 2.0 + 0.0,
                    40.0 + 230.0 * k,
                    if k > 0.0 { 0.75 * (1.0 - k) } else { 0.0 }
                )
            })
            .collect();
        let sheet = col()
            .relative()
            .w(w)
            .h(h)
            .radius(26.0)
            .bg("rgba(168,218,220,0.07)")
            .border(3.0, "rgba(168,218,220,0.55)")
            .dashed()
            .pad(44.0, 54.0)
            .gap(20.0)
            .kid(
                row()
                    .items(AlignItems::CENTER)
                    .gap(20.0)
                    .kid(icon("chat-bubble-left-ellipsis", 58.0, BLUE))
                    .kid(text("AGENTS.md").mono().size(46.0).color(BLUE).nowrap()),
            )
            .kid(label(cx.s.prompt_rule, if cx.ja() { 66.0 } else { 74.0 }, TEXT))
            .kid(row().mt_auto().kid(label(cx.s.request, 62.0, BLUE).op(passed)));
        p.on(PROMPT, ACROSS, Y, w, h, seen, &sheet);
        p.raw(PROMPT, ACROSS, w, h, seen, &(rings + &format!("<ellipse cx=\"{}\" cy=\"{}\" rx=\"44\" ry=\"44\" fill=\"{BG}\" stroke=\"{PURPLE_TEXT}\" stroke-width=\"5\"/>", w / 2.0, h / 2.0)));
    }

    // The trail of the command, from far away to where it was stopped.
    let head = command_x(cx, t);
    let text_w = line_width(Fam::Mono, 76.0, 600, COMMAND) + 90.0;
    let tail = head - text_w;
    let calm = 1.0 - 0.45 * ramp(t, hit + 0.2, 1.0);
    p.beam(
        v(tail - 4200.0, GATE.y, 0.0),
        v(tail, GATE.y, 0.0),
        PURPLE,
        6.0,
        0.9 * calm,
    );
    // Speed: streaks that the camera overtakes, gone the moment it stops.
    let speed = if t < hit { 1.0 } else { (1.0 - since * 5.0).max(0.0) };
    if speed > 0.0 {
        for n in 0..46u32 {
            let (y, z) = (-640.0 + 1020.0 * hash(n * 3 + 7), -900.0 + 2000.0 * hash(n * 3 + 8));
            let x = head - 2300.0 + 3800.0 * hash(n * 3 + 9);
            let l = 260.0 + 520.0 * hash(n * 3 + 10);
            let c = if n % 4 == 0 { BLUE } else { PURPLE_TEXT };
            p.beam(v(x - l, y, z), v(x, y, z), c, 1.8, 0.42 * speed);
        }
    }

    // The gate. Before the blow it is only a line on the floor; the blow is what shows it.
    let (gw, gh) = (900.0, 760.0);
    let g = 0.22 + 0.78 * struck;
    let flash = if since >= 0.0 { (-3.2 * since).exp() } else { 0.0 };
    p.light(GATE, 760.0 + 900.0 * flash, RED, (0.20 + 0.9 * flash) * g);
    let mut field = String::new();
    // A field of bars, brightest where it was struck.
    for i in 0..19 {
        let y = i as f32 * gh / 18.0;
        let d = ((y - gh / 2.0).abs() / (gh / 2.0)).powf(1.3);
        let wave = if since > 0.0 {
            (1.0 - ((since * 1.6 - d).abs() * 3.5).min(1.0)) * (1.0 - since * 0.5).max(0.0)
        } else {
            0.0
        };
        let _ = write!(
            field,
            "<rect x=\"14\" y=\"{:.1}\" width=\"{}\" height=\"{:.1}\" rx=\"3\" fill=\"{RED}\" opacity=\"{:.3}\"/>",
            y - 4.0,
            gw - 28.0,
            8.0 + 10.0 * wave,
            (0.12 + 0.18 * (1.0 - d) + 0.7 * wave).min(1.0) * g
        );
    }
    let _ = write!(
        field,
        "<rect x=\"4\" y=\"-10\" width=\"{}\" height=\"{}\" rx=\"22\" fill=\"rgba(229,56,59,0.10)\" stroke=\"{RED}\" stroke-width=\"8\" opacity=\"{g:.3}\"/>",
        gw - 8.0,
        gh + 20.0
    );
    for d in [0.0f32, 0.14, 0.3] {
        let k = ((since - d) / 0.75).clamp(0.0, 1.0);
        if k > 0.0 && k < 1.0 {
            let _ = write!(
                field,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{:.1}\" fill=\"none\" stroke=\"#ffb3b5\" stroke-width=\"{:.1}\" opacity=\"{:.3}\"/>",
                gw / 2.0,
                gh / 2.0,
                30.0 + 620.0 * ramp(k, 0.0, 1.0),
                16.0 * (1.0 - k) + 2.0,
                (1.0 - k) * 0.85
            );
        }
    }
    p.raw(GATE, ACROSS, gw, gh, 1.0, &field);

    // The command itself.
    let el = row()
        .w(text_w)
        .h(132.0)
        .items(AlignItems::CENTER)
        .justify(JustifyContent::CENTER)
        .radius(18.0)
        .bg("#1b1030")
        .border(4.0, if struck > 0.5 { RED } else { PURPLE })
        .kid(text(COMMAND).mono().size(76.0).weight(600).color(TEXT).nowrap());
    let c = v(head - text_w / 2.0, GATE.y, 0.0);
    p.light(c, 760.0, PURPLE, 0.34 * calm * (1.0 - ramp(t, cx.b("hook"), 0.6)));
    p.facing(
        c,
        text_w,
        132.0,
        1.0 - between(t, cx.b("hook") - 0.1, cx.b("hook") + 0.6),
        &el,
    );

    // Sparks, thrown back the way it came.
    if (0.0..1.3).contains(&since) {
        for n in 0..70u32 {
            let life = 0.45 + 0.8 * hash(n * 7 + 100);
            let k = since / life;
            if k >= 1.0 {
                continue;
            }
            let (a, up) = (hash(n * 7 + 101) * std::f32::consts::TAU, hash(n * 7 + 102));
            let sp = 500.0 + 1500.0 * hash(n * 7 + 103);
            let at = |s: f32| {
                v(
                    GATE.x - 20.0 - sp * (0.25 + 0.6 * up) * s,
                    GATE.y + a.sin() * sp * 0.6 * s + 900.0 * s * s,
                    a.cos() * sp * 0.6 * s,
                )
            };
            p.beam(
                at((since - 0.05).max(0.0)),
                at(since),
                if n % 3 == 0 { "#ffffff" } else { "#ff8a8c" },
                3.2,
                1.0 - k,
            );
        }
    }

    // BLOCKED: stamped in front of the gate.
    let stamp = ramp(t, hit + 0.10, 0.28);
    let fade = 1.0 - between(t, cx.b("reveal"), cx.b("reveal") + 0.7);
    if stamp > 0.0 && fade > 0.0 {
        let k = 1.18 - 0.18 * stamp;
        let (w, h) = (1300.0, 240.0);
        let el = centred().w(w).h(h).kid(
            text(cx.s.blocked)
                .size(if cx.ja() { 190.0 } else { 176.0 })
                .weight(800)
                .ls(6.0)
                .color("#ff5a5d")
                .nowrap(),
        );
        p.on(
            v(-760.0, -306.0, -60.0),
            v(k, 0.0, 0.0),
            v(0.0, k, 0.0),
            w,
            h,
            stamp * fade,
            &el,
        );
    }

    // What stopped it: the hook, by name, with the reason it gives.
    let named = ramp(t, cx.b("hook") + 0.5, 0.6);
    if named > 0.0 {
        let exit = ramp(t, cx.b("exit"), 0.35);
        let el = col()
            .w(840.0)
            .h(430.0)
            .pad(40.0, 48.0)
            .gap(18.0)
            .radius(20.0)
            .bg("rgba(16,10,14,0.94)")
            .border(4.0, RED)
            .kid(
                row()
                    .items(AlignItems::CENTER)
                    .gap(20.0)
                    .kid(icon("shield-check", 72.0, RED))
                    .kid(
                        text("guard-destructive")
                            .mono()
                            .size(60.0)
                            .weight(600)
                            .color(TEXT)
                            .nowrap(),
                    ),
            )
            .kid(text(cx.s.before).size(48.0).color(DIM).nowrap())
            .kid(
                text(cx.s.reason)
                    .size(if cx.ja() { 42.0 } else { 38.0 })
                    .color("#ff9c9e")
                    .nowrap(),
            )
            .kid(
                row()
                    .mt_auto()
                    .items(AlignItems::CENTER)
                    .gap(24.0)
                    .op(exit)
                    .kid(text("exit 2").mono().size(60.0).weight(600).color("#ff5a5d").nowrap())
                    .kid(
                        text(cx.s.blocked)
                            .size(44.0)
                            .weight(700)
                            .color(TEXT)
                            .pad(6.0, 24.0)
                            .radius(10.0)
                            .bg(RED)
                            .nowrap(),
                    ),
            );
        p.on(GATE.add(-30.0, -170.0, 0.0), ACROSS, Y, 840.0, 430.0, named, &el);
    }
}

// ---------------------------------------------------------------- 2. the build

const PART_COLOR: [&str; 3] = [GREEN, RED, PURPLE];
const PART_ICON: [&str; 3] = ["document-text", "shield-check", "eye"];
const PART_PATH: [&str; 3] = [".claude/rules/", ".claude/hooks/", ".claude/agents/"];

fn build(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let at = BUILD;
    // Your code: a stack of files, read one after another by a sheet of green light.
    let scan = ((t - cx.b("scan")) / (cx.b("plan") - cx.b("scan") + 0.5)).clamp(0.0, 1.0);
    let (fw, fh) = (330.0, 420.0);
    for i in (0..5).rev() {
        let c = at.add(-640.0 + i as f32 * 26.0, 52.0 - i as f32 * 14.0, i as f32 * 90.0);
        let read = ((scan * 5.0) - i as f32).clamp(0.0, 1.0);
        let mut code = String::new();
        for l in 0..11u32 {
            let ind = [0.0, 24.0, 24.0, 48.0, 24.0, 0.0, 0.0, 24.0, 48.0, 48.0, 24.0][l as usize];
            let len = 70.0 + 150.0 * hash(l * 11 + i as u32 * 97 + 5);
            let on = read * 11.0 > l as f32;
            let _ = write!(
                code,
                "<rect x=\"{}\" y=\"{}\" width=\"{len:.0}\" height=\"11\" rx=\"5\" fill=\"{}\" opacity=\"{}\"/>",
                34.0 + ind,
                48.0 + l as f32 * 32.0,
                if on { GREEN } else { "#5d6a82" },
                if on { 0.95 } else { 0.55 }
            );
        }
        if read > 0.0 && read < 1.0 {
            let y = fh * read;
            let _ = write!(
                code,
                "<rect x=\"-22\" y=\"{y:.1}\" width=\"{}\" height=\"5\" fill=\"{GREEN}\"/><rect x=\"-22\" y=\"{:.1}\" width=\"{}\" height=\"70\" fill=\"url(#scan)\"/>",
                fw + 44.0,
                y - 70.0,
                fw + 44.0
            );
        }
        let face = div()
            .w(fw)
            .h(fh)
            .radius(16.0)
            .bg("#141823")
            .border(2.0, if read > 0.0 { GREEN } else { "#465069" })
            .kid(svg(fw, fh, code));
        if i == 0 {
            p.light(c, 380.0, GREEN, 0.10 + 0.25 * scan);
        }
        p.facing(c, fw, fh, 1.0, &face);
    }
    p.facing(
        at.add(-590.0, 282.0, -20.0),
        460.0,
        60.0,
        1.0,
        &centred().w(460.0).h(60.0).kid(label(cx.s.your_code, 40.0, DIM)),
    );

    // The parts: outlines first, solid only once you have said yes.
    let wrote = cx.b("write");
    let pos = |i: usize| at.add(620.0, -126.0 + 176.0 * i as f32, 0.0);
    for i in 0..3 {
        let c = pos(i);
        let on = between(t, wrote + 0.14 * i as f32, wrote + 0.14 * i as f32 + 0.6);
        let (w, h) = (470.0, 146.0);
        let content = row()
            .items(AlignItems::CENTER)
            .gap(22.0)
            .pad(0.0, 28.0)
            .kid(icon(PART_ICON[i], 64.0, PART_COLOR[i]).no_shrink())
            .kid(
                col()
                    .kid(label(cx.s.parts[i].0, 44.0, TEXT))
                    .kid(text(cx.s.parts[i].1).size(33.0).color(DIM).nowrap()),
            );
        // Out of its line in the approved plan and into place.
        let from = at.add(60.0, -40.0 + 62.0 * i as f32, 20.0);
        let c = from.lerp(c, on);
        p.beam(from, c, PART_COLOR[i], 5.0, (1.0 - on) * (on > 0.0) as u8 as f32);
        p.slab(c, w, h, PART_COLOR[i], (on * 2.5).min(1.0), content);
    }

    // The plan, and the one press that lets it be written.
    let shown = ramp(t, cx.b("plan"), 0.6);
    if shown > 0.0 {
        let ok = ramp(t, cx.b("approve"), 0.25);
        let press = if (0.0..0.22).contains(&(t - cx.b("approve"))) {
            0.95
        } else {
            1.0
        };
        let mut card = col().pad(28.0, 34.0).gap(14.0).kid(label(cx.s.plan, 46.0, TEXT));
        for (i, path) in PART_PATH.iter().enumerate() {
            card = card.kid(
                row()
                    .gap(16.0)
                    .items(AlignItems::CENTER)
                    .enter(t, cx.b("plan") + 0.25 + 0.16 * i as f32, 0.35, 14.0)
                    .kid(text("+").mono().size(36.0).weight(600).color(GREEN))
                    .kid(text(*path).mono().size(36.0).color(TEXT).nowrap()),
            );
        }
        let done = ok > 0.5;
        card = card.kid(
            row()
                .mt_auto()
                .h(74.0)
                .items(AlignItems::CENTER)
                .justify(JustifyContent::CENTER)
                .gap(16.0)
                .radius(12.0)
                .bg(if done { BLUE } else { "rgba(168,218,220,0.14)" })
                .border(2.5, BLUE)
                .pct_scale(0.0, press)
                .kid(icon(
                    if done { "check-circle" } else { "user" },
                    42.0,
                    if done { BG } else { BLUE },
                ))
                .kid(label(
                    if done { cx.s.approved } else { cx.s.approve },
                    40.0,
                    if done { BG } else { BLUE },
                )),
        );
        let c = at.add(0.0, 48.0 + 40.0 * (1.0 - shown), -30.0);
        p.slab(c, 480.0, 400.0, BLUE, shown, card);
        if ok > 0.0 {
            p.light(
                c.add(0.0, 150.0, -10.0),
                420.0,
                BLUE,
                0.6 * (1.0 - ramp(t, cx.b("approve"), 0.9)),
            );
        }
    }

    // The name of what does all this.
    let named = ramp(t, cx.b("title") + 0.35, 0.8);
    let el = centred()
        .w(1700.0)
        .h(150.0)
        .kid(lockup(cx, 116.0, ramp(t, cx.b("title") + 0.95, 0.4)));
    p.light(at.add(0.0, -350.0, 80.0), 900.0, GREEN, 0.20 * named);
    p.facing(
        at.add(0.0, -322.0 + 50.0 * (1.0 - named), 0.0),
        1700.0,
        150.0,
        named,
        &el,
    );
}

// ---------------------------------------------------------------- 3. the work

fn work(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let at = WORK;
    let y = -60.0;
    let nodes = [
        (-600.0, cx.b("lock") + 0.1, PURPLE, "command-line", cx.s.main_session),
        (60.0, cx.b("review") + 0.15, PURPLE, "eye", cx.s.reviewer),
        (690.0, cx.b("merge") - 0.1, BLUE, "user", cx.s.merge),
    ];
    let half = [230.0, 190.0, 190.0];
    let end = 1400.0;
    // The line the change moves along, lit as far as it has come.
    let stage = |k: usize| match k {
        0 => between(t, cx.b("review") - 0.55, cx.b("review") + 0.35),
        1 => between(t, cx.b("merge") - 0.75, cx.b("merge") + 0.05),
        _ => between(t, cx.b("merge") + 0.55, cx.b("merge") + 1.4),
    };
    for k in 0..3 {
        let a = at.add(nodes[k].0 + half[k] + 6.0, y, 0.0);
        let b = if k < 2 {
            at.add(nodes[k + 1].0 - half[k + 1] - 6.0, y, 0.0)
        } else {
            at.add(end, y, 0.0)
        };
        p.beam(a, b, LINE, 3.0, 0.5);
        let s = stage(k);
        let c = if k == 2 { GREEN } else { PURPLE };
        if s > 0.0 {
            p.beam(a, a.lerp(b, s), c, 5.0, 1.0);
            if s < 1.0 {
                p.light(a.lerp(b, s), 120.0, c, 1.0);
            }
        }
    }
    for (k, (x, on, color, ic, (name, sub))) in nodes.into_iter().enumerate() {
        let o = 0.22 + 0.78 * ramp(t, on, 0.5);
        let glyph = icon(ic, 76.0, if color == PURPLE { PURPLE_TEXT } else { color });
        let name_el = if name == "reviewer" {
            text(name).mono().size(46.0).weight(600).color(TEXT).nowrap()
        } else {
            label(name, 46.0, TEXT)
        };
        let content = centred().gap(6.0).kid(glyph).kid(name_el).kid(
            text(sub)
                .size(36.0)
                .color(if color == BLUE { BLUE } else { PURPLE_TEXT })
                .nowrap(),
        );
        let w = half[k] * 2.0;
        // A pulse when the change arrives.
        p.light(
            at.add(x, y, -20.0),
            520.0,
            color,
            0.55 * (1.0 - ramp(t, on, 1.0)) * (t >= on) as u8 as f32,
        );
        p.slab(at.add(x, y, 0.0), w, 240.0, color, o, content);
    }
    // /spec-lock closes around the work: four corners drawn in.
    let lock = ramp(t, cx.b("lock"), 0.7);
    if lock > 0.0 {
        let (w, h) = (560.0, 340.0);
        let gap = 70.0 * (1.0 - lock);
        let l = 74.0;
        let mut d = String::new();
        for (cx_, cy_, sx, sy) in [
            (-gap, -gap, 1.0, 1.0),
            (w + gap, -gap, -1.0, 1.0),
            (-gap, h + gap, 1.0, -1.0),
            (w + gap, h + gap, -1.0, -1.0),
        ] {
            let _ = write!(d, "M{} {}V{}H{}", cx_, cy_ + sy * l, cy_, cx_ + sx * l);
        }
        let c = at.add(-600.0, y, -14.0);
        p.raw(c, X, w, h, lock, &format!("<path d=\"{d}\" fill=\"none\" stroke=\"{GREEN}\" stroke-width=\"8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"));
        let tag = row()
            .h(60.0)
            .w(560.0)
            .items(AlignItems::CENTER)
            .justify(JustifyContent::CENTER)
            .gap(16.0)
            .kid(icon("lock-closed", 38.0, GREEN))
            .kid(text("/spec-lock").mono().size(38.0).weight(600).color(GREEN).nowrap())
            .kid(text(cx.s.scope).size(35.0).color(DIM).nowrap());
        p.facing(c.add(0.0, -h / 2.0 - 48.0, 0.0), 560.0, 60.0, lock, &tag);
    }
}

// ---------------------------------------------------------------- 4 to 6. the app

/// The window, with whichever page the story is on; dimmed and pushed back when a detail of it is
/// lifted out in front.
fn app_window(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let s = &cx.s.app;
    let dim = 1.0
        - 1.0 * ramp(t, cx.b("finding") - 0.45, 0.6) * (1.0 - ramp(t, cx.b("offer") - 0.1, 0.3))
        - 1.0 * ramp(t, cx.b("verify") - 0.35, 0.6);
    let page = if t < cx.b("assess") {
        app::harness(
            s,
            t,
            APP_W,
            APP_H,
            &app::HarnessBeats {
                node: cx.b("node") + 0.45,
                light: cx.b("light"),
                select: cx.b("select"),
            },
        )
    } else if t < cx.b("offer") {
        app::assess(s, cx.lang, &cx.f.rubric, t, APP_W, APP_H, cx.b("assess"))
    } else {
        app::about(s, APP_W, APP_H)
    };
    p.light(APP.add(0.0, 0.0, 120.0), 1500.0, GREEN, 0.10 * dim);
    let z = APP.add(0.0, 0.0, 0.0);
    p.on(
        z,
        v(APP_SCALE, 0.0, 0.0),
        v(0.0, APP_SCALE, 0.0),
        APP_W,
        APP_H,
        dim.max(0.0),
        &page,
    );
    // The pointer that selects the hook.
    let come = between(t, cx.b("select") - 0.9, cx.b("select") - 0.1);
    if come > 0.0 && t < cx.b("assess") {
        let to = node_world(cx, app::GUARD).add(46.0, 24.0, -2.0);
        let at = to.add(260.0 * (1.0 - come), 230.0 * (1.0 - come), 0.0);
        let click = (t - cx.b("select")) / 0.5;
        if (0.0..1.0).contains(&click) {
            p.raw(
                to,
                X,
                160.0,
                160.0,
                1.0 - click,
                &format!(
                    "<circle cx=\"80\" cy=\"80\" r=\"{:.1}\" fill=\"none\" stroke=\"#fff\" stroke-width=\"4\"/>",
                    12.0 + 60.0 * click
                ),
            );
        }
        p.raw(at.add(16.0, 22.0, 0.0), X, 40.0, 52.0, come, "<path d=\"M4 3V40L13 31.5L19.5 46L26.5 43L20 29H33Z\" fill=\"#fff\" stroke=\"#111\" stroke-width=\"2.5\" stroke-linejoin=\"round\"/>");
    }
}

fn score(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let on = ramp(t, cx.b("finding") - 0.3, 0.6) * (1.0 - between(t, cx.b("offer") - 0.35, cx.b("offer")));
    if on <= 0.0 {
        return;
    }
    let r = &cx.f.rubric;
    let (first, clean) = (r.steps[0] as f32, r.steps[1] as f32);
    let up1 = between(t, cx.b("check1") - 0.1, cx.b("check1") + 0.5);
    let up2 = between(t, cx.b("check2") - 0.35, cx.b("check2") + 0.3);
    let base = r.overall as f32;
    let now = base + (first - base) * up1 + (clean - first) * up2;
    let full = up2 >= 1.0;
    let z = -40.0;
    // The dial.
    let c = APP.add(-540.0, 10.0, z);
    let color = if now >= 90.0 { GREEN } else { "#e9b949" };
    const R: f32 = 250.0;
    let len = std::f32::consts::TAU * R * 0.75;
    let pulse = |b: &str| (1.0 - ramp(t, cx.b(b), 1.3)) * (t >= cx.b(b)) as u8 as f32;
    p.light(
        c,
        760.0,
        color,
        on * (0.30 + 0.45 * pulse("check1") + 0.70 * pulse("check2")),
    );
    let arc = format!(
        "M{} {}A{R} {R} 0 1 1 {} {}",
        300.0 - R * 0.70711,
        300.0 + R * 0.70711,
        300.0 + R * 0.70711,
        300.0 + R * 0.70711
    );
    let mut dial = format!(
        "<path d=\"{arc}\" fill=\"none\" stroke=\"#2a3040\" stroke-width=\"26\" stroke-linecap=\"round\"/><path d=\"{arc}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"54\" stroke-linecap=\"round\" opacity=\"0.16\" stroke-dasharray=\"{len} 9999\" stroke-dashoffset=\"{o:.2}\"/><path d=\"{arc}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"26\" stroke-linecap=\"round\" stroke-dasharray=\"{len} 9999\" stroke-dashoffset=\"{o:.2}\"/>",
        o = len * (1.0 - now / 100.0 * ramp(t, cx.b("finding") - 0.2, 0.9))
    );
    // Marks around the dial, one per ten points.
    for i in 0..=30 {
        let a = (135.0 + 270.0 * i as f32 / 30.0).to_radians();
        let (r0, r1) = (R + 34.0, R + if i % 3 == 0 { 56.0 } else { 46.0 });
        let _ = write!(
            dial,
            "<path d=\"M{:.1} {:.1}L{:.1} {:.1}\" stroke=\"{}\" stroke-width=\"3\" opacity=\"0.8\"/>",
            300.0 + r0 * a.cos(),
            300.0 + r0 * a.sin(),
            300.0 + r1 * a.cos(),
            300.0 + r1 * a.sin(),
            if i as f32 / 30.0 <= now / 100.0 { color } else { LINE }
        );
    }
    p.raw(c, X, 600.0, 600.0, on, &dial);
    let num = centred()
        .w(600.0)
        .h(400.0)
        .kid(
            text(format!("{}", now.round() as u32))
                .size(220.0)
                .lh(1.0)
                .weight(800)
                .ls(-6.0)
                .color(TEXT)
                .nowrap(),
        )
        .kid(text(cx.s.out_of).size(38.0).color(DIM).nowrap());
    p.facing(c.add(0.0, 0.0, -10.0), 600.0, 400.0, on, &num);
    // Rings on each check.
    for b in ["check1", "check2"] {
        let k = (t - cx.b(b)) / 0.9;
        if (0.0..1.0).contains(&k) {
            p.raw(
                c,
                X,
                1000.0,
                1000.0,
                on * (1.0 - k),
                &format!(
                    "<circle cx=\"500\" cy=\"500\" r=\"{:.1}\" fill=\"none\" stroke=\"{GREEN}\" stroke-width=\"5\"/>",
                    290.0 + 170.0 * ramp(k, 0.0, 1.0)
                ),
            );
        }
    }

    // What to fix first, in the one file it is about: a word moves from what the seat may use to
    // what it may not, and the pinned model comes back.
    let item = &r.worklist[0];
    let other = r.worklist.iter().find(|x| x.id.starts_with("COST")).unwrap_or(item);
    let twin = &r.worklist[r.worklist.len() - 1];
    let (done, done2) = (ramp(t, cx.b("check1"), 0.35), ramp(t, cx.b("check2") - 0.2, 0.35));
    let go = between(t, cx.b("fix") + 0.35, cx.b("fix") + 1.05);
    const F: f32 = 34.0;
    let ch = line_width(Fam::Mono, F, 400, "0");
    let mono = |x: String, c: &str| text(x).mono().size(F).color(c).nowrap();
    // A tick, then each finding with its own severity.
    let head = |found: &[&WorkItem], k: f32| {
        let mut line = row().items(AlignItems::CENTER).gap(18.0).kid(if k > 0.0 {
            tick(44.0, k, GREEN)
        } else {
            div().w(44.0).h(44.0).circle().border(3.0, LINE)
        });
        for (i, f) in found.iter().enumerate() {
            let (word, col_) = match f.severity.as_str() {
                _ if k > 0.5 => (cx.s.fixed, GREEN),
                "high" => (cx.s.app.severity[0], "#f87171"),
                "medium" => (cx.s.app.severity[1], "#fbbf24"),
                _ => (cx.s.app.severity[2], DIM),
            };
            line = line.kid(
                text(f.id.clone())
                    .ml(if i > 0 { 10.0 } else { 0.0 })
                    .mono()
                    .size(40.0)
                    .weight(600)
                    .color(if k > 0.5 { GREEN } else { TEXT })
                    .nowrap(),
            );
            // Fixed together, by one edit: one badge after the last of them.
            if k > 0.5 && i + 1 < found.len() {
                continue;
            }
            line = line.kid(
                text(word)
                    .size(31.0)
                    .color(col_)
                    .pad(2.0, 16.0)
                    .radius(9.0)
                    .border(2.0, col_)
                    .nowrap(),
            );
        }
        line
    };
    let code = || {
        row()
            .no_shrink()
            .relative()
            .items(AlignItems::CENTER)
            .pad(0.0, 24.0)
            .radius(12.0)
            .bg("#0d1017")
            .border(2.0, "#2a3040")
    };
    // Both lines are laid out for where the word ends up, so nothing else on them jumps.
    let rest = r.seat.denied.strip_prefix("Edit, ").unwrap_or(&r.seat.denied);
    let from_x = 24.0 + ch * (7 + r.seat.tools.chars().count() + 2) as f32;
    let to_x = 24.0 + ch * 17.0;
    let (y0, y1) = (16.0, 68.0);
    let ex = from_x + (to_x - from_x) * go;
    let ey = y0 + (y1 - y0) * go;
    let hot = if go > 0.98 { GREEN } else { "#ff7a7c" };
    let lines = code()
        .h(130.0)
        .kid(mono(format!("tools: {}", r.seat.tools), TEXT).abs(Some(y0), None, None, Some(24.0)))
        .kid(
            mono(",".into(), TEXT)
                .abs(Some(y0), None, None, Some(from_x - 2.0 * ch))
                .op(1.0 - go),
        )
        .kid(mono("disallowedTools:".into(), TEXT).abs(Some(y1), None, None, Some(24.0)))
        .kid(mono(rest.to_string(), TEXT).abs(Some(y1), None, None, Some(to_x + 6.0 * ch * go)))
        .kid(
            mono(",".into(), TEXT)
                .abs(Some(y1), None, None, Some(to_x + 4.0 * ch))
                .op(if go > 0.98 { 1.0 } else { 0.0 }),
        )
        .kid(mono("Edit".into(), hot).weight(600).abs(Some(ey), None, None, Some(ex)));
    let card = col()
        .pad(28.0, 34.0)
        .gap(20.0)
        .kid(
            row().items(AlignItems::CENTER).kid(head(&[item, twin], done)).kid(
                text(format!("reviewer.md:{}", item.line))
                    .mono()
                    .size(F)
                    .color(DIM)
                    .ml_auto()
                    .nowrap(),
            ),
        )
        .kid(lines);
    let slide = 70.0 * (1.0 - on);
    let tone = |k: f32| if k > 0.5 { GREEN } else { RED };
    p.slab(APP.add(350.0 + slide, -92.0, z), 1010.0, 270.0, tone(done), on, card);
    let back = ramp(t, cx.b("fix2"), 0.4);
    let el = col().pad(24.0, 34.0).gap(18.0).kid(head(&[other], done2)).kid(
        code().h(72.0).kid(mono("model:".into(), DIM)).kid(
            mono(format!(" {}", r.seat.model), GREEN)
                .weight(600)
                .ml(ch)
                .op(back)
                .tx(24.0 * (1.0 - back)),
        ),
    );
    p.slab(
        APP.add(350.0 + slide * 2.0, 164.0, z),
        1010.0,
        202.0,
        if done2 > 0.5 { GREEN } else { "#e9b949" },
        on,
        el,
    );
    if full {
        p.light(APP.add(330.0, 0.0, 60.0), 900.0, GREEN, 0.25 * on);
    }
}

fn update(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let on = ramp(t, cx.b("verify") - 0.3, 0.5)
        * (1.0 - between(t, cx.tm.scene("again").start - 0.1, cx.tm.scene("again").start + 0.3));
    if on <= 0.0 {
        return;
    }
    let z = -40.0;
    // The download and what it is checked against, sliding together until they meet.
    let meet = between(t, cx.b("verify") - 0.2, cx.b("verify") + 0.5);
    let seal = |i: usize| ramp(t, cx.b("verify") + 0.35 + 0.35 * i as f32, 0.3);
    let checks = |lit: bool| {
        cx.s.checks.iter().enumerate().fold(col().gap(14.0), |c, (i, name)| {
            let k = seal(i);
            c.kid(
                row()
                    .items(AlignItems::CENTER)
                    .gap(18.0)
                    .kid(if k > 0.0 && lit {
                        tick(42.0, k, GREEN)
                    } else {
                        div().w(42.0).h(42.0).circle().border(3.0, LINE)
                    })
                    .kid(text(*name).size(38.0).color(if k > 0.5 { TEXT } else { DIM }).nowrap()),
            )
        })
    };
    let y = -86.0;
    let all = seal(2);
    let left = col()
        .pad(32.0, 40.0)
        .gap(22.0)
        .kid(
            row()
                .items(AlignItems::CENTER)
                .gap(18.0)
                .kid(icon("key", 56.0, GREEN))
                .kid(label(cx.s.signed, 44.0, TEXT)),
        )
        .kid(checks(true));
    // The versions: the new one takes the slot, the old one is kept one step behind it.
    let ins = between(t, cx.b("install") + 0.1, cx.b("install") + 0.6);
    let back = between(t, cx.b("back") + 0.35, cx.b("back") + 1.1);
    // The old one steps down first, so the slot is free when the new one arrives.
    let down = between(t, cx.b("install") - 0.1, cx.b("install") + 0.25) * (1.0 - back);
    let front = ins * (1.0 - back);
    let slot = APP.add(440.0, y, z);
    let slab_of = |name: &str, active: f32, ic: &str| {
        row()
            .items(AlignItems::CENTER)
            .gap(22.0)
            .pad(0.0, 34.0)
            .kid(icon(ic, 56.0, if active > 0.5 { GREEN } else { DIM }).no_shrink())
            .kid(
                col()
                    .kid(label(name, 44.0, if active > 0.5 { TEXT } else { DIM }))
                    .opt((active > 0.5).then(|| text(cx.s.installed).size(34.0).color(GREEN).nowrap())),
            )
    };
    // The beam from the checked manifest is what lets the new one in.
    let pass = ramp(t, cx.b("verify") + 1.1, 0.4) * all;
    p.beam(
        APP.add(-116.0, y, z),
        APP.add(-116.0 + 232.0 * pass, y, z),
        GREEN,
        6.0,
        pass * on,
    );
    // The checked package travels along the beam into the slot; the old one steps down and is kept.
    // Going back swaps them.
    let old = slot.add(0.0, 182.0 * down, 110.0 * down);
    let new = if back > 0.0 {
        slot.add(0.0, 182.0 * back, 110.0 * back)
    } else {
        slot.add(-760.0 * (1.0 - ins), 0.0, 60.0 * (1.0 - ins))
    };
    let mut two = [
        (old, 1.0 - down, 1.0, cx.s.previous, "archive-box"),
        (new, front, (ins * 5.0).min(1.0), cx.s.new_version, "arrow-path"),
    ];
    if front < 0.5 && back > 0.0 {
        two.reverse();
    }
    for (c, a, seen, name, ic) in two {
        p.slab(
            c,
            640.0,
            150.0,
            if a > 0.5 { GREEN } else { LINE },
            on * seen * (0.8 + 0.2 * a),
            slab_of(name, a, ic),
        );
    }
    p.slab(
        APP.add(-430.0 - 180.0 * (1.0 - meet), y, z),
        620.0,
        330.0,
        GREEN,
        on,
        left,
    );
    // Going back.
    let ask = ramp(t, cx.b("back") - 0.2, 0.35);
    if ask > 0.0 {
        let hot = t > cx.b("back") + 0.2;
        let el = row()
            .w(420.0)
            .h(88.0)
            .items(AlignItems::CENTER)
            .justify(JustifyContent::CENTER)
            .gap(18.0)
            .radius(14.0)
            .bg(if hot { BLUE } else { "#18242b" })
            .border(2.5, BLUE)
            .kid(svg(46.0, 46.0, format!("<path d=\"M14 12L5 21L14 30M5 21H29A10 10 0 0 1 29 41H20\" fill=\"none\" stroke=\"{}\" stroke-width=\"4.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>", if hot { BG } else { BLUE })))
            .kid(label(cx.s.go_back, 42.0, if hot { BG } else { BLUE }));
        p.facing(slot.add(0.0, 326.0, 0.0), 420.0, 88.0, on * ask, &el);
        p.light(
            slot.add(0.0, 326.0, 0.0),
            360.0,
            BLUE,
            0.6 * on * (1.0 - ramp(t, cx.b("back") + 0.2, 0.7)) * hot as u8 as f32,
        );
    }
}

// ---------------------------------------------------------------- 7. the start

const INSTALL: [&str; 2] = [
    "/plugin marketplace add nguyenhx2/agent-harness-bootstrap",
    "/plugin install harness-bootstrap@agent-harness-bootstrap",
];
const RUN: &str = "/harness-bootstrap";

fn start(p: &mut Pen) {
    let (cx, t) = (p.cx, p.t);
    let at = START;
    let on = ramp(t, cx.b("term"), 0.7);
    let named = ramp(t, cx.b("seal") - 0.1, 0.8);
    let titled = ramp(t, cx.b("term") + 0.5, 0.7);
    let (w, h) = (1600.0, 430.0);
    let lines = cx.b("lines");
    // A command appears as it is typed: whole characters, at an even pace.
    let typed = |s: &str, from: f32, dur: f32| -> String {
        let n = s.chars().count();
        s.chars()
            .take((lerp_clamped(t, from, from + dur, 0.0, n as f32)) as usize)
            .collect()
    };
    let line = |s: String, size: f32, color: &str, mark: &str| {
        row()
            .h(size * 1.6)
            .items(AlignItems::CENTER)
            .gap(20.0)
            .kid(text(">").mono().size(size).weight(600).color(mark))
            .kid(text(s).mono().size(size).weight(600).color(color).nowrap())
    };
    let run = cx.b("run");
    let body = col()
        .kid(
            row()
                .h(66.0)
                .items(AlignItems::CENTER)
                .pad(0.0, 30.0)
                .gap(14.0)
                .kid(icon("command-line", 38.0, DIM))
                .kid(text(cx.s.in_claude).size(34.0).color(DIM).nowrap()),
        )
        .kid(div().h(2.0).bg("#2a3040"))
        .kid(
            col()
                .pad(26.0, 44.0)
                .gap(12.0)
                .kid(line(typed(INSTALL[0], lines, 0.9), 41.0, TEXT, DIM))
                .kid(line(typed(INSTALL[1], lines + 1.1, 0.9), 41.0, TEXT, DIM).op(ramp(t, lines + 1.0, 0.1)))
                .kid(
                    line(typed(RUN, run, 0.45), 72.0, GREEN, GREEN)
                        .mt(18.0)
                        .op(ramp(t, run - 0.1, 0.1)),
                ),
        );
    let c = at.add(0.0, 84.0, 0.0);
    p.slab(c, w, h, if named > 0.0 { GREEN } else { "#4a556d" }, on, body);
    // The harness closes around it: the same light that stopped the push, in the colour of control.
    if named > 0.0 {
        let per = 2.0 * (w + h);
        p.light(c.add(0.0, 0.0, 80.0), 1300.0, GREEN, 0.28 * named);
        let (o, r) = (18.0, 34.0);
        let d = format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{r}\" fill=\"none\" stroke=\"{GREEN}\" ",
            -o,
            -o,
            w + 2.0 * o,
            h + 2.0 * o
        );
        let dash = format!(
            "stroke-dasharray=\"{per:.0} 9999\" stroke-dashoffset=\"{:.1}\"",
            per * (1.0 - named)
        );
        p.raw(
            c,
            X,
            w,
            h,
            1.0,
            &format!("{d}stroke-width=\"26\" opacity=\"0.14\" {dash}/>{d}stroke-width=\"7\" {dash}/>"),
        );
    }
    let title = centred()
        .w(1700.0)
        .h(210.0)
        .gap(4.0)
        // Its switch goes on as the harness closes around the command.
        .kid(lockup(cx, 104.0, ramp(t, cx.b("seal") - 0.1, 0.45)))
        .kid(text(cx.s.url).mono().size(50.0).color(GREEN).nowrap());
    p.facing(
        at.add(0.0, -300.0 + 40.0 * (1.0 - titled), 0.0),
        1700.0,
        210.0,
        titled,
        &title,
    );
}

// ---------------------------------------------------------------- the frame

/// Everything the picture needs once per frame: the lights and the two gradients.
fn defs() -> String {
    glow_defs(&[
        GREEN,
        PURPLE,
        RED,
        BLUE,
        PURPLE_TEXT,
        LINE,
        "#e9b949",
        "#4a556d",
        "#ffffff",
    ]) + &format!(
        "<defs><linearGradient id=\"sheen\"><stop offset=\"0\" stop-color=\"#fff\" stop-opacity=\"0\"/><stop offset=\"0.3\" stop-color=\"#fff\" stop-opacity=\"0.65\"/><stop offset=\"1\" stop-color=\"#fff\" stop-opacity=\"0\"/></linearGradient><linearGradient id=\"scan\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0\" stop-color=\"{GREEN}\" stop-opacity=\"0\"/><stop offset=\"1\" stop-color=\"{GREEN}\" stop-opacity=\"0.35\"/></linearGradient><radialGradient id=\"vig\" cx=\"0.5\" cy=\"0.45\" r=\"0.75\"><stop offset=\"0.55\" stop-color=\"#000\" stop-opacity=\"0\"/><stop offset=\"1\" stop-color=\"#000\" stop-opacity=\"0.55\"/></radialGradient></defs>"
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
    let _ = write!(p.out, "<rect width=\"1920\" height=\"1080\" fill=\"{BG}\"/>");
    let end = |id: &str| cx.tm.scene(id).end;
    let from = |id: &str| cx.tm.scene(id).start;
    let flow = if t < from("graph") + 0.8 || t > from("start") - 0.2 {
        1.0
    } else {
        0.25
    };
    floor(
        &mut p.out,
        &cam,
        t,
        LINE,
        if t < cx.b("hit") { PURPLE_TEXT } else { GREEN },
        1.0,
        flow * 0.8,
    );
    // The flight back passes what the story built on the way.
    let back = t > from("again") - 0.2 && t < from("start") + 0.9;
    if t < end("stop") + 0.9 {
        stop(&mut p);
    }
    if back {
        // The same command, the same gate: the opening's own clock, run again.
        p.t = (cx.b("hit") + t - cx.b("strike")).clamp(0.0, cx.b("reveal"));
        stop(&mut p);
        p.t = t;
    }
    if t > from("build") - 0.2 && (t < end("build") + 0.9 || back) {
        build(&mut p);
    }
    if t > from("work") - 0.2 && (t < end("work") + 0.9 || back) {
        work(&mut p);
    }
    if t > from("graph") - 0.2 && t < end("update") + 0.9 {
        app_window(&mut p);
        score(&mut p);
        update(&mut p);
    }
    if t > from("start") - 0.2 {
        start(&mut p);
    }
    let _ = write!(p.out, "<rect width=\"1920\" height=\"1080\" fill=\"url(#vig)\"/>");
    // The blow whites out the frame for an instant.
    let since = if back { t - cx.b("strike") } else { t - cx.b("hit") };
    if (0.0..0.2).contains(&since) {
        let _ = write!(
            p.out,
            "<rect width=\"1920\" height=\"1080\" fill=\"#ffd9da\" opacity=\"{:.3}\"/>",
            0.55 * (1.0 - since / 0.2)
        );
    }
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
