//! The harness-view 2.0 window, drawn from the app's own Slint sources
//! (tools/harness-view/crates/hv-app/ui): the dark theme of common/theme.slint, the navigation pane
//! and title row of app.slint, the graph of graph/node.slint and the Assess page of
//! pages/assess.slint. Sizes are the app's, scaled up so they read at video size. The words are the
//! app's own strings in both languages (strings.rs, `App`).

use crate::anim::{lerp_clamped, ramp};
use crate::data::Rubric;
use crate::scenes::alpha;
use crate::strings::{App, Lang};
use crate::ui::{span, *};
use taffy::prelude::*;

// common/theme.slint, dark.
const WINDOW: &str = "#1c1c1c";
const PANE: &str = "#202020";
const SURFACE: &str = "#2b2b2b";
const CANVAS: &str = "#1a1a1a";
const FG: &str = "#ffffff";
const MUTED: &str = "#c5c5c5";
const ACCENT: &str = "#60cdff";
const SUCCESS: &str = "#6ccb5f";
const CAUTION: &str = "#fce100";
const CRITICAL: &str = "#ff99a4";
const ON_KIND: &str = "#111827";
const KIND_DISABLED: &str = "#6b7280";
const EDGE: &str = "#64748b";
const EDGE_OFF: &str = "#475569";
const HIGH: &str = "#f87171";
const MEDIUM: &str = "#fbbf24";
const LOW: &str = "#94a3b8";
const INFO: &str = "#64748b";

fn white(aa: &str) -> String {
    alpha("#ffffff", aa)
}

fn vcenter(e: El) -> El {
    e.items(AlignItems::CENTER)
}

const NAV_PAD: f32 = 10.0;
const NAV_ITEM_PAD: f32 = 15.0;
const NAV_ICON: f32 = 22.0;
const NAV_GAP: f32 = 14.0;
const NAV_FONT: f32 = 18.0;

/// The navigation pane is as wide as its longest page name, so the page beside it is narrower in
/// Japanese; what is laid out by hand (the graph) asks here for the width it has.
fn nav_width(s: &App) -> f32 {
    let label = s
        .nav
        .iter()
        .map(|n| line_width(Fam::Sans, NAV_FONT, 400, n).ceil())
        .fold(0.0, f32::max);
    label + NAV_ICON + NAV_GAP + 2.0 * (NAV_ITEM_PAD + NAV_PAD)
}

/// The app window: caption bar, navigation pane, title row with the repository, and one page.
fn window(s: &App, w: f32, h: f32, page: usize, content: El) -> El {
    const BAR: f32 = 38.0;
    const TITLE: f32 = 56.0;
    let glyph = |d: &str| {
        svg(
            16.0,
            16.0,
            format!("<path d=\"{d}\" fill=\"none\" stroke=\"{MUTED}\" stroke-width=\"1.4\"/>"),
        )
    };
    let caption = vcenter(row())
        .h(BAR)
        .no_shrink()
        .bg(PANE)
        .pad(0.0, 16.0)
        .gap(10.0)
        .kid(icon("share", 19.0, ACCENT))
        .kid(
            text(format!("{} - harness-view", s.repo))
                .size(17.0)
                .color(MUTED)
                .nowrap(),
        )
        .kid(
            vcenter(row())
                .gap(30.0)
                .ml_auto()
                .kid(glyph("M2 8.5h12"))
                .kid(glyph("M2.7 2.7h10.6v10.6h-10.6z"))
                .kid(glyph("M2.5 2.5l11 11m0-11l-11 11")),
        );
    const ICONS: [&str; 9] = [
        "share",
        "clipboard-document-check",
        "list-bullet",
        "map",
        "bolt",
        "command-line",
        "puzzle-piece",
        "cog-6-tooth",
        "information-circle",
    ];
    let item = |i: usize| {
        let on = i == page;
        let mut e = vcenter(row())
            .relative()
            .h(44.0)
            .no_shrink()
            .radius(5.0)
            .pad(0.0, NAV_ITEM_PAD)
            .gap(NAV_GAP)
            .kid(icon(ICONS[i], NAV_ICON, FG))
            .kid(text(s.nav[i]).size(NAV_FONT).color(FG).nowrap());
        if on {
            e = e.bg(&white("15")).kid(
                div()
                    .abs(Some(12.0), None, None, Some(0.0))
                    .w(4.0)
                    .h(20.0)
                    .radius(2.0)
                    .bg(ACCENT),
            );
        }
        e
    };
    let nav = col()
        .bg(PANE)
        .w(nav_width(s))
        .pad(10.0, NAV_PAD)
        .gap(2.0)
        .no_shrink()
        .kids((0..7).map(item))
        .kid(col().gap(2.0).mt_auto().kid(item(7)).kid(item(8)));
    let title = vcenter(row())
        .h(TITLE)
        .no_shrink()
        .bg(SURFACE)
        .pad(0.0, 20.0)
        .gap(24.0)
        .kid(
            vcenter(row())
                .gap(10.0)
                .h(38.0)
                .pad(0.0, 14.0)
                .radius(5.0)
                .bg(&white("0f"))
                .border(1.0, &white("17"))
                .kid(icon("folder-open", 21.0, FG))
                .kid(text(s.repo).size(18.0).color(FG).nowrap()),
        )
        .kid(
            vcenter(row())
                .gap(8.0)
                .kid(icon("arrow-path", 19.0, FG))
                .kid(text(s.reload).size(18.0).color(FG).nowrap()),
        );
    col()
        .w(w)
        .h(h)
        .no_shrink()
        .bg(WINDOW)
        .radius(12.0)
        .clip()
        .border(1.5, "#3d3d3d")
        .kid(caption)
        .kid(
            row()
                .h(h - BAR - 3.0)
                .no_shrink()
                .kid(nav)
                .kid(col().grow().kid(title).kid(content)),
        )
}

