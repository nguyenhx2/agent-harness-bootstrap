//! UI behaviour tests on Slint's headless testing backend: the real window, wired the way the
//! app wires it, with the worker replaced by a channel the test reads. Each test drives the UI
//! the way a user or the worker would and checks what reached hv-core or the screen.

use crate::pages::{self, editors, Ctx};
use crate::worker::{Cmd, Out};
use crate::{AppWindow, ConfirmDialogState, Dialogs, EditorState};
use hv_core::view::editors::{Msg, Open, View};
use hv_core::view::text::unbroken;
use hv_core::view::{Built, Msg as PageMsg};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model};
use std::cell::Cell;
use std::sync::mpsc::{channel, Receiver};

thread_local! {
    static BACKEND: Cell<bool> = const { Cell::new(false) };
}

/// The window, wired as app.rs wires it, and what it sends to the worker. Wiring reads the
/// config (the Skills page does), so the window lives in a sandbox: without one, the test passed
/// only while another test happened to hold a sandbox. Bind the sandbox first so it drops last.
fn window() -> (hv_core::testkit::Sandbox, AppWindow, Receiver<Cmd>) {
    let sb = hv_core::testkit::Sandbox::new();
    if !BACKEND.with(|b| b.replace(true)) {
        i_slint_backend_testing::init_no_event_loop();
    }
    let ui = AppWindow::new().unwrap();
    let (tx, rx) = channel();
    pages::wire(&ui, &Ctx { tx });
    crate::confirm::wire(&ui);
    ui.show().unwrap();
    (sb, ui, rx)
}

fn editors_preset(name: &str) -> View {
    match hv_core::view::preset("editors", name).unwrap().into_iter().next() {
        Some(Built::Editors(v)) => v,
        _ => panic!("no editors preset {name}"),
    }
}

fn apply(ui: &AppWindow, v: View) {
    crate::state::with(|st| editors::apply(ui, st, v));
}

fn editor_msgs(rx: &Receiver<Cmd>) -> Vec<Msg> {
    rx.try_iter()
        .filter_map(|c| match c {
            Cmd::Page(PageMsg::Editors(m)) => Some(m),
            _ => None,
        })
        .collect()
}

fn press(ui: &AppWindow, key: Key) {
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

/// Whether an element with this accessible role and label is in the window now.
fn shown(ui: &AppWindow, role: AccessibleRole, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(ui, label).any(|e| e.accessible_role() == Some(role))
}

#[test]
fn esc_on_an_editor_closes_it_in_hv_core_too() {
    let (_sb, ui, rx) = window();
    let v = editors_preset("steps");
    assert_eq!(v.open, Open::Steps);
    apply(&ui, v);
    assert_eq!(ui.global::<Dialogs>().get_open(), "steps");
    // The dialog is in the tree (and took the focus as it was created).
    assert!(shown(&ui, AccessibleRole::Groupbox, &ui.global::<EditorState>().get_title()));
    press(&ui, Key::Escape);
    assert_eq!(ui.global::<Dialogs>().get_open(), "", "Esc did not close the editor");
    let msgs = editor_msgs(&rx);
    assert!(msgs.iter().any(|m| matches!(m, Msg::Close)), "Esc closed the dialog but hv-core still holds the edit");
}

#[test]
fn the_toggle_asks_in_the_confirm_dialog_and_closes_only_when_hv_core_is_done() {
    let (_sb, ui, rx) = window();
    let v = editors_preset("toggle-hard");
    let t = v.toggle.clone().unwrap();
    apply(&ui, v.clone());
    let c = ui.global::<ConfirmDialogState>();
    assert_eq!(ui.global::<Dialogs>().get_open(), "confirm");
    assert_eq!(c.get_purpose(), "toggle");
    let items: Vec<String> = c.get_items().iter().map(|f| f.to_string()).collect();
    let want: Vec<String> = t.files.iter().map(|f| unbroken(f)).collect();
    assert!(!want.is_empty());
    assert_eq!(items, want, "the dialog does not list the files the toggle changes");
    assert_eq!(c.get_phrase(), t.phrase.as_str(), "a protected item must ask for the phrase");

    // Confirm: the reason and the typed phrase go to hv-core; the dialog waits for its answer.
    c.set_note("not needed here".into());
    c.set_typed(t.phrase.as_str().into());
    c.invoke_accepted();
    let msgs = editor_msgs(&rx);
    assert!(msgs.iter().any(|m| matches!(m, Msg::ToggleReason(r) if r == "not needed here")));
    assert!(msgs.iter().any(|m| matches!(m, Msg::ToggleConfirm(p) if *p == t.phrase)));
    assert_eq!(ui.global::<Dialogs>().get_open(), "confirm");

    // Refused: the dialog stays, with the reason.
    let mut failed = v.clone();
    failed.toggle.as_mut().unwrap().problem = "refused: the file changed".into();
    apply(&ui, failed);
    assert_eq!(ui.global::<Dialogs>().get_open(), "confirm", "a failed toggle closed the dialog");
    assert_eq!(c.get_problem(), "refused: the file changed");

    // Done: hv-core drops the toggle, and the dialog goes with it.
    let mut done = v.clone();
    done.toggle = None;
    apply(&ui, done);
    assert_eq!(ui.global::<Dialogs>().get_open(), "", "the dialog outlived a finished toggle");
    assert_eq!(c.get_purpose(), "");
}

#[test]
fn a_cancelled_toggle_is_not_reopened_by_a_view_built_before_the_cancel() {
    let (_sb, ui, rx) = window();
    let v = editors_preset("toggle-soft");
    apply(&ui, v.clone());
    assert_eq!(ui.global::<Dialogs>().get_open(), "confirm");
    press(&ui, Key::Escape);
    assert_eq!(ui.global::<Dialogs>().get_open(), "");
    assert!(editor_msgs(&rx).iter().any(|m| matches!(m, Msg::ToggleCancel)));
    // The worker had not seen the cancel yet: its view still holds the toggle.
    apply(&ui, v);
    assert_eq!(ui.global::<Dialogs>().get_open(), "", "a stale view reopened the cancelled toggle");
    // Nor does it write its question back into the closed dialog, where the next one would start.
    let c = ui.global::<ConfirmDialogState>();
    assert_eq!(c.get_purpose(), "");
    assert_eq!(c.get_note_label(), "", "a stale view refilled the closed dialog");
}

#[test]
fn the_plan_entry_follows_has_plan() {
    let (_sb, ui, _rx) = window();
    let opened = |has_plan| Out::Opened { root: "/work/example".into(), name: "example".into(), has_plan };
    crate::app::handle(&ui, opened(true));
    assert!(shown(&ui, AccessibleRole::Tab, "Plan"), "a repository with a plan shows no Plan entry");
    crate::app::handle(&ui, opened(false));
    assert!(!shown(&ui, AccessibleRole::Tab, "Plan"), "a repository without a plan shows a Plan entry");
    // The dev presets open the fixture repository, which has a plan.
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "assess", "normal")));
    assert!(shown(&ui, AccessibleRole::Tab, "Plan"), "a preset hides the Plan entry the fixture has");
}

