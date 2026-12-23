//! The Skills page and the Skills section of Settings (slice C2, ADR 0004 point 8): every copy of
//! both skills per tool and scope against the app's own version, the places they could still go,
//! and the install plan, file by file, before anything is written.
//!
//! The page's state holds what the app's skills job reported (`Msg::Detected`, `Msg::Planned`,
//! `Msg::Done`); `build` only maps it. Which row may be acted on is decided here.

pub mod cleanup;

use super::assess::Chip;
use super::{Env, PageView, Placeholder};
use crate::config::Config;
use crate::i18n::{tr, trf};
use crate::skills::{display_name, Change, Install, Inventory, Plan, ReadOnly, Scope, SkillError, Target, Tool};
use crate::skills::copies::Advice;
use crate::skills::removed::{Kept, MoveError};
use crate::snapshot::Snapshot;
use crate::table;
use cleanup::{Cleanup, ConflictView, KeptView, Notice};
use crate::update::manifest::is_newer;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub enum Msg {
    /// The job is fetching, planning or installing; the text says which.
    Busy(String),
    Detected(Inventory),
    /// The plan of each copy asked for, or why there is none.
    Planned(Vec<Planned>),
    /// Tick or untick one installed copy.
    Select(PathBuf, bool),
    /// Tick every copy that can be updated, or none.
    SelectAll(bool),
    /// The "replace my changes too" choice of one copy of the review.
    ReplaceLocal(PathBuf, bool),
    /// The plan's table of files: search, filter, sort, fold, page.
    PlanTable(table::Msg),
    /// Leave the review: cancelled before anything was written, or read after it. Not while files
    /// are being written.
    CancelPlan,
    /// The review was confirmed: its copies are being written.
    Confirmed,
    /// What came of one copy, while the others are still written.
    Wrote(Applied),
    /// What came of each copy that was confirmed.
    Done(Vec<Applied>),
    /// The clean-up's review: what is proposed for each copy that competes with another.
    CleanUp(Vec<Advice>),
    /// Move this copy away, or let it stay.
    Choose(PathBuf, bool),
    /// What came of one confirmed copy.
    Moved(PathBuf, Result<(), MoveError>),
    /// All confirmed copies were tried.
    Cleaned,
    /// The copies that were moved away and can be put back.
    Kept(Vec<Kept>),
    /// What came of putting one back or of deleting them.
    Said(Notice),
    /// Settings: update installed copies automatically.
    SetAutoUpdate(bool),
}

/// The plan of one copy.
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub dir: PathBuf,
    pub skill: String,
    pub plan: Result<Plan, SkillError>,
}

/// The files written in one copy.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub dir: PathBuf,
    pub result: Result<usize, SkillError>,
}

/// One copy of the review, with what the page knew of it when it was planned, and what came of it.
#[derive(Debug, Clone)]
pub struct Reviewed {
    pub of: Planned,
    pub at: Option<(Tool, Scope)>,
    pub result: Option<Result<usize, SkillError>>,
}

impl Reviewed {
    /// Nothing can be written in it, or the writing failed. After the end, no answer is a failure
    /// too, never taken for a success.
    fn failed(&self, phase: Phase) -> bool {
        self.of.plan.is_err() || matches!(self.result, Some(Err(_))) || (phase.is_over() && self.result.is_none())
    }
}

/// How far a review got.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    /// It waits for an answer; nothing is written.
    #[default]
    Asking,
    Writing,
    Done,
    /// Some copies are written, others not.
    Partly,
    Failed,
}

impl Phase {
    pub fn is_over(self) -> bool {
        matches!(self, Phase::Done | Phase::Partly | Phase::Failed)
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub inventory: Option<Inventory>,
    /// The ticked copies, by folder. Only what is listed and can be updated counts.
    pub selected: BTreeSet<PathBuf>,
    pub busy: String,
    /// The copies under review, empty for none. One that could not be planned stays in it, so the
    /// review says so, and all of them stay until the user leaves the page with the results.
    pub review: Vec<Reviewed>,
    pub phase: Phase,
    /// How the plan's files are shown; a new plan starts grouped, unsorted and unfiltered.
    pub table: table::Query,
    /// The clean-up under review. Never at the same time as `review`.
    pub cleanup: Option<Cleanup>,
    pub kept: Vec<Kept>,
    /// The folder they are in, as people read it.
    pub kept_in: String,
    pub notice: Option<Notice>,
}

/// Whether the app may update this copy: it can write there, and the copy is not this version or a
/// newer one.
fn updatable(i: &Install) -> bool {
    i.read_only.is_none() && matches!(status_of(i.version.as_deref(), crate::VERSION).0, Status::Older | Status::Unknown)
}

impl State {
    /// List what was found (another folder's copies too). A tick stays only on a copy that is still
    /// listed and can still be updated.
    pub fn list(&mut self, found: Option<Inventory>) {
        self.inventory = found;
        let can = self.updatable();
        self.selected.retain(|p| can.contains(p));
    }

    /// The folders that can be ticked. Two tools can read the same one.
    fn updatable(&self) -> BTreeSet<PathBuf> {
        self.inventory.iter().flat_map(|inv| &inv.installs).filter(|i| updatable(i)).map(|i| i.path.clone()).collect()
    }

