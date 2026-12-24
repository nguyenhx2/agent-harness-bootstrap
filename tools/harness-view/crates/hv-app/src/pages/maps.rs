//! The Maps page: callbacks to `view::maps::Msg`, and the view into `MapsState`. The canvas
//! models are shared with the Harness page.

use super::Ctx;
use super::harness::SceneRows;
use crate::convert::{int, s, txt};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{AppWindow, Dialogs, MapsSource, MapsState};
use hv_core::layout::{Dir, Metrics, Viewport};
use hv_core::view::Msg as PageMsg;
use hv_core::view::maps::{Msg, Status, View};
use slint::ComponentHandle;

#[derive(Default)]
struct MapsRows {
    scene: SceneRows,
    sources: Rows<MapsSource>,
    expanded: Rows<slint::SharedString>,
}

thread_local! {
    static ROWS: MapsRows = MapsRows::default();
}

fn msg(m: Msg) -> Cmd {
    Cmd::Page(PageMsg::Maps(m))
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<MapsState>();
    ROWS.with(|r| {
        g.set_nodes(r.scene.nodes.model());
        g.set_edges(r.scene.edges.model());
        g.set_labels(r.scene.labels.model());
        g.set_live(r.scene.live.model());
        g.set_sources(r.sources.model());
        g.set_expanded(r.expanded.model());
    });
    let c = ctx.clone();
    g.on_set_source(move |id| c.send(msg(Msg::SetSource(id.to_string()))));
    let c = ctx.clone();
    g.on_select(move |id| c.send(msg(Msg::Select(id.to_string()))));
    let c = ctx.clone();
    g.on_step(move |d| {
        if let Some(d) = Dir::parse(&d) {
            c.send(msg(Msg::Step(d)));
        }
    });
    let c = ctx.clone();
    g.on_collapse(move |grp| c.send(msg(Msg::Collapse(grp.to_string()))));
    let c = ctx.clone();
    g.on_collapse_all(move || c.send(msg(Msg::CollapseAll)));
    let c = ctx.clone();
    g.on_set_arrangement(move |a| c.send(msg(Msg::SetArrangement(a.to_string()))));
    let c = ctx.clone();
    g.on_set_lines(move |l| c.send(msg(Msg::SetLines(l.to_string()))));
    let c = ctx.clone();
    g.on_metrics(move |cell, upper, wide| c.send(msg(Msg::Metrics(Metrics { cell, upper, wide, ..Metrics::default() }))));
    let (c, weak) = (ctx.clone(), ui.as_weak());
    g.on_viewport(move |x, y, width, height, zoom| {
        if let Some(ui) = weak.upgrade() {
            crate::viewport::send(&ui, &c, Viewport { x, y, width, height, zoom });
        }
    });
    let weak = ui.as_weak();
    g.on_open_repo(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Dialogs>().set_open(s("repo"));
        }
    });
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<MapsState>();
    g.set_status(match v.status {
        Status::Loading => 0,
        Status::Empty => 1,
        Status::Normal => 2,
        Status::Error => 3,
    });
    g.set_message(txt(&v.message));
    g.set_source(s(&v.source));
    g.set_file(txt(&v.file));
    g.set_state(s(&v.state));
    g.set_notice_title(txt(&v.notice_title));
    g.set_notice(txt(&v.notice));
    // Shown in a selectable field the user copies into a terminal: the hyphens stay ASCII.
    g.set_command(s(&v.command));
    g.set_frame(super::harness::frame(&v.scene.frame));
    g.set_total(int(v.scene.total as i64));
    g.set_file_nodes(int(v.file_nodes as i64));
    g.set_file_edges(int(v.file_edges as i64));
    g.set_clustered(v.clustered);
    g.set_arrangement(s(v.arrangement.as_str()));
    g.set_lines(s(v.lines.as_str()));
    g.set_selected(s(&v.selected));
    g.set_selected_label(txt(&v.selected_label));
    g.set_diagnostics(txt(v.diagnostics.join(" ")));
    ROWS.with(|r| {
        r.scene.sync(&v.scene);
        r.sources.sync(
            v.sources
                .iter()
                .map(|x| MapsSource { id: s(&x.id), label: txt(&x.label), state: s(&x.state), selected: x.selected })
                .collect(),
        );
        r.expanded.sync(v.expanded.iter().map(s).collect());
    });
    let key = (v.fit_key as u32) as i32;
    let refit = g.get_fitted() != key;
    g.set_fit_key(key);
    if let Some(again) = crate::viewport::shown(v.viewport, v.asked, refit) {
        g.invoke_viewport(again.x, again.y, again.width, again.height, again.zoom);
    }
}
