//! Layout tests (slice A1 acceptance): golden coordinates for both arrangements on both fixtures,
//! the same input giving the same layout twice, the trace equal to the neighbour set computed
//! straight from the graph, and the visible set of a viewport.

use super::*;
use crate::model::Graph;
use crate::view::harness;
use serde_json::Value;

const FIXTURE: &str = include_str!("../../../../tests/golden/fixture/graph.json");
const KIT_FIXTURE: &str = include_str!("../../../../tests/golden/kit-fixture/graph.json");

fn input(json: &str) -> (Value, Graph, GraphInput) {
    let v: Value = serde_json::from_str(json).unwrap();
    let g = Graph::from_value(&v);
    let i = harness::input_from(&v, &g, &BTreeSet::new());
    (v, g, i)
}

/// A layout as text: one line per node and per edge, the form the golden files keep.
fn dump(i: &GraphInput, l: &Layout) -> String {
    let mut s = format!("size {} {}\n", l.width, l.height);
    for (n, b) in i.nodes.iter().zip(&l.nodes) {
        s.push_str(&format!("node {} {} {} {} {}\n", n.id, b.x, b.y, b.w, b.h));
    }
    for (e, p) in i.edges.iter().zip(&l.edges) {
        s.push_str(&format!("edge {} {} {} | {}\n", i.nodes[e.from].id, i.nodes[e.to].id, e.kind, p.d));
    }
    s
}

#[test]
fn golden_coordinates_for_both_arrangements_on_both_fixtures() {
    let mut problems = Vec::new();
    for (name, json) in [("fixture", FIXTURE), ("kit-fixture", KIT_FIXTURE)] {
        let (_, _, i) = input(json);
        assert!(!i.nodes.is_empty(), "{name}: no nodes");
        for arr in [Arrangement::Flow, Arrangement::Force] {
            let l = layout(&i, arr, &Metrics::default(), &BTreeMap::new());
            let text = dump(&i, &l);
            if let Some(p) = crate::testkit::golden(&format!("layout/{name}.{}.txt", arr.as_str()), text.as_bytes()) {
                problems.push(p);
            }
        }
    }
    assert!(problems.is_empty(), "layout changed (set HV_GOLDEN_BLESS=1 to record on purpose): {problems:?}");
}

#[test]
fn the_same_input_gives_the_same_layout_twice() {
    for json in [FIXTURE, KIT_FIXTURE] {
        let (_, _, i) = input(json);
        for arr in [Arrangement::Flow, Arrangement::Force] {
            let a = layout(&i, arr, &Metrics::default(), &BTreeMap::new());
            let b = layout(&i.clone(), arr, &Metrics::default(), &BTreeMap::new());
            assert_eq!(a, b, "{arr:?} is not deterministic");
        }
    }
}

/// No two boxes overlap in either arrangement, so no label is hidden under another node.
#[test]
fn boxes_do_not_overlap() {
    for json in [FIXTURE, KIT_FIXTURE, &harness::badges_graph().to_string()] {
        let (_, _, i) = input(json);
        for arr in [Arrangement::Flow, Arrangement::Force] {
            let l = layout(&i, arr, &Metrics::default(), &BTreeMap::new());
            for a in 0..l.nodes.len() {
                for b in a + 1..l.nodes.len() {
                    let (p, q) = (l.nodes[a], l.nodes[b]);
                    let apart = p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
                    assert!(apart, "{arr:?}: {} and {} overlap: {p:?} {q:?}", i.nodes[a].id, i.nodes[b].id);
                }
            }
            assert!(l.nodes.iter().all(|b| b.x >= 0.0 && b.y >= 0.0 && b.x + b.w <= l.width && b.y + b.h <= l.height));
        }
    }
}

#[test]
fn flow_puts_each_kind_in_its_story_column() {
    let (_, _, i) = input(FIXTURE);
    let l = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    let x_of = |id: &str| l.nodes[i.find(id).unwrap()].cx();
    // instruction < rule < hook < agent < gate < human < command < task
    let order = ["instr:agents", "rule:testing", "hook:protect-secrets", "agent:orchestrator", "gate:merge-request", "human", "cmd:deploy", "task:TASK-01"];
    for w in order.windows(2) {
        assert!(x_of(w[0]) < x_of(w[1]), "{} is not left of {}", w[0], w[1]);
    }
}

