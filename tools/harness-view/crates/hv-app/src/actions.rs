//! The actions of the window (ADR 0014). What each is called and when it is possible is decided in
//! `hv_core::view::actions`; here is what each one does, once, whichever menu, button or key asked
//! for it (`run`), and the way from Slint (ui/common/menu.slint) to there.

use crate::convert::{s, txt};
use crate::pages::Ctx;
use crate::state;
use crate::worker::{Cmd, Post};
use crate::{ActionLook, Actions, AppWindow, Dialogs, Echo, EditorState, HarnessState, MapsState, MenuRow, Menus, Nav, Selection, SkillsState, TabsState};
use crate::{jobs, tabs};
use hv_core::i18n::{tr, trf};
use hv_core::view::actions::{Act, Entry, Target, shortcut};
use hv_core::prompt;
use hv_core::view::assess::What;
use hv_core::view::tabs::TabId;
use hv_core::view::{Msg, PageId, editors, tools};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::path::PathBuf;

/// What a menu's lines do, and where a handler sends its work.
#[derive(Default)]
struct Open {
    entries: Vec<Entry>,
    ctx: Option<Ctx>,
}

thread_local! {
    /// The menu on screen.
    static OPEN: RefCell<Open> = RefCell::default();
    /// Started and copied: a test reads what would have been handed to the system.
    #[cfg(test)]
    pub static HANDED: RefCell<Vec<(Act, String)>> = const { RefCell::new(Vec::new()) };
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    OPEN.with(|o| o.borrow_mut().ctx = Some(ctx.clone()));
    let g = ui.global::<Menus>();
    state::with(|st| g.set_rows(st.menu.model()));
    let c = ctx.clone();
    g.on_open(move |kind, key, x, y| {
        if let Some(target) = Target::parse(&kind, &key) {
            c.send(Cmd::Menu { target, at: (x, y) });
        }
    });
    let w = ui.as_weak();
    g.on_pick(move |i| {
        let entry = OPEN.with(|o| usize::try_from(i).ok().and_then(|i| o.borrow().entries.get(i).cloned()));
        if let (Some(ui), Some(entry)) = (w.upgrade(), entry) {
            run(&ui, &entry);
        }
    });
    let g = ui.global::<Actions>();
    g.on_look(|act, _| {
        let Some(spec) = Act::parse(&act).map(Act::spec) else { return ActionLook::default() };
        ActionLook { label: s(spec.label), icon: s(spec.icon), keys: s(spec.keys.map(|k| k.shown()).unwrap_or_default()), tone: s(spec.tone.as_str()) }
    });
    let w = ui.as_weak();
    g.on_run(move |act| {
        if let (Some(ui), Some(act)) = (w.upgrade(), Act::parse(&act)) {
            start(&ui, act, None);
        }
    });
    let c = ctx.clone();
    g.on_run_on(move |act, kind, key| {
        if let (Some(act), Some(target)) = (Act::parse(&act), Target::parse(&kind, &key)) {
            c.send(Cmd::Act { target, act });
        }
    });
    let w = ui.as_weak();
    g.on_shortcut(move |text, ctrl, shift, alt, meta| {
        let (Some(ui), Some((act, folder))) = (w.upgrade(), shortcut(&text, ctrl, shift, alt, meta)) else { return false };
        start(&ui, act, folder);
        true
    });
}

/// Do `act` for the folder on screen, or for the app. `folder`: the number of a tab, from 1; 9 is
/// the last one, as in a browser.
fn start(ui: &AppWindow, act: Act, folder: Option<usize>) {
    let all: Vec<_> = ui.global::<TabsState>().get_tabs().iter().collect();
    let at = all.iter().position(|t| t.active);
    let show = |i: usize| all.get(i).map(|t| Entry { arg: t.id.to_string(), ..Entry::new(Act::ShowFolder, "") });
    let entry = match (act, folder, at) {
        (_, Some(9), _) => show(all.len().wrapping_sub(1)),
        (_, Some(n), _) => show(n.wrapping_sub(1)),
        (Act::NextFolder, _, Some(i)) => show((i + 1) % all.len()),
        (Act::PreviousFolder, _, Some(i)) => show((i + all.len() - 1) % all.len()),
        (Act::NextFolder | Act::PreviousFolder, ..) => None,
        // The registry says whether it can be done.
        (Act::ReopenFolder, ..) => return ask(Target::Folders, act),
        (Act::Reload | Act::CloseFolder, _, Some(i)) => return ask(tab_target(&all[i].id), act),
        (Act::Reload | Act::CloseFolder, ..) => None,
        _ => Some(Entry::new(act, "")),
    };
    if let Some(e) = entry {
        run(ui, &e);
    }
}