/// A choice in a row of chips; the chosen one is filled and underlined in the accent colour.
fn choice(label: &str, count: Option<u32>, dot: Option<&str>, on: bool) -> El {
    let mut e = vcenter(row())
        .relative()
        .h(38.0)
        .no_shrink()
        .radius(5.0)
        .pad(0.0, 14.0)
        .gap(8.0)
        .opt(dot.map(|c| div().w(11.0).h(11.0).circle().bg(c)))
        .kid(
            text(label)
                .size(18.0)
                .weight(if on { 600 } else { 400 })
                .color(FG)
                .nowrap(),
        )
        .opt(count.map(|n| text(n.to_string()).size(16.0).color(MUTED)));
    if on {
        e = e.bg(&white("15")).kid(
            row()
                .abs(None, Some(0.0), Some(0.0), Some(0.0))
                .justify(JustifyContent::CENTER)
                .kid(div().w(20.0).h(3.0).radius(1.5).bg(ACCENT)),
        );
    }
    e
}

// ---------------------------------------------------------------- the Harness page

/// Node kinds: the index is into `App::kinds`.
const KIND_COLOR: [&str; 6] = ["#a5b4fc", "#60a5fa", "#fb923c", "#4ade80", "#facc15", "#22d3ee"];

struct Node {
    label: &'static str,
    kind: usize,
    /// Centre of the box in the graph's own units.
    x: f32,
    y: f32,
    badge: &'static str,
}
const fn node(label: &'static str, kind: usize, x: f32, y: f32, badge: &'static str) -> Node {
    Node {
        label,
        kind,
        x,
        y,
        badge,
    }
}

// A small, fixed picture of a default 2.0 code harness, laid out like the app's Flow: instructions,
// rules, hooks, the one reviewer, commands. The counts the page shows are counted from this list.
const NODES: [Node; 14] = [
    node("AGENTS.md", 0, 92.0, 62.0, "TIERS"),
    node("CLAUDE.md", 0, 92.0, 146.0, ""),
    node("src/api/CLAUDE.md", 0, 92.0, 292.0, ""),
    node("agent-guardrails", 2, 280.0, 62.0, ""),
    node("security-privacy", 2, 280.0, 134.0, ""),
    node("testing", 2, 280.0, 206.0, ""),
    node("guard-destructive", 4, 488.0, 62.0, "PRE"),
    node("protect-secrets", 4, 488.0, 134.0, "PRE"),
    node("agent-history", 4, 488.0, 206.0, "SUB-"),
    node("reviewer", 1, 662.0, 134.0, ""),
    node("src/api", 5, 662.0, 292.0, ""),
    node("/spec-lock", 3, 812.0, 62.0, ""),
    node("/review-changes", 3, 812.0, 134.0, ""),
    node("/test", 3, 812.0, 206.0, ""),
];
/// From the right edge of one node to the left edge of another (indices into NODES).
const EDGES: [(usize, usize); 11] = [
    (0, 3),
    (0, 4),
    (0, 5),
    (2, 10),
    (3, 6),
    (4, 7),
    (6, 9),
    (7, 9),
    (8, 9),
    (9, 12),
    (10, 13),
];
/// The rule the second line switches off.
const TOGGLED: usize = 5;
const NODE_H: f32 = 36.0;
const NODE_FONT: f32 = 15.0;
/// The width the graph is drawn for; it is centred in the canvas, as the app's Fit does.
const GRAPH_W: f32 = 890.0;

