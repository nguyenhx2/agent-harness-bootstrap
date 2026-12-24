//! The editors (slice B2): the detail pane's edit and toggle buttons, the four editor dialogs, and
//! `view::editors::View` into the editors' global, `EditorState` (ui/parts/editors.slint). The
//! toggle asks in the shared ConfirmDialog under the purpose "toggle" (src/confirm.rs): its plan
//! is the list of files, a HARD item needs the typed phrase, and a toggle that fails keeps the
//! dialog open with the reason.
//!
//! A text the user types is sent to the worker as it changes, and the field is written back only
//! when an editor opens, so a view built from an older keystroke never moves the caret or undoes
//! the newest one. The step editor's field can also be changed by the worker (a split, undo, a
//! suggestion): every message about it is counted, and only the answer to the last one is taken.
//!
//! Slint's carets are byte offsets, hv-core's are char indices; `chars` and `bytes` are the one place
//! where they meet.

use super::Ctx;
use crate::convert::{s, txt};
use crate::state::{Rows, UiState};
use crate::table::{self, Table};
use crate::worker::Cmd;
use crate::{AppWindow, ConfirmDialogState, MdBlock, DetailState, Dialogs, CheckGroup, ChoiceItem, EditorState, StepItem};
use hv_core::code::{Code, Lang, Mark};
use hv_core::i18n::{tr, trf};
use hv_core::stepedit::{self, Enter};
use hv_core::view::actions::{self, Act};
use hv_core::view::editors::{category_name, Choice, CATEGORIES, Msg, Open, StepMsg, StepsView, Tier, ToggleView, View};
use hv_core::view::Msg as PageMsg;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
struct EditorRows {
    steps: Rows<StepItem>,
    /// The drawn text of each step by its source, so a row that stays is not built again.
    drawn: HashMap<String, ModelRc<MdBlock>>,
    models: Rows<ChoiceItem>,
    efforts: Rows<ChoiceItem>,
    entries: Table,
    vendors: Rows<ChoiceItem>,
    files: Rows<SharedString>,
}

/// The editor last shown, and whether the last view held a toggle (the dialog opens on the change, so a view built before a Cancel
/// reached the worker does not open it again).
#[derive(Default)]
struct Shown {
    open: Option<(Open, String)>,
    /// The last `Msg::Step` sent, the last text and caret of the field that was, and the step that
    /// is in it.
    seq: u32,
    typed: (String, usize),
    typing: i32,
    /// The reference fields' revision last written (`ReferenceView::rev`).
    ref_rev: u32,
    toggle: bool,
}

thread_local! {
    /// The change of the reference editor as last shown.
    static CHANGE: RefCell<Arc<Code>> = RefCell::default();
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

fn sent<T>(f: impl FnOnce(&mut Shown) -> T) -> T {
    SHOWN.with(|sh| f(&mut sh.borrow_mut()))
}

/// The char index of a byte offset of Slint's; inside a character, the start of it.
fn chars(text: &str, byte: i32) -> usize {
    let byte = usize::try_from(byte).unwrap_or(0);
    text.char_indices().take_while(|(b, c)| b + c.len_utf8() <= byte).count()
}

/// The byte offset of a char index.
fn bytes(text: &str, at: usize) -> i32 {
    text.char_indices().nth(at).map_or(text.len(), |(b, _)| b) as i32
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<EditorState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_steps(r.steps.model());
        g.set_models(r.models.model());
        g.set_efforts(r.efforts.model());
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

    wire_steps(ui, ctx);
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
    g.on_ref_ask(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            send(&c, Msg::ReferenceTable(m));
        }
    });
    let c = ctx.clone();
    g.on_tool_search(move |t| send(&c, Msg::RosterToolSearch(t.to_string())));
    let c = ctx.clone();
    g.on_tools_chosen(move |on| send(&c, Msg::RosterToolsChosen(on)));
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
    let c = ctx.clone();
    g.on_dismiss(move || send(&c, Msg::Dismiss));
}

