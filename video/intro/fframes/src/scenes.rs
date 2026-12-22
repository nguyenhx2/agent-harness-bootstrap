//! The scenes of the intro, one function each, in the order the clip plays them. Every visual beat
//! hangs off a spoken line: a time here is a cue's start, or a fraction of the way through a cue,
//! never a typed second.

use crate::anim::{lerp_clamped, ramp};
use crate::data::{Figures, Timing};
use crate::strings::{Lang, Strings};
use crate::ui::span;
use crate::ui::*;
use taffy::prelude::*;

// The colour grammar of video/README.md: a colour means one thing in every clip, never reassigned.
pub const BG: &str = "#12141a";
pub const PANEL: &str = "#1a1d26";
pub const LINE: &str = "#2a2f3c";
pub const TEXT: &str = "#F8F9FA";
pub const DIM: &str = "#9aa1ad";
pub const NEUTRAL: &str = "#495057";
pub const GREEN: &str = "#52B788"; // deterministic / free / the harness / control
pub const GREEN_DEEP: &str = "#2D6A4F";
pub const PURPLE: &str = "#9D4EDD"; // the AI model / agent / billed tokens
pub const RED: &str = "#E5383B"; // guardrail / a blocked action (#9D0208 is the fill, this is its readable edge)
pub const BLUE: &str = "#A8DADC"; // the human
pub const BLUE_DEEP: &str = "#1D3557";

/// `#rrggbb` with a CSS hex alpha suffix (`${C.line}55`), as an rgba() the renderer reads.
pub fn alpha(hex: &str, aa: &str) -> String {
    let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
    let a = u8::from_str_radix(aa, 16).unwrap_or(255) as f32 / 255.0;
    format!("rgba({},{},{},{:.4})", p(1), p(3), p(5), a)
}

pub const QUESTIONS: [&str; 7] = ["team", "safe", "keys", "loop", "spec", "control", "assess"];

pub struct Cx<'a> {
    pub lang: Lang,
    pub tm: &'a Timing,
    pub s: &'static Strings,
    pub f: &'a Figures,
}

impl Cx<'_> {
    fn cue(&self, scene: &str, n: i32) -> f32 {
        self.tm.at(scene, n)
    }
    fn at(&self, scene: &str, n: i32, frac: f32) -> f32 {
        self.tm.frac(scene, n, frac)
    }
    fn ja(&self) -> bool {
        self.lang == Lang::Ja
    }
}

// ---------------------------------------------------------------- shared pieces

fn card(color: &str) -> El {
    div()
        .bg(PANEL)
        .border(2.0, color)
        .radius(18.0)
        .pad(20.0, 28.0)
        .color(TEXT)
        .size(32.0)
}

fn chip(color: &str) -> El {
    row()
        .items(AlignItems::CENTER)
        .gap(10.0)
        .mono()
        .size(24.0)
        .weight(600)
        .color(color)
        .border(2.0, color)
        .radius(10.0)
        .pad(4.0, 14.0)
        .nowrap()
        .no_shrink()
}

/// An icon placed inline in a block of text: it sits on the baseline, so the line it is on is the
/// icon plus the strut's descent below it.
fn inline_icon(name: &str, size: f32, color: &str, font_size: f32) -> El {
    let (_, desc) = crate::fonts::fonts().ascent_descent(crate::fonts::Face3::Inter, font_size);
    row()
        .h(size + desc)
        .items(AlignItems::FLEX_START)
        .kid(icon(name, size, color))
}

/// The solution area: below the docked question, above the captions.
fn stage(child: El) -> El {
    row()
        .abs(Some(215.0), Some(110.0), Some(210.0), Some(110.0))
        .items(AlignItems::CENTER)
        .justify(JustifyContent::CENTER)
        .kid(child)
}

fn kicker(cx: &Cx, t: f32, at: f32, id: &str) -> El {
    let label = cx.s.kicker(id).to_uppercase();
    text(label)
        .abs(Some(34.0), Some(110.0), None, None)
        .mono()
        .size(22.0)
        .ls(3.0)
        .color(DIM)
        .nowrap()
        .enter(t, at, 0.5, 8.0)
}

fn strip_quotes(s: &str) -> String {
    let s = s.strip_prefix('"').or_else(|| s.strip_prefix('「')).unwrap_or(s);
    let s = s.strip_suffix('"').or_else(|| s.strip_suffix('」')).unwrap_or(s);
    s.to_string()
}

// Bubble geometry. The avatar column is AVATAR wide; the bubble's bottom edge sits level with the
// avatar's, and the tail leaves the bubble's left edge at the avatar's centre height and ends on the
// avatar's rim, so the two always meet whatever the text length.
const AVATAR: f32 = 104.0;
const TAIL_GAP: f32 = 30.0;
const BORDER: f32 = 3.0;
const LABEL_H: f32 = 30.0;
const LABEL_GAP: f32 = 8.0;
const BUBBLE_MAX: f32 = 1320.0; // outer width cap, padding and border included

