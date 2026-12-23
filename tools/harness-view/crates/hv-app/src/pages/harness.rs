//! The Harness page: callbacks to `view::harness::Msg`, and the view into `HarnessState`. Also the
//! two helpers the Maps page shares, because both pages draw on the same canvas: `SceneRows`
//! (the canvas models, updated in place) and `send_viewport` (pan and zoom to the worker,
//! throttled).

use super::Ctx;
use crate::convert::{int, s, txt};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{
    AppWindow, Dialogs, FileColumns, FileRow, GraphColumnData, GraphEdgeData, GraphFit, GraphFitData, GraphFrame, GraphKeyRow, GraphLabelData, GraphLegendData, GraphListRow, GraphLiveData,
    GraphNodeData, HarnessState,
    Selection,
};
use hv_core::layout::{CLUSTER_PREFIX, Dir, Frame, Metrics, Scene, Viewport};
use hv_core::view::harness::{ListRow, Msg, Status, View};
use hv_core::view::tree::TreeRow;
use hv_core::view::Msg as PageMsg;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// The outline of a kind's icon (`Theme.kind-icon`) as path commands, read from the same file.
pub fn kind_outline(kind: &str) -> &'static str {
    macro_rules! svg {
        ($file:literal) => {
            include_str!(concat!("../../ui/icons/", $file, ".svg"))
        };
    }
    let svg = match kind {
        "instruction" => svg!("document-text"),
        "rule" => svg!("scale"),
        "review" => svg!("clipboard-document-list"),
        "command" => svg!("command-line"),
        "agent" => svg!("cpu-chip"),
        "skill" => svg!("puzzle-piece"),
        "hook" => svg!("bolt"),
        "settings" => svg!("cog-6-tooth"),
        "gate" => svg!("shield-check"),
        "human" => svg!("user"),
        "script" => svg!("code-bracket"),
        "module" => svg!("cube"),
        "task" => svg!("flag"),
        "doc" => svg!("book-open"),
        "state" => svg!("circle-stack"),
        "cluster" => svg!("folder"),
        _ => svg!("question-mark-circle"),
    };
    svg.split_once(" d=\"").and_then(|(_, rest)| rest.split_once('"')).map_or("", |(d, _)| d)
}

/// The canvas models of one page.
#[derive(Default)]
pub struct SceneRows {
    pub nodes: Rows<GraphNodeData>,
    pub edges: Rows<GraphEdgeData>,
    pub labels: Rows<GraphLabelData>,
    pub live: Rows<GraphLiveData>,
}

impl SceneRows {
    pub fn sync(&self, sc: &Scene) {
        self.nodes.sync(
            sc.nodes
                .iter()
                .map(|n| GraphNodeData {
                    id: s(&n.id),
                    label: txt(&n.label),
                    full: txt(&n.full),
                    kind: s(&n.kind),
                    icon: s(kind_outline(&n.icon)),
                    x: n.x,
                    y: n.y,
                    w: n.w,
                    h: n.h,
                    badge: txt(&n.badge),
                    tone: s(&n.tone),
                    disabled: n.disabled,
                    selected: n.selected,
                    dim: n.dim,
                    lit: n.lit,
                    hit: n.hit,
                })
                .collect(),
        );
        self.edges.sync(sc.buckets.iter().map(|b| GraphEdgeData { style: s(&b.style), commands: s(&b.d) }).collect());
        self.labels.sync(sc.labels.iter().map(|l| GraphLabelData { x: l.x, y: l.y, w: l.w, h: l.h, text: txt(&l.text), way: s(l.way) }).collect());
        self.live.sync(
            sc.live
                .iter()
                .map(|m| GraphLiveData { id: s(&m.id), state: s(&m.state), x: m.x, y: m.y, w: m.w, h: m.h })
                .collect(),
        );
    }
}

#[derive(Default)]
struct HarnessRows {
    scene: SceneRows,
    legend: Rows<GraphLegendData>,
    list: Rows<FileRow>,
    columns: Rows<GraphColumnData>,
    matches: Rows<GraphListRow>,
}

