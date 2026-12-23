//! The Operations page (slice B3): callbacks to `view::operations::Msg` and the operations job,
//! and the view into `OperationsState`, which the op-plan and op-run dialogs read too.
//!
//! The plan the user confirms is the one the worker last built (`View::plan_ref`), kept here on
//! the UI thread; `ops::apply` makes it again from the compiled-in catalogue and checks the
//! fingerprints before anything runs, so a stale plan is refused rather than run.

use super::Ctx;
use crate::convert::{s, txt};
use crate::jobs;
use crate::state::{Rows, UiState};
use crate::worker::{Cmd, Post};
use crate::{AppWindow, ChoiceItem, Dialogs, OpArg, OpItem, OpLog, OperationsState};
use hv_core::i18n::{tr, trf};
use hv_core::ops::Plan;
use hv_core::view::operations::{Msg, Status, View};
use hv_core::view::Msg as PageMsg;
use hv_core::view::tabs::TabId;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::sync::Arc;

#[derive(Default)]
struct OpRows {
    items: Rows<OpItem>,
    log: Rows<OpLog>,
    args: Rows<OpArg>,
    writes: Rows<SharedString>,
    lines: Rows<SharedString>,
}

thread_local! {
    static ROWS: RefCell<OpRows> = RefCell::new(OpRows::default());
    /// The plan in the dialog, and the tab it was made in.
    static PLAN: RefCell<Option<(Option<TabId>, Arc<Plan>)>> = const { RefCell::new(None) };
    /// The newest run shown (their numbers only grow), so the output dialog opens once per new run:
    /// not on every event, nor for an older one when its folder comes back on screen.
    static SEEN_RUN: RefCell<u64> = const { RefCell::new(0) };
    /// The plan last shown, so its dialog opens when a plan appears and not on every rebuild.
    static SEEN_PLAN: RefCell<String> = const { RefCell::new(String::new()) };
}