/// The pain point. It pops up centre-stage as a speech bubble from "you" while the question is
/// spoken, then docks to the top left and stays there while the answer plays under it.
fn bubble(cx: &Cx, t: f32, text_: &str, at: f32, dock_at: f32, still: bool) -> El {
    let k = if still { 1.0 } else { ramp(t, dock_at, 0.7) };
    let pop = if still { 1.0 } else { ramp(t, at - 0.2, 0.45) };
    let scale = (0.86 + 0.14 * pop) * (1.0 - 0.44 * k);
    let left = lerp_clamped(k, 0.0, 1.0, 960.0, 96.0);
    let top = lerp_clamped(k, 0.0, 1.0, 470.0, 40.0);
    let tx = lerp_clamped(k, 0.0, 1.0, -50.0, 0.0);
    let q = strip_quotes(text_);
    let size = if cx.ja() { 50.0 } else { 56.0 };
    // The bubble is as wide as its text, up to the cap; past it the text wraps inside the cap.
    let lines: Vec<String> = if cx.ja() {
        wrap_ja(&q, 21.0, 22.0)
    } else {
        vec![q.clone()]
    };
    let content_w = lines
        .iter()
        .map(|l| line_width(Fam::Sans, size, 600, l))
        .fold(0.0, f32::max);
    let bw = (content_w.ceil() + 96.0 + 2.0 * BORDER).min(BUBBLE_MAX);
    let body = div()
        .w(bw)
        .bg(BLUE_DEEP)
        .border(BORDER, BLUE)
        .radius(34.0)
        .pad(30.0, 48.0)
        .min_h(AVATAR)
        .mb(LABEL_H + LABEL_GAP)
        .size(size)
        .lh(1.3)
        .weight(600)
        .color(TEXT)
        .no_shrink()
        .tail(BLUE_DEEP, BLUE)
        .kids(lines.into_iter().map(text));
    let avatar = col()
        .items(AlignItems::CENTER)
        .gap(LABEL_GAP)
        .w(AVATAR)
        .no_shrink()
        .kid(
            row()
                .w(AVATAR)
                .h(AVATAR)
                .circle()
                .border(BORDER, BLUE)
                .bg(BLUE_DEEP)
                .items(AlignItems::CENTER)
                .justify(JustifyContent::CENTER)
                .kid(icon("user", 60.0, BLUE)),
        )
        .kid(text(cx.s.you).size(24.0).lh_px(LABEL_H).h(LABEL_H).color(BLUE).nowrap());
    row()
        .abs(Some(top), None, None, Some(left))
        .w(AVATAR + TAIL_GAP + bw)
        .items(AlignItems::FLEX_END)
        .gap(TAIL_GAP)
        .op(pop)
        .pct_scale(tx, scale)
        .kid(avatar)
        .kid(body)
}

/// The lead-in to a question: "Next, safety and cost." is spoken while this card says which question
/// of how many is coming. It clears just before the bubble pops.
fn lead_in(cx: &Cx, t: f32, id: &str) -> Option<El> {
    let lead = cx.tm.cue(id, -1)?;
    let q_at = cx.cue(id, 0);
    let n = QUESTIONS.iter().position(|q| *q == id).map(|i| i + 1).unwrap_or(0);
    let k = ramp(t, lead.start - 0.25, 0.4).min(lerp_clamped(t, q_at - 0.55, q_at - 0.2, 1.0, 0.0));
    if k <= 0.0 {
        return None;
    }
    let label = cx.s.question_of(n, QUESTIONS.len());
    let label = label.to_uppercase();
    Some(
        fill()
            .justify(JustifyContent::CENTER)
            .items(AlignItems::CENTER)
            .pad4(0.0, 0.0, 150.0, 0.0)
            .op(k)
            .kid(
                div()
                    .center()
                    .ty((1.0 - k) * 14.0)
                    .kid(text(label).mono().size(30.0).ls(4.0).color(DIM))
                    .kid(text(cx.s.topic(id)).size(78.0).weight(800).color(TEXT).mt(18.0)),
            ),
    )
}

/// The scene's own question, popping then docking. Scenes that continue a question pass `from`.
fn question(cx: &Cx, t: f32, id: &str, from: Option<&str>) -> Vec<El> {
    let q = from.unwrap_or(id);
    let text_ = cx.tm.cue(q, 0).map(|c| c.text.clone()).unwrap_or_default();
    let mut out = Vec::new();
    if from.is_none() {
        if let Some(l) = lead_in(cx, t, id) {
            out.push(l);
        }
    }
    out.push(bubble(cx, t, &text_, cx.cue(q, 0), cx.cue(q, 1) - 0.45, from.is_some()));
    out
}

/// A row with an icon badge, a title and an optional line under it.
fn row_item(icon_: &str, color: &str, title: El, sub: Option<El>) -> El {
    row()
        .items(AlignItems::CENTER)
        .gap(24.0)
        .kid(
            row()
                .w(70.0)
                .h(70.0)
                .radius(16.0)
                .border(2.0, color)
                .bg(&alpha(color, "1f"))
                .items(AlignItems::CENTER)
                .justify(JustifyContent::CENTER)
                .no_shrink()
                .kid(icon(icon_, 40.0, color)),
        )
        .kid(
            div()
                .kid(div().size(33.0).weight(600).color(TEXT).kid(title.inline()))
                .opt(sub.map(|s| div().size(25.0).color(DIM).mt(4.0).kid(s.inline()))),
        )
}

// ---------------------------------------------------------------- scenes

