//! The folder tabs in the window (ADR 0012): `TabsState` (ui/tabs.slint) to the worker's tab
//! commands, and what the worker says about the tabs back into it.
//!
//! The tab on screen is the one whose views the window shows (`state::shown`). It changes in one
//! step, in `activated`: every page is given the new folder's views, and only then do callbacks
//! speak for the new tab. Between a click on a tab and that step, the window still shows the old
//! folder, and what is clicked there still goes to the old folder.

use crate::convert::{s, txt};
use crate::pages::{self, Ctx, harness};
use crate::state::{self, UiState};
use crate::worker::{Activated, Cmd, Post};
use crate::{AppWindow, ConfirmDialogState, Dialogs, EditorState, HarnessState, MapsState, Nav, Repo, Selection, TabItem, TabsState, TipHost};
use hv_core::i18n::{tr, trf};
use hv_core::view::actions::{Tone, state_words};
use hv_core::view::tabs::{self, Tab, TabId};
use hv_core::view::{Canvas, HarnessLook};
use hv_core::view::{Msg, editors};
use slint::{CloseRequestResponse, ComponentHandle, Model};
use std::cell::Cell;

/// The confirmation purpose of closing a tab that would lose something.
const CLOSE: &str = "close-tab";
/// The same for the whole window.
const LEAVE: &str = "close-window";

thread_local! {
    /// The tab the close question is about, whatever is on screen when it is answered.
    static ASKED: Cell<Option<TabId>> = const { Cell::new(None) };
    /// The question about the window came from "Restart" and not from its close button.
    static TO_RESTART: Cell<bool> = const { Cell::new(false) };
}

fn id(text: &str) -> Option<TabId> {
    text.parse().ok().map(TabId)
}

/// Dialogs that belong to no folder's edit. Under any other the folder stays the same: what the
/// dialog confirms must be what the user read in it.
fn free(ui: &AppWindow) -> bool {
    ["", "repo", "op-run"].contains(&ui.global::<Dialogs>().get_open().as_str())
}

/// Ask the worker for a change of tab.
pub fn ask(ui: &AppWindow, ctx: &Ctx, cmd: Cmd) {
    if !free(ui) {
        refused(ui, &tr("Close the open dialog first. The folder stays the same until then."));
        return;
    }
    ui.global::<TabsState>().set_notice(s(""));
    change(ui, ctx, cmd);
}

