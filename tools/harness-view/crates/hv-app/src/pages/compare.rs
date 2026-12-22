//! The Compare page (issue #108): its buttons to `view::compare::Msg`, and the view into
//! `CompareState`. The folders the view wants read go to `jobs::compare`; its messages belong to
//! the app and not to the tab on screen, but for the two that ask which folder that is.

use super::Ctx;
use crate::convert::{int, path, s, texts, txt};
use crate::jobs::compare as job;
use crate::state::{Rows, UiState};
use crate::worker::{Cmd, Post};
use crate::{
    AppWindow, ChoiceItem, CompareChip, CompareHighlight, CompareNotice, ComparePart, CompareSide, CompareSource, CompareState, DiffRow, TableLine,
};
use hv_core::table;
use hv_core::view::compare::{Choice, Msg, SideDetail, SourceStatus, SourceView, Status, View, Which};
use hv_core::view::editors::DiffKind;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Default)]
struct Local {
    choices: Rows<ChoiceItem>,
    domains: Rows<ChoiceItem>,
    notices: Rows<CompareNotice>,
    highlights: Rows<CompareHighlight>,
    chips: Rows<CompareChip>,
    lines: Rows<TableLine>,
    widest: Rows<slint::SharedString>,
    diff: Rows<DiffRow>,
    /// The way to the worker; `None` for a preset, which reads nothing.
    ctx: Option<Ctx>,
    /// The folder behind each choice.
    folders: HashMap<String, PathBuf>,
    /// The folder and node of the open row on each side, and the row as text.
    places: [(PathBuf, String); 2],
    copy: String,
    /// The row whose files are being read.
    asked: Option<String>,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local::default());
}