fn open(cx: &Cx, t: f32) -> Vec<El> {
    let s = cx.s;
    let frame = ramp(t, cx.cue("open", 1), 1.0);
    let perim = 2.0 * (1060.0 + 300.0);
    let size = if cx.ja() { 50.0 } else { 52.0 };
    // Nothing of the outline is drawn yet before its cue (a dash offset of a whole perimeter
    // leaves the renderer an empty path to dash, which it reports as a failure).
    let outline = if frame <= 0.0 {
        String::new()
    } else {
        format!(
            "<rect x=\"40\" y=\"10\" width=\"1060\" height=\"300\" rx=\"26\" fill=\"none\" stroke=\"{GREEN}\" stroke-width=\"5\" stroke-dasharray=\"{perim}\" stroke-dashoffset=\"{}\"/>",
            perim * (1.0 - frame)
        )
    };
    vec![
        fill()
            .justify(JustifyContent::CENTER)
            .items(AlignItems::CENTER)
            .pad4(0.0, 0.0, 150.0, 0.0)
            .kid(
                div()
                    .center()
                    .kid(
                        row().justify(JustifyContent::CENTER).enter(t, 0.2, 0.6, 18.0).kid(
                            row()
                                .w(120.0)
                                .h(120.0)
                                .radius(26.0)
                                .border(4.0, GREEN)
                                .items(AlignItems::CENTER)
                                .justify(JustifyContent::CENTER)
                                .kid(icon("cpu-chip", 74.0, PURPLE)),
                        ),
                    )
                    .kid(
                        text(s.title)
                            .size(92.0)
                            .weight(800)
                            .color(TEXT)
                            .ls(-2.0)
                            .mt(30.0)
                            .enter(t, 0.4, 0.6, 18.0),
                    )
                    .kid(
                        div()
                            .relative()
                            .w(1140.0)
                            .h(320.0)
                            .mt(46.0)
                            .mx_auto()
                            .kid(svg(1140.0, 320.0, outline).abs(Some(0.0), None, None, Some(0.0)))
                            .kid(
                                col()
                                    .abs(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                    .justify(JustifyContent::CENTER)
                                    .gap(30.0)
                                    .kid(text(s.soul1).size(size).color(TEXT).enter(
                                        t,
                                        cx.cue("open", 0) + 0.6,
                                        0.6,
                                        18.0,
                                    ))
                                    .kid(text(s.soul2).size(size).color(GREEN).weight(700).enter(
                                        t,
                                        cx.cue("open", 1),
                                        0.6,
                                        18.0,
                                    )),
                            ),
                    ),
            ),
    ]
}

/// The framing beat before the questions: every question that follows, listed once.
fn frame(cx: &Cx, t: f32) -> Vec<El> {
    let s = cx.s;
    let items = QUESTIONS.iter().enumerate().map(|(i, q)| {
        row()
            .items(AlignItems::CENTER)
            .gap(20.0)
            .pad(14.0, 24.0)
            .border(2.0, BLUE)
            .radius(16.0)
            .bg(&alpha(BLUE_DEEP, "99"))
            .enter(t, cx.at("frame", 0, 0.35 + i as f32 * 0.09), 0.4, 18.0)
            .kid(
                text((i + 1).to_string())
                    .mono()
                    .size(28.0)
                    .color(BLUE)
                    .w(36.0)
                    .no_shrink(),
            )
            .kid(text(s.topic(q)).size(34.0).weight(600).color(TEXT))
    });
    vec![
        fill()
            .justify(JustifyContent::CENTER)
            .items(AlignItems::CENTER)
            .pad4(0.0, 0.0, 170.0, 0.0)
            .kid(
                row()
                    .items(AlignItems::CENTER)
                    .gap(22.0)
                    .enter(t, cx.cue("frame", 0), 0.5, 18.0)
                    .kid(icon("user-group", 58.0, BLUE))
                    .kid(text(s.frame_title).size(56.0).weight(800).color(TEXT)),
            )
            .kid(
                grid(vec![fr(1.0), fr(1.0)])
                    .gap2(18.0, 60.0)
                    .mt(48.0)
                    .w(1400.0)
                    .kids(items),
            )
            .kid(
                text(s.frame_sub)
                    .size(30.0)
                    .color(GREEN)
                    .mt(40.0)
                    .enter(t, cx.cue("frame", 1) + 0.3, 0.5, 18.0),
            ),
    ]
}

fn profile_icon(p: &str) -> &'static str {
    match p {
        "code" => "code-bracket",
        "research" => "beaker",
        "strategy" => "light-bulb",
        "docs" => "book-open",
        _ => "document-text",
    }
}

/// One line of the default roster: who, and what they do.
fn seat(icon_: &str, color: &str, (name, what): (&str, &str), mono: bool) -> El {
    let name = text(name).size(30.0).weight(700).color(TEXT);
    row()
        .items(AlignItems::CENTER)
        .gap(18.0)
        .kid(icon(icon_, 50.0, color))
        .kid(
            div()
                .kid(if mono { name.mono() } else { name })
                .kid(text(what).size(24.0).color(DIM).mt(2.0)),
        )
}