fn badge_colors(badge: &str) -> (&'static str, &'static str) {
    match badge {
        "PRE" | "OFF" => ("#7f1d1d", "#fecaca"),
        "TIERS" => ("#312e81", "#e0e7ff"),
        _ => ("#78350f", "#fef3c7"),
    }
}

fn node_width(label: &str, badge: &str) -> f32 {
    let w = line_width(Fam::Sans, NODE_FONT, 500, label).ceil() + 24.0;
    if badge.is_empty() {
        w
    } else {
        w + line_width(Fam::Sans, 13.0, 600, badge).ceil() + 14.0
    }
}

/// When each beat of the Harness page falls, in seconds.
pub struct HarnessBeats {
    /// The nodes start to appear.
    pub draw: f32,
    /// The confirmation dialog opens, and the toggle is confirmed.
    pub ask: f32,
    pub off: f32,
}

pub fn harness(s: &App, t: f32, w: f32, h: f32, b: &HarnessBeats) -> El {
    let off = t >= b.off;
    let width = |i: usize| {
        let n = &NODES[i];
        // The toggled node keeps the width it will need, so nothing moves when it is switched off.
        node_width(n.label, if i == TOGGLED { s.off } else { n.badge })
    };
    // The canvas is what the window, the pane and the page's padding leave.
    let dx = (w - 3.0 - nav_width(s) - 40.0 - GRAPH_W) / 2.0;
    let mut g = String::new();
    // CLAUDE.md imports AGENTS.md, right above it.
    let e = ramp(t, b.draw + 0.9, 0.5);
    if e > 0.0 {
        let (x, y1, y2) = (NODES[1].x, NODES[1].y - NODE_H / 2.0, NODES[0].y + NODE_H / 2.0 + 2.0);
        g += &format!(
            "<path opacity=\"{e:.3}\" fill=\"none\" stroke=\"{EDGE}\" stroke-width=\"1.8\" d=\"M{x} {y1}L{x} {y2}M{} {}L{x} {y2}L{} {}\"/>",
            x - 5.0,
            y2 + 8.0,
            x + 5.0,
            y2 + 8.0
        );
    }
    for (i, (p, q)) in EDGES.iter().enumerate() {
        let e = ramp(t, b.draw + 0.9 + i as f32 * 0.12, 0.5);
        if e <= 0.0 {
            continue;
        }
        let color = if off && (*p == TOGGLED || *q == TOGGLED) {
            EDGE_OFF
        } else {
            EDGE
        };
        let (x1, y1) = (NODES[*p].x + width(*p) / 2.0, NODES[*p].y);
        let (x2, y2) = (NODES[*q].x - width(*q) / 2.0 - 2.0, NODES[*q].y);
        let c = ((x2 - x1) * 0.5).max(14.0);
        let dash = if color == EDGE_OFF {
            " stroke-dasharray=\"5 5\""
        } else {
            ""
        };
        g += &format!(
            "<g opacity=\"{e:.3}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.8\"><path d=\"M{x1} {y1}C{} {y1} {} {y2} {x2} {y2}\"{dash}/><path d=\"M{} {}L{x2} {y2}L{} {}\"/></g>",
            x1 + c,
            x2 - c,
            x2 - 8.0,
            y2 - 5.0,
            x2 - 8.0,
            y2 + 5.0
        );
    }
    let nodes = NODES.iter().enumerate().map(|(i, n)| {
        let dead = i == TOGGLED && off;
        let badge = if dead { s.off } else { n.badge };
        let nw = width(i);
        let (bbg, bfg) = badge_colors(if dead { "OFF" } else { badge });
        let lw = line_width(Fam::Sans, NODE_FONT, 500, n.label).ceil();
        let fill = if dead { KIND_DISABLED } else { KIND_COLOR[n.kind] };
        let mut e = vcenter(row())
            .abs(Some(n.y - NODE_H / 2.0), None, None, Some(dx + n.x - nw / 2.0))
            .w(nw)
            .h(NODE_H)
            .radius(7.0)
            .bg(fill)
            .pad4(0.0, 0.0, 0.0, 12.0)
            .op(ramp(t, b.draw + i as f32 * 0.09, 0.35))
            .kid(text(n.label).size(NODE_FONT).weight(500).color(ON_KIND).nowrap());
        if dead {
            e = e.border(1.5, CRITICAL).kid(
                div()
                    .abs(Some(NODE_H / 2.0 - 2.5), None, None, Some(9.0))
                    .w(lw + 3.0)
                    .h(2.0)
                    .bg(ON_KIND),
            );
        }
        e.opt((!badge.is_empty()).then(|| {
            text(badge)
                .abs(
                    Some(if dead { 5.5 } else { 7.0 }),
                    Some(if dead { 4.5 } else { 6.0 }),
                    None,
                    None,
                )
                .h(22.0)
                .lh_px(22.0)
                .pad(0.0, 5.0)
                .radius(5.0)
                .bg(bbg)
                .size(13.0)
                .weight(600)
                .color(bfg)
                .nowrap()
        }))
    });
    // The legend: a chip per kind, in the app's order, with the number of nodes drawn above.
    let legend = [0usize, 1, 2, 3, 4, 5].map(|k| {
        let n = NODES.iter().filter(|x| x.kind == k).count();
        vcenter(row())
            .h(32.0)
            .no_shrink()
            .radius(16.0)
            .border(1.0, KIND_COLOR[k])
            .bg(&alpha(KIND_COLOR[k], "1f"))
            .pad(0.0, 12.0)
            .gap(8.0)
            .kid(div().w(12.0).h(12.0).radius(3.0).bg(KIND_COLOR[k]))
            .kid(text(s.kinds[k]).size(16.0).color(FG).nowrap())
            .kid(text(n.to_string()).size(15.0).color(MUTED))
    });
    let page = col()
        .grow_v()
        .pad4(14.0, 20.0, 16.0, 20.0)
        .gap(10.0)
        .kid(
            row()
                .items(AlignItems::BASELINE)
                .gap(16.0)
                .kid(text(s.nav[0]).size(32.0).weight(600).color(FG))
                .kid(text(s.nodes(NODES.len())).size(17.0).color(MUTED).ty(-4.0)),
        )
        .kid(
            vcenter(row())
                .gap(3.0)
                .kid(choice(s.flow, None, None, true))
                .kid(choice(s.force, None, None, false))
                .kid(choice(s.list, None, None, false))
                .kid(
                    vcenter(row())
                        .grow()
                        .h(38.0)
                        .ml(12.0)
                        .pad(0.0, 14.0)
                        .radius(5.0)
                        .bg(&white("0f"))
                        .border(1.0, &white("17"))
                        .kid(text(s.find).size(17.0).color(MUTED).nowrap()),
                ),
        )
        .kid(row().gap(8.0).kids(legend))
        .kid(
            div()
                .relative()
                .grow_v()
                .radius(10.0)
                .bg(CANVAS)
                .border(1.0, "#2a2a2a")
                .clip()
                .kid(svg(GRAPH_W, 340.0, g).abs(Some(0.0), None, None, Some(dx)))
                .kids(nodes),
        );
    // The confirmation the app asks for before it switches a part off.
    let ask = ramp(t, b.ask, 0.25).min(lerp_clamped(t, b.off - 0.15, b.off, 1.0, 0.0));
    let pressed = t > b.off - 0.45;
    let button = |label: &str, color: &str, hot: bool| {
        text(label)
            .size(18.0)
            .color(color)
            .pad(8.0, 18.0)
            .radius(5.0)
            .bg(&white(if hot { "33" } else { "0f" }))
            .border(1.0, &white("17"))
            .nowrap()
    };
    let dialog = fill()
        .items(AlignItems::CENTER)
        .justify(JustifyContent::CENTER)
        .bg("rgba(0,0,0,0.4)")
        .radius(12.0)
        .op(ask)
        .kid(
            col()
                .w(640.0)
                .gap(14.0)
                .pad(24.0, 28.0)
                .radius(10.0)
                .bg(SURFACE)
                .border(1.0, "#4a4a4a")
                .kid(text(s.ask(NODES[TOGGLED].label)).size(26.0).weight(600).color(FG))
                .kid(text(s.ask_body).size(18.0).lh(1.45).color(MUTED).preline())
                .kid(
                    row()
                        .justify(JustifyContent::FLEX_END)
                        .gap(12.0)
                        .mt(6.0)
                        .kid(button(s.cancel, FG, false))
                        .kid(button(s.disable, CRITICAL, pressed)),
                ),
        );
    div()
        .relative()
        .w(w)
        .h(h)
        .no_shrink()
        .kid(window(s, w, h, 0, page))
        .kid(dialog)
}

