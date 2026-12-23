//! The Activity page (slice C3): wires the page's buttons to `view::activity` messages, keeps the
//! tracker running only while activity is on and the page is on screen (`jobs::activity`), and
//! maps the view to `ActivityState` and `SettingsActivityState` (the Settings section's view is
//! the same one, built with the Settings page).

use super::Ctx;
use crate::convert::{s, txt};
use crate::jobs::activity as job;
use crate::state::{Rows, UiState};
use crate::table::{self, Table};
use crate::worker::Cmd;
use crate::{ActAgent, ActBar, ActLane, ActMark, ActRepo, ActSource, ActivityState, AppWindow, Fact, Nav, SettingsActivityState};
use hv_core::view::activity::{Msg, Status, Tab, View};
use hv_core::view::{Msg as PageMsg, PageId};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Default)]
struct Local {
    sources: Rows<ActSource>,
    sessions: Table,
    facts: Rows<Fact>,
    agents: Rows<ActAgent>,
    verdicts: Table,
    lanes: Rows<ActLane>,
    notices: Rows<slint::SharedString>,
    repos: Rows<ActRepo>,
    /// The repository of the last Activity view, and whether activity is on for it.
    root: PathBuf,
    enabled: bool,
    timer: Option<slint::Timer>,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local::default());
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<ActivityState>();
    LOCAL.with(|l| {
        let l = l.borrow();
        g.set_sources(l.sources.model());
        g.set_session_facts(l.facts.model());
        g.set_agents(l.agents.model());
        g.set_lanes(l.lanes.model());
        g.set_notices(l.notices.model());
        ui.global::<SettingsActivityState>().set_repos(l.repos.model());
    });
    let page = |m: fn() -> Msg| {
        let c = ctx.clone();
        move || c.send(Cmd::Page(PageMsg::Activity(m())))
    };
    g.on_enable(page(|| Msg::Enable));
    g.on_disable(page(|| Msg::Disable));
    g.on_hide_task(page(|| Msg::HideTask));
    let c = ctx.clone();
    g.on_show_tab(move |i| c.send(Cmd::Page(PageMsg::Activity(Msg::Show(Tab::from_index(i))))));
    let c = ctx.clone();
    g.on_ask(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            c.send(Cmd::Page(PageMsg::Activity(Msg::SessionTable(m))));
        }
    });
    let c = ctx.clone();
    g.on_ask_verdicts(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            c.send(Cmd::Page(PageMsg::Activity(Msg::VerdictTable(m))));
        }
    });
    let c = ctx.clone();
    g.on_select(move |id| c.send(Cmd::Page(PageMsg::Activity(Msg::Select(id.to_string())))));
    let c = ctx.clone();
    g.on_show_task(move |i| c.send(Cmd::Page(PageMsg::Activity(Msg::ShowTask(i.max(0) as usize)))));

    // A preset shows fixture data and must not look at the machine.
    if crate::dev::read().preset.is_some() {
        return;
    }
    // Once a second: run the tracker only while the page is on screen and activity is on.
    let weak = ui.as_weak();
    let c = ctx.clone();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(1), move || {
        let Some(ui) = weak.upgrade() else { return };
        let w = ui.window();
        let shown = w.is_visible() && !w.is_minimized() && ui.global::<Nav>().get_page() == PageId::Activity.index();
        let (root, enabled) = LOCAL.with(|l| {
            let l = l.borrow();
            (l.root.clone(), l.enabled)
        });
        job::sync(&root, shown && enabled, &c.here());
    });
    LOCAL.with(|l| l.borrow_mut().timer = Some(timer));
}

fn status(s: Status) -> i32 {
    match s {
        Status::Loading => 0,
        Status::NoRepository => 1,
        Status::Off => 2,
        Status::Waiting => 3,
        Status::Normal => 4,
        Status::Error => 5,
    }
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<ActivityState>();
    g.set_ready(true);
    g.set_status(status(v.status));
    g.set_message(txt(&v.message));
    g.set_session_title(txt(&v.session_title));
    g.set_tab(v.tab.index());
    g.set_nothing(v.nothing);
    g.set_live(v.live as i32);
    g.set_running(v.running as i32);
    g.set_last_seen(txt(&v.last_seen));
    g.set_session(s(&v.session));
    g.set_chosen(v.chosen);
    g.set_has_hook_log(v.has_hook_log);
    g.set_show_text(v.show_text);
    g.set_task_title(txt(&v.task_title));
    g.set_task_text(txt(&v.task_text));

    let u = ui.global::<SettingsActivityState>();
    u.set_ready(true);
    u.set_enabled(v.enabled);
    u.set_show_text(v.show_text);

    LOCAL.with(|l| {
        let mut l = l.borrow_mut();
        // Loading: another folder, which has not said yet whether activity is on for it.
        l.root = v.root.clone();
        l.enabled = v.enabled;
        l.sources.sync(v.sources.iter().map(|x| ActSource { label: s(&x.label), path: s(&x.path) }).collect());
        g.set_sessions(l.sessions.data(&v.sessions, &v.session_chips, 0));
        g.set_verdicts(l.verdicts.data(&v.verdicts, &v.verdict_chips, 0));
        l.facts.sync(table::facts(&v.session_facts));
        l.agents.sync(
            v.agents
                .iter()
                .map(|a| ActAgent {
                    index: a.index as i32,
                    name: txt(&a.name),
                    seat: txt(&a.seat),
                    model: txt(&a.model),
                    effort: txt(&a.effort),
                    status: s(&a.status),
                    status_text: txt(&a.status_text),
                    tools: txt(&a.tools),
                    tokens: txt(&a.tokens),
                    context: txt(&a.context),
                    cost: txt(&a.cost),
                    has_task: a.has_task,
                })
                .collect(),
        );
        l.lanes.sync(
            v.lanes
                .iter()
                .map(|x| ActLane {
                    label: txt(&x.label),
                    kind: x.kind,
                    bars: ModelRc::from(Rc::new(VecModel::from(x.bars.iter().map(|b| ActBar { from: b.0, to: b.1, code: b.2 }).collect::<Vec<_>>()))),
                    marks: ModelRc::from(Rc::new(VecModel::from(x.marks.iter().map(|m| ActMark { at: m.0, code: m.1 }).collect::<Vec<_>>()))),
                })
                .collect(),
        );
        l.notices.sync(v.notices.iter().map(s).collect());
        l.repos.sync(v.enabled_repos.iter().map(|r| ActRepo { id: s(&r.id), path: txt(&r.path), current: r.current }).collect());
    });
}