fn state_label(state: &str) -> String {
    match state {
        "running" => tr("running"),
        "succeeded" => tr("succeeded"),
        "failed" => tr("failed"),
        "cancelled" => tr("cancelled"),
        "timed-out" => tr("timed out"),
        "refused" => tr("refused"),
        other => other.to_string(),
    }
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<OperationsState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_items(r.items.model());
        g.set_log(r.log.model());
        g.set_plan_args(r.args.model());
        g.set_plan_writes(r.writes.model());
        g.set_run_lines(r.lines.model());
    });
    let send = |ctx: &Ctx, m: Msg| ctx.send(Cmd::Page(PageMsg::Operations(m)));
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_prepare(move |id| {
        PLAN.with(|p| *p.borrow_mut() = None);
        if let Some(ui) = w.upgrade() {
            let g = ui.global::<OperationsState>();
            g.set_has_plan(false);
            g.set_plan_typed(s(""));
            ui.global::<Dialogs>().set_open(s("op-plan"));
        }
        send(&c, Msg::Prepare(id.to_string()));
    });
    let c = ctx.clone();
    g.on_set_arg(move |name, value| send(&c, Msg::SetArg { name: name.to_string(), value: value.to_string() }));
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_close_plan(move || {
        if let Some(ui) = w.upgrade() {
            ui.global::<Dialogs>().set_open(s(""));
        }
        send(&c, Msg::ClosePlan);
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_confirm(move |typed| {
        let Some((tab, plan)) = PLAN.with(|p| p.borrow().clone()) else { return };
        jobs::ops::start(Post { tab, ..c.here() }, plan, typed.to_string());
        send(&c, Msg::ClosePlan);
        if let Some(ui) = w.upgrade() {
            ui.global::<Dialogs>().set_open(s("op-run"));
        }
    });
    g.on_cancel(|| jobs::ops::cancel(crate::state::shown()));
    let w = ui.as_weak();
    g.on_show_run(move || {
        if let Some(ui) = w.upgrade() {
            ui.global::<Dialogs>().set_open(s("op-run"));
        }
    });
    let w = ui.as_weak();
    g.on_close_run(move || {
        if let Some(ui) = w.upgrade() {
            ui.global::<Dialogs>().set_open(s(""));
        }
    });
    g.on_copy_command(move || {
        if let Some((_, p)) = PLAN.with(|p| p.borrow().clone()) {
            jobs::ops::copy(p.command.clone());
        }
    });
    g.on_open_terminal(move || {
        if let Some((_, p)) = PLAN.with(|p| p.borrow().clone()) {
            jobs::ops::terminal(p.root.clone());
        }
    });
    let w = ui.as_weak();
    g.on_open_repo(move || {
        if let Some(ui) = w.upgrade() {
            ui.global::<Dialogs>().set_open(s("repo"));
        }
    });
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<OperationsState>();
    g.set_status(match v.status {
        Status::Loading => 0,
        Status::Empty => 1,
        Status::Normal => 2,
    });
    g.set_message(txt(&v.message));
    g.set_python(txt(&v.python));
    let mut items = Vec::new();
    for grp in &v.groups {
        for (i, o) in grp.ops.iter().enumerate() {
            items.push(OpItem {
                id: s(&o.id),
                title: txt(&o.title),
                summary: txt(&o.summary),
                kind: s(&o.kind),
                confirm: s(&o.confirm),
                writes: txt(o.writes.join(", ")),
                unavailable: txt(&o.unavailable),
                group: txt(&grp.title),
                first: i == 0,
            });
        }
    }
    let log: Vec<OpLog> = v
        .log
        .iter()
        .map(|l| OpLog { id: txt(&l.id), label: txt(state_label(&l.state)), state: s(&l.state), code: txt(&l.code), duration: txt(&l.duration) })
        .collect();

    match &v.plan {
        Some(p) => {
            g.set_has_plan(v.plan_ref.is_some());
            g.set_plan_title(txt(&p.title));
            g.set_plan_summary(txt(&p.summary));
            g.set_plan_kind(s(&p.kind));
            g.set_plan_command(txt(&p.command));
            g.set_plan_hashed(p.hashed as i32);
            g.set_plan_confirm(s(&p.confirm));
            g.set_plan_phrase(s(&p.phrase));
            g.set_plan_phrase_shown(txt(&p.phrase));
            g.set_plan_problem(txt(&p.problem));
        }
        None => g.set_has_plan(false),
    }
    PLAN.with(|slot| *slot.borrow_mut() = v.plan_ref.clone().map(|p| (crate::state::shown(), p)));
    let plan_id = v.plan.as_ref().map(|p| p.id.clone()).unwrap_or_default();
    let appeared = SEEN_PLAN.with(|seen| std::mem::replace(&mut *seen.borrow_mut(), plan_id.clone()) != plan_id);
    if appeared && !plan_id.is_empty() && ui.global::<Dialogs>().get_open().is_empty() {
        ui.global::<Dialogs>().set_open(s("op-plan"));
    }

    let lines: Vec<SharedString> = v.run.as_ref().map(|r| r.lines.iter().map(txt).collect()).unwrap_or_default();
    match &v.run {
        Some(r) => {
            g.set_has_run(true);
            g.set_run_title(txt(&r.title));
            g.set_run_state(s(&r.state));
            g.set_run_label(txt(state_label(&r.state)));
            g.set_run_done(r.done);
            let secs = trf("{} s", &[&format!("{:.1}", r.elapsed_ms as f64 / 1000.0)]);
            g.set_run_summary(txt(match r.code {
                Some(c) => trf("exit {}, {}", &[&c, &secs]),
                None => secs,
            }));
            g.set_run_dropped(r.dropped as i32);
            g.set_run_message(txt(&r.message));
            // A run started elsewhere (a preset, a later slice) still shows its output once.
            let fresh = SEEN_RUN.with(|seen| {
                let mut seen = seen.borrow_mut();
                let newer = r.run > *seen;
                *seen = r.run.max(*seen);
                newer
            });
            if fresh && !r.done && ui.global::<Dialogs>().get_open().is_empty() {
                ui.global::<Dialogs>().set_open(s("op-run"));
            }
        }
        None => g.set_has_run(false),
    }
    ROWS.with(|rows| {
        let rows = rows.borrow();
        rows.items.sync(items);
        rows.log.sync(log);
        rows.lines.sync(lines);
        match &v.plan {
            Some(p) => {
                rows.writes.sync(p.writes.iter().map(txt).collect());
                rows.args.sync(
                    p.args
                        .iter()
                        .map(|a| OpArg {
                            name: s(&a.name),
                            label: txt(&a.label),
                            kind: s(&a.kind),
                            values: enum_choices(&a.values, a.required),
                            required: a.required,
                            value: s(&a.value),
                        })
                        .collect(),
                );
            }
            None => {
                rows.writes.sync(Vec::new());
                rows.args.sync(Vec::new());
            }
        }
    });
    g.set_ready(true);
}

/// The values an argument may take; an optional one can also be left open.
fn enum_choices(values: &[String], required: bool) -> ModelRc<ChoiceItem> {
    let any = (!required).then(|| ChoiceItem { label: s(&tr("Any")), ..ChoiceItem::default() });
    let all = any.into_iter().chain(values.iter().map(|v| ChoiceItem { value: s(v), label: txt(v), ..ChoiceItem::default() }));
    ModelRc::new(VecModel::from(all.collect::<Vec<_>>()))
}
