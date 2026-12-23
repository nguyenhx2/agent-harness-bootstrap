//! The Tools page (ADR 0013): callbacks to `view::tools::Msg`, and the view into `ToolsState`.

use super::Ctx;
use crate::convert::{int, s, txt};
use crate::state::{Rows, UiState};
use crate::table::{self, Table};
use crate::jobs;
use crate::worker::{Cmd, Post};
use crate::{AppWindow, Dialogs, Fact, Said, SaidSection, ToolChangeState, ToolDetail, ToolFile, ToolPart, ToolsState};
use hv_core::view::Msg as PageMsg;
use hv_core::view::tabs::TabId;
use hv_core::view::tools::add::{self, Ask, Phase};
use hv_core::view::tools::{Detail, Msg, Part, Status, View};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default)]
struct ToolsRows {
    table: Table,
    reasons: Rows<SharedString>,
    facts: Rows<Fact>,
    parts: Rows<ToolPart>,
    machine: Rows<SharedString>,
    files: Table,
    cautions: Rows<Said>,
    sections: Rows<SaidSection>,
}

/// What the buttons act on: the folder on screen and the change in it.
#[derive(Default)]
struct Now {
    tab: Option<TabId>,
    root: PathBuf,
    /// The open tool has files of an earlier change.
    update: bool,
    /// The recorded tools whose files are behind.
    behind: Vec<String>,
    change: Option<(u64, Ask, Phase, Option<Arc<hv_core::tools::port::Plan>>)>,
    /// The numbers of the change begun last, and of the one confirmed last: a second click finds it
    /// taken, also before the page is drawn again.
    begun: u64,
    confirmed: u64,
}

thread_local! {
    static ROWS: RefCell<ToolsRows> = RefCell::new(ToolsRows::default());
    static NOW: RefCell<Now> = RefCell::new(Now::default());
}

/// Begin a change of the folder on screen: its page opens, and for files the job makes the plan.
fn begin(ui: &AppWindow, ctx: &Ctx, ask: Ask) {
    ui.global::<ToolChangeState>().set_typed(s(""));
    let (id, tab, root) = NOW.with(|n| {
        let mut n = n.borrow_mut();
        n.begun += 1;
        (n.begun, n.tab, n.root.clone())
    });
    let post = Post { tab, ..ctx.here() };
    post.send(Cmd::Page(PageMsg::Tools(Msg::Add(add::Msg::Begin(id, ask.clone())))));
    if let Ask::Files { tools, pointers, .. } = ask {
        jobs::tools::plan(post, id, root, tools, pointers);
    }
}

/// Hand the change on screen to the job, once.
fn confirm(ctx: &Ctx, typed: &str) {
    let taken = NOW.with(|n| {
        let mut n = n.borrow_mut();
        let (id, ask, phase, plan) = n.change.clone()?;
        if phase != Phase::Asking || n.confirmed == id {
            return None;
        }
        n.confirmed = id;
        Some((id, ask, plan, n.tab, n.root.clone()))
    });
    let Some((id, ask, plan, tab, root)) = taken else { return };
    let post = Post { tab, ..ctx.here() };
    post.send(Cmd::Page(PageMsg::Tools(Msg::Add(add::Msg::Confirmed(id)))));
    match (ask, plan) {
        (Ask::Undo, _) => jobs::tools::undo(post, id, root),
        (Ask::Files { .. }, Some(plan)) => jobs::tools::write(post, id, plan, typed.to_string()),
        (Ask::Files { .. }, None) => {}
    }
}