/// The trace of every fixture node is exactly the node, its neighbours by any edge, and the
/// edges that touch it, computed here from the graph `Value` independently of `trace`.
#[test]
fn trace_equals_the_neighbour_set_computed_from_the_graph() {
    for json in [FIXTURE, KIT_FIXTURE] {
        let (v, _, i) = input(json);
        let edges: Vec<(String, String)> = v["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["from"].as_str().unwrap().to_string(), e["to"].as_str().unwrap().to_string()))
            .collect();
        for n in &i.nodes {
            let mut want: BTreeSet<String> = BTreeSet::from([n.id.clone()]);
            for (f, t) in &edges {
                if *f == n.id {
                    want.insert(t.clone());
                }
                if *t == n.id {
                    want.insert(f.clone());
                }
            }
            let got = trace(&i, &n.id);
            let got_ids: BTreeSet<String> = got.nodes.iter().map(|&k| i.nodes[k].id.clone()).collect();
            assert_eq!(got_ids, want, "trace of {}", n.id);
            let want_edges = edges.iter().filter(|(f, t)| *f == n.id || *t == n.id).count();
            assert_eq!(got.edges.len(), want_edges, "traced edges of {}", n.id);
        }
        assert!(trace(&i, "no:such-node").is_empty());
    }
}

#[test]
fn the_visible_set_follows_the_viewport() {
    let (_, _, i) = input(KIT_FIXTURE);
    let l = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    let all: Vec<usize> = (0..l.nodes.len()).collect();
    // Not measured yet: everything.
    assert_eq!(visible(&l, &Viewport::default(), 0.0), all);
    // The whole picture at zoom 1.
    let whole = Viewport { x: 0.0, y: 0.0, width: l.width, height: l.height, zoom: 1.0 };
    assert_eq!(visible(&l, &whole, 0.0), all);
    // Far away: nothing, unless the margin reaches back.
    let away = Viewport { x: l.width + 500.0, y: 0.0, width: 100.0, height: 100.0, zoom: 1.0 };
    assert!(visible(&l, &away, 0.0).is_empty());
    assert!(!visible(&l, &away, 10_000.0).is_empty());
    // A window onto the first node only, zoomed in: exactly the nodes whose box meets it.
    let b = l.nodes[0];
    let vp = Viewport { x: b.x, y: b.y, width: b.w * 2.0, height: b.h * 2.0, zoom: 2.0 };
    let got = visible(&l, &vp, 0.0);
    let want: Vec<usize> = l
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.x + n.w >= b.x && n.x <= b.x + b.w && n.y + n.h >= b.y && n.y <= b.y + b.h)
        .map(|(k, _)| k)
        .collect();
    assert!(got.contains(&0));
    assert_eq!(got, want);
}

#[test]
fn a_dragged_node_keeps_its_place_and_its_edges_follow() {
    let (_, _, i) = input(FIXTURE);
    let id = "agent:orchestrator";
    let k = i.find(id).unwrap();
    let pinned = BTreeMap::from([(id.to_string(), (900.0f32, 700.0f32))]);
    let l = layout(&i, Arrangement::Flow, &Metrics::default(), &pinned);
    assert!((l.nodes[k].cx() - 900.0).abs() <= 0.1 && (l.nodes[k].cy() - 700.0).abs() <= 0.1, "{:?}", l.nodes[k]);
    let free = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    let touching: Vec<usize> = i.edges.iter().enumerate().filter(|(_, e)| e.from == k || e.to == k).map(|(j, _)| j).collect();
    assert!(!touching.is_empty());
    for j in touching {
        assert_ne!(l.edges[j].d, free.edges[j].d, "edge {j} did not follow the dragged node");
    }
}

#[test]
fn node_width_follows_the_measured_font_and_wide_characters() {
    let m = Metrics::default();
    let latin = InNode { label: "abcd".into(), ..InNode::default() };
    let wide = InNode { label: "設計書類".into(), ..InNode::default() };
    let long = InNode { label: "a".repeat(30), ..InNode::default() };
    assert_eq!(node_width(&latin, &m), NODE_MIN_W);
    // Wide and narrow letters are told apart: a name full of `m` is not cut.
    assert!(text_width("mmmm", &m) > 1.5 * text_width("aaaa", &m) && text_width("iiii", &m) < text_width("aaaa", &m));
    assert_eq!(node_width(&wide, &m), round1(4.0 * m.wide + NODE_PAD));
    assert_eq!(node_width(&long, &m), round1(30.0 * m.cell + NODE_PAD));
    let bigger = Metrics { cell: 9.0, ..m };
    assert!(node_width(&long, &bigger) > node_width(&long, &m));
    let badged = InNode { badge: "POST".into(), ..long.clone() };
    assert!(node_width(&badged, &m) > node_width(&long, &m));
    // Eliding counts display columns: a wide character is two.
    assert_eq!(fit_label("abc", 5), ("abc".to_string(), false));
    assert_eq!(fit_label("abcdefgh", 5), ("abcd\u{2026}".to_string(), true));
    assert_eq!(fit_label("設計書類です", 5), ("設計\u{2026}".to_string(), true));
}

