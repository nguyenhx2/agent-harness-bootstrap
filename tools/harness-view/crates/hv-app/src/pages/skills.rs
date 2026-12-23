//! The Skills page (slice C2): wires the page's buttons to the skills job and maps
//! `view::skills::View` to `SkillsState` and `SettingsSkillsState` (the Settings section's view is
//! the same one, built with the Settings page).

use super::Ctx;
use crate::convert::{path, s, txt};
use crate::jobs::skills::{self as job, Job};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::table::{self, Table};
use crate::{AppWindow, ConfirmDialogState, Dialogs, KeptCopy, PlanCopy, RivalCopy, SettingsSkillsState, SkillConflict, SkillRow, SkillsState};
use hv_core::i18n::tr;
use hv_core::view::actions::Tone;
use hv_core::view::skills::{Msg, Phase, Row, Status, View};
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
    files: Table,
    copies: Rows<PlanCopy>,
    job: Option<Sender<Job>>,
    /// The tab the job last looked for and its repository; `None` until the first page build.
    root: Option<(Option<TabId>, PathBuf)>,
    /// The folder and skill of each row on screen, by its key, and of the ticked ones.
    places: HashMap<String, (PathBuf, String)>,
    ticked: Vec<(PathBuf, String)>,
    /// The copies of the review on screen, and whether each one's local changes are replaced.
    /// `None` for one that cannot be updated.
    review: Vec<Option<(PathBuf, bool)>>,
    /// The copies of it that did not work out, and the repository the review was asked for in.
    failed: Vec<(PathBuf, String)>,
    reviewed_in: Option<PathBuf>,
    /// The review is a clean-up: `review` then says which copies go.
    cleaning: bool,
    conflicts: Rows<SkillConflict>,
    kept: Rows<KeptCopy>,
    /// The copies the question about deleting them names.
    emptied: Vec<String>,
}

/// The purpose of the question in the shared confirmation dialog.
const EMPTY: &str = "skills-empty";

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

/// Ask for the plan of these copies, in the repository they are listed for.
fn plan(root: Option<PathBuf>, copies: Vec<(PathBuf, String)>) {
    if copies.is_empty() {
        return;
    }
    LOCAL.with(|l| l.borrow_mut().reviewed_in = root.clone());
    send(Job::Plan { root, copies });
}

/// Look at what an install or update of the copy in `dir` would change, and ask.
pub fn act_on(dir: &std::path::Path) {
    let copy = LOCAL.with(|l| l.borrow().places.values().find(|(d, _)| d == dir).cloned());
    plan(listed_for(), copy.into_iter().collect());
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<SkillsState>();
    LOCAL.with(|l| {
        let l = l.borrow();
        g.set_installs(l.installs.model());
        g.set_targets(l.targets.model());
        g.set_plan_copies(l.copies.model());
        g.set_conflicts(l.conflicts.model());
        g.set_kept(l.kept.model());
    });
    g.on_act(|key| {
        let place = LOCAL.with(|l| l.borrow().places.get(key.as_str()).cloned());
        plan(listed_for(), place.into_iter().collect());
    });
    g.on_update_selected(|| {
        let copies = LOCAL.with(|l| l.borrow().ticked.clone());
        plan(listed_for(), copies);
    });
    g.on_retry(|| {
        let (cleaning, root, copies) = LOCAL.with(|l| (l.borrow().cleaning, l.borrow().reviewed_in.clone(), l.borrow().failed.clone()));
        if cleaning {
            // Looked at again from the start: what is there now is what is asked about.
            send(Job::LookToClean { root });
        } else {
            plan(root, copies);
        }
    });
    g.on_clean_up(|| {
        let root = listed_for();
        LOCAL.with(|l| l.borrow_mut().reviewed_in = root.clone());
        send(Job::LookToClean { root });
    });
    g.on_put_back(|id| send(Job::PutBack(id.to_string())));
    let w = ui.as_weak();
    g.on_empty_kept(move || {
        if let Some(ui) = w.upgrade() {
            ask_to_empty(&ui);
        }
    });
    crate::confirm::register(
        EMPTY,
        |ui| {
            send(Job::Empty(LOCAL.with(|l| std::mem::take(&mut l.borrow_mut().emptied))));
            crate::confirm::close(ui);
        },
        crate::confirm::close,
    );
    let w = ui.as_weak();
    g.on_copy_text(move |text| {
        if let Some(ui) = w.upgrade() {
            crate::actions::copy(&ui, &text);
        }
    });
    g.on_open_link(|url| super::about::open_url(&url));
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
            let cleaning = LOCAL.with(|l| l.borrow().cleaning);
            c.send(Cmd::Page(PageMsg::Skills(if cleaning { Msg::Choose(dir, on) } else { Msg::ReplaceLocal(dir, on) })));
        }
    });
    let c = ctx.clone();
    g.on_confirm_plan(move || {
        let (cleaning, mut confirmed) = LOCAL.with(|l| (l.borrow().cleaning, l.borrow().review.iter().flatten().cloned().collect::<Vec<_>>()));
        if cleaning {
            confirmed.retain(|(_, goes)| *goes);
        }
        if !confirmed.is_empty() {
            // Said first: what the job answers comes after it.
            c.send(Cmd::Page(PageMsg::Skills(Msg::Confirmed)));
            send(if cleaning { Job::Clean(confirmed.into_iter().map(|(d, _)| d).collect()) } else { Job::Apply(confirmed) });
        }
    });
    let c = ctx.clone();
    g.on_cancel_plan(move || {
        send(Job::Cancel);
        c.send(Cmd::Page(PageMsg::Skills(Msg::CancelPlan)));
    });
    let c = ctx.clone();
    g.on_ask(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            c.send(Cmd::Page(PageMsg::Skills(Msg::PlanTable(m))));
        }
    });

    // A preset shows fixture data and must not look at the machine.
    if crate::dev::read().preset.is_none() {
        let auto = hv_core::config::Config::load().skills.auto_update;
        let tx = job::start(ctx.app(), auto);
        LOCAL.with(|l| l.borrow_mut().job = tx);
    }
}