// ---------------------------------------------------------------- the Assess page

/// Inline `code` in the app's monospace face.
fn code(text_: &str) -> Vec<Span> {
    text_
        .split('`')
        .enumerate()
        .filter(|(_, p)| !p.is_empty())
        .map(|(i, p)| if i % 2 == 1 { span(p).mono().em(0.94) } else { span(p) })
        .collect()
}

fn severity(s: &App, sev: &str) -> El {
    let (word, color) = match sev {
        "high" => (s.severity[0], HIGH),
        "medium" => (s.severity[1], MEDIUM),
        _ => (s.severity[2], LOW),
    };
    text(word)
        .size(17.0)
        .color(FG)
        .pad(1.0, 8.0)
        .radius(5.0)
        .bg(&alpha(color, "26"))
        .border(1.0, color)
        .nowrap()
        .no_shrink()
}

/// When each beat of the Assess page falls, in seconds.
pub struct AssessBeats {
    pub open: f32,
    /// "Fix these first" fills in.
    pub fix: f32,
    /// The page scrolls to the findings.
    pub scroll: f32,
    /// The comparison with a saved report is pointed at.
    pub compare: f32,
    /// The rule and place, then the fix, of the first finding light up.
    pub finding: f32,
    pub fix_line: f32,
    pub method: f32,
}