#[test]
fn step_moves_along_edges_in_the_asked_direction() {
    let (_, _, i) = input(FIXTURE);
    let l = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    // The gate sits between the reviewer (left) and the human (right).
    let k = i.find("gate:merge-request").unwrap();
    let right = step(&i, &l, k, Dir::Right).expect("a neighbour to the right");
    assert_eq!(i.nodes[right].id, "human");
    assert!(l.nodes[right].cx() > l.nodes[k].cx());
    assert!(i.edges.iter().any(|e| (e.from == k && e.to == right) || (e.to == k && e.from == right)));
    let left = step(&i, &l, k, Dir::Left).expect("a neighbour to the left");
    assert!(l.nodes[left].cx() < l.nodes[k].cx());
    assert_eq!(i.nodes[left].id, "agent:code-reviewer");
    // The human has no neighbour above-and-up only if none lies that way; whatever it returns
    // must be a neighbour.
    let h = i.find("human").unwrap();
    for d in [Dir::Up, Dir::Down, Dir::Left, Dir::Right] {
        if let Some(n) = step(&i, &l, h, d) {
            assert!(i.edges.iter().any(|e| (e.from == h && e.to == n) || (e.to == h && e.from == n)));
        }
    }
}

#[test]
fn layered_columns_are_derived_when_no_node_has_one() {
    let n = |id: &str| InNode { id: id.into(), label: id.into(), ..InNode::default() };
    let e = |from, to| InEdge { from, to, kind: "x".into(), off: false };
    // a -> b -> c, a -> c, and a cycle c -> a that must not loop forever.
    let i = GraphInput { nodes: vec![n("a"), n("b"), n("c")], edges: vec![e(0, 1), e(1, 2), e(0, 2), e(2, 0)] };
    let l = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    assert!(l.nodes[0].cx() < l.nodes[1].cx() && l.nodes[1].cx() < l.nodes[2].cx());
}

