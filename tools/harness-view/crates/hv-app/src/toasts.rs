//! The toasts at the lower right, one per kind, and the prompt that is copied through them (#111):
//! what was copied, how much of it, and what to do when it could not be.

use crate::convert::{s, txt};
use crate::jobs::clipboard;
use crate::state::Rows;
use crate::{AppWindow, Dialogs, PromptDialogState, ToastView, Toasts};
use hv_core::i18n::{tr, trf};
use hv_core::prompt::{MAX_CHARS, Prompt};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::time::Duration;

const PROMPT: &str = "prompt";
/// A toast that only confirms goes by itself.
const CONFIRMED: Duration = Duration::from_secs(8);

#[derive(Default)]
struct Local {
    list: Rows<ToastView>,
    /// Takes the confirming toast away; a new one starts it again.
    timer: slint::Timer,
    /// The last prompt, for when it has to be copied by hand.
    prompt: Prompt,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local::default());
}

pub fn wire(ui: &AppWindow) {
    let g = ui.global::<Toasts>();
    LOCAL.with(|l| g.set_list(l.borrow().list.model()));
    g.on_dismiss(|i| {
        let list = LOCAL.with(|l| l.borrow().list.0.clone());
        if let Some(i) = usize::try_from(i).ok().filter(|i| *i < list.row_count()) {
            list.remove(i);
        }
    });
    let weak = ui.as_weak();
    g.on_act(move |i| {
        let Some(ui) = weak.upgrade() else { return };
        let list = LOCAL.with(|l| l.borrow().list.0.clone());
        let Some(t) = usize::try_from(i).ok().and_then(|i| list.row_data(i)) else { return };
        if t.kind == PROMPT {
            drop_kind(PROMPT);
            let p = LOCAL.with(|l| l.borrow().prompt.clone());
            show_prompt(&ui, &p.text, p.included, p.total, p.chars, false);
        }
    });
}

fn drop_kind(kind: &str) {
    let list = LOCAL.with(|l| l.borrow().list.0.clone());
    while let Some(i) = list.iter().position(|t| t.kind == kind) {
        list.remove(i);
    }
}

/// Show a toast in place of the one of its kind.
fn show(t: ToastView) {
    let kind = t.kind.to_string();
    let goes = t.severity == "success";
    drop_kind(&kind);
    LOCAL.with(|l| {
        let l = l.borrow();
        l.list.0.push(t);
        l.timer.stop();
        if goes {
            l.timer.start(slint::TimerMode::SingleShot, CONFIRMED, move || drop_kind(&kind));
        }
    });
}

fn toast(severity: &str, title: String, message: String, action: String) {
    show(ToastView { kind: s(PROMPT), severity: s(severity), title: txt(title), message: txt(message), action: txt(action), ..ToastView::default() });
}

/// 12,345: a count of characters a person can read.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Put a prompt on the clipboard and say how much of what was asked for is in it.
pub fn copy_prompt(ui: &AppWindow, p: Prompt) {
    if p.total == 0 {
        return toast("caution", tr("Nothing was copied"), tr("These findings are not there any more. The page shows the ones that are left."), String::new());
    }
    LOCAL.with(|l| l.borrow_mut().prompt = p.clone());
    let weak = ui.as_weak();
    clipboard::put(p.text.clone(), move |ok| {
        let said = move || copied(&p, ok);
        // Tests put it on a clipboard of their own, on this thread.
        if cfg!(test) {
            said();
        } else if let Err(e) = weak.upgrade_in_event_loop(move |_| said()) {
            hv_core::log::warn(format!("no window to say that the prompt was copied: {e}"));
        }
    });
}

fn copied(p: &Prompt, ok: bool) {
    let chars = thousands(p.chars);
    if !ok {
        let why = if cfg!(target_os = "linux") {
            tr("No clipboard program was found (wl-copy, xclip or xsel).")
        } else {
            tr("The system's clipboard program did not take it.")
        };
        toast("critical", tr("The prompt could not be copied"), why, tr("Show the prompt"));
    } else if p.included < p.total {
        toast(
            "caution",
            trf("Prompt copied: {0} of {1} findings", &[&p.included, &p.total]),
            trf("The rest did not fit in one prompt of {} characters. Fix these, assess again, then copy again.", &[&thousands(MAX_CHARS)]),
            String::new(),
        );
    } else {
        toast(
            "success",
            tr("Prompt copied"),
            if p.total == 1 {
                trf("One finding, {} characters. Paste it into your AI agent, opened in this repository.", &[&chars])
            } else {
                trf("{} findings, {} characters. Paste it into your AI agent, opened in this repository.", &[&p.total, &chars])
            },
            String::new(),
        );
    }
}

/// The toast of a development picture (`toast:copied`, `toast:limit`, `toast:failed`); nothing is
/// put on the clipboard.
pub fn preset(state: &str) -> bool {
    let of = |included| Prompt { included, total: 63, chars: 31_204, ..Prompt::default() };
    match state {
        "copied" => copied(&of(63), true),
        "limit" => copied(&of(41), true),
        "failed" => copied(&of(63), false),
        _ => return false,
    }
    true
}

/// Show a prompt to be read. `live`: the Assess page writes it again when its language changes.
pub fn show_prompt(ui: &AppWindow, text: &str, included: usize, total: usize, chars: usize, live: bool) {
    let g = ui.global::<PromptDialogState>();
    g.set_text(s(text));
    g.set_included(included as i32);
    g.set_total(total as i32);
    g.set_chars(s(thousands(chars)));
    g.set_live(live);
    ui.global::<Dialogs>().set_open(s(PROMPT));
}

/// The prompt as it stands in the dialog, to the clipboard.
pub fn copy_shown(ui: &AppWindow) {
    let g = ui.global::<PromptDialogState>();
    let text = g.get_text().to_string();
    let chars = text.chars().count();
    let (included, total) = (g.get_included().max(0) as usize, g.get_total().max(0) as usize);
    copy_prompt(ui, Prompt { text, included, total, chars });
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_count_of_characters_is_grouped_by_thousands() {
        let of = |n| super::thousands(n);
        assert_eq!([of(0), of(999), of(1_000), of(60_000), of(1_234_567)], ["0", "999", "1,000", "60,000", "1,234,567"]);
    }
}
