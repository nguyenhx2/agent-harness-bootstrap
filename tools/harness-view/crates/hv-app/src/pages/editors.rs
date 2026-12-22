//! The editors (slice B2): the detail pane's edit and toggle buttons, the four editor dialogs, and
//! `view::editors::View` into the editors' global, `EditorState` (ui/parts/editors.slint). The
//! toggle asks in the shared ConfirmDialog under the purpose "toggle" (src/confirm.rs): its plan
//! is the list of files, a HARD item needs the typed phrase, and a toggle that fails keeps the
//! dialog open with the reason.
//!
//! A text the user types is sent to the worker as it changes, and the field is written back only
//! when an editor opens, or after a completion or an insert (which change the new-step box), so
//! a view built from an older keystroke never moves the caret or undoes the newest one.

use super::Ctx;
use crate::convert::{s, txt};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{AppWindow, ConfirmDialogState, DetailState, Dialogs, CheckGroup, ChoiceItem, DiffRow, EditorState, StepItem};
use hv_core::i18n::{tr, trf};
use hv_core::view::editors::{category_name, Choice, CATEGORIES, DiffKind, Msg, Open, Tier, ToggleView, View};
use hv_core::view::Msg as PageMsg;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;

#[derive(Default)]
struct EditorRows {
    diff: Rows<DiffRow>,
    steps: Rows<StepItem>,
    models: Rows<ChoiceItem>,
    efforts: Rows<ChoiceItem>,
    entries: Rows<ChoiceItem>,
    vendors: Rows<ChoiceItem>,
    files: Rows<SharedString>,
}

/// The editor last shown, whether hv-core is about to change the new-step box, and whether the
/// last view held a toggle (the dialog opens on the change, so a view built before a Cancel
/// reached the worker does not open it again).
#[derive(Default)]
struct Shown {
    open: Option<(Open, String)>,
    insert_from_core: bool,
    /// The reference fields' revision last written (`ReferenceView::rev`).
    ref_rev: u32,
    toggle: bool,
}

thread_local! {
    static ROWS: RefCell<EditorRows> = RefCell::new(EditorRows::default());
    static SHOWN: RefCell<Shown> = RefCell::new(Shown::default());
}

fn dialog(open: Open) -> &'static str {
    match open {
        Open::Steps => "steps",
        Open::Roster => "roster",
        Open::Reference => "reference",
        Open::Instruction => "instruction",
        Open::None => "",
    }
}

