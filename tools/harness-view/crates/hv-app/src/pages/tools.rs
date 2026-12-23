//! The Tools page (ADR 0013): callbacks to `view::tools::Msg`, and the view into `ToolsState`.

use super::Ctx;
use crate::convert::{int, s, txt};
use crate::state::{Rows, UiState};
use crate::table::{self, Table};
use crate::worker::Cmd;
use crate::{AppWindow, Dialogs, Fact, ToolDetail, ToolFile, ToolPart, ToolsState};
use hv_core::view::Msg as PageMsg;
use hv_core::view::tools::{Detail, Msg, Part, Status, View};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;

#[derive(Default)]
struct ToolsRows {
    table: Table,
    reasons: Rows<SharedString>,
    facts: Rows<Fact>,
    parts: Rows<ToolPart>,
    machine: Rows<SharedString>,
}

thread_local! {
    static ROWS: RefCell<ToolsRows> = RefCell::new(ToolsRows::default());
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<ToolsState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_reasons(r.reasons.model());
        g.set_facts(r.facts.model());
        g.set_parts(r.parts.model());
        g.set_machine(r.machine.model());
    });
    let c = ctx.clone();
    let tell = move |m: Msg| c.send(Cmd::Page(PageMsg::Tools(m)));
    let t = tell.clone();
    g.on_ask(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            t(Msg::Table(m));
        }
    });
    let t = tell.clone();
    g.on_open(move |id| t(Msg::Open(id.to_string())));
    let t = tell.clone();
    g.on_files(move |part| t(Msg::Files(part.to_string())));
    g.on_open_link(move |url| tell(Msg::OpenLink(url.to_string())));
    let weak = ui.as_weak();
    g.on_open_folder(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Dialogs>().set_open(s("repo"));
        }
    });
}

/// An address as it is drawn: without the scheme every one of them has.
fn shown(url: &str) -> SharedString {
    txt(url.strip_prefix("https://").unwrap_or(url).trim_end_matches('/'))
}

fn part(p: &Part) -> ToolPart {
    let files = p.files.iter().map(|f| ToolFile { path: s(&f.path), shown: txt(&f.path), note: txt(&f.note) });
    ToolPart {
        id: s(&p.id),
        name: txt(&p.name),
        state: txt(&p.state),
        tone: s(&p.tone),
        files: ModelRc::new(VecModel::from(files.collect::<Vec<_>>())),
        more: int(p.more as i64),
        unfolded: p.unfolded,
        warnings: ModelRc::new(VecModel::from(crate::convert::texts(&p.warnings))),
        limit: txt(&p.limit),
        condition: txt(&p.condition),
        url: s(&p.url),
        url_shown: shown(&p.url),
        read: txt(&p.read),
    }
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<ToolsState>();
    g.set_status(match v.status {
        Status::Loading => 0,
        Status::Empty => 1,
        Status::Normal => 2,
        Status::Error => 3,
    });
    g.set_message(txt(&v.message));
    g.set_has(txt(&v.has));
    g.set_lacks(txt(&v.lacks));
    g.set_no_guards(txt(&v.no_guards.title));
    g.set_no_guards_text(txt(&v.no_guards.text));
    g.set_diagnostics(txt(v.diagnostics.join(" ")));
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_table(r.table.data(&v.table, &v.chips, 0));
        let none = Detail::default();
        let d = v.detail.as_ref().unwrap_or(&none);
        r.reasons.sync(crate::convert::texts(&d.reasons));
        r.facts.sync(table::facts(&d.facts));
        r.parts.sync(d.parts.iter().map(part).collect());
        r.machine.sync(crate::convert::texts(&d.machine));
        g.set_detail(ToolDetail {
            id: s(&d.id),
            name: txt(&d.name),
            state: txt(&d.state),
            tone: s(&d.tone),
            guards: txt(&d.guards.title),
            guards_text: txt(&d.guards.text),
            docs: s(&d.docs),
            docs_shown: shown(&d.docs),
            docs_read: txt(&d.docs_read),
        });
    });
}
