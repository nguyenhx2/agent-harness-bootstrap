//! The part of a graph on screen, told to the worker (ADR 0007, point 4), for the canvas of the
//! Harness page and of the Maps page.
//!
//! The worker answers with the nodes and lines of that part. A pan or a zoom asks at most once a
//! frame, and only when the answer could differ. A change of the canvas's size asks at once and
//! waits a moment for the answer (ADR 0016): the rows and the gaps of a picture follow the size of
//! its canvas, so without the wait the window draws the picture of the old size first, fitted to
//! the new one, and the right picture a frame later. The worker makes a picture that will be
//! fitted for its fitted view (`hv_core::layout::fitted`), so one answer is enough.

use crate::pages::Ctx;
use crate::worker::{Cmd, Out};
use crate::AppWindow;
use hv_core::layout::Viewport;
use hv_core::view::Built;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a change of size waits for the worker before the window is drawn without the answer.
/// An idle worker takes a few milliseconds; a busy one is not waited for twice (`LATE`).
const WAIT: Duration = Duration::from_millis(50);

thread_local! {
    /// What the canvas shows now.
    static WANT: Cell<Option<Viewport>> = const { Cell::new(None) };
    /// The viewport asked for and not answered yet, and the one the picture on screen was made for.
    /// They differ: the worker makes a picture that will be fitted for its fitted view, whatever
    /// was asked. So a question stops counting when its answer is here (`shown`), and from then on
    /// only the picture itself says what is on screen. Kept after its answer, a question the worker
    /// answered with another view stopped the canvas from asking for the part it really shows: a
    /// selected node at the far end of a wide graph stood in an empty column.
    static ASKED: Cell<Option<Viewport>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Viewport>> = const { Cell::new(None) };
    /// A pan or a zoom waiting for its frame.
    static PENDING: Rc<RefCell<Option<Viewport>>> = Rc::new(RefCell::new(None));
    /// Where the worker's answers can be waited for; none in a preset and in most tests.
    static ANSWERS: RefCell<Option<Arc<Answers>>> = const { RefCell::new(None) };
    /// The last wait ended without an answer: the worker is busy, and the next change of size
    /// does not wait for it again until an answer has come.
    static LATE: Cell<bool> = const { Cell::new(false) };
    /// `WAIT`, or what a test gives a slow machine.
    static PATIENCE: Cell<Duration> = const { Cell::new(WAIT) };
}

/// Wait this long instead of `WAIT`: a test counts what a change of size sets off, and must not
/// depend on how fast its machine is.
#[cfg(test)]
pub fn patience(d: Duration) {
    PATIENCE.set(d);
}

/// The worker's built views, handed straight to the UI thread while it waits for one.
#[derive(Default)]
pub struct Answers(Mutex<Option<Sender<Out>>>);

impl Answers {
    /// From the worker's thread: `out` back, unless the UI thread waits for built views and took
    /// it. The lock is held over the send, so nothing is taken after the wait has ended.
    pub fn offer(&self, out: Out) -> Option<Out> {
        if !matches!(out, Out::Built { .. }) {
            return Some(out);
        }
        match &*self.0.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(tx) => tx.send(out).err().map(|e| e.0),
            None => Some(out),
        }
    }

    fn set(&self, tx: Option<Sender<Out>>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = tx;
    }
}

/// Where this thread's window waits for the worker from now on.
pub fn answers(a: Option<Arc<Answers>>) {
    ANSWERS.with(|w| *w.borrow_mut() = a);
}

/// Whether the worker's answer for `last` still holds for `want`. A new canvas size always asks
/// again: the worker spreads the rows and columns of a Flow over exactly that size, and an answer
/// for a canvas 50 px narrower cuts a node at the right edge.
fn near(want: &Viewport, last: &Viewport) -> bool {
    if want.width == 0.0 || last.width == 0.0 {
        return want == last;
    }
    let slack = hv_core::layout::VISIBLE_MARGIN / 2.0 / want.zoom.max(0.01);
    (want.x - last.x).abs() < slack
        && (want.y - last.y).abs() < slack
        && (want.zoom / last.zoom - 1.0).abs() < 0.1
        && same_size(want, last)
}

fn same_size(a: &Viewport, b: &Viewport) -> bool {
    (a.width - b.width).abs() < 1.0 && (a.height - b.height).abs() < 1.0
}

fn ask(ctx: &Ctx, vp: Viewport) {
    ASKED.set(Some(vp));
    crate::dev::VIEWPORTS.set(crate::dev::VIEWPORTS.get() + 1);
    ctx.send(Cmd::Viewport(vp));
}