fn sent(f: impl FnOnce(&mut Shown)) {
    SHOWN.with(|sh| f(&mut sh.borrow_mut()));
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<EditorState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_diff(r.diff.model());
        g.set_steps(r.steps.model());
        g.set_models(r.models.model());
        g.set_efforts(r.efforts.model());
        g.set_ref_entries(r.entries.model());
        g.set_ref_vendors(r.vendors.model());
    });
    let send = |ctx: &Ctx, m: Msg| ctx.send(Cmd::Page(PageMsg::Editors(m)));

    // The detail pane's buttons act on the node it shows.
    let d = ui.global::<DetailState>();
    let (c, w) = (ctx.clone(), ui.as_weak());
    d.on_edit_steps(move || {
        if let Some(ui) = w.upgrade() {
            send(&c, Msg::OpenSteps(ui.global::<DetailState>().get_id().to_string()));
        }
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    d.on_edit_roster(move || {
        if let Some(ui) = w.upgrade() {
            send(&c, Msg::OpenRoster(ui.global::<DetailState>().get_id().to_string()));
        }
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    d.on_edit_instruction(move || {
        if let Some(ui) = w.upgrade() {
            send(&c, Msg::OpenInstruction(ui.global::<DetailState>().get_id().to_string()));
        }
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    d.on_toggle(move || {
        if let Some(ui) = w.upgrade() {
            send(&c, Msg::Toggle(ui.global::<DetailState>().get_id().to_string()));
        }
    });
    // The toggle's answer. Accepting waits for hv-core: the dialog closes when the view's toggle
    // does, and stays open with the problem when the toggle fails.
    let c = ctx.clone();
    crate::confirm::register(
        TOGGLE,
        move |ui| {
            let g = ui.global::<ConfirmDialogState>();
            send(&c, Msg::ToggleReason(g.get_note().to_string()));
            send(&c, Msg::ToggleConfirm(g.get_typed().to_string()));
        },
        {
            let c = ctx.clone();
            move |ui| {
                crate::confirm::close(ui);
                send(&c, Msg::ToggleCancel);
            }
        },
    );

    let c = ctx.clone();
    g.on_step_move(move |group, from, to| {
        if to >= 0 {
            send(&c, Msg::StepMove { group: group as usize, from: from as usize, to: to as usize });
        }
    });
    let c = ctx.clone();
    g.on_step_enabled(move |group, index, on| send(&c, Msg::StepEnabled { group: group as usize, index: index as usize, on }));
    let c = ctx.clone();
    g.on_step_retitle(move |group, index, text| {
        send(&c, Msg::StepRetitle { group: group as usize, index: index as usize, text: text.to_string() })
    });
    let c = ctx.clone();
    g.on_insert_edited(move |t| send(&c, Msg::InsertText(t.to_string())));
    let c = ctx.clone();
    g.on_pick(move |i| {
        sent(|sh| sh.insert_from_core = true);
        send(&c, Msg::PickSuggestion(i.max(0) as usize));
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_step_insert(move |group| {
        // The box may hold a keystroke the worker has not seen yet.
        if let Some(ui) = w.upgrade() {
            send(&c, Msg::InsertText(ui.global::<EditorState>().get_insert_text().to_string()));
        }
        sent(|sh| sh.insert_from_core = true);
        // At the end of the group.
        send(&c, Msg::StepInsert { group: group as usize, index: usize::MAX });
    });
    let c = ctx.clone();
    g.on_model(move |m| send(&c, Msg::RosterModel(m.to_string())));
    let c = ctx.clone();
    g.on_effort(move |e| send(&c, Msg::RosterEffort(e.to_string())));
    let c = ctx.clone();
    g.on_tool(move |name, on| send(&c, Msg::RosterTool { name: name.to_string(), on }));
    let c = ctx.clone();
    g.on_description_edited(move |t| send(&c, Msg::RosterDescription(t.to_string())));
    let c = ctx.clone();
    g.on_open_reference(move || send(&c, Msg::OpenReference));
    let c = ctx.clone();
    g.on_ref_field(move |field, value| {
        send(&c, Msg::ReferenceField { field: field.to_string(), value: value.to_string() });
    });
    let c = ctx.clone();
    g.on_ref_pick(move |id| send(&c, Msg::ReferencePick(id.to_string())));
    let c = ctx.clone();
    g.on_tool_search(move |t| send(&c, Msg::RosterToolSearch(t.to_string())));
    let c = ctx.clone();
    g.on_tools_chosen(move |on| send(&c, Msg::RosterToolsChosen(on)));
    let c = ctx.clone();
    g.on_step_typing(move |group, index, on| send(&c, Msg::StepTyping { group: group as usize, index: index as usize, on }));
    let c = ctx.clone();
    g.on_discard(move || send(&c, Msg::Discard));
    let c = ctx.clone();
    g.on_keep_editing(move || send(&c, Msg::KeepEditing));
    let c = ctx.clone();
    g.on_text_edited(move |t| send(&c, Msg::InstructionText(t.to_string())));
    let c = ctx.clone();
    g.on_save(move || send(&c, Msg::Save));
    // hv-core knows of every keystroke sent before this one, so it decides: the dialog goes when
    // the view says so, or the view asks "Discard changes?".
    let c = ctx.clone();
    g.on_close(move || send(&c, Msg::Close));
    // Closing the window over a draft is closing its editor: the window stays, with the question.
    let (c, w) = (ctx.clone(), ui.as_weak());
    ui.window().on_close_requested(move || match w.upgrade() {
        Some(ui) if ui.global::<EditorState>().get_dirty() => {
            send(&c, Msg::Close);
            slint::CloseRequestResponse::KeepWindowShown
        }
        _ => slint::CloseRequestResponse::HideWindow,
    });
    let c = ctx.clone();
    g.on_dismiss(move || send(&c, Msg::Dismiss));
}

fn choices(list: &[Choice]) -> Vec<ChoiceItem> {
    list.iter()
        .map(|c| ChoiceItem {
            value: s(&c.value),
            label: txt(&c.label),
            // The id beside a name that is not the id.
            detail: if c.label == c.value { s("") } else { txt(&c.value) },
            on: c.on,
            ..ChoiceItem::default()
        })
        .collect()
}

fn chosen(list: &[Choice]) -> &str {
    list.iter().find(|c| c.on).map_or("", |c| c.value.as_str())
}

/// The longest of these texts, which the check list measures for its columns.
fn widest<'a>(texts: impl Iterator<Item = &'a str>) -> &'a str {
    texts.max_by_key(|t| t.chars().count()).unwrap_or("")
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<EditorState>();
    g.set_title(txt(&v.title));
    g.set_file(txt(&v.file));
    g.set_changed(v.changed);
    let lines = |k: DiffKind| v.diff.iter().filter(|l| l.kind == k).count() as i32;
    g.set_diff_added(lines(DiffKind::Added));
    g.set_diff_removed(lines(DiffKind::Removed));
    g.set_problem(txt(&v.problem));
    g.set_body(txt(&v.steps.body));
    g.set_suggestions(ModelRc::new(VecModel::from(v.steps.suggestions.iter().map(txt).collect::<Vec<_>>())));
    g.set_notice(txt(&v.notice));
    let r = &v.reference;
    g.set_ref_op(s(&r.op));
    g.set_ref_kind(s(&r.kind));
    g.set_ref_vendor(s(&r.vendor));
    g.set_ref_category(s(&r.category));
    g.set_ref_exists(r.exists);
    g.set_ref_id_problem(txt(&r.id_problem));
    g.set_ref_summary(ModelRc::new(VecModel::from(r.summary.iter().map(txt).collect::<Vec<_>>())));
    let groups: Vec<_> = CATEGORIES.iter().map(|c| ChoiceItem { value: s(c), label: txt(&category_name(c)), ..ChoiceItem::default() }).collect();
    g.set_ref_categories(ModelRc::new(VecModel::from(groups)));
    g.set_asking(v.asking);
    g.set_dirty(v.dirty);
    g.set_nested(v.nested);
    let seat = &v.roster;
    g.set_model_value(s(chosen(&seat.models)));
    g.set_effort_value(s(chosen(&seat.efforts)));
    g.set_tools_chosen_only(seat.tools_chosen_only);
    g.set_tool_widest(txt(widest(seat.tools.iter().map(|t| t.label.as_str()))));
    g.set_tool_count(txt(&trf("{} of {} selected", &[&seat.tools_on, &seat.tools.len()])));
    g.set_tool_groups(ModelRc::new(VecModel::from(
        seat.tool_groups
            .iter()
            .map(|t| CheckGroup { name: txt(&t.name), items: ModelRc::new(VecModel::from(choices(&t.tools))) })
            .collect::<Vec<_>>(),
    )));
    g.set_ref_change(txt(&r.change));

    let mut steps = Vec::new();
    for grp in &v.steps.groups {
        let n = grp.steps.len();
        for (i, st) in grp.steps.iter().enumerate() {
            steps.push(StepItem {
                group: st.group as i32,
                index: st.index as i32,
                num: txt(&st.num),
                text: s(&st.text),
                shown: txt(&st.shown),
                enabled: st.enabled,
                can_disable: st.can_disable,
                heading: txt(&grp.heading),
                first: i == 0,
                last: i + 1 == n,
            });
        }
    }
    ROWS.with(|rows| {
        let rows = rows.borrow();
        rows.diff.sync(
            v.diff
                .iter()
                .map(|l| DiffRow {
                    kind: match l.kind {
                        DiffKind::Same => 0,
                        DiffKind::Added => 1,
                        DiffKind::Removed => 2,
                        DiffKind::Skipped => 3,
                    },
                    text: txt(&l.text),
                })
                .collect(),
        );
        rows.steps.sync(steps);
        rows.models.sync(choices(&seat.models).into_iter().map(|c| ChoiceItem { icon: s(&seat.vendor_icon), ..c }).collect());
        rows.efforts.sync(choices(&seat.efforts));
        rows.vendors.sync(
            r.vendor_choices.iter().map(|x| ChoiceItem { value: s(&x.id), label: txt(&x.name), icon: s(&x.icon), ..ChoiceItem::default() }).collect(),
        );
        rows.entries.sync(choices(&v.reference.entries));
        rows.files.sync(v.toggle.as_ref().map(|t| t.files.iter().map(txt).collect()).unwrap_or_default());
    });

    toggle(ui, v.toggle.as_ref());

    // Free text: written when the editor opens (see the module header).
    let key = (v.open != Open::None).then(|| (v.open, v.file.clone()));
    SHOWN.with(|sh| {
        let mut sh = sh.borrow_mut();
        let opened = key.is_some() && sh.open != key;
        if opened {
            g.set_description(s(&v.roster.description));
            g.set_tool_query(s(&v.roster.tool_search));
            g.set_text(s(&v.text));
        }
        // The reference fields follow hv-core only when it changed them itself (an entry picked,
        // another vendor or kind), never a view built from an older keystroke.
        if opened || sh.ref_rev != r.rev {
            sh.ref_rev = r.rev;
            g.set_ref_id(s(&r.id));
            g.set_ref_label(s(&r.label));
            g.set_ref_note(s(&r.note));
        }
        if opened || std::mem::take(&mut sh.insert_from_core) {
            g.set_insert_text(s(&v.steps.insert_text));
        }
        let dialogs = ui.global::<Dialogs>();
        let showing = dialogs.get_open();
        let mine = ["steps", "roster", "reference", "instruction"].contains(&showing.as_str());
        match &key {
            Some((open, _)) if opened => dialogs.set_open(s(dialog(*open))),
            // Saved or closed in hv-core: take the dialog down.
            None if sh.open.is_some() && mine => dialogs.set_open(s("")),
            _ => {}
        }
        sh.open = key;
    });
}

/// The ConfirmDialog purpose of the toggle.
const TOGGLE: &str = "toggle";

/// The toggle's question in the ConfirmDialog: opened when the view gains a toggle, filled from
/// it while it lasts, and taken down when hv-core drops it (done or cancelled).
fn toggle(ui: &AppWindow, t: Option<&ToggleView>) {
    let c = ui.global::<ConfirmDialogState>();
    let asking = c.get_purpose() == TOGGLE && ui.global::<Dialogs>().get_open() == "confirm";
    let was = SHOWN.with(|sh| std::mem::replace(&mut sh.borrow_mut().toggle, t.is_some()));
    let Some(t) = t else {
        if asking {
            crate::confirm::close(ui);
        }
        return;
    };
    if was && !asking {
        return; // cancelled here, and hv-core has not heard yet
    }
    if !was {
        c.set_typed(s(""));
        c.set_note(s(""));
        c.set_purpose(s(TOGGLE));
        ROWS.with(|r| c.set_items(r.borrow().files.model()));
        ui.global::<Dialogs>().set_open(s("confirm"));
    }
    let hard = t.tier == Tier::Hard;
    c.set_title(txt(&if t.enable { trf("Enable {}?", &[&t.name]) } else { trf("Disable {}?", &[&t.name]) }));
    let what = if t.enable {
        tr("It moves back where it was, and a hook's registration returns to settings.json.")
    } else {
        tr("It is parked in .claude/disabled/ and recorded in disabled.json, so enabling it restores it exactly.")
    };
    let mut why = Vec::new();
    if hard {
        why.push(tr("This item is protected."));
    }
    if !t.protects.is_empty() {
        why.push(t.protects.clone());
    }
    c.set_message(txt(&if why.is_empty() { what } else { format!("{}\n\n{what}", why.join(if hv_core::i18n::current() == "ja" { "" } else { " " })) }));
    c.set_confirm_text(s(&if t.enable { tr("Enable") } else { tr("Disable") }));
    c.set_danger(!t.enable);
    c.set_items_label(s(tr("Files it changes")));
    c.set_note_label(s(&if t.enable { String::new() } else { tr("Reason (kept in disabled.json)") }));
    c.set_phrase(s(if hard { &t.phrase } else { "" }));
    c.set_phrase_shown(txt(if hard { &t.phrase } else { "" }));
    c.set_problem(txt(&t.problem));
}