pub fn assess(s: &App, lang: Lang, r: &Rubric, t: f32, w: f32, h: f32, b: &AssessBeats) -> El {
    let ja = lang == Lang::Ja;
    let count = |sev: &str| r.worklist.iter().filter(|x| x.severity == sev).count() as u32;
    let heading = |x: &str| text(x).size(22.0).weight(600).color(FG);
    let grown = ramp(t, b.open + 0.3, 0.9);
    let score = row()
        .gap(40.0)
        .items(AlignItems::CENTER)
        .kid(
            row()
                .items(AlignItems::BASELINE)
                .gap(14.0)
                .kid(
                    text(((r.overall as f32 * grown).round() as u32).to_string())
                        .size(60.0)
                        .lh(1.0)
                        .weight(700)
                        .color(FG),
                )
                .kid(text(s.overall).size(18.0).color(MUTED).ty(-3.0)),
        )
        .kids(["high", "medium", "low"].map(|x| {
            vcenter(row())
                .gap(9.0)
                .kid(severity(s, x))
                .kid(text(count(x).to_string()).size(18.0).color(FG))
        }));
    let mut cats = grid(vec![auto(), fr(1.0), auto(), auto()])
        .gap2(5.0, 18.0)
        .items(AlignItems::CENTER)
        .size(18.0)
        .color(FG);
    for c in &r.scores {
        let color = if c.score >= 90 {
            SUCCESS
        } else if c.score >= 70 {
            CAUTION
        } else {
            CRITICAL
        };
        cats = cats
            .kid(text(if ja { c.name_ja.clone() } else { c.name.clone() }).nowrap())
            .kid(
                div().h(12.0).radius(6.0).bg(&white("0f")).kid(
                    div()
                        .w_pct(c.score as f32 / 100.0 * grown)
                        .h(12.0)
                        .radius(6.0)
                        .bg(color),
                ),
            )
            .kid(text(format!("{}/100", c.score)).mono().size(17.0).nowrap())
            .kid(text(s.findings_n(c.findings)).color(MUTED).nowrap());
    }
    let fixes = r.worklist.iter().enumerate().map(|(i, x)| {
        let mut line = code(if ja { &x.full_ja } else { &x.full });
        line.push(span(s.fix_note(x.effort, x.after)).color(MUTED));
        row()
            .items(AlignItems::BASELINE)
            .gap(12.0)
            .size(18.0)
            .color(FG)
            .enter(t, b.fix + i as f32 * 0.35, 0.4, 14.0)
            .kid(text(format!("{}.", i + 1)).w(18.0).no_shrink())
            .kid(
                text(x.id.clone())
                    .mono()
                    .size(17.0)
                    .color(MUTED)
                    .w(74.0)
                    .nowrap()
                    .no_shrink(),
            )
            .kid(rich(line))
    });
    let total = r.worklist.len() as u32;
    let lit = ramp(t, b.compare, 0.3);
    let chips = vcenter(row())
        .gap(6.0)
        .kid(choice(s.all, Some(total), None, true))
        .kid(choice(s.severity[0], Some(count("high")), Some(HIGH), false))
        .kid(choice(s.severity[1], Some(count("medium")), Some(MEDIUM), false))
        .kid(choice(s.severity[2], Some(count("low")), Some(LOW), false))
        .kid(choice(s.severity[3], Some(0), Some(INFO), false))
        .kid(
            vcenter(row())
                .h(38.0)
                .pad(0.0, 14.0)
                .gap(9.0)
                .radius(5.0)
                .border(1.5, &alpha(ACCENT, &format!("{:02x}", (lit * 255.0) as u8)))
                .bg(&alpha(ACCENT, &format!("{:02x}", (lit * 32.0) as u8)))
                .kid(icon("document-text", 20.0, FG))
                .kid(text(s.compare).size(18.0).color(FG).nowrap()),
        );
    // The first finding, as the page lists it. A part the voice is naming is brought up in the
    // accent colour.
    let first = &r.worklist[0];
    let tint = |at: f32, rest: &str| {
        if ramp(t, at, 0.35) > 0.5 {
            ACCENT.to_string()
        } else {
            rest.to_string()
        }
    };
    let finding = col()
        .gap(7.0)
        .pad(14.0, 18.0)
        .radius(7.0)
        .bg(&white("0d"))
        .size(18.0)
        .color(FG)
        .kid(
            vcenter(row())
                .gap(12.0)
                .kid(severity(s, &first.severity))
                .kid(
                    text(first.id.clone())
                        .mono()
                        .size(17.0)
                        .color(&tint(b.finding, MUTED))
                        .nowrap(),
                )
                .kid(rich(code(if ja { &first.finding_ja } else { &first.finding }))),
        )
        .kid(
            row()
                .items(AlignItems::BASELINE)
                .gap(10.0)
                .kid(
                    text(s.fix_label)
                        .weight(600)
                        .color(&tint(b.fix_line, FG))
                        .nowrap()
                        .no_shrink(),
                )
                .kid(rich(code(if ja { &first.fix_ja } else { &first.fix }))),
        )
        .kid(
            row()
                .items(AlignItems::BASELINE)
                .gap(20.0)
                .kid(
                    text(format!(".claude/agents/reviewer.md:{}", first.line))
                        .mono()
                        .size(17.0)
                        .color(&tint(b.finding, MUTED))
                        .nowrap(),
                )
                .kid(text(s.show_in).nowrap()),
        );
    let method = col()
        .gap(8.0)
        .kid(heading(s.how))
        .kid(
            row()
                .items(AlignItems::BASELINE)
                .gap(26.0)
                .size(18.0)
                .color(MUTED)
                .kid(text(s.rubric_line(r.rules, r.categories)).nowrap())
                .kid(
                    text(s.arithmetic(&r.scores[0], &r.worklist[0].id, r.weight_high))
                        .mono()
                        .size(17.0)
                        .color(SUCCESS)
                        .nowrap(),
                )
                .kid(text(s.no_model).nowrap()),
        )
        .enter(t, b.method, 0.4, 14.0);
    const SCROLL: f32 = 322.0;
    let y = SCROLL * ease(lerp_clamped(t, b.scroll, b.scroll + 0.9, 0.0, 1.0));
    let content = col()
        .pad4(16.0, 24.0, 20.0, 24.0)
        .gap(18.0)
        .ty(-y)
        .kid(
            row()
                .items(AlignItems::BASELINE)
                .gap(16.0)
                .kid(text(s.nav[1]).size(32.0).weight(600).color(FG))
                .kid(text(s.purposes).size(18.0).color(MUTED).ty(-4.0)),
        )
        .kid(score)
        .kid(col().gap(8.0).kid(heading(s.categories)).kid(cats))
        .kid(col().gap(8.0).kid(heading(s.fix_first)).kids(fixes))
        .kid(col().gap(8.0).kid(heading(s.findings)).kid(chips).kid(finding))
        .kid(method);
    window(s, w, h, 1, div().grow_v().clip().kid(content))
}

/// Ease in and out: a page scrolled by hand starts and stops softly.
fn ease(k: f32) -> f32 {
    k * k * (3.0 - 2.0 * k)
}