fn team(cx: &Cx, t: f32) -> Vec<El> {
    let (s, f) = (cx.s, cx.f);
    let a = cx.cue("team", 1);
    let b = cx.cue("team", 2);
    let k = cx.cue("team", 3);
    let wire = cx.at("team", 3, 0.5);
    let profiles = f.profiles.iter().enumerate().map(|(i, p)| {
        row()
            .items(AlignItems::CENTER)
            .gap(14.0)
            .border(2.0, LINE)
            .radius(12.0)
            .pad(12.0, 14.0)
            .size(27.0)
            .nowrap()
            .enter(t, cx.at("team", 1, 0.62 + i as f32 * 0.09), 0.4, 18.0)
            .kid(icon(profile_icon(p), 34.0, GREEN))
            .kid(text(s.profile(p)))
    });
    let mut out = vec![kicker(cx, t, a - 0.4, "team")];
    out.extend(question(cx, t, "team", None));
    out.push(stage(
        col()
            .items(AlignItems::CENTER)
            .kid(
                row()
                    .gap(40.0)
                    .items(AlignItems::STRETCH)
                    .kid(
                        card(GREEN)
                            .w(450.0)
                            .into_col(0.0)
                            .justify(JustifyContent::CENTER)
                            .enter(t, a, 0.5, 18.0)
                            .kid(inline_icon("magnifying-glass", 64.0, GREEN, 32.0))
                            .kid(text(s.reads_code).size(36.0).weight(700).mt(16.0))
                            .kid(text(s.reads_code_sub).size(27.0).color(DIM).mt(10.0)),
                    )
                    .kid(
                        card(GREEN)
                            .w(540.0)
                            .into_col(0.0)
                            .justify(JustifyContent::CENTER)
                            .enter(t, cx.at("team", 1, 0.45), 0.5, 18.0)
                            .kid(text(s.purpose_q).size(32.0).weight(700).mb(18.0))
                            .kid(grid(vec![fr(1.0), fr(1.0)]).gap(16.0).kids(profiles)),
                    )
                    .kid(
                        card(PURPLE)
                            .w(620.0)
                            .into_col(14.0)
                            .enter(t, b, 0.5, 18.0)
                            .kid(seat("command-line", GREEN, s.main_session, false))
                            .kid(seat("shield-check", PURPLE, s.reviewer, true).enter(
                                t,
                                cx.at("team", 2, 0.3),
                                0.4,
                                14.0,
                            ))
                            .kid(
                                div()
                                    .border(2.0, NEUTRAL)
                                    .dashed()
                                    .radius(14.0)
                                    .pad(12.0, 18.0)
                                    .enter(t, cx.at("team", 2, 0.62), 0.4, 14.0)
                                    .kid(
                                        row()
                                            .items(AlignItems::BASELINE)
                                            .gap(16.0)
                                            .kid(text(s.pack.0).mono().size(27.0).weight(600))
                                            .kid(text(s.pack.1).size(24.0).color(GREEN)),
                                    )
                                    .kid(text(s.pack_seats).size(22.0).color(DIM).mt(6.0)),
                            )
                            .kid(
                                text(s.roster_range(f.roster_min, f.roster_max, f.seats))
                                    .size(23.0)
                                    .color(DIM)
                                    .enter(t, cx.at("team", 2, 0.8), 0.4, 10.0),
                            ),
                    ),
            )
            .kid(
                row()
                    .items(AlignItems::CENTER)
                    .gap(24.0)
                    .mt(32.0)
                    .size(28.0)
                    .enter(t, k, 0.5, 18.0)
                    .kid(icon("magnifying-glass", 40.0, GREEN))
                    .kid(text(s.skill_find).weight(700))
                    .kid(text(s.skill_find_sub).color(DIM))
                    .kid(icon("link", 40.0, GREEN).enter(t, wire, 0.4, 18.0))
                    .kid(text("/skill-wire").mono().color(GREEN).enter(t, wire, 0.4, 18.0))
                    .kid(text(s.skill_wire_sub).color(DIM).enter(t, wire, 0.4, 18.0)),
            ),
    ));
    out
}

fn safe(cx: &Cx, t: f32) -> Vec<El> {
    let (s, f) = (cx.s, cx.f);
    let a = cx.cue("safe", 1);
    let b = cx.cue("safe", 2);
    let cmd = "git push --force origin main";
    let typed = lerp_clamped(t, b, b + 1.1, 0.0, cmd.len() as f32).floor() as usize;
    let blocked = ramp(t, b + 1.2, 0.25);
    let n = f.eval_cases;
    let mut out = vec![kicker(cx, t, a - 0.4, "safe")];
    out.extend(question(cx, t, "safe", None));
    out.push(stage(
        row()
            .gap(44.0)
            .items(AlignItems::STRETCH)
            .kid(
                col()
                    .gap(28.0)
                    .w(1000.0)
                    .kid(
                        card(LINE)
                            .mono()
                            .size(36.0)
                            .min_h(200.0)
                            .enter(t, a + 0.2, 0.5, 18.0)
                            .kid(
                                row()
                                    .justify(JustifyContent::SPACE_BETWEEN)
                                    .items(AlignItems::CENTER)
                                    .mb(14.0)
                                    .kid(text("agent $").size(22.0).color(DIM))
                                    .kid(
                                        chip(GREEN)
                                            .sans()
                                            .enter(t, b, 0.4, 18.0)
                                            .kid(icon("check-circle", 24.0, GREEN))
                                            .kid(text(s.by_default)),
                                    ),
                            )
                            .kid(rich(vec![span("$ ").color(PURPLE), span(&cmd[..typed])]))
                            .kid(
                                row()
                                    .items(AlignItems::CENTER)
                                    .gap(16.0)
                                    .mt(20.0)
                                    .color(RED)
                                    .weight(600)
                                    .op(blocked)
                                    .kid(icon("no-symbol", 44.0, RED))
                                    .kid(text(s.blocked))
                                    .kid(text(s.blocked_by).color(DIM).weight(400).size(28.0)),
                            )
                            .kid(text(s.never_lands).sans().size(26.0).color(DIM).mt(8.0).op(blocked)),
                    )
                    .kid(
                        card(GREEN)
                            .items(AlignItems::CENTER)
                            .enter(t, b + 2.2, 0.5, 18.0)
                            .into_row(22.0)
                            .kid(icon("check-circle", 52.0, GREEN))
                            .kid(
                                div()
                                    .kid(text(s.eval_line(n)).mono().size(34.0).color(GREEN).weight(600))
                                    .kid(text(s.eval_sub).size(24.0).color(DIM).mt(4.0)),
                            ),
                    ),
            )
            .kid(
                card(RED)
                    .w(560.0)
                    .into_col(18.0)
                    .justify(JustifyContent::CENTER)
                    .enter(t, a, 0.5, 18.0)
                    .kid(icon("shield-check", 84.0, RED))
                    .kid(text(s.hooks_line(f.hooks)).size(36.0).weight(700).preline())
                    .kid(
                        row()
                            .items(AlignItems::CENTER)
                            .gap(14.0)
                            .size(30.0)
                            .color(GREEN)
                            .enter(t, cx.cue("safe", 1) + 1.2, 0.5, 18.0)
                            .kid(icon("cpu-chip", 40.0, DIM))
                            .kid(text(s.no_model)),
                    ),
            ),
    ));
    out
}

