//! The harness-view 2.0 window, drawn from the app's own Slint sources
//! (tools/harness-view/crates/hv-app/ui): the dark theme of common/theme.slint, the navigation pane
//! and title row of app.slint, the graph of graph/node.slint and the Assess page of
//! pages/assess.slint. Sizes are the app's, scaled up so they read at video size. The words are the
//! app's own strings in both languages (strings.rs, `App`).

use crate::anim::ramp;
use crate::data::Rubric;
use crate::scenes::{RED, alpha};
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
const EDGE: &str = "#64748b";
const HIGH: &str = "#f87171";
const MEDIUM: &str = "#fbbf24";
const LOW: &str = "#94a3b8";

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
        .kid(mark(22.0, 1.0))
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
const KIND_COLOR: [&str; 8] = [
    "#a5b4fc", "#60a5fa", "#fb923c", "#4ade80", "#facc15", "#fb7185", "#fdba74", "#5eead4",
];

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

// Part of the graph `harness-view scan` writes for a freshly scaffolded default harness: 14 of its
// nodes, placed in columns along the links, as its Free arrangement lets you. Every edge below is in that scan, in this
// direction. The counts the page shows are counted from this list.
const NODES: [Node; 14] = [
    node("settings.json", 5, 88.0, 122.0, ""),
    node("CLAUDE.md", 0, 88.0, 198.0, ""),
    node("AGENTS.md", 0, 88.0, 274.0, "TIERS"),
    node("guard-main-commit", 4, 290.0, 46.0, "PRE"),
    node("guard-destructive", 4, 290.0, 122.0, "PRE"),
    node("protect-secrets", 4, 290.0, 198.0, "PRE"),
    node("conventional-commits", 2, 506.0, 46.0, ""),
    node("agent-guardrails", 2, 506.0, 122.0, ""),
    node("security-privacy", 2, 506.0, 198.0, ""),
    node("reviewer", 1, 672.0, 122.0, ""),
    node("/review-changes", 3, 812.0, 46.0, ""),
    node("Merge request", 6, 812.0, 122.0, ""),
    node("Human", 7, 812.0, 198.0, ""),
    node("task-tracking", 2, 506.0, 274.0, ""),
];
/// From the right edge of one node to the left edge of another (indices into NODES).
const EDGES: [(usize, usize); 13] = [
    (0, 3),  // triggers
    (0, 4),  // triggers
    (0, 5),  // triggers
    (3, 6),  // enforces
    (4, 7),  // enforces
    (5, 7),  // enforces
    (5, 8),  // enforces
    (2, 13), // cites
    (13, 9), // gates
    (6, 9),  // gates
    (7, 9),  // gates
    (9, 10), // invokes
    (9, 11), // reviews
];
/// Straight down or up: CLAUDE.md imports AGENTS.md, the merge request escalates to the human.
const UPRIGHT: [(usize, usize); 2] = [(1, 2), (11, 12)];
/// The hook that stopped the push: the one the page opens on and the pointer selects.
pub const GUARD: usize = 4;
const NODE_H: f32 = 36.0;
const NODE_FONT: f32 = 15.0;
/// The width the graph is drawn for; it is centred in the canvas, as the app's Fit does.
const GRAPH_W: f32 = 890.0;