/// Deleting the kept copies cannot be undone: the question names each one.
fn ask_to_empty(ui: &AppWindow) {
    use slint::Model;
    let kept: Vec<KeptCopy> = LOCAL.with(|l| l.borrow().kept.0.iter().collect());
    if kept.is_empty() {
        return;
    }
    crate::confirm::close(ui);
    LOCAL.with(|l| l.borrow_mut().emptied = kept.iter().map(|k| k.id.to_string()).collect());
    let c = ui.global::<ConfirmDialogState>();
    c.set_purpose(s(EMPTY));
    c.set_title(s(tr("Delete the copies that were moved away?")));
    c.set_message(s(tr("They are deleted for good and cannot be put back after that. The copies your tools load are not touched.")));
    c.set_items_label(s(tr("Where they came from")));
    c.set_items(ModelRc::new(VecModel::from(kept.iter().map(|k| k.path.clone()).collect::<Vec<_>>())));
    c.set_confirm_text(s(tr("Delete for good")));
    c.set_tone(s(Tone::Remove.as_str()));
    ui.global::<Dialogs>().set_open(s("confirm"));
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
        path: path(&r.path),
        version: txt(&r.version),
        status: s(status(r.status)),
        status_text: txt(&r.status_text),
        action: txt(&r.action),
        note: txt(&r.note),
        selectable: r.selectable,
        selected: r.selected,
    }
}

fn phase(p: Phase) -> &'static str {
    match p {
        Phase::Asking => "asking",
        Phase::Writing => "writing",
        Phase::Done => "done",
        Phase::Partly => "partly",
        Phase::Failed => "failed",
    }
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<SkillsState>();
    g.set_ready(true);
    g.set_loading(v.loading);
    g.set_app_version(txt(&v.app_version));
    g.set_busy(txt(&v.busy));
    g.set_selectable(v.selectable as i32);
    g.set_selected(v.selected as i32);
    g.set_can_act(v.can_act);
    g.set_has_plan(v.plan.is_some());
    let plan = v.plan.unwrap_or_default();
    g.set_plan_title(txt(&plan.title));
    g.set_plan_phase(s(phase(plan.phase)));
    g.set_plan_outcome(txt(&plan.outcome));
    g.set_plan_summary(txt(&plan.summary));
    g.set_plan_local_changes(plan.local_changes as i32);
    g.set_plan_local_text(txt(&plan.local_text));
    g.set_plan_writes(plan.writes as i32);
    g.set_plan_failed(plan.failed as i32);
    g.set_can_clean(v.can_clean);
    g.set_plan_cleaning(plan.cleaning);
    g.set_plan_warning(txt(&plan.warning));
    g.set_kept_summary(path(&v.kept.summary));
    let notice = v.notice.as_ref();
    g.set_notice_title(txt(notice.map(|n| n.title.as_str()).unwrap_or_default()));
    g.set_notice_text(path(notice.map(|n| n.text.as_str()).unwrap_or_default()));
    g.set_notice_good(notice.is_some_and(|n| n.good));

    let u = ui.global::<SettingsSkillsState>();
    u.set_ready(true);
    u.set_auto_update(v.auto_update);

    let detect = LOCAL.with(|l| {
        let mut l = l.borrow_mut();
        l.installs.sync(v.installs.iter().map(row).collect());
        l.targets.sync(v.targets.iter().map(row).collect());
        g.set_plan_files(l.files.data(&plan.table, &plan.chips, 0));
        l.places = v.installs.iter().chain(&v.targets).map(|r| (r.key.clone(), (r.place.clone(), r.skill_id.clone()))).collect();
        l.ticked = v.installs.iter().filter(|r| r.selected).map(|r| (r.place.clone(), r.skill_id.clone())).collect();
        l.cleaning = plan.cleaning;
        // In a clean-up only a copy with a choice can go.
        l.review = plan.copies.iter().map(|c| (!c.failed && (c.can_choose || !plan.cleaning)).then(|| (c.place.clone(), c.replace_local))).collect();
        l.failed = plan.copies.iter().filter(|c| c.failed).map(|c| (c.place.clone(), c.skill_id.clone())).collect();
        l.copies.sync(
            plan.copies
                .iter()
                .map(|c| PlanCopy {
                    name: txt(&c.name),
                    path: path(&c.path),
                    summary: path(&c.summary),
                    state: s(c.state),
                    state_text: txt(&c.state_text),
                    can_choose: c.can_choose,
                    replace_local: c.replace_local,
                    // To be copied, so exactly as it is.
                    command: s(&c.command),
                    command_text: txt(&c.command),
                })
                .collect(),
        );
        l.conflicts.sync(
            v.conflicts
                .iter()
                .map(|c| SkillConflict {
                    title: txt(&c.title),
                    text: txt(&c.text),
                    old: c.old,
                    copies: ModelRc::new(VecModel::from(
                        c.copies
                            .iter()
                            .map(|r| RivalCopy { what_for: txt(&r.what_for), path: path(&r.path), version: txt(&r.version), newest: r.newest, old: r.old })
                            .collect::<Vec<_>>(),
                    )),
                    source: s(&c.source),
                    command: s(&c.command),
                    command_text: txt(&c.command),
                })
                .collect(),
        );
        l.kept.sync(v.kept.rows.iter().map(|k| KeptCopy { id: s(&k.id), name: txt(&k.name), path: path(&k.path), detail: txt(&k.detail) }).collect());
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
