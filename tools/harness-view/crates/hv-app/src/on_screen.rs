//! On screen means shown and not minimized (IMPLEMENTATION.md section 7). Read once a second on
//! the UI thread by a wrapped `Timer` (a component cannot inherit Timer); a change is sent to the
//! worker, which then stops or resumes rebuilding.

use crate::AppWindow;
use crate::worker::Cmd;
use slint::ComponentHandle;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::Sender;

pub struct OnScreen {
    _timer: slint::Timer,
}

impl OnScreen {
    pub fn start(ui: &AppWindow, tx: Sender<Cmd>) -> OnScreen {
        let weak = ui.as_weak();
        let last = Rc::new(Cell::new(true));
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(1), move || {
            let Some(ui) = weak.upgrade() else { return };
            let w = ui.window();
            let now = w.is_visible() && !w.is_minimized();
            if now != last.get() {
                last.set(now);
                let _ = tx.send(Cmd::SetOnScreen(now));
            }
        });
        OnScreen { _timer: timer }
    }
}