#[test]
fn a_large_graph_folds_into_clusters_and_an_expanded_one_opens() {
    let mut i = GraphInput::default();
    for g in 0..12 {
        for k in 0..20 {
            i.nodes.push(InNode { id: format!("g{g}/f{k}"), label: format!("f{k}"), group: format!("g{g}"), ..InNode::default() });
        }
    }
    for g in 0..11 {
        // inside one group, and from group g to group g+1 twice
        i.edges.push(InEdge { from: g * 20, to: g * 20 + 1, kind: "imports".into(), off: false });
        i.edges.push(InEdge { from: g * 20 + 2, to: (g + 1) * 20, kind: "imports".into(), off: false });
        i.edges.push(InEdge { from: g * 20 + 3, to: (g + 1) * 20 + 4, kind: "imports".into(), off: false });
    }
    assert!(i.nodes.len() > CLUSTER_ABOVE);
    let c = cluster(&i, &BTreeSet::new());
    assert_eq!(c.input.nodes.len(), 12);
    assert!(c.cluster_of.iter().all(Option::is_some));
    assert_eq!(c.members.iter().sum::<usize>(), i.nodes.len());
    assert_eq!(c.input.edges.len(), 11, "one edge per pair of groups and direction, none inside a group");
    assert_eq!(c.input.nodes[0].badge, "20");
    let open = cluster(&i, &BTreeSet::from(["g3".to_string()]));
    assert_eq!(open.input.nodes.len(), 11 + 20);
    assert!(open.input.nodes.iter().any(|n| n.id == "g3/f5"));
    assert!(!open.input.nodes.iter().any(|n| n.id == format!("{CLUSTER_PREFIX}g3")));
    // The edge inside the opened group survives; edges into it now end on a member.
    assert!(open.input.edges.iter().any(|e| open.input.nodes[e.from].id == "g3/f0" && open.input.nodes[e.to].id == "g3/f1"));
    let l = layout(&open.input, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    assert_eq!(l.nodes.len(), open.input.nodes.len());
}

#[test]
fn the_scene_batches_edges_by_style_and_dims_outside_the_trace() {
    let (_, _, i) = input(FIXTURE);
    let l = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    let plain = scene(&i, &l, "", "", &BTreeSet::new(), &Viewport::default(), &[]);
    assert_eq!(plain.buckets.iter().map(|b| b.style.as_str()).collect::<Vec<_>>(), STYLES.to_vec());
    assert!(plain.nodes.iter().all(|n| !n.dim && !n.lit));
    assert_eq!(plain.nodes.len(), i.nodes.len());
    assert!(plain.labels.is_empty());
    let t = scene(&i, &l, "agent:orchestrator", "", &BTreeSet::new(), &Viewport::default(), &[]);
    let tr = trace(&i, "agent:orchestrator");
    assert_eq!(t.nodes.iter().filter(|n| n.lit).count(), tr.nodes.len());
    assert_eq!(t.nodes.iter().filter(|n| n.dim).count(), i.nodes.len() - tr.nodes.len());
    assert!(!t.labels.is_empty() && t.labels.len() <= tr.edges.len());
    let lit = t.buckets.iter().find(|b| b.style == "lit").unwrap();
    assert_eq!(lit.d.matches(" C ").count(), tr.edges.len());
    assert!(t.nodes.iter().any(|n| n.selected && n.id == "agent:orchestrator"));
}

/// The fitted view (#86): at every canvas the app is checked at, both arrangements of both
/// fixtures are drawn with labels at least `LABEL_FLOOR_PX` and never above `FIT_MAX_ZOOM`. When
/// the zoom is above the floor the layout's bounding box lies inside the canvas and one axis
/// fills it. A Flow picture on a canvas taller than it has its rows spread, as the page draws it,
/// and the spread picture still fits at the same zoom while using the height.
#[test]
fn a_fit_shows_the_whole_layout_with_readable_labels() {
    // Canvas sizes of the Harness and Maps pages at 1440, 1024 and 375 wide, a tall and a tiny one.
    let canvases = [(1270.0, 640.0), (1270.0, 540.0), (850.0, 480.0), (460.0, 470.0), (350.0, 400.0), (2400.0, 1400.0), (120.0, 90.0)];
    let floor = LABEL_FLOOR_PX / NODE_FONT_PX;
    for json in [FIXTURE, KIT_FIXTURE] {
        let (_, _, i) = input(json);
        for arr in [Arrangement::Flow, Arrangement::Force] {
            let base = layout(&i, arr, &Metrics::default(), &BTreeMap::new());
            for (cw, ch) in canvases {
                let vp = Viewport { x: 0.0, y: 0.0, width: cw, height: ch, zoom: 1.0 };
                let r = if arr == Arrangement::Flow { spread_for(&base, &vp) } else { 1.0 };
                let l = if r > 1.0 { spread(&i, &base, arr, r, 0.0) } else { base.clone() };
                let flow = arr == Arrangement::Flow;
                let f = fit(l.width, l.height, cw, ch, flow).expect("a fit");
                let at = format!("{arr:?} {}x{} spread {r} on {cw}x{ch}: {f:?}", l.width, l.height);
                assert!(NODE_FONT_PX * f.zoom >= LABEL_FLOOR_PX - 1e-3, "labels below the floor: {at}");
                assert!(f.zoom <= FIT_MAX_ZOOM + 1e-6, "{at}");
                let (w, h) = (l.width * f.zoom, l.height * f.zoom);
                // Centred, overflowing or not, except a Flow too wide or too tall: that
                // starts at its left or top edge.
                let want_x = if flow && w > cw { 0.0 } else { (cw - w) / 2.0 };
                let want_y = if flow && h > ch { 0.0 } else { (ch - h) / 2.0 };
                assert!((f.pan_x - want_x).abs() < 0.5 && (f.pan_y - want_y).abs() < 0.5, "not placed as promised: {at}");
                if f.zoom > floor + 1e-6 {
                    assert!(f.pan_x >= -0.5 && f.pan_y >= -0.5, "the picture starts off the canvas: {at}");
                    assert!(f.pan_x + w <= cw + 0.5 && f.pan_y + h <= ch + 0.5, "the layout spills out: {at}");
                    let full = w >= cw - 0.5 || h >= ch - 0.5 || f.zoom >= FIT_MAX_ZOOM - 1e-6;
                    assert!(full, "the fit leaves both axes short: {at}");
                }
                if r > 1.0 {
                    // Spreading never changes the zoom, and leaves less than a tenth of the height.
                    let unspread = fit(base.width, base.height, cw, ch, true).expect("a fit");
                    assert!((unspread.zoom - f.zoom).abs() < 1e-4, "the spread changed the zoom: {at}");
                    assert!(h <= ch + 0.5 && (r >= MAX_SPREAD || h >= ch * 0.85), "the spread leaves the height unused: {at}");
                    for (a, b) in base.nodes.iter().zip(&l.nodes) {
                        assert_eq!((a.x, a.w, a.h), (b.x, b.w, b.h), "a spread moved or resized a box sideways");
                        let back = unspread_y(b.y + b.h / 2.0, b.h, r);
                        assert!((back - (a.y + a.h / 2.0)).abs() < 0.2, "a drop on the spread picture lands elsewhere: {at}");
                    }
                }
            }
        }
    }
    // The fixture's Flow on the 1440 canvas is short and wide: it must spread.
    let (_, _, i) = input(FIXTURE);
    let base = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    assert!(spread_for(&base, &Viewport { x: 0.0, y: 0.0, width: 1270.0, height: 640.0, zoom: 1.0 }) > 1.0);
    assert_eq!(spread_for(&base, &Viewport::default()), 1.0, "an unmeasured canvas spreads nothing");
    assert_eq!(fit(0.0, 10.0, 100.0, 100.0, false), None, "nothing to fit");
    assert_eq!(fit(10.0, 10.0, 0.0, 100.0, true), None, "a canvas not measured yet");
}

/// A Flow too wide for the canvas opens on whole columns: at the fitted view no box crosses the
/// right edge, and a drop on the widened picture lands where it was let go.
#[test]
fn a_flow_too_wide_for_the_canvas_opens_on_whole_columns() {
    let mut widened = 0;
    for json in [FIXTURE, KIT_FIXTURE, &harness::badges_graph().to_string()] {
        let (_, _, i) = input(json);
        let base = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
        for width in [560.0, 700.0, 820.0, 900.0, 1160.0] {
            let vp = Viewport { x: 0.0, y: 0.0, width, height: 600.0, zoom: 1.0 };
            let e = widen_for(&base, &vp);
            let l = spread(&i, &base, Arrangement::Flow, 1.0, e);
            let f = fit(l.width, l.height, width, 600.0, true).expect("a fit");
            if l.width * f.zoom <= width + 1.0 {
                assert_eq!(e, 0.0, "a picture that fits was widened");
                continue;
            }
            widened += 1;
            let edge = width / f.zoom;
            let cut: Vec<_> = i.nodes.iter().zip(&l.nodes).filter(|(_, b)| b.x < edge && b.x + b.w > edge).map(|(n, _)| &n.id).collect();
            assert!(cut.is_empty() || e >= MAX_WIDEN, "{width}: the edge cuts {cut:?} (widened {e})");
            for (a, b) in base.nodes.iter().zip(&l.nodes) {
                assert!((unspread_x(b.cx(), &base, e) - a.cx()).abs() < 0.2, "a drop lands elsewhere");
            }
        }
    }
    assert!(widened > 5, "no canvas was too narrow: {widened}");
}

/// The pointer lights the edges of the node under it and dims nothing; a selection wins over it.
#[test]
fn a_hovered_node_lights_only_its_own_edges() {
    let (_, _, i) = input(FIXTURE);
    let l = layout(&i, Arrangement::Flow, &Metrics::default(), &BTreeMap::new());
    let id = "agent:app-dev";
    let k = i.find(id).unwrap();
    let own = i.edges.iter().filter(|e| e.from == k || e.to == k).count();
    let s = scene(&i, &l, "", id, &BTreeSet::new(), &Viewport::default(), &[]);
    let lit = |s: &Scene| s.buckets.iter().find(|b| b.style == "lit").unwrap().d.matches(" C ").count();
    assert!(own > 0 && own < i.edges.len());
    assert_eq!(lit(&s), own);
    assert!(s.nodes.iter().all(|n| !n.dim) && s.labels.is_empty());
    let sel = scene(&i, &l, "human", id, &BTreeSet::new(), &Viewport::default(), &[]);
    assert_eq!(sel, scene(&i, &l, "human", "", &BTreeSet::new(), &Viewport::default(), &[]));
}
