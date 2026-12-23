//! "Restart to use it" (issue #113): start the installed program and close this one.
//!
//! In this order, so that nothing is lost when a step fails: the question a closing window asks
//! (`tabs::may_leave`), the open folders written down by the worker, the new program started and
//! heard from, and only then this window closed. Until then it stays as it is.

use crate::pages::Ctx;
use crate::worker::Cmd;
use crate::{AboutState, AppWindow, tabs};
use hv_core::i18n::trf;
use hv_core::update;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Set for the program being started; it then prints `READY` once its window works.
const ASKED: &str = "HARNESS_VIEW_TELL_READY";
const READY: &str = "ready";
/// A version older than this handshake (after a rollback) says nothing: one that still runs after
/// this long has started.
const LONG_ENOUGH: Duration = Duration::from_secs(10);

static WAITED_FOR: AtomicBool = AtomicBool::new(false);

thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

fn ctx() -> Option<Ctx> {
    CTX.with(|c| c.borrow().clone())
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
    let (c, w) = (ctx.clone(), ui.as_weak());
    ui.global::<AboutState>().on_restart_now(move || {
        if let Some(ui) = w.upgrade()
            && !ui.global::<AboutState>().get_restarting()
            && tabs::may_leave(&ui, &c, true)
        {
            go(&ui);
        }
    });
}

/// Nothing holds the window any more: have the open folders written down (`saved` goes on).
pub fn go(ui: &AppWindow) {
    if let Some(c) = ctx() {
        ui.global::<AboutState>().set_restarting(true);
        c.send(Cmd::SaveSession);
    }
}

/// The worker's answer to `Cmd::SaveSession`.
pub fn saved(ui: &AppWindow, done: Result<(), String>) {
    if let Err(why) = done {
        return failed(ui, &why);
    }
    let Some(exe) = update::this_install().map(|d| update::apply::app_exe(&d)) else {
        return failed(ui, "no program folder");
    };
    let weak = ui.as_weak();
    let spawned = std::thread::Builder::new().name("hv-restart".into()).spawn(move || {
        let done = start(&exe, LONG_ENOUGH);
        let _ = weak.upgrade_in_event_loop(move |ui| started(&ui, done));
    });
    if let Err(e) = spawned {
        failed(ui, &e.to_string());
    }
}

/// The new program runs, or it does not and this window stays.
pub fn started(ui: &AppWindow, done: Result<(), String>) {
    match done {
        Ok(()) => {
            hv_core::log::log("restart: the installed program has started, this one closes");
            ui.global::<AboutState>().set_restarting(false);
            // Something typed while it was starting is asked about like any other edit.
            if ctx().is_none_or(|c| tabs::saved_everywhere(ui, &c)) {
                tabs::leave(ui);
            }
        }
        Err(why) => failed(ui, &why),
    }
}

fn failed(ui: &AppWindow, why: &str) {
    hv_core::log::error(format!("restart: {why}"));
    ui.global::<AboutState>().set_restarting(false);
    tabs::refused(ui, &trf("Harness View did not start again, so this window stays open: {}", &[&why]));
}

/// Start `exe` and wait until it says that its window works. It ended before that: it did not
/// start.
fn start(exe: &Path, long_enough: Duration) -> Result<(), String> {
    let mut c = Command::new(exe);
    c.env(ASKED, "1");
    watch(c, exe, long_enough)
}

fn watch(mut c: Command, exe: &Path, long_enough: Duration) -> Result<(), String> {
    let shown = hv_core::paths::shown(exe);
    let mut child = c
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{shown}: {e}"))?;
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        // Ends with the line, with the program, or with this process.
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(out).read_line(&mut line);
            if line.trim() == READY {
                let _ = tx.send(());
            }
        });
    }
    let end = Instant::now() + long_enough;
    loop {
        if rx.recv_timeout(Duration::from_millis(50)).is_ok() {
            return Ok(());
        }
        match child.try_wait() {
            Ok(Some(status)) => return Err(format!("{shown}: {status}")),
            Ok(None) if Instant::now() < end => {
                // The sender is gone when an older version closed its output: no hot loop then.
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => return Ok(()),
            Err(e) => return Err(format!("{shown}: {e}")),
        }
    }
}

/// The other side, first thing in `main`: whether another harness-view waits to hear that this one
/// has started. The variable goes, so nothing this program starts inherits it.
pub fn note_asked() {
    if std::env::var_os(ASKED).is_some() {
        WAITED_FOR.store(true, Ordering::Relaxed);
        // SAFETY: no other thread runs yet.
        unsafe { std::env::remove_var(ASKED) };
    }
}

/// Tell it once the event loop runs. Never `println!`, which panics when that program is gone.
pub fn tell_ready() {
    if !WAITED_FOR.load(Ordering::Relaxed) {
        return;
    }
    slint::Timer::single_shot(Duration::ZERO, || {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{READY}").and_then(|()| out.flush());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system's shell, run as a program that says `line`, or nothing, and then goes on or ends.
    fn program(line: &str, code: Option<i32>) -> (Command, &'static Path) {
        let end = code.map_or("ping -n 30 127.0.0.1 >nul".to_string(), |c| format!("exit {c}"));
        let (exe, flag, end) = if cfg!(windows) { ("cmd.exe", "/C", end) } else { ("sh", "-c", code.map_or("exec sleep 30".into(), |c| format!("exit {c}"))) };
        let said = if line.is_empty() { end } else if cfg!(windows) { format!("echo {line}&{end}") } else { format!("echo {line}; {end}") };
        let mut c = Command::new(exe);
        c.arg(flag);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            c.raw_arg(said);
        }
        #[cfg(not(windows))]
        c.arg(said);
        (c, Path::new(exe))
    }

    #[test]
    fn a_program_has_started_when_it_says_so_or_still_runs_after_a_while() {
        let t = Instant::now();
        let (c, exe) = program(READY, None);
        assert_eq!(watch(c, exe, Duration::from_secs(20)), Ok(()));
        assert!(t.elapsed() < Duration::from_secs(10), "its word was not heard");
        // One from before the handshake.
        let (c, exe) = program("", None);
        assert_eq!(watch(c, exe, Duration::from_millis(400)), Ok(()));
    }

    #[test]
    fn a_program_that_ends_or_is_not_there_did_not_start() {
        for code in [0, 3] {
            let (c, exe) = program("", Some(code));
            assert!(watch(c, exe, Duration::from_secs(20)).is_err(), "exit {code} counted as a start");
        }
        let gone = std::env::temp_dir().join("hv-no-such-program");
        let why = start(&gone, Duration::from_secs(20)).unwrap_err();
        assert!(why.contains("hv-no-such-program"), "{why}");
    }
}