fn tab_target(id: &str) -> Target {
    Target::parse("tab", id).unwrap_or(Target::Folders)
}

fn ask(target: Target, act: Act) {
    send(Cmd::Act { target, act });
}

fn send(cmd: Cmd) {
    if let Some(c) = OPEN.with(|o| o.borrow().ctx.clone()) {
        c.send(cmd);
    }
}

/// The worker answered `Cmd::Menu`: open it, unless it is empty or a dialog came in between.
pub fn show(ui: &AppWindow, entries: Vec<Entry>, at: (f32, f32)) {
    // Under a dialog nothing has a menu; in the step editor its own steps have one.
    let dialog = ui.global::<Dialogs>().get_open();
    let steps = dialog == "steps" && entries.iter().all(|e| e.act.of_steps());
    if entries.is_empty() || !(dialog.is_empty() || steps) {
        return;
    }
    let rows = entries
        .iter()
        .map(|e| {
            let spec = e.act.spec();
            MenuRow {
                label: txt(&e.label),
                icon: s(spec.icon),
                keys: s(spec.keys.map(|k| k.shown()).unwrap_or_default()),
                note: txt(&e.note),
                why: txt(&e.why),
                checked: e.checked,
                tone: s(spec.tone.as_str()),
                first: e.first,
            }
        })
        .collect();
    state::with(|st| st.menu.sync(rows));
    OPEN.with(|o| o.borrow_mut().entries = entries);
    let g = ui.global::<Menus>();
    g.set_x(at.0);
    g.set_y(at.1);
    g.set_opened(g.get_opened() + 1);
}

/// The worker answered `Cmd::Act`.
pub fn answered(ui: &AppWindow, entry: &Entry) {
    if entry.enabled() {
        run(ui, entry);
    } else {
        tabs::refused(ui, &entry.why);
    }
}

/// Say for a moment that something was done.
fn said(ui: &AppWindow, what: String) {
    let g = ui.global::<Echo>();
    g.set_text(txt(what));
    g.set_count(g.get_count() + 1);
}

/// Give `arg` to the system: the clipboard, the file manager, a terminal. Not in a test.
fn hand(act: Act, arg: &str) {
    #[cfg(test)]
    HANDED.with(|h| h.borrow_mut().push((act, arg.to_string())));
    match act {
        _ if cfg!(test) => {}
        Act::Reveal => jobs::ops::reveal(PathBuf::from(arg)),
        Act::Terminal => jobs::ops::terminal(PathBuf::from(arg)),
        _ => jobs::ops::copy(arg.to_string()),
    }
}

/// Copy `text` and say so.
pub fn copy(ui: &AppWindow, text: &str) {
    hand(Act::CopyRow, text);
    said(ui, tr("Copied"));
}