fn lean(cx: &Cx, t: f32) -> Vec<El> {
    let (s, f) = (cx.s, cx.f);
    let beats = [
        cx.cue("lean", 0),
        cx.cue("lean", 1),
        cx.at("lean", 1, 0.62),
        cx.cue("lean", 2),
    ];
    let rows = s.lean.iter().enumerate().map(|(i, r)| {
        let k = ramp(t, beats[i], 0.45);
        let title = if i == 2 {
            text(s.rounds(f.review_rounds))
        } else {
            rich(vec![
                span(r.title).mono().color(GREEN).size(28.0).mr(16.0),
                span(r.text),
            ])
        };
        let sub = if i == 2 {
            Some(text(s.rounds_sub(f.review_rounds)))
        } else if i == 3 {
            Some(
                row()
                    .gap(14.0)
                    .mt(6.0)
                    .kid(chip(PURPLE).kid(text(s.depth(f.spawn_depth))))
                    .kid(chip(PURPLE).kid(text(s.concurrent(f.max_subagents)))),
            )
        } else {
            Some(text(r.sub))
        };
        row_item(r.icon, if i == 3 { PURPLE } else { GREEN }, title, sub)
            .op(k)
            .tx((1.0 - k) * -24.0)
    });
    let mut out = vec![kicker(cx, t, -1.0, "lean")];
    out.extend(question(cx, t, "lean", Some("safe")));
    out.push(stage(card(LINE).w(1500.0).pad(26.0, 40.0).into_col(24.0).kids(rows)));
    out
}

fn keys(cx: &Cx, t: f32) -> Vec<El> {
    let s = cx.s;
    let a = cx.cue("keys", 1);
    let b = cx.cue("keys", 2);
    let files = [
        (".env", false),
        (".env.local", false),
        ("secrets/", false),
        ("deploy.pem", false),
        (".env.example", true),
    ];
    let rows = files.iter().enumerate().map(|(i, (name, ok))| {
        row()
            .items(AlignItems::CENTER)
            .gap(16.0)
            .mt(8.0)
            .mb(8.0)
            .enter(t, a + 0.4 + i as f32 * 0.35, 0.35, 18.0)
            .kid(icon(
                if *ok { "check-circle" } else { "no-symbol" },
                34.0,
                if *ok { GREEN } else { RED },
            ))
            .kid(text(*name).mono().size(28.0).w(280.0).no_shrink())
            .kid(
                text(if *ok { s.allowed } else { s.blocked_word })
                    .size(24.0)
                    .color(if *ok { GREEN } else { RED }),
            )
    });
    let mut out = vec![kicker(cx, t, a - 0.4, "keys")];
    out.extend(question(cx, t, "keys", None));
    out.push(stage(
        col()
            .gap(26.0)
            .kid(
                row()
                    .gap(40.0)
                    .kid(
                        card(RED)
                            .w(640.0)
                            .enter(t, a, 0.5, 18.0)
                            .kid(
                                row()
                                    .items(AlignItems::CENTER)
                                    .gap(16.0)
                                    .mb(14.0)
                                    .kid(icon("lock-closed", 46.0, RED))
                                    .kid(text(s.protect_secrets).mono().size(30.0).weight(600))
                                    .kid(chip(DIM).ml_auto().size(20.0).sans().kid(text(s.always))),
                            )
                            .kids(rows),
                    )
                    .kid(
                        card(GREEN)
                            .w(820.0)
                            .enter(t, b, 0.5, 18.0)
                            .kid(
                                row()
                                    .items(AlignItems::CENTER)
                                    .gap(16.0)
                                    .mb(18.0)
                                    .kid(icon("eye-slash", 46.0, GREEN))
                                    .kid(text(s.env_read).mono().size(30.0).weight(600)),
                            )
                            .kid(
                                div()
                                    .mono()
                                    .size(25.0)
                                    .bg(BG)
                                    .radius(12.0)
                                    .pad(16.0, 20.0)
                                    .lh(1.6)
                                    .kid(text("$ python env-read.py run -- npm test").color(DIM))
                                    .kid(
                                        rich(vec![
                                            span(format!("{} ", s.env_out)),
                                            span("[redacted:DATABASE_URL]").color(GREEN),
                                        ])
                                        .enter(t, b + 1.4, 0.4, 18.0),
                                    ),
                            )
                            .kid(
                                text(s.env_note)
                                    .size(26.0)
                                    .color(DIM)
                                    .mt(16.0)
                                    .enter(t, b + 2.0, 0.4, 18.0),
                            ),
                    ),
            )
            .kid(
                row()
                    .gap(40.0)
                    .kid(
                        card(LINE)
                            .w(640.0)
                            .pad(14.0, 24.0)
                            .enter(t, b + 2.6, 0.5, 18.0)
                            .kid(row_item(
                                "magnifying-glass",
                                GREEN,
                                text(s.secret_scan).size(27.0),
                                Some(text(s.secret_scan_sub).size(21.0)),
                            )),
                    )
                    .kid(
                        card(LINE)
                            .w(820.0)
                            .pad(14.0, 24.0)
                            .dashed()
                            .enter(t, b + 3.2, 0.5, 18.0)
                            .kid(row_item(
                                "key",
                                DIM,
                                text(s.strict).mono().size(26.0),
                                Some(text(s.strict_sub).size(21.0)),
                            )),
                    ),
            ),
    ));
    out
}

