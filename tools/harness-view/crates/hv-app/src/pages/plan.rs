//! The Plan page (slice B1): callbacks to `view::plan::Msg`, and the view into `PlanState`.

use super::Ctx;
use crate::convert::{int, s, txt};
use crate::state::{Rows, UiState};
use crate::table::{self, Table};
use crate::worker::Cmd;
use crate::{AppWindow, Dialogs, FactRow, MdBlock, Nav, PlanDetail, PlanRow, PlanState, PlanWidest, Selection, TableChip};
use hv_core::i18n::trf;
use hv_core::view::assess::{self, What};
use hv_core::view::links::Go;
use hv_core::view::plan::tree::{self, By, Col, Kind};
use hv_core::view::plan::{Detail, Msg, Status, Tab, View, DRIFT, status_label};
use hv_core::view::{Msg as PageMsg, PageId};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};

#[derive(Default)]
struct PlanRows {
    blocks: Rows<MdBlock>,
    detail: Rows<MdBlock>,
    facts: Rows<FactRow>,
    rows: Rows<PlanRow>,
    chips: Rows<TableChip>,
    board: Table,
    /// The width of the preview last taken from the settings: only another one moves the splitter.
    pane: Cell<Option<u32>>,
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
        g.set_facts(r.facts.model());
        g.set_rows(r.rows.model());
        g.set_chips(r.chips.model());
    });
    let c = ctx.clone();
    let tell = move |m: Msg| c.send(Cmd::Page(PageMsg::Plan(m)));
    let t = tell.clone();
    g.on_show_tab(move |i| t(Msg::Show(Tab::from_index(i))));
    let t = tell.clone();
    g.on_find(move |x| t(Msg::Search(x.to_string())));
    let t = tell.clone();
    g.on_filter(move |x| t(Msg::Filter(x.to_string())));
    let t = tell.clone();
    g.on_clear(move || t(Msg::Clear));
    let t = tell.clone();
    g.on_sort_by(move |i| {
        if let Some(col) = Col::from_index(i) {
            t(Msg::Sort(col));
        }
    });
    let t = tell.clone();
    g.on_group_by(move |i| t(Msg::Group(By::from_index(i))));
    let t = tell.clone();
    g.on_fold(move |key, open| t(Msg::Fold(key.to_string(), open)));
    let t = tell.clone();
    g.on_fold_all(move |open| t(Msg::FoldAll(open)));
    let t = tell.clone();
    g.on_ask_board(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            t(Msg::BoardTable(m));
        }
    });
    let t = tell.clone();
    g.on_open(move |to, group| {
        t(Msg::In(group.to_string()));
        t(Msg::OpenLink(to.to_string()));
    });
    let t = tell.clone();
    g.on_close(move || t(Msg::Open(String::new())));
    let t = tell.clone();
    g.on_back(move || t(Msg::Back));
    let t = tell.clone();
    g.on_whole_file(move || t(Msg::WholeFile));
    let t = tell.clone();
    g.on_pane(move |w| t(Msg::Pane(w as u32)));
    let t = tell.clone();
    g.on_show_drift(move || {
        t(Msg::Show(Tab::Tasks));
        t(Msg::Clear);
        t(Msg::Filter(DRIFT.into()));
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
    g.on_open_link(move |h| tell(Msg::OpenLink(h.to_string())));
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
        r.rows.sync(v.tree.rows.iter().map(row).collect());
        r.chips.sync(v.chips.iter().map(|c| TableChip { key: s(&c.key), label: txt(&c.label), count: c.count as i32, on: c.on }).collect());
        g.set_board(r.board.data(&v.board_table, &v.board_chips, 1));
        let none = Detail::default();
        let d = v.detail.as_ref().unwrap_or(&none);
        let t = d.task.clone().unwrap_or_default();
        g.set_detail(PlanDetail {
            id: txt(&d.title),
            title: txt(&d.lead),
            text: txt(&d.text),
            status: s(tree::word(&t.status)),
            status_label: txt(status_label(&t.status)),
            drift: if t.drift { txt(trf("the task file says {}", &[&status_label(&t.file_status)])) } else { s("") },
            problems: txt(t.problems.join("\n")),
            node: s(&d.node),
            file: txt(&d.file),
            path: s(&d.file),
            section: d.section,
            note: txt(&d.note),
            back: d.back,
        });
        r.facts.sync(super::detail::fact_rows(&d.facts));
        r.detail.sync(super::detail::md_blocks(&d.blocks));
        g.set_detail_code(crate::code::doc(&d.code));
        if v.status == Status::Normal && r.pane.replace(Some(v.pane)) != Some(v.pane) {
            g.set_pane_w(if v.pane > 0 { v.pane as f32 } else { 480.0 });
        }
    });
    let w = &v.tree.widest;
    g.set_widest(PlanWidest { id: txt(&w.id), status: txt(&w.status), owner: txt(&w.owner), priority: txt(&w.priority), phase: txt(&w.phase) });
    g.set_of(s(crate::state::shown().map(|t| t.0.to_string()).unwrap_or_default()));
    g.set_search(s(&v.search));
    g.set_group(v.by.index());
    g.set_sort(v.sort.map_or(-1, |x| x.0.index()));
    g.set_descending(v.sort.is_some_and(|x| x.1));
    g.set_total(int(v.tasks.len() as i64));
    g.set_matched(int(v.tree.matched as i64));
    g.set_narrowed(v.tree.matched < v.tasks.len());
    g.set_notice(txt(&v.notice));
    // After the rows: it moves the list to one of them.
    g.set_at(v.at.map_or(-1, |i| i as i32));
}

fn row(r: &tree::Row) -> PlanRow {
    let go = match r.kind {
        Kind::Group => String::new(),
        _ if !r.task.is_empty() => Go::Task(r.task.clone()).href(),
        _ if !r.node.is_empty() => Go::Node(r.node.clone()).href(),
        _ => String::new(),
    };
    let words = |list: &[&str], by| list.iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(by);
    PlanRow {
        kind: match r.kind {
            Kind::Group => 0,
            Kind::Task => 1,
            Kind::Needs => 2,
            Kind::Needed => 3,
        },
        depth: r.depth as i32,
        key: s(&r.key),
        go: s(go),
        group: s(&r.group),
        name: txt(&r.name),
        title: txt(&r.title),
        tip: txt(words(&[&r.title, &r.mark], "\n")),
        spoken: s(words(&[&r.name, &r.title, &r.status_label, &r.owner, &r.priority], ", ")),
        status: s(tree::word(&r.status)),
        status_label: txt(&r.status_label),
        // A line may end between two owners.
        owner: txt(r.owner.replace('+', "+\u{200b}").replace('/', "/\u{200b}")),
        priority: txt(&r.priority),
        phase: txt(&r.phase),
        done: r.done as i32,
        total: r.total as i32,
        problem: r.problem,
        noted: !r.mark.is_empty() && !r.problem,
        can_open: r.can_open,
        expanded: r.expanded,
        selected: r.selected,
        parent: r.parent as i32,
        menu_kind: s(if r.menu.is_empty() { "" } else { "task" }),
        menu_key: s(&r.menu),
    }
}
