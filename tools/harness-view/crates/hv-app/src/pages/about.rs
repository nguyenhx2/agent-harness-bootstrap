//! The About page, the update dialog and the mark of a newer version in the navigation (slice C1).
//! `wire` starts the update job (not in a preset, a test sandbox or with `HARNESS_VIEW_NO_UPDATE`)
//! and keeps it told whether the window is on screen; `apply` maps `view::about::View` to `AboutState`,
//! `SettingsUpdatesState` and `UpdateDialogState`. The view also drives the Updates section of
//! Settings, which is built with that page.

use super::Ctx;
use crate::convert::{s, txt};
use crate::jobs::update::{self as job, Job};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{AboutCredit, AboutState, AppWindow, Dialogs, SettingsUpdatesState, UpdateDialogState, UpdateNews, UpdateNote};
use hv_core::view::about::{Kind, Msg, View};
use hv_core::view::Msg as PageMsg;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Default)]
struct Local {
    notes: Rows<UpdateNote>,
    credits: Rows<AboutCredit>,
    replaces: Rows<slint::SharedString>,
    /// The offered version, for Skip.
    offer: String,
    job: Option<Sender<Job>>,
    timer: Option<slint::Timer>,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local::default());
}

fn send(j: Job) {
    LOCAL.with(|l| {
        if let Some(tx) = &l.borrow().job {
            let _ = tx.send(j);
        }
    });
}

/// Open an `https://` page in the browser: no shell, the URL is one argument.
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let r = if cfg!(windows) {
        std::process::Command::new("explorer").arg(url).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = r {
        hv_core::log::warn(format!("open {url}: {e}"));
    }
}

/// Start the update job, unless this run must not reach the network.
fn start_job(ui: &AppWindow, ctx: &Ctx) {
    // A dev picture shows the settings of a first run, before any check.
    let dev = crate::dev::read();
    if dev.preset.is_some() || dev.snapshot.is_some() || hv_core::update::disabled_by_env() {
        return;
    }
    let on_screen = Arc::new(AtomicBool::new(true));
    let weak = ui.as_weak();
    let notify = move |st: &hv_core::update::Status| {
        let bar = hv_core::view::about::build_view(Some(st), &hv_core::config::Config::load(), false);
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                status_bar(&ui, &bar);
            }
        });
    };
    let tx = job::start(ctx.app(), on_screen.clone(), notify);
    // On screen means shown and not minimized, read once a second like the worker's.
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(1), move || {
        if let Some(ui) = weak.upgrade() {
            let w = ui.window();
            on_screen.store(w.is_visible() && !w.is_minimized(), Ordering::Relaxed);
        }
    });
    LOCAL.with(|l| {
        let mut l = l.borrow_mut();
        l.job = tx;
        l.timer = Some(timer);
    });
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let a = ui.global::<AboutState>();
    LOCAL.with(|l| {
        let l = l.borrow();
        a.set_notes(l.notes.model());
        a.set_credits(l.credits.model());
        let d = ui.global::<UpdateDialogState>();
        d.set_notes(l.notes.model());
        d.set_replaces(l.replaces.model());
    });
    a.on_check_now(|| send(Job::CheckNow));
    a.on_rollback(|| send(Job::Rollback));
    a.on_open_page(|| open_url(&hv_core::update::releases_page()));
    let weak = ui.as_weak();
    a.on_install(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Dialogs>().set_open(s("update"));
        }
    });
    let weak = ui.as_weak();
    ui.global::<UpdateDialogState>().on_confirm(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Dialogs>().set_open(s(""));
        }
        send(Job::Install);
    });
    crate::restart::wire(ui, ctx);
    let c = ctx.clone();
    a.on_skip(move || {
        let v = LOCAL.with(|l| l.borrow().offer.clone());
        c.send(Cmd::Page(PageMsg::About(Msg::Skip(v))));
    });
    start_job(ui, ctx);
}

pub fn send_check() {
    send(Job::CheckNow);
}

fn kind(k: Kind) -> i32 {
    match k {
        Kind::Off => 0,
        Kind::Idle => 1,
        Kind::Checking => 2,
        Kind::UpToDate => 3,
        Kind::Available => 4,
        Kind::Downloading => 5,
        Kind::Installing => 6,
        Kind::Installed => 7,
        Kind::RolledBack => 8,
        Kind::Failed => 9,
    }
}

fn status_bar(ui: &AppWindow, v: &View) {
    let b = ui.global::<UpdateNews>();
    b.set_state(s(&v.status_bar));
    b.set_version(txt(&v.offer));
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let a = ui.global::<AboutState>();
    a.set_ready(true);
    a.set_version(txt(&v.version));
    a.set_target(txt(&v.target));
    a.set_kind(kind(v.kind));
    a.set_headline(txt(&v.headline));
    a.set_detail(txt(&v.detail));
    a.set_offer(txt(&v.offer));
    a.set_progress(v.progress);
    a.set_withdrawn(v.withdrawn);
    a.set_skipped(v.skipped);
    a.set_can_install(v.can_install);
    a.set_can_check(v.can_check);
    a.set_install_blocked(txt(&v.install_blocked));
    a.set_previous(txt(&v.previous));
    a.set_previous_note(txt(&v.previous_note));
    a.set_installed(txt(&v.installed));
    a.set_restart(txt(&v.restart));
    a.set_restart_note(txt(&v.restart_note));
    a.set_can_restart(v.can_restart);
    a.set_over(txt(&v.over));

    let d = ui.global::<UpdateDialogState>();
    d.set_version(txt(&v.offer));
    d.set_replaced(txt(&v.on_disk));
    d.set_over(txt(&v.over));
    d.set_withdrawn(v.withdrawn);

    let u = ui.global::<SettingsUpdatesState>();
    u.set_ready(true);
    u.set_enabled(v.enabled);
    u.set_note(txt(&v.enabled_note));
    let waits = matches!(v.kind, Kind::Installed | Kind::RolledBack) && !v.restart.is_empty();
    u.set_headline(txt(if waits { &v.restart } else { &v.headline }));
    u.set_can_check(v.can_check);
    u.set_checking(v.kind == Kind::Checking);

    status_bar(ui, &v);
    LOCAL.with(|l| {
        let mut l = l.borrow_mut();
        l.offer = v.offer.clone();
        l.notes.sync(v.notes.iter().map(|n| UpdateNote { heading: txt(&n.heading), text: txt(&n.text) }).collect());
        l.credits.sync(
            v.credits
                .iter()
                .map(|c| AboutCredit { name: txt(&c.name), licence: txt(&c.licence), text: txt(&c.text) })
                .collect(),
        );
        l.replaces.sync(v.replaces.iter().map(txt).collect());
    });
}