thread_local! {
    static ROWS: HarnessRows = HarnessRows::default();
    /// The viewport last sent to the worker, and the one waiting for the throttle.
    static SENT: RefCell<Option<Viewport>> = const { RefCell::new(None) };
    static PENDING: Rc<RefCell<Option<Viewport>>> = Rc::new(RefCell::new(None));
}

/// Whether the worker's answer for `last` still holds for `want`. A new canvas size always asks
/// again: the worker spreads the rows and columns of a Flow over exactly that size, and an answer
/// for a canvas 50 px narrower cuts a node at the right edge.
fn near(want: &Viewport, last: &Viewport) -> bool {
    if want.width == 0.0 || last.width == 0.0 {
        return want == last;
    }
    let slack = hv_core::layout::VISIBLE_MARGIN / 2.0 / want.zoom.max(0.01);
    (want.x - last.x).abs() < slack
        && (want.y - last.y).abs() < slack
        && (want.zoom / last.zoom - 1.0).abs() < 0.1
        && (want.width - last.width).abs() < 1.0
        && (want.height - last.height).abs() < 1.0
}

/// Tell the worker what part of the graph is on screen, at most once a frame, and only when the
/// visible set could change: a pan smaller than half the margin the scene keeps around the
/// viewport, or a small zoom, cannot bring a new node in. The worker answers with the graph view
/// alone (`Worker::build_canvas`).
pub fn send_viewport(ctx: &Ctx, vp: Viewport) {
    let want = vp;
    let last = SENT.with(|s| *s.borrow());
    if let Some(l) = last {
        if near(&want, &l) {
            return;
        }
    }
    let pending = PENDING.with(Rc::clone);
    let was_waiting = pending.borrow_mut().replace(want).is_some();
    if was_waiting {
        return;
    }
    let ctx = ctx.clone();
    slint::Timer::single_shot(Duration::from_millis(16), move || {
        if let Some(v) = pending.borrow_mut().take() {
            SENT.with(|s| *s.borrow_mut() = Some(v));
            ctx.send(Cmd::Viewport(v));
        }
    });
}

/// Another folder is on screen: what was sent, and a move waiting for its frame, were for the one
/// before.
pub fn forget_viewport() {
    SENT.with(|s| *s.borrow_mut() = None);
    PENDING.with(|p| *p.borrow_mut() = None);
}