fn loop_(cx: &Cx, t: f32) -> Vec<El> {
    let (s, f) = (cx.s, cx.f);
    let a = cx.cue("loop", 1);
    let b = cx.cue("loop", 2);
    // The steps light in the order they are named, across the second half of the line.
    let lit = |i: usize| ramp(t, cx.at("loop", 1, 0.42 + i as f32 * 0.1), 0.3);
    let inline = cx.at("loop", 2, 0.5);
    let guarded = cx.at("loop", 2, 0.78);
    let mut steps = row().items(AlignItems::FLEX_START).gap(14.0);
    for (i, st) in s.loop_steps.iter().enumerate() {
        let on = lit(i) > 0.5;
        let mut step = text(*st)
            .h(70.0)
            .lh_px(66.0)
            .pad(0.0, 24.0)
            .radius(14.0)
            .border(2.0, if on { GREEN } else { LINE })
            .bg(&if on { alpha(GREEN_DEEP, "66") } else { PANEL.to_string() })
            .size(30.0)
            .weight(600)
            .nowrap();
        if i == 0 || *st == "verify-plan" {
            step = step.mono();
        }
        let sub = text(s.loop_subs[i])
            .size(22.0)
            .lh_px(30.0)
            .color(if on { GREEN } else { DIM })
            .nowrap();
        let sub = if s.loop_subs[i].is_ascii() && !s.loop_subs[i].contains(' ') {
            sub.mono()
        } else {
            sub
        };
        steps = steps.kid(col().items(AlignItems::CENTER).gap(8.0).kid(step).kid(sub));
        if i < s.loop_steps.len() - 1 {
            steps = steps.kid(text("->").mono().color(DIM).size(30.0).pad(15.0, 0.0));
        }
    }
    let n = f.tiers.len();
    // One column for who runs a tier, as wide as the longest of them.
    let who_w = f
        .tiers
        .iter()
        .map(|x| line_width(Fam::Sans, 25.0, 400, &s.who(&x.who)).ceil())
        .fold(0.0, f32::max);
    let tiers = f.tiers.iter().enumerate().map(|(i, tier)| {
        // The tier whose work a second pair of eyes checks.
        let reviewed = tier.who.contains("reviewer");
        let hot = if tier.name == "Inline" {
            ramp(t, inline, 0.3)
        } else if reviewed {
            ramp(t, guarded, 0.3)
        } else {
            0.0
        };
        let color = if reviewed { PURPLE } else { GREEN };
        let mut r = grid(vec![length(190.0), fr(1.0), auto(), length(110.0)])
            .items(AlignItems::CENTER)
            .gap(20.0)
            .pad(9.0, 14.0)
            .radius(10.0)
            .border(2.0, if hot > 0.5 { color } else { "none" });
        if hot > 0.5 {
            r = r.bg(&alpha(color, "26"));
        }
        let dots = (0..n).map(|d| div().w(20.0).h(20.0).radius(5.0).bg(if d <= i { color } else { LINE }));
        r.kid(
            text(tier.name.clone())
                .weight(700)
                .size(31.0)
                .color(if hot > 0.5 { color } else { TEXT }),
        )
        .kid(text(s.tier_when(&tier.name)).size(27.0))
        .kid(text(s.who(&tier.who)).size(25.0).color(DIM).w(who_w).nowrap())
        .kid(row().gap(8.0).kids(dots))
    });
    let mut out = vec![kicker(cx, t, a - 0.4, "loop")];
    out.extend(question(cx, t, "loop", None));
    out.push(stage(
        col()
            .gap(30.0)
            .items(AlignItems::CENTER)
            .kid(
                div().enter(t, a, 0.5, 18.0).kid(steps).kid(
                    row()
                        .items(AlignItems::CENTER)
                        .justify(JustifyContent::CENTER)
                        .gap(14.0)
                        .mt(14.0)
                        .color(BLUE)
                        .size(25.0)
                        .enter(t, cx.at("loop", 1, 0.95), 0.4, 18.0)
                        .kid(icon("arrow-uturn-left", 30.0, BLUE))
                        .kid(text(s.loop_back))
                        .kid(text(format!("- {}", s.oracle)).color(DIM)),
                ),
            )
            .kid(card(LINE).w(1560.0).pad(14.0, 28.0).enter(t, b, 0.5, 18.0).kids(tiers)),
    ));
    out
}

