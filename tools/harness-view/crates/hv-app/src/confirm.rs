//! The shared confirmation dialog (ui/dialogs/confirm.slint), usable from any page.
//!
//! A page registers, once at wire time, what accepting and cancelling do for its `purpose`, then
//! fills `ConfirmDialogState` (purpose included) and opens the dialog. The shell sends the
//! dialog's two callbacks here; a purpose nobody registered just closes the dialog, as before.
//! A handler decides itself when the dialog goes away: one that waits for the worker leaves it
//! open, so a write that fails can show its problem in place.

use crate::convert::s;
use crate::{AppWindow, ConfirmDialogState, Dialogs};
use slint::{ComponentHandle, ModelRc};
use std::cell::RefCell;
use std::collections::HashMap;

type Handler = Box<dyn Fn(&AppWindow)>;

thread_local! {
    static HANDLERS: RefCell<HashMap<&'static str, (Handler, Handler)>> = RefCell::new(HashMap::new());
}

/// What `accept` and `cancel` do while the dialog is asking for `purpose`.
pub fn register(purpose: &'static str, accept: impl Fn(&AppWindow) + 'static, cancel: impl Fn(&AppWindow) + 'static) {
    HANDLERS.with(|h| h.borrow_mut().insert(purpose, (Box::new(accept), Box::new(cancel))));
}

/// Take the dialog down and forget the question, so the next one starts from a blank dialog.
pub fn close(ui: &AppWindow) {
    let g = ui.global::<ConfirmDialogState>();
    g.set_purpose(s(""));
    g.set_items_label(s(""));
    g.set_items(ModelRc::default());
    g.set_note_label(s(""));
    g.set_note(s(""));
    g.set_phrase(s(""));
    g.set_phrase_shown(s(""));
    g.set_typed(s(""));
    g.set_problem(s(""));
    if ui.global::<Dialogs>().get_open() == "confirm" {
        ui.global::<Dialogs>().set_open(s(""));
    }
}

fn answer(ui: &AppWindow, accepted: bool) {
    let purpose = ui.global::<ConfirmDialogState>().get_purpose();
    let handled = HANDLERS.with(|h| match h.borrow().get(purpose.as_str()) {
        Some((accept, cancel)) => {
            if accepted { accept(ui) } else { cancel(ui) }
            true
        }
        None => false,
    });
    if !handled {
        close(ui);
    }
}

/// The shell's wiring of the dialog's callbacks (app.rs).
pub fn wire(ui: &AppWindow) {
    let g = ui.global::<ConfirmDialogState>();
    let w = ui.as_weak();
    g.on_accepted(move || {
        if let Some(ui) = w.upgrade() {
            answer(&ui, true);
        }
    });
    let w = ui.as_weak();
    g.on_cancelled(move || {
        if let Some(ui) = w.upgrade() {
            answer(&ui, false);
        }
    });
}