/// Tell the worker what part of the graph is on screen, when the nodes and lines there could
/// differ from what was asked for or is shown: a pan smaller than half the margin the scene keeps
/// around the viewport, or a small zoom, cannot bring a new node in. The worker answers with the
/// graph view alone (`Worker::build_canvas`).
pub fn send(ui: &AppWindow, ctx: &Ctx, want: Viewport) {
    WANT.set(Some(want));
    let (asked, shown) = (ASKED.get(), SHOWN.get());
    if asked.is_some_and(|l| near(&want, &l)) || shown.is_some_and(|l| near(&want, &l)) {
        return;
    }
    let pending = PENDING.with(Rc::clone);
    if want.width > 0.0 && !asked.or(shown).is_some_and(|l| same_size(&want, &l)) {
        // Whatever waited was for the size before.
        pending.borrow_mut().take();
        let waiter = ANSWERS.with(|a| a.borrow().clone()).filter(|_| !LATE.get() && !crate::state::busy());
        match waiter {
            Some(a) => wait(ui, ctx, &a, want),
            None => ask(ctx, want),
        }
        return;
    }
    let was_waiting = pending.borrow_mut().replace(want).is_some();
    if was_waiting {
        return;
    }
    let ctx = ctx.clone();
    slint::Timer::single_shot(Duration::from_millis(16), move || {
        if let Some(v) = pending.borrow_mut().take() {
            // An answer that came meanwhile may hold for it.
            if !SHOWN.get().is_some_and(|l| near(&v, &l)) {
                ask(&ctx, v);
            }
        }
    });
}

/// Ask for `want` and put the worker's views on screen as they come, until the one made for this
/// size has come or `WAIT` is over. Whatever comes later takes the usual way.
fn wait(ui: &AppWindow, ctx: &Ctx, answers: &Answers, want: Viewport) {
    let (tx, rx) = mpsc::channel();
    answers.set(Some(tx));
    let start = Instant::now();
    ask(ctx, want);
    let mut answered = false;
    while !answered {
        let Ok(out) = rx.recv_timeout(PATIENCE.get().saturating_sub(start.elapsed())) else { break };
        answered = made_for(&out, &want);
        crate::app::handle(ui, out);
    }
    answers.set(None);
    for out in rx.try_iter() {
        crate::app::handle(ui, out);
    }
    LATE.set(!answered);
    crate::dev::WAITED_US.set(crate::dev::WAITED_US.get() + start.elapsed().as_micros() as u32);
}

/// Whether `out` holds the graph of the folder on screen, made for a canvas of the size of `want`.
fn made_for(out: &Out, want: &Viewport) -> bool {
    let Out::Built { tab, views, .. } = out else { return false };
    *tab == crate::state::shown()
        && views.iter().any(|v| match v {
            Built::Harness(h) => same_size(&h.viewport, want),
            Built::Maps(m) => same_size(&m.viewport, want),
            _ => false,
        })
}

/// A graph made for `vp` is on screen now, the answer to the question `asked`. `refit`: its canvas
/// will fit it, and then says what it shows by itself. Without that, the viewport to ask for
/// again, when the canvas shows another part than the picture was made for and no question for it
/// is on its way: the worker took the picture for one that would be fitted.
pub fn shown(vp: Viewport, asked: Viewport, refit: bool) -> Option<Viewport> {
    LATE.set(false);
    if ASKED.get() == Some(asked) {
        ASKED.set(None);
    }
    if vp.width <= 0.0 {
        return None;
    }
    SHOWN.set(Some(vp));
    if refit {
        return None;
    }
    WANT.get().filter(|w| !near(w, &vp) && !ASKED.get().is_some_and(|a| near(w, &a)))
}

/// Another folder is on screen: what was asked for and shown, and a move waiting for its frame,
/// were for the one before.
pub fn forget() {
    WANT.set(None);
    ASKED.set(None);
    SHOWN.set(None);
    LATE.set(false);
    PENDING.with(|p| *p.borrow_mut() = None);
}

/// What the canvas shows and what the picture on screen was made for, when the one holds for the
/// other and nothing is asked or waiting: the window has come to rest on the right picture.
#[cfg(test)]
pub fn at_rest() -> Result<(Viewport, Viewport), String> {
    let (want, asked, shown) = (WANT.get(), ASKED.get(), SHOWN.get());
    let pending = PENDING.with(|p| *p.borrow());
    match (want, shown) {
        (Some(w), Some(s)) if near(&w, &s) && pending.is_none() && asked.is_none_or(|a| near(&w, &a)) => Ok((w, s)),
        _ => Err(format!("the canvas shows {want:?}, the picture is for {shown:?}, asked {asked:?}, waiting {pending:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resize_asks_the_worker_again_and_a_small_pan_does_not() {
        let last = Viewport { x: 0.0, y: 0.0, width: 1200.0, height: 600.0, zoom: 1.0 };
        assert!(near(&Viewport { x: 30.0, ..last }, &last));
        assert!(!near(&Viewport { x: 300.0, ..last }, &last));
        assert!(!near(&Viewport { width: 1270.0, ..last }, &last));
        assert!(!near(&Viewport { height: 570.0, ..last }, &last));
    }
}