fn msg(m: Msg) -> Cmd {
    Cmd::Page(PageMsg::Harness(m))
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    // The canvas of this page and of Maps asks here for its fitted view.
    ui.global::<GraphFit>().on_fit(|f, w, h| match hv_core::layout::fit(
        Frame { x: f.x, y: f.y, w: f.w, h: f.h, focus: (f.focus_x, f.focus_y) },
        w,
        h,
    ) {
        Some(f) => GraphFitData { ok: true, zoom: f.zoom, pan_x: f.pan_x, pan_y: f.pan_y },
        None => GraphFitData::default(),
    });
    let g = ui.global::<HarnessState>();
    ROWS.with(|r| {
        g.set_nodes(r.scene.nodes.model());
        g.set_edges(r.scene.edges.model());
        g.set_labels(r.scene.labels.model());
        g.set_live(r.scene.live.model());
        g.set_legend(r.legend.model());
        g.set_list(r.list.model());
        g.set_columns(r.columns.model());
        g.set_matches(r.matches.model());
    });
    // Every selection goes through `Selection.select`: the graph, its list, and a neighbour
    // clicked in the detail pane. The detail pane follows `Selection.node`; the graph's trace and
    // the pane's title follow the worker's answer to `Msg::Select`.
    let (c, weak) = (ctx.clone(), ui.as_weak());
    ui.global::<Selection>().on_select(move |id| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Selection>().set_node(id.clone());
        }
        c.send(msg(Msg::Select(id.to_string())));
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_select(move |id| {
        // A folded card opens; it is no node, so the selection and the detail pane do not change.
        if id.starts_with(CLUSTER_PREFIX) {
            c.send(msg(Msg::Select(id.to_string())));
            return;
        }
        if let Some(ui) = weak.upgrade() {
            ui.global::<Selection>().invoke_select(id);
        }
    });
    let c = ctx.clone();
    g.on_step(move |d| {
        if let Some(d) = Dir::parse(&d) {
            c.send(msg(Msg::Step(d)));
        }
    });
    let c = ctx.clone();
    g.on_hover(move |id| c.send(Cmd::Hover(id.to_string())));
    let c = ctx.clone();
    g.on_set_search(move |q| c.send(msg(Msg::Search(q.to_string()))));
    let c = ctx.clone();
    g.on_show_kind(move |k, on| c.send(msg(Msg::ShowKind(k.to_string(), on))));
    let c = ctx.clone();
    g.on_set_arrangement(move |a| c.send(msg(Msg::SetArrangement(a.to_string()))));
    let c = ctx.clone();
    g.on_set_lines(move |l| c.send(msg(Msg::SetLines(l.to_string()))));
    let c = ctx.clone();
    g.on_all_lines(move |on| c.send(msg(Msg::AllLines(on))));
    let c = ctx.clone();
    g.on_fold_column(move |col, on| c.send(msg(Msg::FoldColumn(col.max(0) as u32, on))));
    let c = ctx.clone();
    g.on_set_narrow(move |on| c.send(msg(Msg::Narrow(on))));
    let c = ctx.clone();
    g.on_fold_all(move |on| c.send(msg(Msg::FoldAll(on))));
    let c = ctx.clone();
    g.on_show_list(move |on| c.send(msg(Msg::ShowList(on))));
    let c = ctx.clone();
    g.on_group_list(move |by| c.send(msg(Msg::GroupList(by.to_string()))));
    let c = ctx.clone();
    g.on_open_group(move |key, open| c.send(msg(Msg::OpenGroup(key.to_string(), open))));
    let c = ctx.clone();
    g.on_metrics(move |cell, upper, wide| c.send(msg(Msg::Metrics(Metrics { cell, upper, wide, ..Metrics::default() }))));
    let c = ctx.clone();
    g.on_moved(move |id, x, y| c.send(msg(Msg::Moved { id: id.to_string(), x, y })));
    let c = ctx.clone();
    g.on_arrange(move || c.send(msg(Msg::Arrange)));
    let c = ctx.clone();
    g.on_viewport(move |x, y, width, height, zoom| send_viewport(&c, Viewport { x, y, width, height, zoom }));
    let weak = ui.as_weak();
    g.on_open_repo(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Dialogs>().set_open(s("repo"));
        }
    });
    set_key(ui);
    // The worker reports the selection back after a step; the detail pane follows `Selection`.
}

/// Fill the Key in the UI language: at the start, and when the language changes.
pub fn set_key(ui: &AppWindow) {
    let rows = hv_core::view::key::groups().into_iter().flat_map(|g| {
        let title = GraphKeyRow { sample: s("title"), text: txt(&g.title), ..GraphKeyRow::default() };
        std::iter::once(title).chain(g.rows.into_iter().map(|r| GraphKeyRow {
            sample: s(r.sample),
            value: s(&r.value),
            icon: s(if r.sample == "node" { kind_outline(&r.value) } else { "" }),
            label: txt(&r.label),
            badge: txt(&r.badge),
            state: s(r.state),
            text: txt(&r.text),
        }))
    });
    ui.global::<HarnessState>().set_key_rows(slint::ModelRc::new(slint::VecModel::from(rows.collect::<Vec<_>>())));
}

/// The frame of a scene as the canvas takes it.
pub fn frame(f: &Frame) -> GraphFrame {
    GraphFrame { x: f.x, y: f.y, w: f.w, h: f.h, focus_x: f.focus.0, focus_y: f.focus.1 }
}

fn file_row(r: &TreeRow) -> FileRow {
    FileRow {
        depth: int(r.depth as i64),
        folder: r.folder,
        expanded: r.expanded,
        key: s(&r.key),
        name: txt(&r.name),
        note: txt(&r.note),
        full: txt(&r.full),
        kind: s(&r.kind),
        kind_label: txt(&r.kind_label),
        badge: txt(&r.badge),
        tone: s(&r.tone),
        disabled: r.disabled,
        count: int(r.count as i64),
        links_in: int(r.links.0 as i64),
        links_out: int(r.links.1 as i64),
        selected: r.selected,
        parent: int(r.parent as i64),
    }
}

