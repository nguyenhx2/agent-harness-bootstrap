//! The Skills page (slice C2): wires the page's buttons to the skills job and maps
//! `view::skills::View` to `SkillsState` and `SettingsSkillsState` (the Settings section's view is
//! the same one, built with the Settings page).

use super::Ctx;
use crate::convert::{s, txt};
use crate::jobs::skills::{self as job, Job};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{AppWindow, CopyResult, PlanChip, PlanCopy, SettingsSkillsState, SkillRow, SkillsState, TableLine};
use hv_core::table;
use hv_core::view::skills::{Msg, Row, Status, View};
use hv_core::view::Msg as PageMsg;
use hv_core::view::tabs::TabId;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

#[derive(Default)]
struct Local {
    installs: Rows<SkillRow>,
    targets: Rows<SkillRow>,
    lines: Rows<TableLine>,
    chips: Rows<PlanChip>,
    widest: Rows<slint::SharedString>,
    copies: Rows<PlanCopy>,
    results: Rows<CopyResult>,
    job: Option<Sender<Job>>,
    /// The tab the job last looked for and its repository; `None` until the first page build.
    root: Option<(Option<TabId>, PathBuf)>,
    /// The folder and skill of each row on screen, by its key, and of the ticked ones.
    places: HashMap<String, (PathBuf, String)>,
    ticked: Vec<(PathBuf, String)>,
    /// The copies of the review on screen, and whether each one's local changes are replaced.
    /// `None` for one that cannot be updated.
    review: Vec<Option<(PathBuf, bool)>>,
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

/// The jobs the page's buttons ask for, instead of running them.
#[cfg(test)]
pub fn jobs_asked_for() -> std::sync::mpsc::Receiver<Job> {
    let (tx, rx) = std::sync::mpsc::channel();
    LOCAL.with(|l| l.borrow_mut().job = Some(tx));
    rx
}

/// The repository whose rows are on screen.
fn listed_for() -> Option<PathBuf> {
    LOCAL.with(|l| l.borrow().root.clone()).map(|(_, r)| r).filter(|r| !r.as_os_str().is_empty())
}

/// Look at what an install or update of the copy in `dir` would change, and ask.
pub fn act_on(dir: &std::path::Path) {
    let copy = LOCAL.with(|l| l.borrow().places.values().find(|(d, _)| d == dir).cloned());
    if let Some(copy) = copy {
        send(Job::Plan { root: listed_for(), copies: vec![copy] });
    }
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<SkillsState>();
    LOCAL.with(|l| {
        let l = l.borrow();
        g.set_installs(l.installs.model());
        g.set_targets(l.targets.model());
        g.set_table_lines(l.lines.model());
        g.set_plan_chips(l.chips.model());
        g.set_table_widest(l.widest.model());
        g.set_plan_copies(l.copies.model());
        g.set_results(l.results.model());
    });
    g.on_act(|key| {
        let place = LOCAL.with(|l| l.borrow().places.get(key.as_str()).cloned());
        if let Some(copy) = place {
            send(Job::Plan { root: listed_for(), copies: vec![copy] });
        }
    });
    g.on_update_selected(|| {
        let copies = LOCAL.with(|l| l.borrow().ticked.clone());
        if !copies.is_empty() {
            send(Job::Plan { root: listed_for(), copies });
        }
    });
    let c = ctx.clone();
    g.on_pick(move |key, on| {
        let place = LOCAL.with(|l| l.borrow().places.get(key.as_str()).cloned());
        if let Some((dir, _)) = place {
            c.send(Cmd::Page(PageMsg::Skills(Msg::Select(dir, on))));
        }
    });
    let c = ctx.clone();
    g.on_pick_all(move |on| c.send(Cmd::Page(PageMsg::Skills(Msg::SelectAll(on)))));
    g.on_refresh(|| send(Job::Detect { tab: crate::state::shown(), root: listed_for() }));
    let c = ctx.clone();
    g.on_set_replace_local(move |n, on| {
        // Kept here at once: the confirmation may come before the review is drawn again.
        let dir = LOCAL.with(|l| {
            let mut l = l.borrow_mut();
            let (dir, replace) = l.review.get_mut(usize::try_from(n).ok()?)?.as_mut()?;
            *replace = on;
            Some(dir.clone())
        });
        if let Some(dir) = dir {
            c.send(Cmd::Page(PageMsg::Skills(Msg::ReplaceLocal(dir, on))));
        }
    });
    g.on_confirm_plan(|| {
        let confirmed: Vec<_> = LOCAL.with(|l| l.borrow().review.iter().flatten().cloned().collect());
        if !confirmed.is_empty() {
            send(Job::Apply(confirmed));
        }
    });
    let c = ctx.clone();
    g.on_cancel_plan(move || {
        send(Job::Cancel);
        c.send(Cmd::Page(PageMsg::Skills(Msg::CancelPlan)));
    });
    let ask = |ctx: &Ctx, m: table::Msg| ctx.send(Cmd::Page(PageMsg::Skills(Msg::PlanTable(m))));
    let c = ctx.clone();
    g.on_table_filter(move |k| ask(&c, table::Msg::Filter(k.to_string())));
    let c = ctx.clone();
    g.on_table_searched(move |q| ask(&c, table::Msg::Search(q.to_string())));
    let c = ctx.clone();
    g.on_table_group(move |on| ask(&c, table::Msg::Group(on)));
    let c = ctx.clone();
    g.on_table_sort_by(move |i| ask(&c, table::Msg::Sort(i.max(0) as usize)));
    let c = ctx.clone();
    g.on_table_fold(move |k| ask(&c, table::Msg::Fold(k.to_string())));
    let c = ctx.clone();
    g.on_table_show_page(move |n| ask(&c, table::Msg::Page(n.max(0) as usize)));
    let (c, w) = (ctx.clone(), ui.as_weak());
    g.on_table_clear(move || {
        if let Some(ui) = w.upgrade() {
            ui.global::<SkillsState>().set_table_search(s(""));
        }
        ask(&c, table::Msg::Clear);
    });

    // A preset shows fixture data and must not look at the machine.
    if crate::dev::read().preset.is_none() {
        let auto = hv_core::config::Config::load().skills.auto_update;
        let tx = job::start(ctx.app(), auto);
        LOCAL.with(|l| l.borrow_mut().job = tx);
    }
}

fn status(s: Status) -> &'static str {
    match s {
        Status::Current => "success",
        Status::Older => "caution",
        Status::Newer => "attention",
        Status::Unknown => "neutral",
    }
}

