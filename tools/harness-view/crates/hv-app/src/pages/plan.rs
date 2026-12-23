//! The Plan page (slice B1): callbacks to `view::plan::Msg`, and the view into `PlanState`.

use super::Ctx;
use crate::convert::{int, s, txt};
use crate::state::{Rows, UiState};
use crate::table::{self, Table};
use crate::worker::Cmd;
use crate::{AppWindow, Dialogs, Fact, MdBlock, Nav, PlanDetail, PlanState, Selection};
use hv_core::i18n::{tr, trf};
use hv_core::view::assess::{self, What};
use hv_core::view::plan::{DRIFT, Detail, Msg, Status, Tab, View, status_label};
use hv_core::view::{Msg as PageMsg, PageId};
use slint::ComponentHandle;
use std::cell::RefCell;

#[derive(Default)]
struct PlanRows {
    blocks: Rows<MdBlock>,
    detail: Rows<MdBlock>,
    plan_facts: Rows<Fact>,
    file_facts: Rows<Fact>,
    tasks: Table,
    board: Table,
}

thread_local! {
    static ROWS: RefCell<PlanRows> = RefCell::new(PlanRows::default());
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<PlanState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_blocks(r.blocks.model());
        g.set_detail_blocks(r.detail.model());
        g.set_plan_facts(r.plan_facts.model());
        g.set_file_facts(r.file_facts.model());
    });
    let c = ctx.clone();
    let tell = move |m: Msg| c.send(Cmd::Page(PageMsg::Plan(m)));
    let t = tell.clone();
    g.on_show_tab(move |i| t(Msg::Show(Tab::from_index(i))));
    let t = tell.clone();
    g.on_ask(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            t(Msg::Table(m));
        }
    });
    let t = tell.clone();
    g.on_ask_board(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            t(Msg::BoardTable(m));
        }
    });
    let t = tell.clone();
    g.on_open(move |id| t(Msg::Open(id.to_string())));
    let t = tell.clone();
    g.on_show_drift(move || {
        t(Msg::Show(Tab::Tasks));
        t(Msg::Table(hv_core::table::Msg::Clear));
        t(Msg::Table(hv_core::table::Msg::Filter(DRIFT.into())));
    });
    let c = ctx.clone();
    g.on_copy(move |key| c.send(Cmd::CopyPrompt(if key.is_empty() { What::Board } else { What::One(key.to_string()) })));
    let (c, weak) = (ctx.clone(), ui.as_weak());
    g.on_assess(move || {
        let Some(ui) = weak.upgrade() else { return };
        // The rules of the board start with this; the search looks at the rule too.
        c.send(Cmd::Page(PageMsg::Assess(assess::Msg::Find("BRD-".into()))));
        ui.global::<Nav>().invoke_navigate(PageId::Assess.index());
    });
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
    g.set_tab(v.tab.index());
    g.set_board_count(int(v.board.len() as i64));
    g.set_drift(int(v.tasks.iter().filter(|t| t.drift).count() as i64));
    g.set_diagnostics(txt(v.diagnostics.join(" ")));
    ROWS.with(|r| {
        let r = r.borrow();
        r.blocks.sync(super::detail::md_blocks(&v.blocks));
        g.set_tasks(r.tasks.data(&v.table, &v.chips, 0));
        g.set_board(r.board.data(&v.board_table, &v.board_chips, 1));
        let none = Detail::default();
        let d = v.detail.as_ref().unwrap_or(&none);
        let t = &d.task;
        g.set_detail(PlanDetail {
            id: s(&t.id),
            title: txt(&d.lead),
            text: txt(&d.text),
            status: s(&t.status),
            status_label: txt(status_label(&t.status)),
            drift: if t.drift { txt(trf("the task file says {}", &[&status_label(&t.file_status)])) } else { s("") },
            node: s(&t.node),
            file: txt(&d.file),
            path: s(&d.file),
            note: txt(&d.note),
        });
        let facts = [(tr("Owner"), &t.owner), (tr("Phase"), &t.phase), (tr("Priority"), &t.priority), (tr("Waits for"), &t.deps)];
        r.plan_facts.sync(facts.into_iter().filter(|f| !f.1.is_empty()).map(|(name, value)| Fact { name: txt(name), value: txt(value) }).collect());
        r.file_facts.sync(table::facts(&d.facts));
        r.detail.sync(super::detail::md_blocks(&d.blocks));
    });
}