    fn at(&self, dir: &Path) -> Option<(Tool, Scope)> {
        let inv = self.inventory.as_ref()?;
        let installed = inv.installs.iter().find(|i| i.path == dir).map(|i| (i.tool, i.scope));
        installed.or_else(|| inv.targets.iter().find(|t| t.path == dir).map(|t| (t.tool, t.scope)))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Status {
    #[default]
    Unknown,
    Current,
    Older,
    Newer,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// What the app sends back to act on it: `i<n>` for an install, `t<n>` for a target.
    pub key: String,
    pub skill: String,
    pub tool: String,
    pub scope: String,
    pub path: String,
    /// The skill as its folder names it: what an install is asked for, whatever `skill` shows.
    pub skill_id: String,
    /// The folder itself; `path` is how people read it, which Windows does not write the same way.
    pub place: PathBuf,
    pub version: String,
    pub status: Status,
    pub status_text: String,
    /// The button, empty when there is none.
    pub action: String,
    /// Shown instead of a button: the plugin command, or why the copy is left alone.
    pub note: String,
    /// Can be ticked for an update of several copies; `note` says why not.
    pub selectable: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanFile {
    pub rel: String,
    /// 0 add, 1 replace, 2 local change, 3 same.
    pub kind: i32,
    pub change: String,
}

/// One copy of the review.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopyView {
    /// The skill, the tool and the scope.
    pub name: String,
    pub path: String,
    /// The folder itself, for the confirmation; `path` is how people read it.
    pub place: PathBuf,
    /// The skill as its folder names it, to plan it again.
    pub skill_id: String,
    /// What will be written, what was, or why nothing is.
    pub summary: String,
    /// "ready", "changed" (files of it were changed here), "waiting", "writing", "done" or
    /// "failed", and the same in words.
    pub state: &'static str,
    pub state_text: String,
    pub failed: bool,
    pub local_changes: usize,
    /// The user may choose: what happens to those files, or in a clean-up whether the copy goes.
    pub can_choose: bool,
    pub replace_local: bool,
    /// A tool's own command for this copy, to copy.
    pub command: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanView {
    /// A clean-up: copies are moved away, and nothing is written into one.
    pub cleaning: bool,
    /// What the choices made so far would take away.
    pub warning: String,
    pub title: String,
    pub phase: Phase,
    /// How it went, in one line, and what follows from it; empty while it is asked.
    pub outcome: String,
    pub copies: Vec<CopyView>,
    pub summary: String,
    pub files: Vec<PlanFile>,
    pub kept: Vec<String>,
    pub local_changes: usize,
    /// What happens to them with the choices made so far.
    pub local_text: String,
    pub writes: usize,
    /// The copies that did not work out, which can be tried again.
    pub failed: usize,
    /// The files as the table shows them: the page on screen, your changed files first.
    pub table: table::View,
    pub chips: Vec<Chip>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub app_version: String,
    pub loading: bool,
    pub installs: Vec<Row>,
    pub targets: Vec<Row>,
    /// The tools that load a skill from more than one place.
    pub conflicts: Vec<ConflictView>,
    /// There are copies that compete, so there is something to clean up.
    pub can_clean: bool,
    pub kept: KeptView,
    pub notice: Option<Notice>,
    pub busy: String,
    pub plan: Option<PlanView>,
    /// How many copies can be ticked, and how many are.
    pub selectable: usize,
    pub selected: usize,
    /// Buttons work: nothing is running and no plan is open.
    pub can_act: bool,
    pub auto_update: bool,
    /// The repository root the inventory is for; the app detects again when it changes.
    pub root: PathBuf,
}

fn scope_text(s: Scope) -> String {
    match s {
        Scope::Project => tr("This folder"),
        Scope::User => tr("All folders"),
        Scope::Plugin => tr("Plugin"),
    }
}

fn status_of(version: Option<&str>, app: &str) -> (Status, String) {
    match version {
        None => (Status::Unknown, tr("Version unknown")),
        Some(v) if v == app => (Status::Current, tr("Up to date")),
        Some(v) if is_newer(v, app) => (Status::Newer, tr("Newer than this app")),
        Some(_) => (Status::Older, trf("Older than {}", &[&app])),
    }
}

fn install_row(n: usize, i: &Install, app: &str, selected: &BTreeSet<PathBuf>) -> Row {
    let (status, status_text) = status_of(i.version.as_deref(), app);
    let (action, note) = match (i.read_only, status) {
        (Some(ReadOnly::Plugin), _) => (String::new(), trf("Update it in {}: {}", &[&i.tool.label(), &crate::skills::plugin_command(i.tool, &i.skill)])),
        (Some(ReadOnly::Linked), _) => (String::new(), tr("A linked folder; Harness View does not write through links.")),
        (None, Status::Current) => (String::new(), tr("Already this version, so there is nothing to update.")),
        (None, Status::Newer) => (String::new(), tr("Newer than this app, so it is left as it is.")),
        (None, Status::Older | Status::Unknown) => (trf("Update to {}", &[&app]), String::new()),
    };
    Row {
        key: format!("i{n}"),
        skill: display_name(&i.skill).to_string(),
        tool: i.tool.label().to_string(),
        scope: scope_text(i.scope),
        path: crate::paths::shown(&i.path),
        skill_id: i.skill.clone(),
        place: i.path.clone(),
        // No version: the status says so ("Version unknown"); the version column stays empty.
        version: i.version.clone().unwrap_or_default(),
        status,
        status_text,
        action,
        note,
        selectable: updatable(i),
        selected: updatable(i) && selected.contains(&i.path),
    }
}

fn target_row(n: usize, t: &Target, app: &str) -> Row {
    Row {
        key: format!("t{n}"),
        skill: display_name(&t.skill).to_string(),
        tool: t.tool.label().to_string(),
        scope: scope_text(t.scope),
        path: crate::paths::shown(&t.path),
        skill_id: t.skill.clone(),
        place: t.path.clone(),
        version: String::new(),
        status: Status::Unknown,
        status_text: tr("Not installed"),
        action: trf("Install {}", &[&app]),
        note: String::new(),
        ..Row::default()
    }
}

/// The table's rows: every file of the plan, and the files already there that stay as they are.
fn plan_rows(files: &[PlanFile], kept: &[String]) -> Vec<table::Row> {
    // What may hold the user's own work comes first, what does not change last.
    const LOOK: [(&str, i64, &str); 4] = [("new", 2, "success"), ("replaced", 1, "attention"), ("yours", 0, "caution"), ("same", 4, "neutral")];
    let row = |rel: &str, status: &str, (filter, rank, tone): (&str, i64, &str)| {
        let (folder, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        table::Row {
            key: rel.to_string(),
            cells: vec![rel.to_string(), status.to_string()],
            short: name.to_string(),
            ranked: Some(1),
            rank,
            filter: filter.into(),
            group: if folder.is_empty() { tr("Top folder") } else { folder.to_string() },
            tone: tone.into(),
            ..table::Row::default()
        }
    };
    let there = tr("Not part of this version, stays");
    files
        .iter()
        .map(|f| row(&f.rel, &f.change, LOOK[(f.kind.max(0) as usize).min(3)]))
        .chain(kept.iter().map(|k| row(k, &there, ("kept", 3, "neutral"))))
        .collect()
}

fn plan_chips(rows: &[table::Row], filter: &str) -> Vec<Chip> {
    let names = [
        ("yours", tr("Your changes")),
        ("replaced", tr("Replaced")),
        ("new", tr("Added")),
        ("kept", tr("Not part of this version")),
        ("same", tr("Already this version")),
    ];
    super::assess::chips(rows, filter, tr("All files"), &names)
}

/// The files of one plan and what happens to them.
fn plan_files(p: &Plan) -> Vec<PlanFile> {
    p.files
        .iter()
        .map(|f| {
            let (kind, change) = match f.change {
                Change::Add => (0, tr("Added")),
                Change::Replace => (1, tr("Replaced")),
                Change::LocalChange if p.replace_local => (2, tr("Your change is replaced")),
                Change::LocalChange => (2, tr("Your change is kept")),
                Change::Same => (3, tr("Already this version")),
            };
            PlanFile { rel: f.rel.clone(), kind, change }
        })
        .collect()
}

/// "Harness Bootstrap · Claude Code · This folder".
fn copy_name(c: &Reviewed) -> String {
    let whole = |s: &str| s.replace(' ', "\u{a0}");
    let skill = whole(display_name(&c.of.skill));
    // It wraps between the three parts only.
    c.at.map_or(skill.clone(), |(tool, scope)| format!("{skill}\u{a0}· {}\u{a0}· {}", whole(tool.label()), whole(&scope_text(scope))))
}

fn writes_text(writes: usize) -> String {
    if writes == 0 {
        tr("Nothing to write: every file is already this version or kept as you changed it.")
    } else {
        trf("{} files will be written. Nothing is deleted.", &[&writes])
    }
}

fn written_text(files: usize) -> String {
    match files {
        0 => tr("Nothing was written: every file is already this version or kept as you changed it."),
        n => trf("{} files written.", &[&n]),
    }
}

fn copy_state(next: bool, summary: String) -> (&'static str, String, String) {
    if next { ("writing", tr("Writing"), summary) } else { ("waiting", tr("Waiting"), summary) }
}

/// `next`: the first copy that has no result yet, which is the one being written.
fn copy_view(c: &Reviewed, phase: Phase, next: bool) -> CopyView {
    let local_changes = c.of.plan.as_ref().map_or(0, Plan::local_changes);
    let (state, state_text, summary) = match (&c.of.plan, &c.result) {
        (Err(e), _) => ("failed", tr("Cannot be updated"), e.describe()),
        (_, Some(Ok(n))) => ("done", tr("Done"), written_text(*n)),
        (_, Some(Err(e))) => ("failed", tr("Not updated"), e.describe()),
        (_, None) if phase.is_over() => ("failed", tr("Not updated"), tr("No answer came for this copy. Try it again to see what is there now.")),
        (Ok(p), None) => {
            let files = writes_text(p.writes().count());
            match phase {
                Phase::Writing => copy_state(next, files),
                _ if local_changes > 0 => ("changed", tr("Changed here"), files),
                _ => ("ready", tr("Ready"), files),
            }
        }
    };
    CopyView {
        name: copy_name(c),
        path: crate::paths::shown(&c.of.dir),
        place: c.of.dir.clone(),
        skill_id: c.of.skill.clone(),
        summary,
        state,
        state_text,
        failed: c.failed(phase),
        local_changes,
        can_choose: local_changes > 0 && phase == Phase::Asking,
        replace_local: c.of.plan.as_ref().is_ok_and(|p| p.replace_local),
        command: String::new(),
    }
}

/// What happens to the files that were changed here: they are the one thing an update can lose.
fn local_text(plans: &[&Plan]) -> String {
    let all: usize = plans.iter().map(|p| p.local_changes()).sum();
    let lost: usize = plans.iter().filter(|p| p.replace_local).map(|p| p.local_changes()).sum();
    if all == 0 {
        String::new()
    } else if lost == 0 {
        tr("They may hold your own edits, so they stay as they are and do not get this version's text.")
    } else if lost == all {
        tr("They are replaced with this version's text. Your edits in them are lost.")
    } else {
        trf("Replaced: {} of {}. Your edits in those are lost. The others stay as they are.", &[&lost, &all])
    }
}

fn outcome_text(copies: &[Reviewed], phase: Phase) -> String {
    let good = copies.iter().filter(|c| !c.failed(phase)).count();
    let files: usize = copies.iter().filter_map(|c| c.result.as_ref()?.as_ref().ok()).sum();
    match phase {
        Phase::Asking => String::new(),
        Phase::Writing => tr("A file that is written is complete. Leave the app open until it is done."),
        Phase::Done => written_text(files),
        Phase::Partly => trf("{} of {} copies are done. Below is why the others are not.", &[&good, &copies.len()]),
        Phase::Failed if copies.iter().all(|c| c.of.plan.is_err()) => tr("Nothing was written."),
        Phase::Failed => tr("Each copy below says why."),
    }
}

/// The review: every file of every copy in one table. With several copies the group is the copy, and
/// a file says its whole path where no group does. Once it is over, only the files of the copies
/// that worked out are listed: nothing is said about files that were not written.
fn plan_view(copies: &[Reviewed], phase: Phase, query: &table::Query) -> Option<PlanView> {
    let first = copies.first()?;
    let shown = |c: &&Reviewed| !phase.is_over() || !c.failed(phase);
    let plans: Vec<&Plan> = copies.iter().filter(shown).filter_map(|c| c.of.plan.as_ref().ok()).collect();
    let several = copies.len() > 1;
    let (mut files, mut kept, mut rows) = (Vec::new(), Vec::new(), Vec::new());
    for (n, p) in plans.iter().enumerate() {
        let of = plan_files(p);
        let mut these = plan_rows(&of, &p.kept);
        if several {
            let dir = crate::paths::shown(&p.dir);
            let sep = if dir.contains('\\') { '\\' } else { '/' };
            for r in &mut these {
                r.short = r.key.clone();
                r.key = format!("{n}/{}", r.key);
                r.cells[0] = format!("{dir}{sep}{}", r.short);
                r.group = dir.clone();
            }
        }
        rows.extend(these);
        files.extend(of);
        kept.extend(p.kept.iter().cloned());
    }
    let writes = plans.iter().map(|p| p.writes().count()).sum();
    Some(PlanView {
        table: table::view(&rows, query, table::PAGE_SIZE),
        chips: plan_chips(&rows, &query.filter),
        title: match several {
            true => trf("Update {} copies to {}", &[&copies.len(), &crate::VERSION]),
            false => trf("Install {} {}", &[&display_name(&first.of.skill), &crate::VERSION]),
        },
        phase,
        outcome: outcome_text(copies, phase),
        copies: {
            let next = copies.iter().position(|c| c.of.plan.is_ok() && c.result.is_none());
            copies.iter().enumerate().map(|(n, c)| copy_view(c, phase, next == Some(n))).collect()
        },
        summary: writes_text(writes),
        files,
        kept,
        local_changes: plans.iter().map(|p| p.local_changes()).sum(),
        local_text: local_text(&plans),
        writes,
        failed: copies.iter().filter(|c| c.failed(phase)).count(),
        ..PlanView::default()
    })
}

pub fn build_view(state: &State, config: &Config, root: PathBuf, operation_running: bool) -> View {
    let app = crate::VERSION;
    let (installs, targets) = match &state.inventory {
        Some(inv) => (
            inv.installs.iter().enumerate().map(|(n, i)| install_row(n, i, app, &state.selected)).collect(),
            inv.targets.iter().enumerate().map(|(n, t)| target_row(n, t, app)).collect(),
        ),
        None => (Vec::new(), Vec::new()),
    };
    let can = state.updatable();
    View {
        app_version: app.to_string(),
        loading: state.inventory.is_none(),
        installs,
        targets,
        conflicts: state.inventory.as_ref().map(|i| cleanup::conflict_views(&i.seen)).unwrap_or_default(),
        can_clean: state.inventory.as_ref().is_some_and(|i| !crate::skills::copies::conflicts(&i.seen).is_empty()),
        kept: cleanup::kept_view(&state.kept, &state.kept_in),
        notice: state.notice.clone(),
        busy: state.busy.clone(),
        plan: plan_view(&state.review, state.phase, &state.table).or_else(|| cleanup::plan_view(state)),
        selectable: can.len(),
        selected: can.intersection(&state.selected).count(),
        can_act: state.busy.is_empty() && state.review.is_empty() && state.cleanup.is_none() && !operation_running,
        auto_update: config.skills.auto_update,
        root,
    }
}

/// The review is over: every copy says what came of it, on the same page.
fn finish(state: &mut State, applied: Vec<Applied>) {
    state.busy.clear();
    for a in applied {
        wrote(state, a);
    }
    if state.review.is_empty() {
        return;
    }
    let bad = state.review.iter().filter(|c| c.failed(Phase::Done)).count();
    state.phase = match bad {
        0 => Phase::Done,
        n if n < state.review.len() => Phase::Partly,
        _ => Phase::Failed,
    };
}

fn wrote(state: &mut State, a: Applied) {
    match state.review.iter_mut().find(|c| c.of.dir == a.dir) {
        Some(c) => c.result = Some(a.result),
        // Its page is gone; it is not lost without a word.
        None => crate::log::warn(format!("skills: an answer for {}, which is not under review", crate::paths::shown(&a.dir))),
    }
}

pub struct Page;

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;
    const NEEDS_REPOSITORY: bool = false;

    fn update(state: &mut State, msg: Msg, _snap: &Snapshot, _env: &Env) {
        match msg {
            Msg::Busy(what) => state.busy = what,
            Msg::Detected(inv) => {
                state.list(Some(inv));
                state.busy.clear();
            }
            Msg::Select(dir, on) => {
                if !on {
                    state.selected.remove(&dir);
                } else if state.updatable().contains(&dir) {
                    state.selected.insert(dir);
                }
            }
            Msg::SelectAll(on) => state.selected = if on { state.updatable() } else { BTreeSet::new() },
            Msg::Planned(copies) => {
                state.review = copies.into_iter().map(|of| Reviewed { at: state.at(&of.dir), of, result: None }).collect();
                state.phase = Phase::Asking;
                state.cleanup = None;
                state.notice = None;
                state.table = table::Query::grouped();
                state.busy.clear();
                // Nothing to ask: each says why.
                if state.review.iter().all(|c| c.of.plan.is_err()) {
                    finish(state, Vec::new());
                }
            }
            Msg::ReplaceLocal(dir, on) => {
                for c in state.review.iter_mut().filter(|c| c.of.dir == dir) {
                    if let Ok(p) = &mut c.of.plan {
                        p.replace_local = on;
                    }
                }
            }
            Msg::PlanTable(m) => state.table.update(m),
            Msg::CancelPlan if state.phase == Phase::Writing || state.cleanup.as_ref().is_some_and(|c| c.phase == Phase::Writing) => {}
            Msg::CancelPlan => {
                state.review.clear();
                state.cleanup = None;
                state.phase = Phase::Asking;
            }
            Msg::Confirmed => {
                if let Some(c) = state.cleanup.as_mut().filter(|c| c.phase == Phase::Asking && c.items.iter().any(|i| i.chosen)) {
                    c.phase = Phase::Writing;
                }
                if state.phase == Phase::Asking && !state.review.is_empty() {
                    state.phase = Phase::Writing;
                }
            }
            Msg::Wrote(a) => wrote(state, a),
            Msg::Done(applied) => finish(state, applied),
            Msg::CleanUp(advice) => {
                state.busy.clear();
                state.review.clear();
                state.notice = None;
                state.table = table::Query::grouped();
                state.cleanup = Some(Cleanup::new(advice));
            }
            Msg::Choose(dir, on) => {
                if let Some(c) = &mut state.cleanup {
                    c.choose(&dir, on);
                }
            }
            Msg::Moved(dir, result) => match &mut state.cleanup {
                Some(c) => c.moved(&dir, result),
                None => crate::log::warn(format!("skills: an answer for {}, which is not under review", crate::paths::shown(&dir))),
            },
            Msg::Cleaned => {
                state.busy.clear();
                if let Some(c) = &mut state.cleanup {
                    c.finish();
                }
            }
            Msg::Kept(kept) => {
                state.kept = kept;
                state.kept_in = crate::paths::shown(&crate::skills::removed::folder());
            }
            Msg::Said(n) => {
                state.busy.clear();
                state.notice = Some(n);
            }
            Msg::SetAutoUpdate(on) => {
                if let Err(e) = Config::update(|c| c.skills.auto_update = on) {
                    crate::log::error(format!("skills: could not save: {e:#}"));
                }
            }
        }
    }

    fn build(snap: &Snapshot, state: &State, env: &Env) -> View {
        build_view(state, &env.config, snap.root.clone(), env.operations_running)
    }

    fn placeholder(_p: Placeholder) -> View {
        build_view(&State::default(), &Config::default(), PathBuf::new(), false)
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || preset(None, "", None)),
            ("empty", || preset(Some(sample(false)), "", None)),
            ("normal", || preset(Some(sample(true)), "", None)),
            // The download failed: nothing could be planned.
            ("error", || {
                let mut state = State { inventory: Some(sample(true)), review: reviewed(sample_plan()), ..State::default() };
                state.review[0].of.plan = Err(SkillError::Fetch(crate::update::Problem::Offline("dns error: no such host".into())));
                finish(&mut state, Vec::new());
                build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
            }),
            ("busy", || preset(Some(sample(true)), &tr("Downloading and verifying Harness Bootstrap..."), None)),
            ("plan", || preset(Some(sample(true)), "", Some(sample_large_plan()))),
            ("plan-small", || preset(Some(sample(true)), "", Some(sample_plan()))),
            ("plan-no-match", || {
                let table = table::Query { search: "no such file".into(), ..table::Query::grouped() };
                let state = State { inventory: Some(sample(true)), review: reviewed(sample_large_plan()), table, ..State::default() };
                build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
            }),
            ("selected", || {
                let mut state = State { inventory: Some(sample_several()), ..State::default() };
                state.selected = state.updatable().into_iter().take(2).collect();
                build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
            }),
            ("review", || build_view(&sample_review(), &Config::default(), PathBuf::from(EXAMPLE), false)),
            ("writing", || {
                let mut state = sample_review();
                state.phase = Phase::Writing;
                state.busy = trf("Writing copy {} of {}...", &[&2, &2]);
                let dir = state.review[0].of.dir.clone();
                wrote(&mut state, Applied { dir, result: Ok(97) });
                build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
            }),
            ("copies", || build_view(&sample_copies(), &Config::default(), PathBuf::from(EXAMPLE), false)),
            ("off", || {
                use crate::skills::copies::Taken;
                let mut state = sample_copies();
                state.kept.clear();
                let i = state.inventory.as_mut().expect("the sample");
                i.seen.retain(|s| s.install.scope == Scope::User && s.install.tool == Tool::ClaudeCode);
                let by = "harness-bootstrap@agent-harness-bootstrap".to_string();
                i.seen[0].taken = Some(Taken { command: format!("claude plugin uninstall {by} --scope user"), by, on: false });
                build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
            }),
            ("clean", || {
                let mut state = sample_copies();
                state.cleanup = Some(Cleanup::new(sample_advice(&state)));
                build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
            }),
            ("cleaned", || {
                let mut state = sample_copies();
                let mut c = Cleanup::new(sample_advice(&state));
                let dirs: Vec<PathBuf> = c.items.iter().map(|i| i.advice.dir.clone()).collect();
                dirs.iter().for_each(|d| c.choose(d, true));
                for (n, d) in cleanup::chosen(&c).iter().enumerate() {
                    c.moved(d, if n == 0 { Ok(()) } else { Err(MoveError::Changed) });
                }
                c.finish();
                state.cleanup = Some(c);
                build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
            }),
            ("results", || sample_results(true)),
            ("failed", || sample_results(false)),
            ("done", || {
                let mut state = State { inventory: Some(sample(true)), review: reviewed(sample_plan()), table: table::Query::grouped(), ..State::default() };
                finish(&mut state, vec![Applied { dir: sample_plan().dir, result: Ok(3) }]);
                build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
            }),
        ]
    }
}

const EXAMPLE: &str = "/home/user/projects/example-repo";

fn preset(inv: Option<Inventory>, busy: &str, plan: Option<Plan>) -> View {
    let review = plan.map(reviewed).unwrap_or_default();
    let state = State { inventory: inv, busy: busy.to_string(), review, table: table::Query::grouped(), ..State::default() };
    build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
}

/// The review of three copies after its end: the first one written, or none.
fn sample_results(first: bool) -> View {
    let mut state = sample_review();
    let dirs: Vec<PathBuf> = state.review.iter().map(|c| c.of.dir.clone()).collect();
    let changed = |f: &str| Err(SkillError::Changed(f.into()));
    let applied = vec![
        Applied { dir: dirs[0].clone(), result: if first { Ok(97) } else { changed("SKILL.md") } },
        Applied { dir: dirs[1].clone(), result: changed("assets/root/AGENTS.md") },
    ];
    finish(&mut state, applied);
    build_view(&state, &Config::default(), PathBuf::from(EXAMPLE), false)
}

fn sample(installed: bool) -> Inventory {
    let v = crate::VERSION;
    // Built as strings, so a preset shows `/` on every system.
    let home = |rest: &str| PathBuf::from(format!("/home/user/{rest}"));
    let repo = |rest: &str| home(&format!("projects/example-repo/{rest}"));
    let mut inv = Inventory::default();
    if installed {
        let i = |tool, scope, skill: &str, path: PathBuf, version: Option<&str>, read_only| Install {
            tool,
            scope,
            skill: skill.into(),
            path,
            version: version.map(str::to_string),
            read_only,
        };
        inv.installs = vec![
            i(Tool::ClaudeCode, Scope::Project, "harness-bootstrap", repo(".claude/skills/harness-bootstrap"), Some("1.20.0"), None),
            i(Tool::ClaudeCode, Scope::User, "spec-builder", home(".claude/skills/spec-builder"), Some(v), None),
            i(Tool::Codex, Scope::User, "harness-bootstrap", home(".agents/skills/harness-bootstrap"), None, Some(ReadOnly::Linked)),
            i(
                Tool::ClaudeCode,
                Scope::Plugin,
                "harness-bootstrap",
                home(".claude/plugins/cache/agent-harness-bootstrap/harness-bootstrap/1.22.0/skills/harness-bootstrap"),
                Some("1.22.0"),
                Some(ReadOnly::Plugin),
            ),
        ];
    }
    let t = |tool, scope, skill: &str, path: PathBuf| Target { tool, scope, skill: skill.into(), path };
    inv.targets = vec![
        t(Tool::ClaudeCode, Scope::Project, "spec-builder", repo(".claude/skills/spec-builder")),
        t(Tool::Cursor, Scope::User, "spec-builder", home(".cursor/skills/spec-builder")),
    ];
    inv
}

/// A review of this one plan.
fn reviewed(p: Plan) -> Vec<Reviewed> {
    vec![Reviewed { of: Planned { dir: p.dir.clone(), skill: p.skill.clone(), plan: Ok(p) }, at: Some((Tool::ClaudeCode, Scope::Project)), result: None }]
}

/// Older copies in three tools beside those of `sample`.
fn sample_several() -> Inventory {
    let mut inv = sample(true);
    let older = |tool, rest: &str, skill: &str| Install {
        tool,
        scope: Scope::User,
        skill: skill.into(),
        path: PathBuf::from(format!("/home/user/{rest}/{skill}")),
        version: Some("1.20.0".into()),
        read_only: None,
    };
    inv.installs.insert(1, older(Tool::Cursor, ".cursor/skills", "harness-bootstrap"));
    inv.installs.insert(2, older(Tool::Codex, ".codex/skills", "spec-builder"));
    inv
}

/// The copies of one computer that compete: an old plugin beside a new folder copy, a second folder
/// of Codex, and one the user changed; two that were moved away before.
fn sample_copies() -> State {
    use crate::skills::copies::{Loads, PluginUse, Seen};
    let home = |rest: &str| PathBuf::from(format!("/home/user/{rest}"));
    let v = crate::VERSION;
    let see = |tool, scope, path: PathBuf, version: &str, readers: &[(Tool, Loads)], plugin: Option<PluginUse>| Seen {
        install: Install {
            tool,
            scope,
            skill: "harness-bootstrap".into(),
            path,
            version: Some(version.into()),
            read_only: plugin.as_ref().map(|_| ReadOnly::Plugin),
        },
        readers: readers.to_vec(),
        plugin,
        linked_from: None,
        taken: None,
    };
    let (yes, maybe) = (Loads::Yes, Loads::Maybe);
    let plugin = PluginUse { id: "harness-bootstrap@agent-harness-bootstrap".into(), scope: "user".into(), loads: yes };
    let cache = ".claude/plugins/cache/agent-harness-bootstrap/harness-bootstrap/1.19.0/skills/harness-bootstrap";
    let seen = vec![
        see(Tool::ClaudeCode, Scope::Project, home("projects/example-repo/.claude/skills/harness-bootstrap"), "1.20.0", &[(Tool::ClaudeCode, yes)], None),
        see(Tool::ClaudeCode, Scope::User, home(".claude/skills/harness-bootstrap"), v, &[(Tool::ClaudeCode, yes)], None),
        see(Tool::Codex, Scope::User, home(".agents/skills/harness-bootstrap"), v, &[(Tool::Codex, yes)], None),
        see(Tool::Codex, Scope::User, home(".codex/skills/harness-bootstrap"), "1.18.0", &[(Tool::Codex, maybe)], None),
        see(Tool::ClaudeCode, Scope::Plugin, home(cache), "1.19.0", &[(Tool::ClaudeCode, yes)], Some(plugin)),
    ];
    let installs = seen.iter().map(|s| s.install.clone()).collect();
    let kept = |id: &str, from: &str, version: &str, at: u64| Kept {
        id: id.into(),
        skill: "harness-bootstrap".into(),
        from: home(from),
        version: Some(version.into()),
        removed_at: at,
        bytes: 3_400_000,
    };
    State {
        inventory: Some(Inventory { installs, seen, ..Inventory::default() }),
        table: table::Query::grouped(),
        kept: vec![kept("2", ".cursor/skills/harness-bootstrap", "1.17.0", 1_797_000_000), kept("1", ".codex/skills/harness-bootstrap", "1.12.0", 1_796_000_000)],
        kept_in: "/home/user/.local/share/harness-view/skills/removed".into(),
        ..State::default()
    }
}

fn sample_advice(state: &State) -> Vec<Advice> {
    use crate::skills::copies::{advise, Own};
    let own = |p: &Path| if p.starts_with(EXAMPLE) { Own::Yes(vec!["SKILL.md".into(), "assets/root/AGENTS.md".into()]) } else { Own::No };
    advise(state.inventory.as_ref().map_or(&[][..], |i| &i.seen), &own)
}

/// Three copies under review: a large one, one with a local change, and one that cannot be updated.
fn sample_review() -> State {
    let mut state = State { inventory: Some(sample_several()), table: table::Query::grouped(), ..State::default() };
    state.selected = state.updatable();
    let copies: Vec<(PathBuf, String)> =
        state.inventory.iter().flat_map(|inv| &inv.installs).filter(|i| updatable(i)).map(|i| (i.path.clone(), i.skill.clone())).collect();
    let plans = [Ok(sample_large_plan()), Ok(sample_plan()), Err(SkillError::Archive("spec-builder/SKILL.md missing".into()))];
    state.review = copies
        .into_iter()
        .zip(plans)
        .map(|((dir, skill), plan)| Reviewed {
            at: state.at(&dir),
            result: None,
            of: Planned { plan: plan.map(|p| Plan { dir: dir.clone(), skill: skill.clone(), ..p }), dir, skill },
        })
        .collect();
    state
}

fn sample_plan() -> Plan {
    use crate::skills::FileChange;
    let f = |rel: &str, change| FileChange { rel: rel.into(), change, have: None, want: String::new() };
    Plan {
        skill: "harness-bootstrap".into(),
        dir: PathBuf::from("/home/user/projects/example-repo/.claude/skills/harness-bootstrap"),
        version: crate::VERSION.into(),
        files: vec![
            f("SKILL.md", Change::Replace),
            f("assets/references/pricing.json", Change::Replace),
            f("assets/root/AGENTS.md", Change::LocalChange),
            f("assets/scripts/build_operations.py", Change::Add),
            f("LICENSE.md", Change::Same),
        ],
        kept: vec!["notes-for-our-team.md".into()],
        replace_local: false,
    }
}

/// A plan of the size a real update has: 130 files in the skill's own folders, many of them
/// changed by hand.
fn sample_large_plan() -> Plan {
    use crate::skills::FileChange;
    const TREE: [(&str, &[&str]); 12] = [
        ("", &["SKILL.md", "CHANGELOG.md", "LICENSE.md", "NOTICE.md", "README.md", "README.ja.md", "VERSION"]),
        (".claude-plugin/", &["plugin.json", "icon.png"]),
        ("assets/audit/", &["FINDING.md", "commands-security-scan.md", "commands-triage-findings.md"]),
        ("assets/ci/github/", &["board-sync.yml.tmpl", "deploy.yml.tmpl", "gates.yml.tmpl", "release.yml.tmpl"]),
        (
            "assets/claude/agents/",
            &[
                "ba-analyst.md", "checker.md", "code-reviewer.md", "data-modeler.md", "db-engineer.md", "db-seeder.md", "debugger.md", "dev-agent.md",
                "devops.md", "history-tracker.md", "merge-manager.md", "orchestrator.md", "qa-test.md", "researcher.md", "reviewer.md",
                "security-reviewer.md", "spec-guardian.md", "strategist.md", "writer.md",
            ],
        ),
        (
            "assets/claude/commands/",
            &[
                "agent-permissions.md", "board-audit.md", "board-sync.md", "brainstorm.md", "code-graph.md", "db-migration.md", "deploy.md", "docs-graph.md",
                "fix-issue.md", "harness-toggle.md", "harness-tune.md", "harness-update.md", "review-changes.md", "spec-lock.md", "task-new.md",
            ],
        ),
        (
            "assets/claude/hooks/",
            &[
                "guard-agent-spawn.ps1", "guard-agent-spawn.sh", "guard-commit.ps1", "guard-commit.sh", "guard-migrations.ps1", "guard-migrations.sh",
                "protect-harness.ps1", "protect-harness.sh", "protect-secrets.ps1", "protect-secrets.sh", "session-start.ps1", "session-start.sh",
            ],
        ),
        ("assets/claude/rules/", &["agent-dispatch.md", "conventional-commits.md", "documentation.md", "security.md", "testing.md", "windows-and-line-endings.md"]),
        ("assets/references/", &["models-and-tools.json", "pricing.json", "rubric.json"]),
        ("assets/root/", &["AGENTS.md", "CLAUDE.md", "GEMINI.md"]),
        ("assets/scripts/", &["build_operations.py", "code-graph.py", "docs-graph.py", "gates.py", "harness-check.py", "task-list.py", "verify-plan.py"]),
        ("scripts/", &["scaffold.py", "upgrade.py"]),
    ];
    let mut names: Vec<String> = TREE.iter().flat_map(|(dir, files)| files.iter().map(move |f| format!("{dir}{f}"))).collect();
    // The step references make up the rest; their numbers show the order of names.
    let steps = 130 - names.len();
    names.extend((1..=steps).map(|n| format!("references/steps/step-{n}.md")));
    let files = names
        .into_iter()
        .enumerate()
        .map(|(n, rel)| {
            let change = match n % 7 {
                0 | 2 | 5 => Change::LocalChange,
                1 | 3 => Change::Add,
                4 => Change::Replace,
                _ => Change::Same,
            };
            FileChange { rel, change, have: None, want: String::new() }
        })
        .collect();
    Plan { files, kept: vec!["notes-for-our-team.md".into(), "assets/claude/agents/our-own-reviewer.md".into()], ..sample_plan() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_offer_only_what_may_be_done() {
        let v = preset(Some(sample(true)), "", None);
        let by_path = |s: &str| v.installs.iter().find(|r| r.path.contains(s)).unwrap().clone();
        let older = by_path("example-repo/.claude");
        assert_eq!((older.status, older.action.is_empty()), (Status::Older, false));
        let current = by_path(".claude/skills/spec-builder");
        assert_eq!((current.status, current.action.as_str()), (Status::Current, ""));
        let linked = by_path(".agents");
        assert!(linked.action.is_empty() && !linked.note.is_empty());
        let plugin = by_path("plugins/cache");
        assert!(plugin.action.is_empty() && plugin.note.contains("/plugin update harness-bootstrap@agent-harness-bootstrap"));
        assert!(v.targets.iter().all(|t| !t.action.is_empty()));
        assert!(v.can_act);
    }

    /// Windows' own form of a path is not the one people read, and only the first finds the copy.
    #[test]
    fn a_row_and_a_plan_carry_the_folder_itself_beside_the_path_shown() {
        let real = PathBuf::from(r"\\?\C:\repo\.claude\skills\harness-bootstrap");
        let mut inv = sample(true);
        inv.installs[0].path = real.clone();
        let v = preset(Some(inv), "", Some(Plan { dir: real.clone(), ..sample_plan() }));
        let p = v.plan.unwrap();
        for (place, shown) in [(&v.installs[0].place, &v.installs[0].path), (&p.copies[0].place, &p.copies[0].path)] {
            assert_eq!(place, &real);
            assert!(shown.starts_with("C:"), "{shown}");
        }
        assert_eq!(v.installs[0].skill_id, "harness-bootstrap");
        assert_eq!(v.installs[0].skill, "Harness Bootstrap");
    }

    #[test]
    fn a_plan_names_local_changes_and_blocks_other_actions() {
        let v = preset(Some(sample(true)), "", Some(sample_plan()));
        let p = v.plan.clone().unwrap();
        assert_eq!((p.local_changes, p.writes), (1, 3));
        assert!(p.files.iter().any(|f| f.kind == 2 && f.change == tr("Your change is kept")));
        assert!(!v.can_act);
        let mut st = State { inventory: Some(sample(true)), review: reviewed(sample_plan()), ..State::default() };
        Page::update(&mut st, Msg::ReplaceLocal(sample_plan().dir, true), &Snapshot::empty(), &Env::new(std::sync::Arc::new(Config::default())));
        let q = build_view(&st, &Config::default(), PathBuf::new(), false).plan.unwrap();
        assert_eq!(q.writes, 4);
        // What it does to your edits is said, and says something else once they are given up.
        assert!(!p.local_text.is_empty() && !q.local_text.is_empty() && p.local_text != q.local_text);
    }

    #[test]
    fn a_large_plan_shows_your_changes_first_and_every_file_once() {
        let env = Env::new(std::sync::Arc::new(Config::default()));
        let mut st = State { inventory: Some(sample(true)), ..State::default() };
        Page::update(&mut st, Msg::Planned(vec![planned(sample_large_plan())]), &Snapshot::empty(), &env);
        let plan = |st: &State| build_view(st, &Config::default(), PathBuf::new(), false).plan.unwrap();
        let p = plan(&st);
        assert_eq!((p.files.len(), p.table.total, p.table.pages), (130, 132, 3));
        assert!(p.table.grouped && p.table.lines[0].group && p.table.lines[1].tone == "caution", "{:?}", p.table.lines[1]);
        // The chips add up to the whole, and one of them filters.
        assert_eq!(p.chips[0].count, p.chips[1..].iter().map(|c| c.count).sum::<usize>());
        assert_eq!((p.chips[1].key.as_str(), p.chips[1].count), ("yours", p.local_changes));
        Page::update(&mut st, Msg::PlanTable(table::Msg::Filter("yours".into())), &Snapshot::empty(), &env);
        let p = plan(&st);
        assert_eq!(p.table.matched, p.local_changes);
        assert!(p.table.lines.iter().all(|l| l.group || l.tone == "caution") && p.chips[1].on);
        // Another plan starts over.
        Page::update(&mut st, Msg::Planned(vec![planned(sample_plan())]), &Snapshot::empty(), &env);
        assert_eq!(plan(&st).table.filter, "");
    }

    fn planned(p: Plan) -> Planned {
        Planned { dir: p.dir.clone(), skill: p.skill.clone(), plan: Ok(p) }
    }

    fn does(st: &mut State, m: Msg) {
        Page::update(st, m, &Snapshot::empty(), &Env::new(std::sync::Arc::new(Config::default())));
    }

    fn shown(st: &State) -> View {
        build_view(st, &Config::default(), PathBuf::new(), false)
    }

    #[test]
    fn only_a_copy_that_can_be_updated_is_ticked_and_the_others_say_why() {
        let mut st = State { inventory: Some(sample_several()), ..State::default() };
        let v = shown(&st);
        assert_eq!((v.selectable, v.selected), (3, 0));
        for r in &v.installs {
            assert_eq!(r.selectable, r.note.is_empty(), "{}: {}", r.path, r.note);
            assert_eq!(r.selectable, !r.action.is_empty(), "{}", r.path);
            does(&mut st, Msg::Select(r.place.clone(), true));
        }
        let v = shown(&st);
        assert_eq!((v.selected, st.selected.len()), (3, 3));
        assert!(v.installs.iter().all(|r| r.selected == r.selectable), "a copy the app cannot update was ticked");
        does(&mut st, Msg::Select(v.installs[0].place.clone(), false));
        assert_eq!(shown(&st).selected, 2);
        does(&mut st, Msg::SelectAll(true));
        assert_eq!((shown(&st).selected, st.selected.len()), (3, 3));
        // Updated meanwhile, or another folder's list: its tick goes, the others stay.
        let mut now = sample_several();
        now.installs[0].version = Some(crate::VERSION.into());
        now.installs.remove(1);
        does(&mut st, Msg::Detected(now));
        assert_eq!((shown(&st).selected, st.selected.len()), (1, 1));
        does(&mut st, Msg::SelectAll(false));
        assert!(st.selected.is_empty());
    }

    #[test]
    fn one_review_lists_the_files_of_every_copy() {
        let mut st = sample_review();
        let p = shown(&st).plan.unwrap();
        assert_eq!(p.copies.len(), 3);
        assert_eq!(p.copies.iter().map(|c| c.failed).collect::<Vec<_>>(), [false, false, true]);
        assert!(p.copies[2].summary.contains("spec-builder/SKILL.md"), "why it cannot be updated is not said");
        // Each copy is a group; the same file of two copies is two rows, and named in full where
        // there are no groups.
        let all = table::Query { grouped: true, ..table::Query::default() };
        let rows = |st: &State, q: &table::Query| table_of(st, q);
        let lines = rows(&st, &all).lines;
        let groups: Vec<&str> = lines.iter().filter(|l| l.group).map(|l| l.key.as_str()).collect();
        assert_eq!(BTreeSet::from_iter(groups), BTreeSet::from([p.copies[0].path.as_str(), p.copies[1].path.as_str()]));
        let lines = rows(&st, &table::Query::default()).lines;
        let skill = lines.iter().filter(|l| l.cells[0].ends_with("/SKILL.md")).count();
        assert_eq!(skill, 2);
        let keys: BTreeSet<&String> = lines.iter().map(|l| &l.key).collect();
        assert_eq!(keys.len(), lines.len(), "two files have the same key");
        // The choice about local changes is each copy's own.
        assert!(p.copies[0].local_changes > 0 && p.copies[1].local_changes == 1);
        does(&mut st, Msg::ReplaceLocal(p.copies[1].place.clone(), true));
        let q = shown(&st).plan.unwrap();
        assert_eq!(q.copies.iter().map(|c| c.replace_local).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(q.writes, p.writes + 1);
    }

    fn table_of(st: &State, q: &table::Query) -> table::View {
        let mut rows = Vec::new();
        let v = plan_view(&st.review, st.phase, q).unwrap();
        for page in 0..v.table.pages {
            rows.extend(plan_view(&st.review, st.phase, &table::Query { page, ..q.clone() }).unwrap().table.lines);
        }
        let mut seen = BTreeSet::new();
        rows.retain(|l| !l.group || seen.insert(l.key.clone()));
        table::View { lines: rows, ..v.table }
    }

    #[test]
    fn every_copy_has_a_result_and_a_failure_hides_none() {
        let mut st = sample_review();
        let dirs: Vec<PathBuf> = st.review.iter().map(|c| c.of.dir.clone()).collect();
        let states = |st: &State| shown(st).plan.unwrap().copies.iter().map(|c| c.state).collect::<Vec<_>>();
        assert_eq!(states(&st), ["changed", "changed", "failed"]);
        // While it is written each copy says how far it is, and the page cannot be left.
        does(&mut st, Msg::Confirmed);
        assert_eq!(states(&st), ["writing", "waiting", "failed"]);
        does(&mut st, Msg::Wrote(Applied { dir: dirs[0].clone(), result: Ok(97) }));
        assert_eq!(states(&st), ["done", "writing", "failed"]);
        does(&mut st, Msg::CancelPlan);
        assert_eq!(shown(&st).plan.map(|p| p.phase), Some(Phase::Writing), "the review was left while files were written");
        // The second failed, the third could not be planned.
        let failed = Err(SkillError::Changed("a.md".into()));
        does(&mut st, Msg::Done(vec![Applied { dir: dirs[0].clone(), result: Ok(97) }, Applied { dir: dirs[1].clone(), result: failed }]));
        let p = shown(&st).plan.unwrap();
        assert_eq!((p.phase, p.failed), (Phase::Partly, 2));
        assert!(p.outcome.contains('1') && p.outcome.contains('3'), "{}", p.outcome);
        assert_eq!(states(&st), ["done", "failed", "failed"]);
        assert!(p.copies[1].summary.contains("a.md") && p.copies[2].summary.contains("SKILL.md"));
        assert!(p.copies.iter().all(|c| !c.can_choose), "a choice that no longer does anything");
        // The table lists only what was written.
        assert_eq!(p.table.total, 132);
        // No answer for a copy is said too, never taken for a success.
        let mut st = sample_review();
        does(&mut st, Msg::Confirmed);
        does(&mut st, Msg::Done(vec![Applied { dir: dirs[0].clone(), result: Ok(1) }]));
        assert_eq!(states(&st), ["done", "failed", "failed"]);
        // Nothing could be planned: nothing is asked, and each says why.
        let mut st = sample_review();
        let none = st.review.iter().map(|c| Planned { plan: Err(SkillError::NotWritable), ..c.of.clone() }).collect();
        does(&mut st, Msg::Planned(none));
        let p = shown(&st).plan.unwrap();
        assert_eq!((p.phase, p.failed, p.table.total), (Phase::Failed, 3, 0));
        // One copy that worked out.
        does(&mut st, Msg::Planned(vec![planned(sample_plan())]));
        does(&mut st, Msg::Confirmed);
        does(&mut st, Msg::Done(vec![Applied { dir: sample_plan().dir, result: Ok(3) }]));
        let p = shown(&st).plan.unwrap();
        assert!(p.phase == Phase::Done && p.outcome.contains('3') && p.title.contains("Harness Bootstrap"), "{}", p.outcome);
    }

    #[test]
    fn leaving_the_review_keeps_the_ticks_that_still_mean_something() {
        let mut st = sample_review();
        let ticked = st.selected.clone();
        assert_eq!(ticked.len(), 3);
        does(&mut st, Msg::CancelPlan);
        assert!(shown(&st).plan.is_none() && shown(&st).can_act);
        assert_eq!(st.selected, ticked);
        // After an update that worked for one of them, the other two are still ticked.
        let mut st = sample_review();
        does(&mut st, Msg::Confirmed);
        let first = st.review[0].of.dir.clone();
        does(&mut st, Msg::Done(vec![Applied { dir: first.clone(), result: Ok(97) }]));
        let mut now = sample_several();
        now.installs.iter_mut().filter(|i| i.path == first).for_each(|i| i.version = Some(crate::VERSION.into()));
        does(&mut st, Msg::Detected(now));
        does(&mut st, Msg::CancelPlan);
        assert_eq!(st.selected, ticked.into_iter().filter(|d| *d != first).collect());
        assert_eq!(shown(&st).selected, 2);
    }

    #[test]
    fn a_clean_up_moves_only_what_the_user_chose_and_may_choose() {
        let mut st = sample_copies();
        let advice = sample_advice(&st);
        assert!(!shown(&st).conflicts.is_empty() && shown(&st).can_act);
        does(&mut st, Msg::CleanUp(advice));
        let v = shown(&st);
        let p = v.plan.unwrap();
        assert!(p.cleaning && !v.can_act);
        // Proposed: the second folder of Codex and nothing else.
        assert_eq!(p.copies.iter().filter(|c| c.replace_local).map(|c| c.path.as_str()).collect::<Vec<_>>(), ["/home/user/.codex/skills/harness-bootstrap"]);
        assert!(p.copies.iter().all(|c| !c.summary.is_empty()), "a copy without a reason");
        // The changed one and the plugin's cannot be chosen; the changed files are listed.
        for c in p.copies.iter().filter(|c| c.path.contains("example-repo") || c.path.contains("plugins")) {
            assert!(!c.can_choose);
            does(&mut st, Msg::Choose(c.place.clone(), true));
        }
        assert_eq!((shown(&st).plan.unwrap().writes, p.table.total), (1, 2));
        assert!(p.copies.iter().any(|c| c.command.starts_with("claude plugin uninstall")));
        // Taking the last one of a tool is said before it is done.
        assert_eq!(p.warning, "");
        does(&mut st, Msg::Choose("/home/user/.agents/skills/harness-bootstrap".into(), true));
        assert!(shown(&st).plan.unwrap().warning.contains("Codex"));
        // While they are moved nothing can be chosen and the page is not left.
        let chosen = cleanup::chosen(st.cleanup.as_ref().unwrap());
        assert_eq!(chosen.len(), 2);
        does(&mut st, Msg::Confirmed);
        does(&mut st, Msg::Choose(chosen[0].clone(), false));
        does(&mut st, Msg::CancelPlan);
        assert_eq!(shown(&st).plan.map(|p| (p.phase, p.writes)), Some((Phase::Writing, 2)));
        does(&mut st, Msg::Moved(chosen[0].clone(), Ok(())));
        // No answer for the second is no success.
        does(&mut st, Msg::Cleaned);
        let p = shown(&st).plan.unwrap();
        assert_eq!((p.phase, p.failed), (Phase::Partly, 1));
        does(&mut st, Msg::CancelPlan);
        assert!(shown(&st).plan.is_none() && shown(&st).can_act);
    }

    #[test]
    fn nothing_chosen_is_nothing_to_confirm() {
        let mut st = sample_copies();
        let mut advice = sample_advice(&st);
        // A proposal for a copy with the user's own changes would be a mistake: it is not followed.
        for a in &mut advice {
            a.propose = true;
            a.changed = vec!["a.md".into()];
        }
        does(&mut st, Msg::CleanUp(advice));
        assert_eq!(shown(&st).plan.unwrap().writes, 0);
        does(&mut st, Msg::Confirmed);
        assert_eq!(shown(&st).plan.unwrap().phase, Phase::Asking);
    }
}