fn row(r: &Row) -> SkillRow {
    SkillRow {
        key: s(&r.key),
        skill: txt(&r.skill),
        tool: txt(&r.tool),
        scope: txt(&r.scope),
        path: txt(&r.path),
        version: txt(&r.version),
        status: s(status(r.status)),
        status_text: txt(&r.status_text),
        action: txt(&r.action),
        note: txt(&r.note),
        selectable: r.selectable,
        selected: r.selected,
    }
}

/// A line of a table as Slint draws it. `key` goes back as it came; the rest is display text.
fn line(l: &table::Line) -> TableLine {
    TableLine {
        group: l.group,
        key: s(&l.key),
        shown: txt(&l.key),
        cells: ModelRc::new(VecModel::from(l.cells.iter().map(txt).collect::<Vec<_>>())),
        tone: s(&l.tone),
        count: l.count as i32,
        heads: l.heads as i32,
        folded: l.folded,
        ..TableLine::default()
    }
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<SkillsState>();
    g.set_ready(true);
    g.set_loading(v.loading);
    g.set_app_version(txt(&v.app_version));
    g.set_busy(txt(&v.busy));
    g.set_message(txt(&v.message));
    g.set_message_title(txt(&v.message_title));
    g.set_selectable(v.selectable as i32);
    g.set_selected(v.selected as i32);
    g.set_message_error(v.message_error);
    g.set_can_act(v.can_act);
    // The search box keeps what is typed in it; another plan starts with an empty one.
    if g.get_has_plan() != v.plan.is_some() {
        g.set_table_search(s(v.plan.as_ref().map(|p| p.table.search.as_str()).unwrap_or_default()));
    }
    g.set_has_plan(v.plan.is_some());
    let plan = v.plan.clone().unwrap_or_default();
    g.set_plan_title(txt(&plan.title));
    g.set_plan_dir(txt(&plan.dir));
    g.set_plan_summary(txt(&plan.summary));
    g.set_plan_local_changes(plan.local_changes as i32);
    g.set_plan_writes(plan.writes as i32);
    let tv = &plan.table;
    g.set_table_grouped(tv.grouped);
    g.set_table_sort(tv.sort);
    g.set_table_descending(tv.desc);
    g.set_table_page(tv.page as i32);
    g.set_table_pages(tv.pages as i32);
    g.set_table_total(tv.total as i32);
    g.set_table_matched(tv.matched as i32);

    let u = ui.global::<SettingsSkillsState>();
    u.set_ready(true);
    u.set_auto_update(v.auto_update);

    let detect = LOCAL.with(|l| {
        let mut l = l.borrow_mut();
        l.installs.sync(v.installs.iter().map(row).collect());
        l.targets.sync(v.targets.iter().map(row).collect());
        l.lines.sync(tv.lines.iter().map(line).collect());
        l.chips.sync(plan.chips.iter().map(|c| PlanChip { key: s(&c.key), label: txt(&c.label), count: c.count as i32, on: c.on }).collect());
        l.widest.sync(tv.widest.iter().map(txt).collect());
        l.places = v.installs.iter().chain(&v.targets).map(|r| (r.key.clone(), (r.place.clone(), r.skill_id.clone()))).collect();
        l.ticked = v.installs.iter().filter(|r| r.selected).map(|r| (r.place.clone(), r.skill_id.clone())).collect();
        l.review = plan.copies.iter().map(|c| (!c.failed).then(|| (c.place.clone(), c.replace_local))).collect();
        l.copies.sync(
            plan.copies
                .iter()
                .map(|c| PlanCopy {
                    name: txt(&c.name),
                    path: txt(&c.path),
                    summary: txt(&c.summary),
                    failed: c.failed,
                    local_changes: c.local_changes as i32,
                    replace_local: c.replace_local,
                })
                .collect(),
        );
        l.results.sync(v.outcomes.iter().map(|o| CopyResult { name: txt(&o.name), path: txt(&o.path), text: txt(&o.text), failed: o.failed }).collect());
        // Look again when the open repository changed, also for a new tab of the same one: what was
        // found went to the old tab.
        let now = Some((crate::state::shown(), v.root.clone()));
        let changed = l.job.is_some() && l.root != now;
        if changed {
            l.root = now;
        }
        changed
    });
    if detect {
        send(Job::Detect { tab: crate::state::shown(), root: Some(v.root).filter(|r| !r.as_os_str().is_empty()) });
    }
}