fn spec(cx: &Cx, t: f32) -> Vec<El> {
    let (s, f) = (cx.s, cx.f);
    let a = cx.cue("spec", 1);
    let b = cx.cue("spec", 2);
    let sheet_at = cx.at("spec", 1, 0.35);
    let index_at = cx.at("spec", 1, 0.72);
    let mut sheet = grid(vec![length(90.0), fr(1.0), length(70.0), length(70.0), length(80.0)])
        .gap2(8.0, 10.0)
        .items(AlignItems::CENTER)
        .size(22.0)
        .kid(div())
        .kid(div())
        .kid(text(s.yes).color(DIM).center())
        .kid(text(s.no).color(DIM).center())
        .kid(text(s.change).color(DIM).center());
    for (i, r) in s.sheet_rows.iter().enumerate() {
        let tick = ramp(t, sheet_at + 0.8 + i as f32 * 0.5, 0.25);
        sheet = sheet
            .kid(text(format!("FR-0{}", i + 1)).mono().color(GREEN))
            .kid(text(*r).size(23.0));
        for c in 0..3 {
            let mut bx = row()
                .w(26.0)
                .h(26.0)
                .border(2.0, LINE)
                .radius(6.0)
                .items(AlignItems::CENTER)
                .justify(JustifyContent::CENTER);
            if c == 0 {
                bx = bx.kid(icon("check-circle", 22.0, BLUE).op(tick));
            }
            sheet = sheet.kid(row().justify(JustifyContent::CENTER).kid(bx));
        }
    }
    let index_lines = std::iter::once(text("FR-02").color(GREEN)).chain(
        s.index_keys
            .iter()
            .map(|k| text(*k).color(TEXT).pad4(0.0, 0.0, 0.0, 22.0)),
    );
    let chips_font = |c: El| c.sans();
    let mut out = vec![kicker(cx, t, a - 0.4, "spec")];
    out.extend(question(cx, t, "spec", None));
    out.push(stage(
        col()
            .gap(24.0)
            .items(AlignItems::CENTER)
            .kid(
                row()
                    .gap(34.0)
                    .items(AlignItems::STRETCH)
                    .kid(
                        card(BLUE)
                            .w(800.0)
                            .enter(t, sheet_at, 0.5, 18.0)
                            .kid(
                                row()
                                    .items(AlignItems::CENTER)
                                    .gap(14.0)
                                    .mb(12.0)
                                    .kid(icon("document-check", 42.0, BLUE))
                                    .kid(text(s.sheet).mono().size(28.0).weight(600))
                                    .kid(text(s.sheet_for).size(23.0).color(DIM).ml_auto()),
                            )
                            .kid(sheet),
                    )
                    .kid(
                        card(GREEN)
                            .w(440.0)
                            .enter(t, a, 0.5, 18.0)
                            .into_col(0.0)
                            .justify(JustifyContent::CENTER)
                            .kid(icon("document-text", 56.0, GREEN))
                            .kid(text(s.contract).size(36.0).weight(700).mt(10.0))
                            .kid(text("docs/specs/").mono().size(24.0).color(DIM).mt(6.0))
                            .kid(
                                text(s.sections(f.spec_core, f.spec_optional))
                                    .size(25.0)
                                    .color(TEXT)
                                    .mt(12.0)
                                    .preline(),
                            ),
                    )
                    .kid(
                        card(PURPLE)
                            .w(460.0)
                            .enter(t, index_at, 0.5, 18.0)
                            .kid(
                                row()
                                    .items(AlignItems::CENTER)
                                    .gap(14.0)
                                    .mb(12.0)
                                    .kid(icon("list-bullet", 42.0, PURPLE))
                                    .kid(text(s.index).mono().size(28.0).weight(600)),
                            )
                            .kid(text(s.index_for).size(23.0).color(DIM).mb(10.0))
                            .kid(
                                div()
                                    .mono()
                                    .size(22.0)
                                    .lh(1.5)
                                    .bg(BG)
                                    .radius(10.0)
                                    .pad(10.0, 16.0)
                                    .kids(index_lines),
                            ),
                    ),
            )
            .kid(
                row()
                    .gap(22.0)
                    .items(AlignItems::CENTER)
                    .kid(
                        chips_font(chip(GREEN))
                            .size(23.0)
                            .enter(t, cx.at("spec", 1, 0.95), 0.4, 18.0)
                            .kid(text(s.gwt)),
                    )
                    .kid(
                        chip(BLUE)
                            .enter(t, b + 0.1, 0.4, 18.0)
                            .kid(text("AS-01"))
                            .kid(text(s.as_).sans().weight(400)),
                    )
                    .kid(
                        chip(BLUE)
                            .enter(t, b + 0.5, 0.4, 18.0)
                            .kid(text("OI-01"))
                            .kid(text(s.oi).sans().weight(400)),
                    )
                    .kid(
                        text(s.never_invented)
                            .size(28.0)
                            .weight(700)
                            .color(GREEN)
                            .enter(t, b + 1.2, 0.4, 18.0),
                    ),
            ),
    ));
    out
}