fn badge_colors(badge: &str) -> (&'static str, &'static str) {
    match badge {
        "PRE" => ("#7f1d1d", "#fecaca"),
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

/// How far the page's centre is to the right of the window's, because of the navigation pane.
pub fn nav_offset(s: &App) -> f32 {
    nav_width(s) / 2.0
}

/// Where a node sits in the window's own pixels, for a camera that wants to look at it.
pub fn node_at(s: &App, w: f32, i: usize) -> (f32, f32) {
    let left = nav_width(s) + 20.0 + (w - 3.0 - nav_width(s) - 40.0 - GRAPH_W) / 2.0;
    (left + NODES[i].x, GRAPH_TOP + NODES[i].y)
}
/// The canvas starts this far down the window: caption bar, title row and the page's own header.
const GRAPH_TOP: f32 = 248.0;

/// When each beat of the Harness page falls, in seconds.
pub struct HarnessBeats {
    /// The hook that stopped the push flashes.
    pub node: f32,
    /// The graph lights up, layer by layer.
    pub light: f32,
    /// The hook is selected: its neighbours stay lit, the rest fades, as in the app.
    pub select: f32,
}

fn toolbar(s: &App) -> El {
    let button = |name: &str| centred_row().w(37.0).h(37.0).no_shrink().kid(icon(name, 21.0, FG));
    let sep = || div().w(1.0).h(23.0).no_shrink().bg(&white("24"));
    centred_row()
        .h(46.0)
        .pad(0.0, 5.0)
        .gap(4.0)
        .radius(9.0)
        .bg("#2c2c2c")
        .border(1.0, &white("24"))
        .kid(
            vcenter(row())
                .h(37.0)
                .pad(0.0, 9.0)
                .gap(7.0)
                .kid(icon("question-mark-circle", 21.0, FG))
                .kid(text(s.key).size(15.0).weight(600).color(FG).nowrap()),
        )
        .kid(sep())
        .kid(button("magnifying-glass-minus"))
        .kid(text("100%").pad(0.0, 6.0).size(15.0).weight(600).color(FG).nowrap())
        .kid(button("magnifying-glass-plus"))
        .kid(button("arrows-pointing-out"))
        .kid(sep())
        .kid(button("layout"))
        .kid(button("lines"))
        .kid(button("arrange"))
        .kid(sep())
        // Every card is open: there is nothing left to expand.
        .kid(button("chevron-double-down").op(0.4))
        .kid(button("chevron-double-up"))
}

fn centred_row() -> El {
    vcenter(row()).justify(JustifyContent::CENTER)
}

pub fn harness(s: &App, t: f32, w: f32, h: f32, b: &HarnessBeats) -> El {
    let width = |i: usize| node_width(NODES[i].label, NODES[i].badge);
    let picked = ramp(t, b.select, 0.45);
    let near = |i: usize| {
        i == GUARD
            || EDGES
                .iter()
                .any(|&(p, q)| (p == i && q == GUARD) || (q == i && p == GUARD))
    };
    // A node lights when the wave from the left reaches it.
    let lit_at = |i: usize| b.light + NODES[i].x / GRAPH_W * 1.5 + NODES[i].y / 300.0 * 0.25;
    let shown = |i: usize| {
        let lit = if i == GUARD {
            1.0
        } else {
            0.16 + 0.84 * ramp(t, lit_at(i), 0.4)
        };
        if near(i) { lit } else { lit * (1.0 - 0.84 * picked) }
    };
    // The canvas is what the window, the pane and the page's padding leave.
    let dx = (w - 3.0 - nav_width(s) - 40.0 - GRAPH_W) / 2.0;
    let mut g = String::new();
    for &(p, q) in &UPRIGHT {
        let dir = (NODES[q].y - NODES[p].y).signum();
        let (x, y1, y2) = (
            NODES[p].x,
            NODES[p].y + dir * NODE_H / 2.0,
            NODES[q].y - dir * (NODE_H / 2.0 + 2.0),
        );
        g += &format!(
            "<path opacity=\"{:.3}\" fill=\"none\" stroke=\"{EDGE}\" stroke-width=\"1.8\" d=\"M{x} {y1}L{x} {y2}M{} {}L{x} {y2}L{} {}\"/>",
            shown(p),
            x - 5.0,
            y2 - dir * 8.0,
            x + 5.0,
            y2 - dir * 8.0
        );
    }
    for &(p, q) in &EDGES {
        let mine = p == GUARD || q == GUARD;
        let e = ramp(t, lit_at(p) + 0.15, 0.5) * if mine { 1.0 } else { 1.0 - 0.84 * picked };
        if e <= 0.0 {
            continue;
        }
        let hot = mine && picked > 0.5;
        let (color, sw) = if hot { (ACCENT, 2.8) } else { (EDGE, 1.8) };
        let (x1, y1) = (NODES[p].x + width(p) / 2.0, NODES[p].y);
        let (x2, y2) = (NODES[q].x - width(q) / 2.0 - 2.0, NODES[q].y);
        let c = ((x2 - x1) * 0.5).max(14.0);
        g += &format!(
            "<g opacity=\"{e:.3}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{sw}\"><path d=\"M{x1} {y1}C{} {y1} {} {y2} {x2} {y2}\"/><path d=\"M{} {}L{x2} {y2}L{} {}\"/></g>",
            x1 + c,
            x2 - c,
            x2 - 8.0,
            y2 - 5.0,
            x2 - 8.0,
            y2 + 5.0
        );
        // The light itself, running down the edge as the wave passes, and again on the selection.
        for start in [lit_at(p) + 0.15, if mine { b.select + 0.1 } else { f32::MAX }] {
            let k = (t - start) / 0.6;
            if (0.0..1.0).contains(&k) {
                let m = 1.0 - k;
                let bez = |a: f32, b: f32, c: f32, d: f32| {
                    m * m * m * a + 3.0 * m * m * k * b + 3.0 * m * k * k * c + k * k * k * d
                };
                let (px, py) = (bez(x1, x1 + c, x2 - c, x2), bez(y1, y1, y2, y2));
                g += &format!(
                    "<circle cx=\"{px:.1}\" cy=\"{py:.1}\" r=\"14\" fill=\"{ACCENT}\" opacity=\"0.18\"/><circle cx=\"{px:.1}\" cy=\"{py:.1}\" r=\"4.5\" fill=\"#ffffff\"/>"
                );
            }
        }
    }
    // The hook that stopped the push, still ringing.
    let ring = (t - b.node) / 1.1;
    for k in [ring, ring - 0.35] {
        if (0.0..1.0).contains(&k) {
            let grow = 26.0 * ramp(k, 0.0, 1.0);
            g += &format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{:.1}\" fill=\"none\" stroke=\"{RED}\" stroke-width=\"3\" opacity=\"{:.3}\"/>",
                NODES[GUARD].x - width(GUARD) / 2.0 - grow,
                NODES[GUARD].y - NODE_H / 2.0 - grow,
                width(GUARD) + 2.0 * grow,
                NODE_H + 2.0 * grow,
                7.0 + grow,
                1.0 - k
            );
        }
    }
    let nodes = NODES.iter().enumerate().map(|(i, n)| {
        let (bbg, bfg) = badge_colors(n.badge);
        let nw = width(i);
        let mut e = vcenter(row())
            .abs(Some(n.y - NODE_H / 2.0), None, None, Some(dx + n.x - nw / 2.0))
            .w(nw)
            .h(NODE_H)
            .radius(7.0)
            .bg(KIND_COLOR[n.kind])
            .pad4(0.0, 0.0, 0.0, 12.0)
            .op(shown(i))
            .kid(text(n.label).size(NODE_FONT).weight(500).color(ON_KIND).nowrap());
        if i == GUARD && picked > 0.5 {
            e = e.border(2.5, FG);
        }
        e.opt((!n.badge.is_empty()).then(|| {
            text(n.badge)
                .abs(Some(7.0), Some(6.0), None, None)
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
    let legend = [0usize, 1, 2, 3, 4, 6, 7, 5].map(|k| {
        let n = NODES.iter().filter(|x| x.kind == k).count();
        vcenter(row())
            .h(32.0)
            .no_shrink()
            .radius(16.0)
            .border(1.0, KIND_COLOR[k])
            .bg(&alpha(KIND_COLOR[k], "1f"))
            .pad(0.0, 9.0)
            .gap(6.0)
            .kid(div().w(12.0).h(12.0).radius(3.0).bg(KIND_COLOR[k]))
            .kid(text(s.kinds[k]).size(15.5).color(FG).nowrap())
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
                .kid(choice(s.graph, None, None, true))
                .kid(choice(s.list, None, None, false))
                .kid(
                    vcenter(row())
                        .w(253.0)
                        .h(38.0)
                        .ml(12.0)
                        .pad(0.0, 14.0)
                        .radius(5.0)
                        .bg(&white("0f"))
                        .border(1.0, &white("17"))
                        .kid(text(s.find).size(17.0).color(MUTED).nowrap()),
                ),
        )
        .kid(row().gap(6.0).kids(legend))
        .kid(
            div()
                .relative()
                .grow_v()
                .radius(10.0)
                .bg(CANVAS)
                .border(1.0, "#2a2a2a")
                .clip()
                .kid(svg(GRAPH_W, 340.0, g).abs(Some(0.0), None, None, Some(dx)))
                .kids(nodes)
                // Out of the picture once the camera is in on the hook: only its corner would be left.
                .kid(toolbar(s).abs(None, Some(9.0), Some(9.0), None).op(1.0 - picked)),
        );
    window(s, w, h, 0, page)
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

pub fn assess(s: &App, lang: Lang, r: &Rubric, t: f32, w: f32, h: f32, open: f32) -> El {
    let ja = lang == Lang::Ja;
    let count = |sev: &str| r.worklist.iter().filter(|x| x.severity == sev).count() as u32;
    let heading = |x: &str| text(x).size(22.0).weight(600).color(FG);
    let grown = ramp(t, open + 0.3, 0.9);
    let score = row()
        .gap(40.0)
        .items(AlignItems::CENTER)
        .kid(
            row()
                .items(AlignItems::BASELINE)
                .gap(14.0)
                .kid(text(r.overall.to_string()).size(60.0).lh(1.0).weight(700).color(FG))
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
        let color = match c.score.unwrap_or(0) {
            90.. => SUCCESS,
            70.. => CAUTION,
            _ => CRITICAL,
        };
        cats = cats
            .kid(text(if ja { c.name_ja.clone() } else { c.name.clone() }).nowrap())
            .kid(
                div().h(12.0).radius(6.0).bg(&white("0f")).kid(
                    div()
                        .w_pct(c.score.unwrap_or(0) as f32 / 100.0 * grown)
                        .h(12.0)
                        .radius(6.0)
                        .bg(color),
                ),
            )
            .kid(
                text(c.score.map_or("n/a".to_string(), |n| format!("{n}/100")))
                    .mono()
                    .size(17.0)
                    .nowrap(),
            )
            .kid(text(s.findings_n(c.findings)).color(MUTED).nowrap());
    }
    let fixes = r.worklist.iter().enumerate().map(|(i, x)| {
        let mut line = code(if ja { &x.full_ja } else { &x.full });
        line.push(span(s.fix_note(x.effort, x.after)).color(MUTED));
        row()
            .items(AlignItems::FLEX_START)
            .gap(12.0)
            .size(18.0)
            .color(FG)
            .enter(t, open + 0.5 + i as f32 * 0.12, 0.4, 14.0)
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
    let content = col()
        .pad4(16.0, 24.0, 20.0, 24.0)
        .gap(18.0)
        .kid(
            row()
                .items(AlignItems::BASELINE)
                .gap(16.0)
                .kid(text(s.nav[1]).size(32.0).weight(600).color(FG))
                .kid(text(s.purposes).size(18.0).color(MUTED).ty(-4.0)),
        )
        .kid(score)
        .kid(col().gap(8.0).kid(heading(s.categories)).kid(cats))
        .kid(col().gap(8.0).kid(heading(s.fix_first)).kids(fixes));
    window(s, w, h, 1, div().grow_v().clip().kid(content))
}

/// The About page: the update card of pages/about.slint and what stands behind it.
pub fn about(s: &App, w: f32, h: f32) -> El {
    let card = |title: &str| {
        col()
            .gap(14.0)
            .pad(20.0, 22.0)
            .radius(8.0)
            .bg(SURFACE)
            .kid(text(title).size(20.0).weight(600).color(FG))
    };
    let content = col()
        .pad4(18.0, 24.0, 20.0, 24.0)
        .gap(18.0)
        .kid(text(s.nav[8]).size(32.0).weight(600).color(FG))
        .kid(
            card(s.updates).kid(
                row().kid(
                    vcenter(row())
                        .gap(9.0)
                        .h(40.0)
                        .pad(0.0, 15.0)
                        .radius(5.0)
                        .bg(&white("0f"))
                        .border(1.0, &white("17"))
                        .kid(icon("arrow-path", 19.0, FG))
                        .kid(text(s.check_now).size(18.0).color(FG).nowrap()),
                ),
            ),
        )
        .kid(card(s.this_copy).kid(text(s.manifest_note).size(18.0).color(MUTED)));
    window(s, w, h, 8, div().grow_v().clip().kid(content))
}