pub fn list_rows(rows: &[ListRow]) -> Vec<GraphListRow> {
    rows.iter()
        .map(|r| GraphListRow {
            id: s(&r.id),
            label: txt(&r.label),
            kind: s(&r.kind),
            kind_label: txt(&r.kind_label),
            badge: txt(&r.badge),
            tone: s(&r.tone),
            disabled: r.disabled,
            selected: r.selected,
        })
        .collect()
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<HarnessState>();
    g.set_status(match v.status {
        Status::Loading => 0,
        Status::Empty => 1,
        Status::Normal => 2,
        Status::Error => 3,
    });
    g.set_message(txt(&v.message));
    g.set_frame(frame(&v.scene.frame));
    g.set_total(int(v.shown_nodes as i64));
    g.set_arrangement(s(v.arrangement.as_str()));
    g.set_lines(s(v.lines.as_str()));
    let [x, y, w, h] = v.selected_box;
    g.set_selected_box(GraphFrame { x, y, w, h, ..GraphFrame::default() });
    g.set_quiet(v.quiet);
    g.set_still_lines(crate::app::software_renderer() && v.links > hv_core::layout::QUIET_ABOVE);
    g.set_links(int(v.links as i64));
    g.set_can_expand(v.can_expand);
    g.set_can_collapse(v.can_collapse);
    g.set_selected_folded(v.selected_folded);
    g.set_list_mode(v.list_mode);
    g.set_list_by_kind(v.list_by_kind);
    let c = &v.list_columns;
    g.set_list_columns(FileColumns { name: c.name, depth: int(c.depth as i64), kind: c.kind, state: c.state });
    g.set_search(s(&v.search));
    g.set_match_count(int(v.match_count as i64));
    g.set_selected(s(&v.selected));
    g.set_selected_label(txt(&v.selected_label));
    g.set_hidden_nodes(int(v.hidden_nodes as i64));
    g.set_diagnostics(txt(v.diagnostics.join(" ")));
    // A step on the worker moved the selection: the detail pane follows it.
    let sel = ui.global::<Selection>();
    if !v.selected.is_empty() && !v.selected_folded && sel.get_node() != v.selected.as_str() {
        sel.set_node(s(&v.selected));
    }
    ROWS.with(|r| {
        r.scene.sync(&v.scene);
        let heads = v.columns.iter().map(|c| GraphColumnData {
            col: int(c.col as i64),
            x: c.x,
            w: c.w,
            left: c.left,
            right: c.right,
            icon: c.kinds.first().map(|k| s(k)).unwrap_or_default(),
            label: txt(&c.label),
            count: int(c.count as i64),
            folded: c.folded,
            foldable: c.foldable,
            lit: c.lit,
            fan: txt(&c.fan),
            way: s(c.way),
        });
        r.columns.sync(heads.collect());
        let legend: Vec<GraphLegendData> = v
            .legend
            .iter()
            // A kind this repository lacks has nothing to filter.
            .filter(|l| l.present)
            .map(|l| GraphLegendData {
                kind: s(&l.kind),
                label: txt(&l.label),
                count: int(l.count as i64),
                shown: l.shown,
            })
            .collect();
        r.legend.sync(legend);
        r.list.sync(v.list.iter().map(file_row).collect());
        r.matches.sync(list_rows(&v.matches));
    });
    // After the rows: the list brings this one into view.
    g.set_list_at(v.list.iter().position(|r| r.selected).map_or(-1, |i| int(i as i64)));
    // The fitted view follows a new repository, arrangement or filter, not every rebuild. Set
    // last, after the content size it fits.
    g.set_fit_key((v.fit_key as u32) as i32);
    // A dropped node has its new place in this view.
    g.set_drag_id(s(""));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resize_asks_the_worker_again_and_a_small_pan_does_not() {
        let last = Viewport { x: 0.0, y: 0.0, width: 1200.0, height: 600.0, zoom: 1.0 };
        assert!(near(&Viewport { x: 30.0, ..last }, &last));
        assert!(!near(&Viewport { x: 300.0, ..last }, &last));
        assert!(!near(&Viewport { width: 1270.0, ..last }, &last));
        assert!(!near(&Viewport { height: 570.0, ..last }, &last));
    }
}