fn which(b: bool) -> Which {
    if b { Which::B } else { Which::A }
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<CompareState>();
    LOCAL.with(|l| {
        let mut l = l.borrow_mut();
        g.set_choices(l.choices.model());
        g.set_domains(l.domains.model());
        g.set_notices(l.notices.model());
        g.set_highlights(l.highlights.model());
        g.set_chips(l.chips.model());
        g.set_table_lines(l.lines.model());
        g.set_table_widest(l.widest.model());
        g.set_diff(l.diff.model());
        l.ctx = crate::dev::read().preset.is_none().then(|| ctx.clone());
    });
    let send = |ctx: &Ctx, m: Msg| job::send(&ctx.app(), m);
    let c = ctx.clone();
    g.on_choose(move |b, value| {
        if let Some(folder) = LOCAL.with(|l| l.borrow().folders.get(value.as_str()).cloned()) {
            send(&c, Msg::Choose(which(b), folder));
        }
    });
    let c = ctx.clone();
    g.on_browse(move |b| {
        let title = if b { hv_core::i18n::tr("Choose folder B") } else { hv_core::i18n::tr("Choose folder A") };
        if let Some(folder) = rfd::FileDialog::new().set_title(title).pick_folder() {
            send(&c, Msg::Choose(which(b), folder));
        }
    });
    let c = ctx.clone();
    g.on_swap(move || send(&c, Msg::Swap));
    let c = ctx.clone();
    g.on_read_again(move || send(&c, Msg::Read(None)));
    let c = ctx.clone();
    g.on_read(move |b| send(&c, Msg::Read(Some(which(b)))));
    let c = ctx.clone();
    g.on_stop(move |b| send(&c, Msg::Cancel(which(b))));
    let c = ctx.clone();
    g.on_set_domain(move |d| send(&c, Msg::Domain(d.to_string())));
    let c = ctx.clone();
    g.on_set_everything(move |on| send(&c, Msg::Everything(on)));
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_look(move |n| {
        if let Some(ui) = w.upgrade() {
            ui.global::<CompareState>().set_search(s(""));
        }
        send(&c, Msg::Look(usize::try_from(n).unwrap_or(0)));
    });
    let c = ctx.clone();
    g.on_select(move |key| send(&c, Msg::Select(key.to_string())));
    let ask = move |ctx: &Ctx, m: table::Msg| send(ctx, Msg::Table(m));
    let c = ctx.clone();
    g.on_table_filter(move |k| ask(&c, table::Msg::Filter(k.to_string())));
    let c = ctx.clone();
    g.on_table_searched(move |q| ask(&c, table::Msg::Search(q.to_string())));
    let c = ctx.clone();
    g.on_table_group(move |on| ask(&c, table::Msg::Group(on)));
    let c = ctx.clone();
    g.on_table_sort_by(move |i| ask(&c, table::Msg::Sort(i.max(0) as usize)));
    let c = ctx.clone();
    g.on_table_fold(move |k| ask(&c, table::Msg::Fold(k.to_string())));
    let c = ctx.clone();
    g.on_table_show_page(move |n| ask(&c, table::Msg::Page(n.max(0) as usize)));
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_table_clear(move || {
        if let Some(ui) = w.upgrade() {
            ui.global::<CompareState>().set_search(s(""));
        }
        ask(&c, table::Msg::Clear);
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_show_in(move |b| {
        let (root, node) = LOCAL.with(|l| l.borrow().places[usize::from(b)].clone());
        if let Some(ui) = w.upgrade().filter(|_| !node.is_empty()) {
            crate::tabs::ask(&ui, &c, Cmd::Show { root, node });
        }
    });
    let w = ui.as_weak();
    g.on_copy(move || {
        if let Some(ui) = w.upgrade() {
            crate::actions::copy(&ui, &LOCAL.with(|l| l.borrow().copy.clone()));
        }
    });
}

/// Compare the folder of `tab` with another: the page opens on it.
pub fn with_tab(ui: &AppWindow, tab: &Post) {
    job::send(tab, Msg::With);
    ui.global::<crate::Nav>().invoke_navigate(hv_core::view::PageId::Compare.index());
}

fn source(v: &SourceView) -> CompareSource {
    CompareSource {
        value: s(&v.value),
        name: txt(&v.name),
        path: path(&v.path),
        status: match v.status {
            SourceStatus::NotChosen => 0,
            SourceStatus::Reading => 1,
            SourceStatus::Stopped => 2,
            SourceStatus::Ready => 3,
            SourceStatus::Failed => 4,
        },
        step: txt(&v.step),
        problem: path(&v.problem),
        score: txt(&v.score),
    }
}

fn choice(c: &Choice) -> ChoiceItem {
    ChoiceItem { value: s(&c.value), label: txt(&c.label), detail: txt(&c.detail), icon: s(""), on: false }
}

fn side(d: &SideDetail) -> CompareSide {
    let parts: Vec<ComparePart> = d.parts.iter().map(|p| ComparePart {
            label: txt(&p.label),
            text: path(&p.text),
            // A SHA-256 has no place to break.
            whole: p.text.len() == 64 && p.text.bytes().all(|b| b.is_ascii_hexdigit()),
        }).collect();
    CompareSide { name: txt(&d.name), file: path(&d.file), parts: ModelRc::new(VecModel::from(parts)), can_show: !d.node.is_empty() }
}

fn line(l: &table::Line) -> TableLine {
    let spoken = if l.group { format!("{}, {}", l.key, l.count) } else { l.cells.join(", ") };
    TableLine {
        group: l.group,
        key: s(&l.key),
        shown: txt(l.cells.first().map(String::as_str).unwrap_or_default()),
        cells: ModelRc::new(VecModel::from(texts(&l.cells))),
        tone: s(&l.tone),
        count: int(l.count as i64),
        folded: l.folded,
        spoken: txt(spoken),
        ..TableLine::default()
    }
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<CompareState>();
    g.set_status(match v.status {
        Status::Empty => 0,
        Status::Loading => 1,
        Status::Normal => 2,
        Status::Error => 3,
    });
    g.set_message(txt(&v.message));
    g.set_a(source(&v.a));
    g.set_b(source(&v.b));
    g.set_summary(txt(&v.summary));
    g.set_score_difference(txt(&v.score_difference));
    g.set_means(txt(&v.means));
    g.set_domain(s(&v.domain));
    g.set_everything(v.everything);
    g.set_empty_text(txt(&v.empty_text));
    let t = &v.table;
    g.set_table_grouped(t.grouped);
    g.set_table_sort(t.sort);
    g.set_table_descending(t.desc);
    g.set_table_page(int(t.page as i64));
    g.set_table_pages(int(t.pages as i64));
    g.set_table_total(int(t.total as i64));
    g.set_table_matched(int(t.matched as i64));
    g.set_has_detail(v.detail.is_some());
    let d = v.detail.unwrap_or_default();
    g.set_detail_key(s(&d.key));
    g.set_detail_title(txt(&d.title));
    g.set_detail_about(txt(&d.about));
    g.set_detail_state(txt(&d.state));
    g.set_detail_tone(s(&d.tone));
    g.set_detail_means(txt(&d.means));
    g.set_detail_note(txt(&d.lines_note));
    g.set_detail_a(side(&d.a));
    g.set_detail_b(side(&d.b));

    // The page's own requests are sent once `LOCAL` is free again.
    let (ctx, files) = LOCAL.with(|l| {
        let mut l = l.borrow_mut();
        l.folders = v.choices.iter().map(|c| (c.value.clone(), c.folder.clone())).collect();
        l.choices.sync(v.choices.iter().map(choice).collect());
        l.domains.sync(v.domains.iter().map(choice).collect());
        l.notices.sync(
            v.notices.iter().map(|n| CompareNotice { tone: s(&n.tone), title: txt(&n.title), message: txt(&n.message), refresh: n.refresh }).collect(),
        );
        l.highlights.sync(v.highlights.iter().map(|h| CompareHighlight { text: txt(&h.text), tone: s(h.tone) }).collect());
        l.chips.sync(
            v.chips
                .iter()
                .map(|c| CompareChip { key: s(&c.key), label: txt(&c.label), means: txt(&c.means), count: int(c.count as i64), on: c.on })
                .collect(),
        );
        l.lines.sync(t.lines.iter().map(line).collect());
        l.widest.sync(texts(&t.widest));
        l.diff.sync(
            d.lines
                .iter()
                .map(|x| DiffRow {
                    kind: match x.kind {
                        DiffKind::Same => 0,
                        DiffKind::Added => 1,
                        DiffKind::Removed => 2,
                        DiffKind::Skipped => 3,
                    },
                    text: txt(&x.text),
                })
                .collect(),
        );
        l.places = [(d.a.root, d.a.node), (d.b.root, d.b.node)];
        l.copy = d.copy;
        let asked = d.files.is_some().then(|| d.key.clone());
        let files = d.files.filter(|_| l.asked != asked);
        l.asked = asked;
        (l.ctx.clone(), files)
    });
    let Some(ctx) = ctx else { return };
    job::sync(&v.reads, &ctx.app());
    if let Some(files) = files {
        job::texts(d.key, files, ctx.app());
    }
    if v.start {
        job::send(&ctx.here(), Msg::Start);
    }
}