/// Do it. Every action has its arm here, so none is offered that does nothing.
pub fn run(ui: &AppWindow, e: &Entry) {
    if !e.enabled() {
        return;
    }
    let arg = e.arg.as_str();
    let tabs_state = ui.global::<TabsState>();
    let harness = ui.global::<HarnessState>();
    let edit = |m: editors::Msg| send(Cmd::Page(Msg::Editors(m)));
    let tab = arg.parse().ok().map(TabId);
    match e.act {
        Act::OpenFolder => tabs_state.invoke_open(),
        Act::ShowFolder => tabs_state.invoke_activate(s(arg)),
        Act::Reload => tabs_state.invoke_retry(),
        // Shortcuts that `start` turns into a folder.
        Act::NextFolder | Act::PreviousFolder => start(ui, e.act, None),
        Act::MoveLeft | Act::MoveRight => {
            if let Some(i) = tabs_state.get_tabs().iter().position(|t| t.id == arg) {
                let i = i as i32;
                tabs_state.invoke_move(s(arg), if e.act == Act::MoveLeft { (i - 1).max(0) } else { i + 1 });
            }
        }
        Act::CloseFolder => tabs_state.invoke_close(s(arg)),
        Act::CloseOthers | Act::CloseRight => {
            if let (Some(keep), Some(c)) = (tab, OPEN.with(|o| o.borrow().ctx.clone())) {
                tabs::ask(ui, &c, Cmd::CloseOthers { keep, right: e.act == Act::CloseRight });
            }
        }
        Act::ReopenFolder => tabs_state.invoke_reopen(),
        Act::CompareWith => {
            if let (Some(tab), Some(c)) = (tab, OPEN.with(|o| o.borrow().ctx.clone())) {
                crate::pages::compare::with_tab(ui, &Post { tab: Some(tab), ..c.here() });
            }
        }
        Act::Settings => ui.global::<Nav>().invoke_navigate(PageId::Settings.index()),
        Act::Details => {
            harness.invoke_select(s(arg));
            harness.set_pane_open(true);
        }
        Act::OpenGroup if ui.global::<Nav>().get_page() == PageId::Maps.index() => ui.global::<MapsState>().invoke_select(s(arg)),
        Act::OpenGroup => harness.invoke_select(s(arg)),
        Act::EditSeat => edit(editors::Msg::OpenRoster(arg.into())),
        Act::EditSteps => edit(editors::Msg::OpenSteps(arg.into())),
        Act::EditFile => edit(editors::Msg::OpenInstruction(arg.into())),
        Act::SwitchOff | Act::SwitchOn => edit(editors::Msg::Toggle(arg.into())),
        Act::HideKind => harness.invoke_show_kind(s(arg), false),
        Act::ShowInHarness => {
            harness.set_pane_open(true);
            let nav = ui.global::<Nav>();
            if nav.get_page() == PageId::Harness.index() {
                harness.invoke_select(s(arg));
            } else {
                // The Harness page opens on it.
                ui.global::<Selection>().set_node(s(arg));
                nav.invoke_navigate(PageId::Harness.index());
            }
        }
        Act::Fit => {
            let g = ui.global::<Menus>();
            g.set_graph_fits(g.get_graph_fits() + 1);
        }
        Act::ArrangeAgain => harness.invoke_arrange(),
        Act::ExpandAll => harness.invoke_fold_all(false),
        Act::CollapseAll => harness.invoke_fold_all(true),
        Act::ShowKey => harness.set_key_open(true),
        Act::ShowList => harness.invoke_show_list(true),
        Act::ShowGraph => harness.invoke_show_list(false),
        Act::OpenDocs => send(Cmd::Page(Msg::Tools(tools::Msg::OpenLink(arg.into())))),
        Act::InstallSkill => crate::pages::skills::act_on(&PathBuf::from(arg)),
        Act::LookAgain => ui.global::<SkillsState>().invoke_refresh(),
        Act::CopyPath | Act::CopyId | Act::CopyName | Act::CopyRule => {
            hand(e.act, arg);
            said(ui, trf("Copied: {}", &[&arg]));
        }
        // Written by the worker, and said by a toast with how much is in it.
        Act::CopyPrompt if prompt::known_rule(arg) => send(Cmd::CopyPrompt(What::Rule(arg.into()))),
        Act::CopyPrompt => send(Cmd::CopyPrompt(What::One(arg.into()))),
        Act::CopyFix | Act::CopyRow => {
            hand(e.act, arg);
            said(ui, tr("Copied"));
        }
        Act::Reveal | Act::Terminal => hand(e.act, arg),
        Act::Undo => ui.global::<EditorState>().invoke_step_undo(),
        Act::Redo => ui.global::<EditorState>().invoke_step_redo(),
        Act::StepList => {
            if let Some((id, list)) = arg.split_once(':') {
                let act = format!("{}:{list}", e.act.as_str());
                ui.global::<EditorState>().invoke_step_do(id.parse().unwrap_or(0), s(act));
            }
        }
        Act::StepUp
        | Act::StepDown
        | Act::StepTop
        | Act::StepBottom
        | Act::StepDuplicate
        | Act::StepAbove
        | Act::StepBelow
        | Act::StepOff
        | Act::StepOn
        | Act::StepDelete => ui.global::<EditorState>().invoke_step_do(arg.parse().unwrap_or(0), s(e.act.as_str())),
    }
}