/// The update dialog's notes in the middle of a gap: each line sits right under the one before.
/// The ScrollView stretched short notes to its own height, and the layout shared the spare room
/// out between the headings and texts.
#[test]
fn the_update_notes_have_no_gaps_at_any_width() {
    let (_sb, ui, _rx) = window();
    for (w, h) in [(1440.0, 900.0), (1024.0, 768.0), (375.0, 760.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, h));
        crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "dialog", "update")));
        let notes = ui.global::<crate::UpdateDialogState>().get_notes();
        let blocks: Vec<_> = notes.iter().flat_map(|n| [n.heading, n.text]).filter(|t| !t.is_empty()).collect();
        assert!(blocks.len() >= 4, "the preset has too few notes to show a gap: {blocks:?}");
        // The About page behind the dialog shows the same notes; the dialog's come last in the tree.
        let at: Vec<_> = blocks
            .iter()
            .map(|t| {
                let e = ElementHandle::find_by_accessible_label(&ui, t).last().unwrap_or_else(|| panic!("{t:?} is not shown at {w}"));
                (e.absolute_position().y, e.size().height)
            })
            .collect();
        for (i, p) in at.windows(2).enumerate() {
            let gap = p[1].0 - (p[0].0 + p[0].1);
            assert!((0.0..=12.5).contains(&gap), "{gap} px between {:?} and {:?} at {w} px", blocks[i], blocks[i + 1]);
        }
        // Nor may a text itself be stretched: one line of 14 px text is under 24 px tall.
        assert!(at[0].1 < 24.0, "the first heading is {} px tall at {w} px", at[0].1);
        ui.global::<Dialogs>().set_open("".into());
    }
}

/// A portable copy that cannot save says so on whatever page is open, and Settings shows the mode
/// and the whole path.
#[test]
fn settings_shows_a_portable_copy_and_every_page_its_problem() {
    let (_sb, ui, _rx) = window();
    let g = ui.global::<crate::SettingsGeneralState>();
    let bar = ui.global::<crate::DataFolder>();
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "settings", "normal")));
    assert_eq!((g.get_portable().as_str(), bar.get_problem().as_str()), ("No", ""));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "settings", "portable")));
    assert_eq!((g.get_portable().as_str(), bar.get_problem().as_str()), ("Yes", ""));
    let path = g.get_data_dir();
    // Shown with hyphens that do not break a line.
    assert!(path.replace('\u{2011}', "-").ends_with("-portable/harness-view-data"), "{path}");
    // Tall enough that the card is not scrolled out of view, where no element is found.
    for w in [1440.0, 1024.0, 375.0] {
        ui.window().set_size(slint::LogicalSize::new(w, 1600.0));
        let e = ElementHandle::find_by_accessible_label(&ui, &path).next().unwrap_or_else(|| panic!("the data folder is not shown in full at {w} px"));
        assert!(e.absolute_position().x + e.size().width <= w, "the data folder runs out of a {w} px window");
    }
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "settings", "unwritable")));
    let said = format!("Nothing can be saved. {}", bar.get_problem());
    for page in [7, 0, 8] {
        ui.global::<crate::Nav>().set_page(page);
        assert!(shown(&ui, AccessibleRole::Text, &said), "page {page} does not say that nothing can be saved");
    }
}

#[test]
fn the_bundled_japanese_catalogue_wraps_between_phrases() {
    let (_sb, ui, _rx) = window();
    slint::select_bundled_translation("ja").unwrap();
    // build.rs bundles the catalogue through hv-core's phrase pass: the nav entry's @tr text
    // is the katakana word held together, exactly as hv-core's `tr` would give it.
    let held = hv_core::view::cjk::join("\u{30cf}\u{30fc}\u{30cd}\u{30b9}");
    assert!(held.contains('\u{2060}'));
    let found = shown(&ui, AccessibleRole::Tab, &held);
    slint::select_bundled_translation("").unwrap();
    assert!(found, "the Harness entry is not {held:?} in the Japanese window");
}