/// The step editor's callbacks. Each message takes the next number.
fn wire_steps(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<EditorState>();
    let step = |c: &Ctx, what: StepMsg| {
        let send = |what| {
            let seq = sent(|sh| {
                sh.seq = sh.seq.wrapping_add(1);
                sh.seq
            });
            c.send(Cmd::Page(PageMsg::Editors(Msg::Step { seq, what })));
        };
        // A caret that only moved is told when it matters: the step may be moved with its field, and
        // undo comes back to here.
        if matches!(what, StepMsg::Do { .. } | StepMsg::Undo | StepMsg::Redo) {
            let field = sent(|sh| (sh.typing != 0).then(|| sh.typed.clone()));
            if let Some((text, caret)) = field {
                send(StepMsg::Text { text, caret });
            }
        }
        send(what);
    };
    let w = ui.as_weak();
    g.on_step_moved(move |at| {
        if let Some(ui) = w.upgrade() {
            let g = ui.global::<EditorState>();
            // A field that is made anew, because its row is another one, starts from here.
            g.set_step_caret(at);
            let text = g.get_step_text();
            sent(|sh| sh.typed.1 = chars(&text, at));
        }
    });
    let c = ctx.clone();
    g.on_step_open(move |key| step(&c, StepMsg::Open(key)));
    let c = ctx.clone();
    g.on_step_choose(move |key| step(&c, StepMsg::Choose(key)));
    let c = ctx.clone();
    g.on_step_go(move |by| step(&c, StepMsg::Go(by)));
    let c = ctx.clone();
    g.on_step_edited(move |text, caret| {
        let caret = chars(&text, caret);
        sent(|sh| sh.typed = (text.to_string(), caret));
        step(&c, StepMsg::Text { text: text.to_string(), caret });
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_step_enter(move |text, from, to| {
        let (from, to) = (chars(&text, from), chars(&text, to));
        let next = match stepedit::on_enter(&text, from, to) {
            Enter::Line => return false,
            Enter::Leave => None,
            Enter::Above => Some(String::new()),
            Enter::Split(after) => Some(after),
        };
        // The field takes the next step's text now: what is typed before the worker has answered
        // belongs to that step.
        if let (Some(ui), Some(next)) = (w.upgrade(), next) {
            let g = ui.global::<EditorState>();
            g.set_step_text(s(&next));
            g.set_step_caret(0);
            sent(|sh| sh.typed = (next, 0));
        }
        step(&c, StepMsg::Enter { text: text.to_string(), from, to });
        true
    });
    let c = ctx.clone();
    g.on_step_backspace(move || step(&c, StepMsg::Backspace));
    let c = ctx.clone();
    g.on_step_leave(move || step(&c, StepMsg::Leave));
    let c = ctx.clone();
    g.on_step_pick(move |i| step(&c, StepMsg::Pick(i.max(0) as usize)));
    let c = ctx.clone();
    g.on_step_quiet(move || step(&c, StepMsg::Quiet));
    let c = ctx.clone();
    // "step-up", or "step-list:2" for the list it goes to.
    g.on_step_do(move |id, act| {
        let (act, list) = act.split_once(':').unwrap_or((&act, "0"));
        if let Some(what) = Act::parse(act).and_then(|a| a.step(list.parse().unwrap_or(usize::MAX))) {
            step(&c, StepMsg::Do { id, what });
        }
    });
    let c = ctx.clone();
    g.on_step_drop(move |id, over, after| step(&c, StepMsg::Drop { id, over, after }));
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_step_key(move |text, ctrl, shift, alt, meta, typing| {
        let Some(act) = actions::step_shortcut(&text, ctrl, shift, alt, meta, typing) else { return false };
        let Some(ui) = w.upgrade() else { return false };
        let chosen = ui.global::<EditorState>().get_step_chosen();
        match act.step(0) {
            Some(what) if chosen > 0 => step(&c, StepMsg::Do { id: chosen, what }),
            Some(_) => {}
            None => step(&c, if act == Act::Undo { StepMsg::Undo } else { StepMsg::Redo }),
        }
        true
    });
    let c = ctx.clone();
    g.on_step_undo(move || step(&c, StepMsg::Undo));
    let c = ctx.clone();
    g.on_step_redo(move || step(&c, StepMsg::Redo));
    let c = ctx.clone();
    g.on_steps_again(move || c.send(Cmd::Page(PageMsg::Editors(Msg::StepsAgain))));
    let c = ctx.clone();
    g.on_steps_keep(move || c.send(Cmd::Page(PageMsg::Editors(Msg::StepsKeep))));
}

fn choices(list: &[Choice]) -> Vec<ChoiceItem> {
    list.iter()
        .map(|c| ChoiceItem {
            value: s(&c.value),
            label: txt(&c.label),
            // The id beside a name that is not the id.
            detail: if c.label == c.value { s("") } else { txt(&c.value) },
            on: c.on,
            tip: txt(&c.tip),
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
    let lines = |k: Mark| (0..v.diff.len()).filter(|i| v.diff.mark(*i) == k).count() as i32;
    g.set_diff(crate::code::doc(&v.diff));
    g.set_diff_added(lines(Mark::Added));
    g.set_diff_removed(lines(Mark::Removed));
    g.set_problem(txt(&v.problem));
    g.set_notice(txt(&v.notice));
    let r = &v.reference;
    g.set_ref_op(s(&r.op));
    g.set_ref_kind(s(&r.kind));
    g.set_ref_vendor(s(&r.vendor));
    g.set_ref_category(s(&r.category));
    g.set_ref_picked(r.picked);
    g.set_ref_heading(txt(&r.heading));
    g.set_ref_source(txt(&r.source));
    g.set_ref_saved(txt(&r.saved));
    g.set_ref_id_problem(txt(&r.id_problem));
    g.set_ref_summary(ModelRc::new(VecModel::from(r.summary.iter().map(txt).collect::<Vec<_>>())));
    let groups: Vec<_> = CATEGORIES.iter().map(|c| ChoiceItem { value: s(c), label: txt(category_name(c)), ..ChoiceItem::default() }).collect();
    g.set_ref_categories(ModelRc::new(VecModel::from(groups)));
    g.set_asking(v.asking);
    g.set_dirty(v.dirty);
    g.set_nested(v.nested);
    let seat = &v.roster;
    g.set_model_value(s(chosen(&seat.models)));
    g.set_effort_value(s(chosen(&seat.efforts)));
    g.set_tools_chosen_only(seat.tools_chosen_only);
    g.set_tool_widest(txt(widest(seat.tools.iter().map(|t| t.label.as_str()))));
    g.set_tool_count(txt(trf("{} of {} selected", &[&seat.tools_on, &seat.tools.len()])));
    g.set_tool_groups(ModelRc::new(VecModel::from(
        seat.tool_groups
            .iter()
            .map(|t| CheckGroup { name: txt(&t.name), items: ModelRc::new(VecModel::from(choices(&t.tools))) })
            .collect::<Vec<_>>(),
    )));
    g.set_ref_change(CHANGE.with(|c| {
        // The same text keeps its handle, and with it what is selected in it.
        let mut c = c.borrow_mut();
        if c.text() != r.change {
            *c = Arc::new(Code::new(Lang::Json, r.change.as_str()));
        }
        crate::code::doc(&c)
    }));

    steps(ui, &v.steps);
    ROWS.with(|rows| {
        let rows = rows.borrow();
        rows.models.sync(choices(&seat.models).into_iter().map(|c| ChoiceItem { icon: s(&seat.vendor_icon), ..c }).collect());
        rows.efforts.sync(choices(&seat.efforts));
        rows.vendors.sync(
            r.vendor_choices.iter().map(|x| ChoiceItem { value: s(&x.id), label: txt(&x.name), icon: s(&x.icon), ..ChoiceItem::default() }).collect(),
        );
        g.set_ref_table(rows.entries.data(&r.table, &r.chips, 0));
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

/// The rows of the step editor, and its field.
fn steps(ui: &AppWindow, v: &StepsView) {
    let g = ui.global::<EditorState>();
    // One line, for a screen reader.
    let spoken = |text: &str| txt(text.split_whitespace().collect::<Vec<_>>().join(" "));
    ROWS.with(|rows| {
        let mut rows = rows.borrow_mut();
        let mut had = std::mem::take(&mut rows.drawn);
        let items: Vec<StepItem> = v
            .rows
            .iter()
            .map(|x| {
                let r = &x.row;
                let mut draw = |text: &str| {
                    if text.is_empty() {
                        return ModelRc::default();
                    }
                    if let Some(b) = rows.drawn.get(text) {
                        return b.clone();
                    }
                    let b = had.remove(text).unwrap_or_else(|| {
                        ModelRc::new(VecModel::from(super::detail::md_blocks(&hv_core::markdown::parse(text))))
                    });
                    rows.drawn.insert(text.to_string(), b.clone());
                    b
                };
                StepItem {
                    key: r.key,
                    num: s(&r.num),
                    spoken: spoken(&r.text),
                    // The field shows the source; it is drawn when it is left.
                    blocks: draw(if r.typing { "" } else { &r.text }),
                    enabled: r.enabled,
                    typing: r.typing,
                    add: r.add,
                    first: r.first,
                    heading: txt(&x.heading),
                    intro: draw(&x.intro),
                }
            })
            .collect();
        let chosen = v.rows.iter().zip(&items).find(|(r, _)| r.row.key == v.chosen).map(|(_, i)| i.spoken.clone());
        g.set_step_chosen_spoken(chosen.unwrap_or_default());
        rows.steps.sync(items);
    });
    g.set_body(txt(&v.body));
    g.set_step_chosen(v.chosen);
    g.set_step_can_undo(v.can_undo);
    g.set_step_can_redo(v.can_redo);
    g.set_step_said(txt(&v.said));
    g.set_step_stale(v.stale);
    let old: Vec<SharedString> = slint::Model::iter(&g.get_step_suggestions()).collect();
    let new: Vec<SharedString> = v.suggestions.iter().map(s).collect();
    if old != new {
        g.set_step_hot(if v.eager && !new.is_empty() { 0 } else { -1 });
        g.set_step_suggestions(ModelRc::new(VecModel::from(new)));
    }
    let answers_the_last = sent(|sh| sh.seq == v.seq || v.seq == 0);
    // An older answer would put back what was typed over since. The rows it brings are right all the
    // same: which step is in the field was decided before.
    if answers_the_last && v.typing != 0 {
        let set = sent(|sh| {
            let set = sh.typed.0 != v.text || (sh.typing != v.typing && sh.typed.1 != v.caret);
            sh.typed = (v.text.clone(), v.caret);
            set
        });
        if set {
            g.set_step_text(s(&v.text));
        }
        g.set_step_caret(bytes(&v.text, v.caret));
        if set {
            g.set_step_caret_set(g.get_step_caret_set() + 1);
        }
    }
    sent(|sh| sh.typing = v.typing);
    g.set_step_typing(v.typing);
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
    c.set_tone(s(if t.enable { "" } else { Act::SwitchOff.tone().as_str() }));
    c.set_items_label(s(tr("Files it changes")));
    c.set_note_label(s(&if t.enable { String::new() } else { tr("Reason (kept in disabled.json)") }));
    c.set_phrase(s(if hard { &t.phrase } else { "" }));
    c.set_phrase_shown(txt(if hard { &t.phrase } else { "" }));
    c.set_problem(txt(&t.problem));
}

#[cfg(test)]
mod tests {
    use super::{bytes, chars};

    #[test]
    fn a_caret_is_the_same_place_in_bytes_and_in_characters() {
        // One, two, three and four bytes, and an emoji of three characters.
        let text = "a\u{e9}\u{65e5}\u{672c}\u{1f600}\u{1f469}\u{200d}\u{1f4bb}.";
        for (at, (byte, _)) in text.char_indices().chain([(text.len(), ' ')]).enumerate() {
            assert_eq!((chars(text, byte as i32), bytes(text, at)), (at, byte as i32));
        }
        // Inside a character: its start, and never a panic.
        assert_eq!((chars(text, 4), chars(text, -1), chars(text, 999)), (2, 0, 9));
        assert_eq!(bytes(text, 999), text.len() as i32);
    }
}
