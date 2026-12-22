//! The Plan page (slice B1): callbacks to `view::plan::Msg`, and the view into `PlanState`.

use super::Ctx;
use crate::convert::{int, s, txt};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{AppWindow, Dialogs, MdBlock, Nav, PlanCount, PlanFinding, PlanState, PlanTask, Selection};
use hv_core::i18n::tr;
use hv_core::view::plan::{Msg, Status, View};
use hv_core::view::{Msg as PageMsg, PageId};
use slint::ComponentHandle;
use std::cell::RefCell;

#[derive(Default)]
struct PlanRows {
    blocks: Rows<MdBlock>,
    tasks: Rows<PlanTask>,
    counts: Rows<PlanCount>,
    board: Rows<PlanFinding>,
}

thread_local! {
    static ROWS: RefCell<PlanRows> = RefCell::new(PlanRows::default());
}

/// A board state in the UI language; anything the board does not define stays as written.
fn status_label(status: &str) -> String {
    match status {
        "Planned" => tr("Planned"),
        "Active" => tr("Active"),
        "Blocked" => tr("Blocked"),
        "Pending" => tr("Pending"),
        "Done" => tr("Done"),
        "Canceled" => tr("Canceled"),
        other => other.to_string(),
    }
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<PlanState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_blocks(r.blocks.model());
        g.set_tasks(r.tasks.model());
        g.set_counts(r.counts.model());
        g.set_board(r.board.model());
    });
    let c = ctx.clone();
    g.on_set_filter(move |f| c.send(Cmd::Page(PageMsg::Plan(Msg::Filter(f.to_string())))));
    let c = ctx.clone();
    g.on_open_link(move |h| c.send(Cmd::Page(PageMsg::Plan(Msg::OpenLink(h.to_string())))));
    let weak = ui.as_weak();
    g.on_jump(move |node| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<Selection>().set_node(node);
        ui.global::<Nav>().invoke_navigate(PageId::Harness.index());
    });
    let weak = ui.as_weak();
    g.on_open_repo(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Dialogs>().set_open(s("repo"));
        }
    });
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<PlanState>();
    g.set_status(match v.status {
        Status::Loading => 0,
        Status::Empty => 1,
        Status::NoPlan => 2,
        Status::Normal => 3,
        Status::Error => 4,
    });
    g.set_message(txt(&v.message));
    g.set_file(txt(&v.file));
    g.set_title(txt(&v.title));
    g.set_total_tasks(int(v.total_tasks as i64));
    g.set_filter(s(&v.filter));
    g.set_diagnostics(txt(v.diagnostics.join(" ")));
    ROWS.with(|r| {
        let r = r.borrow();
        r.blocks.sync(super::detail::md_blocks(&v.blocks));
        r.tasks.sync(
            v.tasks
                .iter()
                .map(|t| PlanTask {
                    id: txt(&t.id),
                    title: txt(&t.title),
                    owner: txt(&t.owner),
                    phase: txt(&t.phase),
                    priority: txt(&t.priority),
                    status: s(&t.status),
                    status_label: txt(status_label(&t.status)),
                    node: s(&t.node),
                    file_status: txt(status_label(&t.file_status)),
                    drift: t.drift,
                })
                .collect(),
        );
        r.counts.sync(
            v.counts
                .iter()
                .map(|c| PlanCount { status: s(&c.status), label: txt(status_label(&c.status)), count: int(c.count as i64) })
                .collect(),
        );
        r.board.sync(
            v.board
                .iter()
                .map(|f| PlanFinding {
                    severity: s(&f.severity),
                    rubric: txt(&f.rubric),
                    title: txt(&f.title),
                    evidence: txt(&f.evidence),
                    node: s(&f.node),
                })
                .collect(),
        );
    });
}