fn wire_change(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<ToolChangeState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_cautions(r.cautions.model());
        g.set_sections(r.sections.model());
    });
    let start = {
        let (c, weak) = (ctx.clone(), ui.as_weak());
        move |ask: Ask| {
            if let Some(ui) = weak.upgrade() {
                begin(&ui, &c, ask);
            }
        }
    };
    let b = start.clone();
    g.on_add(move |id| {
        let update = NOW.with(|n| n.borrow().update);
        b(Ask::Files { tools: vec![id.to_string()], update, pointers: None });
    });
    let b = start.clone();
    g.on_update_all(move || {
        let tools = NOW.with(|n| n.borrow().behind.clone());
        if !tools.is_empty() {
            b(Ask::Files { tools, update: true, pointers: None });
        }
    });
    let b = start.clone();
    g.on_undo(move || b(Ask::Undo));
    let b = start.clone();
    g.on_set_pointers(move |on| {
        if let Some((_, Ask::Files { tools, update, .. }, ..)) = NOW.with(|n| n.borrow().change.clone()) {
            b(Ask::Files { tools, update, pointers: Some(on) });
        }
    });
    g.on_retry(move || {
        if let Some((_, ask, ..)) = NOW.with(|n| n.borrow().change.clone()) {
            start(ask);
        }
    });
    let c = ctx.clone();
    g.on_confirm(move |typed| confirm(&c, &typed));
    let c = ctx.clone();
    g.on_leave(move || {
        let (tab, planning) = NOW.with(|n| (n.borrow().tab, n.borrow().change.as_ref().is_some_and(|c| c.2 == Phase::Planning)));
        if planning {
            jobs::ops::cancel(tab);
        }
        c.send(Cmd::Page(PageMsg::Tools(Msg::Add(add::Msg::Leave))));
    });
    let c = ctx.clone();
    g.on_ask(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            c.send(Cmd::Page(PageMsg::Tools(Msg::Add(add::Msg::Table(m)))));
        }
    });
}

fn said((name, text): &(String, String)) -> Said {
    Said { name: txt(name), text: txt(text) }
}

fn apply_change(ui: &AppWindow, rows: &ToolsRows, v: Option<&add::ChangeView>) {
    let g = ui.global::<ToolChangeState>();
    g.set_open(v.is_some());
    let none = add::ChangeView::default();
    let v = v.unwrap_or(&none);
    g.set_phase(s(match v.phase {
        Phase::Planning => "planning",
        Phase::Asking => "asking",
        Phase::Writing => "writing",
        Phase::Done => "done",
        Phase::Partly => "partly",
        Phase::Failed => "failed",
    }));
    g.set_title(txt(&v.title));
    g.set_subtitle(txt(&v.subtitle));
    g.set_tone(s(&v.tone));
    g.set_said(txt(&v.said));
    g.set_said_text(txt(&v.said_text));
    g.set_phrase(s(&v.phrase));
    g.set_phrase_shown(txt(&v.phrase));
    g.set_asks_pointers(v.pointers.is_some());
    g.set_pointers(v.pointers.unwrap_or(true));
    g.set_action(txt(&v.action));
    g.set_ready(v.ready);
    g.set_undoes(v.ask == Some(Ask::Undo));
    g.set_deletes(v.deletes);
    g.set_can_retry(v.can_retry);
    g.set_can_undo(v.can_undo);
    rows.cautions.sync(v.cautions.iter().map(said).collect());
    let section = |x: &add::Section| SaidSection { title: txt(&x.title), lines: ModelRc::new(VecModel::from(x.lines.iter().map(said).collect::<Vec<_>>())) };
    rows.sections.sync(v.sections.iter().map(section).collect());
    g.set_files(rows.files.data(&v.table, &v.chips, 0));
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    wire_change(ui, ctx);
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
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        n.tab = crate::state::shown();
        n.root = v.root.clone();
        n.update = v.detail.as_ref().is_some_and(|d| d.offer.update);
        n.behind = v.earlier.behind.clone();
        n.change = v.change.as_ref().and_then(|c| Some((c.id, c.ask.clone()?, c.phase, c.plan.clone())));
    });
    g.set_earlier(txt(&v.earlier.text));
    g.set_earlier_unfinished(v.earlier.unfinished);
    g.set_earlier_undo(v.earlier.undo);
    g.set_earlier_behind(!v.earlier.behind.is_empty());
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
        apply_change(ui, &r, v.change.as_ref());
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
            action: txt(&d.offer.action),
            can_act: d.offer.enabled,
            why: txt(&d.offer.why),
        });
    });
}