fn control(cx: &Cx, t: f32) -> Vec<El> {
    let s = cx.s;
    let a = cx.cue("control", 1);
    let b = cx.cue("control", 2);
    // What the app is comes while the first line describes it; switching off and the archive land on
    // the words that name them; the updates, which the voice leaves to the picture, come last.
    let beats = [
        cx.at("control", 1, 0.3),
        cx.at("control", 1, 0.7),
        b,
        cx.at("control", 2, 0.5),
        cx.at("control", 2, 0.85),
    ];
    let app = crate::app::HarnessBeats {
        draw: a + 0.4,
        ask: b - 0.1,
        off: b + 1.7,
    };
    let ctl = s.ctl.iter().enumerate().map(|(i, r)| {
        let title = text(r.text).size(29.0);
        let title = if r.text.starts_with("harness-view") {
            title.mono().size(27.0)
        } else {
            title
        };
        row_item(r.icon, GREEN, title, Some(text(r.sub).size(23.0))).enter(t, beats[i], 0.45, 14.0)
    });
    let mut out = vec![kicker(cx, t, a - 0.4, "control")];
    out.extend(question(cx, t, "control", None));
    out.push(stage(
        row()
            .gap(40.0)
            .items(AlignItems::CENTER)
            .kid(crate::app::harness(&s.app, t, 1170.0, 650.0, &app).enter(t, a, 0.5, 18.0))
            .kid(col().gap(26.0).kids(ctl)),
    ));
    out
}

fn assess(cx: &Cx, t: f32) -> Vec<El> {
    let (s, f) = (cx.s, cx.f);
    let a = cx.cue("assess", 1);
    let b = cx.cue("assess", 2);
    let app = crate::app::AssessBeats {
        open: a,
        fix: cx.at("assess", 1, 0.35),
        scroll: b - 0.7,
        compare: b - 0.1,
        finding: cx.at("assess", 2, 0.1),
        fix_line: cx.at("assess", 2, 0.5),
        method: cx.at("assess", 2, 0.7),
    };
    let mut out = vec![kicker(cx, t, a - 0.4, "assess")];
    out.extend(question(cx, t, "assess", None));
    out.push(stage(
        crate::app::assess(&s.app, cx.lang, &f.rubric, t, 1700.0, 650.0, &app).enter(t, a, 0.5, 18.0),
    ));
    out
}

fn close(cx: &Cx, t: f32) -> Vec<El> {
    let s = cx.s;
    let st = cx.tm.scene("close").start;
    let c = cx.cue("close", 0);
    vec![
        fill()
            .justify(JustifyContent::CENTER)
            .items(AlignItems::CENTER)
            .pad4(0.0, 0.0, 150.0, 0.0)
            .kid(
                div()
                    .center()
                    .kid(text(s.close_a).size(66.0).color(TEXT).enter(t, st + 0.1, 0.6, 18.0))
                    .kid(
                        text(s.close_b)
                            .size(66.0)
                            .color(GREEN)
                            .weight(700)
                            .mt(14.0)
                            .enter(t, c + 1.6, 0.6, 18.0),
                    )
                    .kid(
                        row()
                            .items(AlignItems::CENTER)
                            .justify(JustifyContent::CENTER)
                            .gap(22.0)
                            .mt(80.0)
                            .enter(t, c + 2.8, 0.6, 18.0)
                            .kid(
                                row()
                                    .w(76.0)
                                    .h(76.0)
                                    .radius(18.0)
                                    .border(3.0, GREEN)
                                    .items(AlignItems::CENTER)
                                    .justify(JustifyContent::CENTER)
                                    .kid(icon("cpu-chip", 46.0, PURPLE)),
                            )
                            .kid(text(s.title).size(50.0).weight(800).color(TEXT)),
                    )
                    .kid(
                        row()
                            .items(AlignItems::CENTER)
                            .justify(JustifyContent::CENTER)
                            .gap(14.0)
                            .mt(20.0)
                            .mono()
                            .size(34.0)
                            .color(GREEN)
                            .enter(t, c + 3.2, 0.6, 18.0)
                            .kid(icon("link", 36.0, GREEN))
                            .kid(text(s.url)),
                    ),
            ),
    ]
}

pub fn scene(cx: &Cx, id: &str, t: f32) -> Vec<El> {
    match id {
        "open" => open(cx, t),
        "frame" => frame(cx, t),
        "team" => team(cx, t),
        "safe" => safe(cx, t),
        "lean" => lean(cx, t),
        "keys" => keys(cx, t),
        "loop" => loop_(cx, t),
        "spec" => spec(cx, t),
        "control" => control(cx, t),
        "assess" => assess(cx, t),
        "close" => close(cx, t),
        _ => vec![],
    }
}

// ---------------------------------------------------------------- captions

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
    let lines = if cx.ja() {
        wrap_ja(&c.text, 31.0, 34.0)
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
                    .max_w(1640.0)
                    .center()
                    .size(if cx.ja() { 42.0 } else { 44.0 })
                    .lh(1.32)
                    .weight(500)
                    .color(TEXT)
                    .kids(lines.into_iter().map(|l| text(l).nowrap())),
            ),
    )
}
