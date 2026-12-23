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
        for arr in Arrangement::ALL {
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
        for arr in Arrangement::ALL {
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
        for arr in Arrangement::ALL {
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
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    let x_of = |id: &str| l.nodes[i.find(id).unwrap()].cx();
    // Who starts, what is told, what can be asked, who does it, what checks, the work.
    let order = ["human", "instr:agents", "rule:testing", "cmd:deploy", "agent:orchestrator", "hook:protect-secrets", "task:TASK-01"];
    assert!((x_of("human") - x_of("gate:merge-request")).abs() < 0.2);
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
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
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
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &pinned);
    assert!((l.nodes[k].cx() - 900.0).abs() <= 0.1 && (l.nodes[k].cy() - 700.0).abs() <= 0.1, "{:?}", l.nodes[k]);
    let free = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    let touching: Vec<usize> = i.edges.iter().enumerate().filter(|(_, e)| e.from == k || e.to == k).map(|(j, _)| j).collect();
    assert!(!touching.is_empty());
    for j in touching {
        assert_ne!(l.edges[j].d, free.edges[j].d, "edge {j} did not follow the dragged node");
    }
}

#[test]
fn node_width_follows_the_measured_font_and_wide_characters() {
    let m = Metrics::default();
    let latin = InNode { label: "abc".into(), ..InNode::default() };
    let wide = InNode { label: "設計書類".into(), ..InNode::default() };
    let long = InNode { label: "a".repeat(30), ..InNode::default() };
    assert_eq!(node_width(&latin, &m), NODE_MIN_W);
    // Wide and narrow letters are told apart: a name full of `m` is not cut.
    assert!(text_width("mmmm", &m) > 1.5 * text_width("aaaa", &m) && text_width("iiii", &m) < text_width("aaaa", &m));
    assert_eq!(node_width(&wide, &m), round1(4.0 * m.wide + ICON_W + NODE_PAD));
    assert_eq!(node_width(&long, &m), round1(30.0 * m.cell + ICON_W + NODE_PAD));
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
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    // The gate stands in the column of the human, who approves it, left of the reviewer.
    let k = i.find("gate:merge-request").unwrap();
    let human = i.find("human").unwrap();
    let to_human = if l.nodes[human].cy() > l.nodes[k].cy() { Dir::Down } else { Dir::Up };
    assert_eq!(step(&i, &l, k, to_human), Some(human));
    let right = step(&i, &l, k, Dir::Right).expect("a neighbour to the right");
    assert_eq!(i.nodes[right].id, "agent:code-reviewer");
    assert!(l.nodes[right].cx() > l.nodes[k].cx());
    assert!(i.edges.iter().any(|e| (e.from == k && e.to == right) || (e.to == k && e.from == right)));
    assert_eq!(step(&i, &l, right, Dir::Left).map(|n| l.nodes[n].cx() < l.nodes[right].cx()), Some(true));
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
    let e = |from, to| InEdge { from, to, kind: "x".into(), ..InEdge::default() };
    // a -> b -> c, a -> c, and a cycle c -> a that must not loop forever.
    let i = GraphInput { nodes: vec![n("a"), n("b"), n("c")], edges: vec![e(0, 1), e(1, 2), e(0, 2), e(2, 0)] };
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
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
        i.edges.push(InEdge { from: g * 20, to: g * 20 + 1, kind: "imports".into(), ..InEdge::default() });
        i.edges.push(InEdge { from: g * 20 + 2, to: (g + 1) * 20, kind: "imports".into(), ..InEdge::default() });
        i.edges.push(InEdge { from: g * 20 + 3, to: (g + 1) * 20 + 4, kind: "imports".into(), ..InEdge::default() });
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
    let l = layout(&open.input, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    assert_eq!(l.nodes.len(), open.input.nodes.len());
}

/// How many pairs of nodes `edges` join: what `scene` draws one line for.
fn pairs(i: &GraphInput, edges: impl Iterator<Item = usize>) -> usize {
    edges.map(|j| (i.edges[j].from.min(i.edges[j].to), i.edges[j].from.max(i.edges[j].to))).collect::<BTreeSet<_>>().len()
}

/// The words of a traced node: one label per neighbour and direction, with every word of the edges
/// that way once, and none under a node or under another label - in any arrangement, for any node.
#[test]
fn a_label_never_covers_a_name_or_another_label() {
    let apart = |a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)| {
        (a.0 - b.0).abs() >= (a.2 + b.2) / 2.0 - 0.01 || (a.1 - b.1).abs() >= (a.3 + b.3) / 2.0 - 0.01
    };
    let mut seen = 0;
    for json in [FIXTURE, KIT_FIXTURE] {
        let (_, _, i) = input(json);
        for arr in Arrangement::ALL {
            let l = layout(&i, arr, &Metrics::default(), &BTreeMap::new());
            for (k, n) in i.nodes.iter().enumerate() {
                let s = scene(&i, &l, &Draw { selected: &n.id, ..Draw::default() });
                let mut want: Vec<String> = Vec::new();
                let ends: BTreeSet<(usize, usize)> = i.edges.iter().filter(|e| e.from == k || e.to == k).map(|e| (e.from, e.to)).collect();
                for (from, to) in &ends {
                    let mut words: Vec<&str> = Vec::new();
                    for e in i.edges.iter().filter(|e| (e.from, e.to) == (*from, *to)) {
                        if !words.contains(&e.word.as_str()) {
                            words.push(&e.word);
                        }
                    }
                    want.push(words.join(", "));
                }
                let mut got: Vec<String> = s.labels.iter().map(|l| l.text.clone()).collect();
                want.sort();
                got.sort();
                assert_eq!(got, want, "{arr:?} {}", n.id);
                for (p, a) in s.labels.iter().enumerate() {
                    let at = (a.x, a.y, a.w, a.h);
                    let hit = l.nodes.iter().zip(&i.nodes).find(|(b, _)| !apart(at, (b.cx(), b.cy(), b.w, b.h)));
                    assert!(hit.is_none(), "{arr:?} {}: {} lies on {:?}", n.id, a.text, hit.map(|h| &h.1.id));
                    let twin = s.labels[p + 1..].iter().find(|b| !apart(at, (b.x, b.y, b.w, b.h)));
                    assert!(twin.is_none(), "{arr:?} {}: {} lies on {twin:?}", n.id, a.text);
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 500, "{seen}");
}

/// Two nodes with edges both ways: one line with a head at each end, and two labels that say which
/// way each word runs.
#[test]
fn edges_both_ways_are_one_line_with_two_heads_and_two_labels() {
    let n = |id: &str| InNode { id: id.into(), label: id.into(), ..InNode::default() };
    let e = |from, to, word: &str| InEdge { from, to, word: word.into(), ..InEdge::default() };
    let mut i = GraphInput { nodes: vec![n("a"), n("b")], edges: vec![e(0, 1, "names"), e(0, 1, "delegates"), e(1, 0, "gates"), e(0, 1, "names")] };
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    assert!(l.nodes[0].cx() < l.nodes[1].cx());
    let line = |s: &Scene, style: &str| s.buckets.iter().find(|b| b.style == style).unwrap().d.clone();
    let s = scene(&i, &l, &Draw { selected: "a", ..Draw::default() });
    let d = line(&s, "lit");
    assert_eq!((d.matches(" C ").count(), d.matches("M ").count()), (1, 3), "one line and two heads: {d}");
    let got: Vec<_> = s.labels.iter().map(|l| (l.text.as_str(), l.way)).collect();
    assert_eq!(got, [("names, delegates", "right"), ("gates", "left")]);
    // The head at the start has its tip on the first node.
    let tip = points(d.rsplit_once("M ").unwrap().1)[1];
    assert!((tip.0 - (l.nodes[0].x + l.nodes[0].w)).abs() < 0.2, "{tip:?}");
    i.edges.remove(2);
    let s = scene(&i, &l, &Draw { selected: "a", ..Draw::default() });
    assert_eq!(line(&s, "lit").matches("M ").count(), 2, "one head when every edge runs one way");
    assert_eq!(s.labels.iter().map(|l| l.way).collect::<Vec<_>>(), [""]);
}

/// Every line is drawn until the user chooses to rest the graph; then a pointed node brings only
/// its own. A line that is not on screen is not drawn.
#[test]
fn a_graph_rests_without_lines_only_when_asked() {
    let v = harness::large_graph();
    let i = harness::input_from(&v, &Graph::from_value(&v), &BTreeSet::new());
    assert_eq!((i.nodes.len(), i.edges.len()), (97, 511));
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    let line = |s: &Scene, style: &str| s.buckets.iter().find(|b| b.style == style).unwrap().d.matches(" C ").count();
    let cut = |n: usize| GraphInput { edges: i.edges[..n].to_vec(), ..i.clone() };
    // (edges, what the user chose, the software renderer, whether it rests)
    let cases = [
        (511, None, false, false),
        (511, Some(true), false, false),
        (3, Some(false), false, true),
        (511, Some(false), false, true),
        (MANY_LINES, None, true, false),
        (MANY_LINES + 1, None, true, true),
        (511, Some(true), true, false),
    ];
    for (n, chosen, software, rests) in cases {
        let i = cut(n);
        let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
        let s = scene(&i, &l, &Draw { quiet: quiet(i.edges.len(), chosen, software), ..Draw::default() });
        assert_eq!(s.lines == 0, rests, "{n} edges, {chosen:?}, software {software}: {} lines", s.lines);
        assert_eq!(line(&s, "base") == 0, rests);
    }
    let k = i.find("agent:planner").unwrap();
    let own = pairs(&i, (0..i.edges.len()).filter(|&j| i.edges[j].from == k || i.edges[j].to == k));
    for (hovered, selected) in [("agent:planner", ""), ("", "agent:planner")] {
        let s = scene(&i, &l, &Draw { hovered, selected, quiet: true, ..Draw::default() });
        assert_eq!((s.lines, line(&s, "lit")), (own, own));
        assert_eq!(s.nodes.iter().filter(|n| n.lit).count(), trace(&i, "agent:planner").nodes.len());
        assert_eq!(s.nodes.iter().any(|n| n.dim), hovered.is_empty());
    }
    let all = scene(&i, &l, &Draw::default());
    assert_eq!(all.lines, pairs(&i, 0..i.edges.len()));
    // Zoomed in on a corner, most lines are elsewhere; every one that crosses the view stays.
    let vp = Viewport { x: 0.0, y: 0.0, width: 900.0, height: 500.0, zoom: 3.0 };
    let s = scene(&i, &l, &Draw { viewport: vp, ..Draw::default() });
    assert!(s.lines < all.lines / 2, "{} of {} lines", s.lines, all.lines);
    let crosses = |d: &str| points(d).iter().any(|p| p.0 >= 0.0 && p.0 <= 300.0 && p.1 >= 0.0 && p.1 <= 167.0);
    let base = &s.buckets.iter().find(|b| b.style == "base").unwrap().d;
    for p in l.edges.iter().filter(|p| crosses(&p.d)) {
        // The line itself, whichever edge of its pair was drawn.
        let ends = |q: &EdgePath| (q.start, q.end);
        let twin = l.edges.iter().any(|q| (ends(q) == ends(p) || (q.end, q.start) == ends(p)) && base.contains(&q.d));
        assert!(twin, "missing: {}", p.d);
    }
}

/// A column wraps where the screen ends, and every lane starts at the top, under the heading.
#[test]
fn lanes_are_as_long_as_the_canvas_and_start_at_the_top() {
    let m = Metrics::default();
    let vp = |height: f32| Viewport { x: 0.0, y: 0.0, width: 1270.0, height, zoom: 1.0 };
    assert_eq!([0.0, 100.0, 561.0, 900.0, 9000.0].map(|h| rows_for(&vp(h), &m)), [0, ROWS.0, 20, 32, ROWS.1]);
    let v = harness::large_graph();
    let i = harness::input_from(&v, &Graph::from_value(&v), &BTreeSet::new());
    for height in [420.0, 561.0, 780.0] {
        let rows = rows_for(&vp(height), &m);
        let l = layout(&i, How { rows, ..How::default() }, &m, &BTreeMap::new());
        // The lanes of each column, by their middle.
        let mut lanes: BTreeMap<(u32, i32), Vec<f32>> = BTreeMap::new();
        for (n, b) in i.nodes.iter().zip(&l.nodes) {
            let c = n.column.unwrap();
            // A middle is rounded with its box, so those of one lane differ by a tenth.
            let x = lanes.keys().find(|(k, x)| *k == c && (*x as f32 / 10.0 - b.cx()).abs() < 1.0).map_or((b.cx() * 10.0) as i32, |k| k.1);
            lanes.entry((c, x)).or_default().push(b.y);
        }
        let first = |ys: &Vec<f32>| ys.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(lanes.values().all(|ys| first(ys) == ROW_MARGIN && ys.len() <= rows), "{height}: {lanes:?}");
        let commands = lanes.keys().filter(|(c, _)| *c == harness::flow_column("command")).count();
        assert_eq!(commands, 20usize.div_ceil(rows), "{height}: 20 commands, {rows} rows");
        // A full lane fits the canvas at the smallest zoom of a fit.
        assert!(rows == ROWS.0 || l.height * LABEL_FLOOR_PX / NODE_FONT_PX <= height, "{height}: {} high", l.height);
    }
}

/// How much of a large harness a window shows at once, with labels one can read: the whole of it on
/// a screen of 2048 x 1240 logical pixels, and most of it at 1440 x 900.
#[test]
fn a_large_harness_fits_a_large_window_and_mostly_fits_a_small_one() {
    let m = Metrics::default();
    let v = harness::large_graph();
    let i = harness::input_from(&v, &Graph::from_value(&v), &BTreeSet::new());
    let shown = |width: f32, height: f32| {
        let vp = Viewport { x: 0.0, y: 0.0, width, height, zoom: 1.0 };
        let how = How { rows: rows_for(&vp, &m), ..How::default() };
        let base = layout(&i, how, &m, &BTreeMap::new());
        let (d, ..) = drawn(&i, &base, how, &vp);
        let l = d.unwrap_or(base);
        let f = fit(l.frame(), width, height).unwrap();
        assert!(f.zoom >= LABEL_FLOOR_PX / NODE_FONT_PX - 1e-6);
        l.nodes.iter().filter(|b| (b.x + b.w) * f.zoom + f.pan_x <= width + 0.5 && (b.y + b.h) * f.zoom <= height + 0.5).count()
    };
    assert_eq!(shown(1878.0, 900.0), 97);
    // A canvas a little too narrow for the usual gaps: they shrink, and it is all there still.
    let rows = rows_for(&Viewport { height: 900.0, ..Viewport::default() }, &m);
    let usual = layout(&i, How { rows, ..How::default() }, &m, &BTreeMap::new()).width * LABEL_FLOOR_PX / NODE_FONT_PX;
    assert_eq!(shown(usual - 30.0, 900.0), 97);
    let small = shown(1270.0, 561.0);
    assert!(small >= 80, "{small} of 97 nodes at 1440 x 900");
}

/// The same edge to every other node of a column is one line to its heading; take one away and each
/// node has its own line again.
#[test]
fn a_node_linked_to_a_whole_column_gets_one_line_to_its_heading() {
    let v = harness::large_graph();
    let i = harness::input_from(&v, &Graph::from_value(&v), &BTreeSet::new());
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    let columns: Vec<Span> = (0..7)
        .map(|c| {
            let nodes: Vec<usize> = (0..i.nodes.len()).filter(|&k| i.nodes[k].column == Some(c)).collect();
            let x = nodes.iter().map(|&k| l.nodes[k].x).fold(f32::INFINITY, f32::min);
            Span { x, w: nodes.iter().map(|&k| l.nodes[k].x + l.nodes[k].w).fold(0.0, f32::max) - x, nodes }
        })
        .collect();
    let draw = |i: &GraphInput, id: &str| scene(i, &l, &Draw { selected: id, columns: &columns, ..Draw::default() });
    let fan = |s: &Scene| s.fans.iter().map(|f| (f.column, f.count, f.words.clone(), f.out, f.back)).collect::<Vec<_>>();
    let lit = |s: &Scene| s.buckets.iter().find(|b| b.style == "lit").unwrap().d.matches(" C ").count();
    let human = draw(&i, "human:Human");
    assert_eq!(fan(&human), [(3, 20, "invokes".to_string(), true, false)]);
    assert_eq!((lit(&human), human.labels.len()), (2, 1), "one line to the commands, one to the gate");
    // The commands are neither lit nor dimmed; what has no link is dimmed.
    assert!(human.nodes.iter().filter(|n| n.kind == "command").all(|n| !n.lit && !n.dim));
    assert!(human.nodes.iter().filter(|n| n.kind == "skill").all(|n| n.dim));
    // Its own column: every other seat. An edge of another type keeps its line and its word.
    let lead = draw(&i, "agent:orchestrator");
    assert_eq!(fan(&lead)[0], (4, 17, "spawns, delegates".to_string(), true, false));
    // Every hook to the settings file beside them.
    assert_eq!(fan(&draw(&i, "settings:settings.json")), [(6, 11, "triggers".to_string(), false, true)]);
    // The headings stand over the picture: no word goes up there.
    let words = i.nodes.iter().flat_map(|n| draw(&i, &n.id).labels).collect::<Vec<_>>();
    assert!(words.len() > 300 && words.iter().all(|w| w.y - w.h / 2.0 >= 0.0), "{} words, one under the headings", words.len());
    let mut less = i.clone();
    let k = less.edges.iter().position(|e| e.kind == "invokes" && less.nodes[e.from].kind == "human").unwrap();
    less.edges.remove(k);
    let l = layout(&less, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    let s = scene(&less, &l, &Draw { selected: "human:Human", columns: &columns, ..Draw::default() });
    assert_eq!((s.fans.len(), lit(&s), s.labels.len()), (0, 20, 20), "nineteen commands and the gate");
}

#[test]
fn the_scene_batches_edges_by_style_and_dims_outside_the_trace() {
    let (_, _, i) = input(FIXTURE);
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    let plain = scene(&i, &l, &Draw::default());
    assert_eq!(plain.buckets.iter().map(|b| b.style.as_str()).collect::<Vec<_>>(), STYLES.to_vec());
    assert!(plain.nodes.iter().all(|n| !n.dim && !n.lit));
    assert_eq!(plain.nodes.len(), i.nodes.len());
    assert!(plain.labels.is_empty());
    let t = scene(&i, &l, &Draw { selected: "agent:orchestrator", ..Draw::default() });
    let tr = trace(&i, "agent:orchestrator");
    assert_eq!(t.nodes.iter().filter(|n| n.lit).count(), tr.nodes.len());
    assert_eq!(t.nodes.iter().filter(|n| n.dim).count(), i.nodes.len() - tr.nodes.len());
    assert!(!t.labels.is_empty());
    let lit = t.buckets.iter().find(|b| b.style == "lit").unwrap();
    assert_eq!(lit.d.matches(" C ").count(), pairs(&i, tr.edges.iter().copied()));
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
        for arr in Arrangement::ALL {
            let base = layout(&i, arr, &Metrics::default(), &BTreeMap::new());
            for (cw, ch) in canvases {
                let vp = Viewport { x: 0.0, y: 0.0, width: cw, height: ch, zoom: 1.0 };
                let r = if arr == Arrangement::Organized { spread_for(&base, &vp) } else { 1.0 };
                let l = if r > 1.0 { spread(&i, &base, LineStyle::Curved, r, 0.0) } else { base.clone() };
                let f = fit(l.frame(), cw, ch).expect("a fit");
                let at = format!("{arr:?} {}x{} spread {r} on {cw}x{ch}: {f:?}", l.width, l.height);
                assert!(NODE_FONT_PX * f.zoom >= LABEL_FLOOR_PX - 1e-3, "labels below the floor: {at}");
                assert!(f.zoom <= FIT_MAX_ZOOM + 1e-6, "{at}");
                let (w, h) = (l.width * f.zoom, l.height * f.zoom);
                // Centred when it fits. Too large, it opens where it starts: the first column, the
                // first row, the middle of the mind map or of the spring layout.
                let open = |over: f32, canvas: f32, at: f32| if over > 0.0 { (canvas / 2.0 - at * f.zoom).clamp(-over, 0.0) } else { -over / 2.0 };
                let (at_x, at_y) = match arr {
                    Arrangement::Organized | Arrangement::Free => (0.0, 0.0),
                    Arrangement::Hierarchical => (l.width / 2.0, 0.0),
                    Arrangement::Graph => (l.width / 2.0, l.height / 2.0),
                    Arrangement::MindMap => l.focus,
                };
                let (want_x, want_y) = (open(w - cw, cw, at_x), open(h - ch, ch, at_y));
                assert!((f.pan_x - want_x).abs() < 0.5 && (f.pan_y - want_y).abs() < 0.5, "not placed as promised: {at}");
                if f.zoom > floor + 1e-6 {
                    assert!(f.pan_x >= -0.5 && f.pan_y >= -0.5, "the picture starts off the canvas: {at}");
                    assert!(f.pan_x + w <= cw + 0.5 && f.pan_y + h <= ch + 0.5, "the layout spills out: {at}");
                    let full = w >= cw - 0.5 || h >= ch - 0.5 || f.zoom >= FIT_MAX_ZOOM - 1e-6;
                    assert!(full, "the fit leaves both axes short: {at}");
                }
                if r > 1.0 {
                    // Spreading never changes the zoom, and leaves less than a tenth of the height.
                    let unspread = fit(base.frame(), cw, ch).expect("a fit");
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
    let base = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    assert!(spread_for(&base, &Viewport { x: 0.0, y: 0.0, width: 1270.0, height: 640.0, zoom: 1.0 }) > 1.0);
    assert_eq!(spread_for(&base, &Viewport::default()), 1.0, "an unmeasured canvas spreads nothing");
    assert_eq!(fit(Frame { w: 0.0, h: 10.0, ..Frame::default() }, 100.0, 100.0), None, "nothing to fit");
    assert_eq!(fit(Frame { w: 10.0, h: 10.0, ..Frame::default() }, 0.0, 100.0), None, "a canvas not measured yet");
}

/// A Flow too wide for the canvas opens on whole columns: at the fitted view no box crosses the
/// right edge, and a drop on the widened picture lands where it was let go.
#[test]
fn a_flow_too_wide_for_the_canvas_opens_on_whole_columns() {
    let mut widened = 0;
    for json in [FIXTURE, KIT_FIXTURE, &harness::badges_graph().to_string()] {
        let (_, _, i) = input(json);
        let base = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
        for width in [560.0, 700.0, 820.0, 900.0, 1160.0] {
            let vp = Viewport { x: 0.0, y: 0.0, width, height: 600.0, zoom: 1.0 };
            let e = widen_for(&base, &vp);
            let l = spread(&i, &base, LineStyle::Curved, 1.0, e);
            let f = fit(l.frame(), width, 600.0).expect("a fit");
            if l.width * f.zoom <= width + 1.0 {
                assert!(e <= 0.0 && e >= -MAX_SQUEEZE, "a picture that fits was widened: {e}");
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
    let l = layout(&i, Arrangement::Organized, &Metrics::default(), &BTreeMap::new());
    let id = "agent:app-dev";
    let k = i.find(id).unwrap();
    let own = pairs(&i, (0..i.edges.len()).filter(|&j| i.edges[j].from == k || i.edges[j].to == k));
    let s = scene(&i, &l, &Draw { hovered: id, ..Draw::default() });
    let lit = |s: &Scene| s.buckets.iter().find(|b| b.style == "lit").unwrap().d.matches(" C ").count();
    assert!(own > 0 && own < i.edges.len());
    assert_eq!(lit(&s), own);
    assert!(s.nodes.iter().all(|n| !n.dim) && s.labels.is_empty());
    let sel = scene(&i, &l, &Draw { selected: "human", hovered: id, ..Draw::default() });
    assert_eq!(sel, scene(&i, &l, &Draw { selected: "human", ..Draw::default() }));
}

/// The numbers of a path string, in pairs.
fn points(d: &str) -> Vec<(f32, f32)> {
    let v: Vec<f32> = d.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    v.chunks(2).map(|c| (c[0], c[1])).collect()
}

/// In every arrangement and style, a line leaves the border of its first node and its head's tip
/// is on the border of its second; elbows have right angles only, a straight line is one run; and
/// changing the style moves no node.
#[test]
fn every_line_style_joins_the_two_borders_in_every_arrangement() {
    let on_border = |p: (f32, f32), b: &NodeBox| {
        let (dx, dy) = ((p.0 - b.cx()).abs() - b.w / 2.0, (p.1 - b.cy()).abs() - b.h / 2.0);
        dx <= 0.2 && dy <= 0.2 && (dx.abs() <= 0.2 || dy.abs() <= 0.2)
    };
    let (_, _, i) = input(FIXTURE);
    for arr in Arrangement::ALL {
        let base = layout(&i, arr, &Metrics::default(), &BTreeMap::new());
        for lines in LineStyle::ALL {
            let l = layout(&i, How { arrangement: arr, lines, centre: "", rows: 0 }, &Metrics::default(), &BTreeMap::new());
            assert_eq!(l.nodes, base.nodes, "{arr:?} {lines:?}: the style moved a node");
            for (e, p) in i.edges.iter().zip(&l.edges).filter(|(e, _)| e.from != e.to) {
                let at = format!("{arr:?} {lines:?} {} -> {}: {}", i.nodes[e.from].id, i.nodes[e.to].id, p.d);
                // The line, then the head: M side L tip L side.
                let (line, head) = p.d.rsplit_once("M ").unwrap();
                assert!(on_border(points(line)[0], &l.nodes[e.from]), "leaves elsewhere: {at}");
                assert!(on_border(points(head)[1], &l.nodes[e.to]), "ends elsewhere: {at}");
                let pts = points(line);
                if lines == LineStyle::Elbow {
                    assert!(pts.windows(2).all(|w| (w[0].0 - w[1].0).abs() < 0.11 || (w[0].1 - w[1].1).abs() < 0.11), "not right angles: {at}");
                    assert!(!line.contains(['C', 'Q']), "{at}");
                    // The run up or down keeps to the gaps between the columns.
                    for w in pts.windows(2).filter(|w| arr == Arrangement::Organized && (w[0].0 - w[1].0).abs() < 0.11) {
                        let (x, top, end) = (w[0].0, w[0].1.min(w[1].1), w[0].1.max(w[1].1));
                        let hit = l.nodes.iter().find(|b| b.x < x && x < b.x + b.w && b.y < end && b.y + b.h > top);
                        assert!(hit.is_none(), "runs behind {hit:?}: {at}");
                    }
                }
                if lines == LineStyle::Straight {
                    assert_eq!(pts.len(), 2, "{at}");
                }
            }
        }
        // The style is not ignored.
        let drawn: BTreeSet<String> = LineStyle::ALL
            .iter()
            .map(|&lines| layout(&i, How { arrangement: arr, lines, centre: "", rows: 0 }, &Metrics::default(), &BTreeMap::new()).edges.iter().map(|e| e.d.as_str()).collect())
            .collect();
        assert_eq!(drawn.len(), 4, "{arr:?}: two styles draw the same");
    }
}

#[test]
fn a_hierarchy_puts_every_node_above_those_it_leads_to() {
    let n = |id: &str| InNode { id: id.into(), label: id.into(), column: Some(3), ..InNode::default() };
    let e = |from, to| InEdge { from, to, kind: "x".into(), ..InEdge::default() };
    // a -> b -> d, a -> c -> d, s -> d (a source right above d), alone.
    let i = GraphInput { nodes: ["a", "b", "c", "d", "s", "alone"].map(n).to_vec(), edges: vec![e(0, 1), e(0, 2), e(1, 3), e(2, 3), e(4, 3)] };
    let l = layout(&i, Arrangement::Hierarchical, &Metrics::default(), &BTreeMap::new());
    let y = |k: usize| l.nodes[k].cy();
    for e in &i.edges {
        assert!(y(e.from) < y(e.to), "{} is not above {}", i.nodes[e.from].id, i.nodes[e.to].id);
    }
    assert_eq!(y(4), y(1), "a source sits right above what it leads to");
    assert!(y(5) > y(3), "a node with no link sits under the rest");
    // A row too long for one line is broken, not run off the side.
    let mut wide = GraphInput { nodes: (0..60).map(|k| n(&format!("node-{k:02}"))).collect(), edges: Vec::new() };
    wide.edges = (1..60).map(|k| e(0, k)).collect();
    let l = layout(&wide, Arrangement::Hierarchical, &Metrics::default(), &BTreeMap::new());
    assert!(l.width < 1300.0, "{}", l.width);
}

#[test]
fn a_mind_map_has_the_asked_node_in_the_middle_and_partners_on_both_sides() {
    for json in [FIXTURE, KIT_FIXTURE] {
        let (_, _, i) = input(json);
        let degree = |k: usize| i.edges.iter().filter(|e| e.from != e.to && (e.from == k || e.to == k)).count();
        for id in ["agent:orchestrator", "human", ""] {
            let l = layout(&i, How { arrangement: Arrangement::MindMap, centre: id, ..How::default() }, &Metrics::default(), &BTreeMap::new());
            let k = i.nodes.iter().zip(&l.nodes).position(|(_, b)| (b.cx() - l.focus.0).abs() < 0.2 && (b.cy() - l.focus.1).abs() < 0.2).expect("a node in the middle");
            if id.is_empty() {
                assert!(degree(k) > 3, "{} is no hub", i.nodes[k].id);
            } else {
                assert_eq!(i.nodes[k].id, id);
            }
            let near: BTreeSet<usize> = i.edges.iter().filter(|e| e.from == k || e.to == k).map(|e| if e.from == k { e.to } else { e.from }).collect();
            if near.len() > 1 {
                let left = near.iter().filter(|&&j| l.nodes[j].cx() < l.nodes[k].x).count();
                assert!(left > 0 && left < near.len(), "{id}: {left} of {} on the left", near.len());
            }
        }
    }
}

#[test]
fn a_free_picture_keeps_every_node_and_finds_room_for_a_new_one() {
    let (_, _, i) = input(FIXTURE);
    let m = Metrics::default();
    let start = layout(&i, Arrangement::Organized, &m, &BTreeMap::new());
    assert_eq!(layout(&i, Arrangement::Free, &m, &BTreeMap::new()).nodes, start.nodes, "it does not start from the columns");
    let mut pins: BTreeMap<String, (f32, f32)> = i.nodes.iter().zip(&start.nodes).map(|(n, b)| (n.id.clone(), (b.cx(), b.cy()))).collect();
    // One far out to the top left: it stays there, moves nothing, and the frame reaches it.
    pins.insert("human".into(), (-300.0, -200.0));
    let new = "agent:orchestrator";
    pins.remove(new);
    let l = layout(&i, Arrangement::Free, &m, &pins);
    for (n, b) in i.nodes.iter().zip(&l.nodes) {
        if let Some(p) = pins.get(&n.id) {
            assert!((b.cx() - p.0).abs() < 0.2 && (b.cy() - p.1).abs() < 0.2, "{} moved", n.id);
        }
    }
    let f = l.frame();
    assert!(l.nodes.iter().all(|b| b.x >= f.x && b.y >= f.y && b.x + b.w <= f.x + f.w && b.y + b.h <= f.y + f.h), "{f:?}");
    let at = fit(f, 400.0, 300.0).unwrap();
    assert!((at.pan_x + f.x * at.zoom).abs() < 0.5 && (at.pan_y + f.y * at.zoom).abs() < 0.5, "a fit hides the far node");
    let k = i.find(new).unwrap();
    let apart = |p: &NodeBox, q: &NodeBox| p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
    assert!(l.nodes.iter().enumerate().all(|(j, b)| j == k || apart(b, &l.nodes[k])), "the new node covers another");
}

/// A harness the size of the largest sample: every arrangement in well under a second.
#[test]
fn a_harness_of_220_nodes_is_laid_out_at_once() {
    let kinds = ["instruction", "rule", "hook", "skill", "agent", "command", "script", "task"];
    let nodes: Vec<InNode> = (0..220)
        .map(|k| InNode { id: format!("n{k:03}"), label: format!("a-node-{k}"), column: Some(harness::flow_column(kinds[k % 8])), ..InNode::default() })
        .collect();
    let edges = (0..650).map(|k| InEdge { from: (k * 7) % 220, to: (k * k + 13) % 220, kind: "uses".into(), ..InEdge::default() }).collect();
    let i = GraphInput { nodes, edges };
    for arr in Arrangement::ALL {
        let t = std::time::Instant::now();
        let l = layout(&i, arr, &Metrics::default(), &BTreeMap::new());
        // Generous: a debug build on a busy machine. The release build takes a tenth of it.
        assert!(t.elapsed().as_millis() < 3000, "{arr:?} took {:?}", t.elapsed());
        assert_eq!(l.nodes.len(), 220);
        println!("{arr:?} {:?}", t.elapsed());
    }
}