/// `cmd`, with how this tab looks now, so it comes back the same.
fn change(ui: &AppWindow, ctx: &Ctx, cmd: Cmd) {
    let h = ui.global::<HarnessState>();
    let m = ui.global::<MapsState>();
    ctx.send(Cmd::Look {
        harness: HarnessLook {
            canvas: Canvas { zoom: h.get_zoom(), pan_x: h.get_pan_x(), pan_y: h.get_pan_y(), touched: h.get_touched(), fitted: h.get_fitted() },
            key_open: h.get_key_open(),
            pane_open: h.get_pane_open(),
            pane_w: h.get_pane_w(),
        },
        maps: Canvas { zoom: m.get_zoom(), pan_x: m.get_pan_x(), pan_y: m.get_pan_y(), touched: m.get_touched(), fitted: m.get_fitted() },
    });
    ctx.send(cmd);
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<TabsState>();
    state::with(|st| g.set_tabs(st.tabs.model()));
    let asking = |f: fn(TabId) -> Cmd| {
        let (c, w) = (ctx.clone(), ui.as_weak());
        move |tab: slint::SharedString| {
            if let (Some(ui), Some(tab)) = (w.upgrade(), id(&tab)) {
                ask(&ui, &c, f(tab));
            }
        }
    };
    g.on_activate(asking(Cmd::Activate));
    g.on_close(asking(|tab| Cmd::Close { tab, sure: false }));
    let c = ctx.clone();
    g.on_move(move |tab, to| {
        if let (Some(tab), Ok(to)) = (id(&tab), usize::try_from(to)) {
            c.send(Cmd::Move { tab, to });
        }
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_reopen(move || {
        if let Some(ui) = w.upgrade() {
            ask(&ui, &c, Cmd::Reopen);
        }
    });
    let w = ui.as_weak();
    g.on_open(move || {
        if let Some(ui) = w.upgrade().filter(free) {
            ui.global::<Dialogs>().set_open(s("repo"));
        }
    });
    let c = ctx.clone();
    g.on_retry(move || c.send(Cmd::Reload));
    let (c, w) = (ctx.clone(), ui.as_weak());
    ui.window().on_close_requested(move || match w.upgrade() {
        Some(ui) if !may_leave(&ui, &c, false) => CloseRequestResponse::KeepWindowShown,
        _ => CloseRequestResponse::HideWindow,
    });
    let c = ctx.clone();
    crate::confirm::register(
        LEAVE,
        move |ui| {
            crate::confirm::close(ui);
            // An edit may have begun in the folder behind the question.
            if !saved_everywhere(ui, &c) {
                return;
            }
            if TO_RESTART.get() {
                crate::restart::go(ui);
            } else {
                leave(ui);
            }
        },
        crate::confirm::close,
    );
    let w = ui.as_weak();
    g.on_dismiss(move || {
        if let Some(ui) = w.upgrade() {
            ui.global::<TabsState>().set_notice(s(""));
        }
    });
    let c = ctx.clone();
    crate::confirm::register(
        CLOSE,
        move |ui| {
            crate::confirm::close(ui);
            if let Some(tab) = ASKED.take() {
                crate::jobs::ops::cancel(Some(tab));
                ask(ui, &c, Cmd::Close { tab, sure: true });
            }
        },
        |ui| {
            ASKED.set(None);
            crate::confirm::close(ui);
        },
    );
}

/// Closing `tab` would lose something: ask in the shared confirmation dialog.
pub fn ask_close(ui: &AppWindow, tab: TabId, name: &str, running: Option<&str>, draft: bool) {
    if !free(ui) {
        return;
    }
    ASKED.set(Some(tab));
    let c = ui.global::<ConfirmDialogState>();
    crate::confirm::close(ui);
    let mut why = Vec::new();
    if let Some(what) = running {
        why.push(trf("{} is still running in this folder. Closing the tab stops it.", &[&what]));
    }
    if draft {
        why.push(tr("An edit in this folder is not saved. Closing the tab loses it."));
    }
    c.set_purpose(s(CLOSE));
    c.set_title(txt(trf("Close {}?", &[&name])));
    c.set_message(txt(why.join("\n\n")));
    c.set_confirm_text(s(tr("Close the tab")));
    // An unsaved edit is lost for good; a run is only stopped.
    c.set_tone(s(if draft { Tone::Remove } else { Tone::Off }.as_str()));
    ui.global::<Dialogs>().set_open(s("confirm"));
}

/// Whether the window may close now, or be replaced by the new program (`restart`). When it would
/// lose something it asks, and the answer goes on from there.
pub fn may_leave(ui: &AppWindow, ctx: &Ctx, restart: bool) -> bool {
    if !saved_everywhere(ui, ctx) {
        return false;
    }
    let busy: Vec<String> = ui.global::<TabsState>().get_tabs().iter().filter(|t| t.running).map(|t| t.name.to_string()).collect();
    if busy.is_empty() {
        return true;
    }
    TO_RESTART.set(restart);
    // An editor with nothing typed in it would come back over the question.
    ctx.send(Cmd::Page(Msg::Editors(editors::Msg::Close)));
    crate::confirm::close(ui);
    let c = ui.global::<ConfirmDialogState>();
    c.set_purpose(s(LEAVE));
    c.set_title(s(if restart { tr("Restart Harness View?") } else { tr("Close Harness View?") }));
    c.set_message(txt(trf("An operation is still running in {}. Closing the window stops it.", &[&busy.join(", ")])));
    c.set_confirm_text(s(if restart { tr("Restart") } else { tr("Close the window") }));
    c.set_tone(s(Tone::Off.as_str()));
    ui.global::<Dialogs>().set_open(s("confirm"));
    false
}

/// Close the window, once what runs in it was stopped, or after five seconds.
pub fn leave(ui: &AppWindow) {
    crate::jobs::ops::cancel_all();
    let (weak, timer) = (ui.as_weak(), std::rc::Rc::new(slint::Timer::default()));
    let (kept, start) = (timer.clone(), std::time::Instant::now());
    let gone = move || {
        let Some(ui) = weak.upgrade() else { return true };
        let over = !crate::jobs::ops::any() || start.elapsed().as_secs() >= 5;
        if over && let Err(e) = ui.hide() {
            hv_core::log::warn(format!("close the window: {e}"));
        }
        over
    };
    if !gone() {
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(50), move || {
            if gone() {
                kept.stop();
            }
        });
    }
}

/// No folder holds an edit that is not saved. Else the window stays: closing the editor asks
/// "Discard changes?", in its own folder, which comes on screen for it.
pub fn saved_everywhere(ui: &AppWindow, ctx: &Ctx) -> bool {
    let close = || Cmd::Page(Msg::Editors(editors::Msg::Close));
    let g = ui.global::<TabsState>();
    let shown = g.get_active();
    let drafts: Vec<TabItem> = g.get_tabs().iter().filter(|t| t.draft).collect();
    if ui.global::<EditorState>().get_dirty() || drafts.iter().any(|t| t.id == shown) {
        ctx.send(close());
        return false;
    }
    let Some((t, tab)) = drafts.iter().find_map(|t| Some((t, id(&t.id)?))) else { return true };
    // An editor on screen with nothing typed in it would hold its folder there.
    ctx.send(close());
    change(ui, ctx, Cmd::Activate(tab));
    Post { tab: Some(tab), ..ctx.here() }.send(close());
    refused(ui, &trf("An edit in {} is not saved. Save it or discard it, then close the window.", &[&t.name]));
    false
}

pub fn refused(ui: &AppWindow, why: &str) {
    ui.global::<TabsState>().set_notice(txt(why));
}

pub fn list(ui: &AppWindow, st: &mut UiState, tabs: &[Tab], active: Option<TabId>) {
    let g = ui.global::<TabsState>();
    g.set_active(s(active.map(|t| t.0.to_string()).unwrap_or_default()));
    let cuts = tabs::cuts(&tabs.iter().map(|t| t.name.clone()).collect::<Vec<_>>());
    let item = |t: &Tab| {
        let state = state_words(t);
        let cut = tabs.iter().position(|x| x.id == t.id).map_or(t.name.len(), |i| cuts[i]);
        TabItem {
            id: s(t.id.0.to_string()),
            name: txt(&t.name),
            head: txt(&t.name[..cut]),
            tail: txt(&t.name[cut..]),
            path: txt(&t.path),
            active: Some(t.id) == active,
            changed: t.changed,
            busy: t.busy,
            running: t.running,
            draft: t.draft,
            failed: txt(&t.failed),
            // The most pressing word comes first.
            mark: txt(state.split(", ").next().unwrap_or_default()),
            state: txt(&state),
        }
    };
    st.tabs.sync(tabs.iter().map(item).collect());
    let on = tabs.iter().find(|t| Some(t.id) == active);
    g.set_now(on.map(item).unwrap_or_default());
    g.set_problem(txt(on.map(|t| t.failed.as_str()).unwrap_or_default()));
    let r = ui.global::<Repo>();
    r.set_open(on.is_some());
    r.set_name(txt(on.map(|t| t.name.as_str()).unwrap_or_default()));
    r.set_root(txt(on.map(|t| t.path.as_str()).unwrap_or_default()));
    r.set_busy(on.is_some_and(|t| t.busy));
    ui.global::<Nav>().set_has_plan(on.is_some_and(|t| t.has_plan));
}

/// Another tab is on screen, all of it at once.
pub fn activated(ui: &AppWindow, st: &mut UiState, a: Activated) {
    ui.global::<TipHost>().set_shown(false);
    // What the window still held of the folder before: a pan waiting for its frame, a dialog
    // opened between the click on the tab and now. The editors' own dialogs close with their view.
    harness::forget_viewport();
    let dialogs = ui.global::<Dialogs>();
    if ["op-plan", "op-run"].contains(&dialogs.get_open().as_str()) {
        dialogs.set_open(s(""));
    }
    state::set_shown(a.tab);
    ui.global::<Nav>().set_page(a.page.index());
    pages::apply(ui, st, a.generation, a.views);

    let g = ui.global::<HarnessState>();
    g.set_zoom(a.harness.canvas.zoom);
    g.set_pan_x(a.harness.canvas.pan_x);
    g.set_pan_y(a.harness.canvas.pan_y);
    g.set_touched(a.harness.canvas.touched);
    g.set_fitted(a.harness.canvas.fitted);
    g.set_key_open(a.harness.key_open);
    g.set_pane_open(a.harness.pane_open);
    g.set_pane_w(a.harness.pane_w);
    // Known before the graph is: the Harness page opens on it without choosing it again.
    g.set_selected(s(&a.selected));
    ui.global::<Selection>().set_node(s(if a.node.is_empty() { &a.selected } else { &a.node }));
    let g = ui.global::<MapsState>();
    g.set_zoom(a.maps.zoom);
    g.set_pan_x(a.maps.pan_x);
    g.set_pan_y(a.maps.pan_y);
    g.set_touched(a.maps.touched);
    g.set_fitted(a.maps.fitted);
}
