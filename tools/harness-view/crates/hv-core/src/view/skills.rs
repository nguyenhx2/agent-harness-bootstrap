//! The Skills page and the Skills section of Settings (slice C2, ADR 0004 point 8): every copy of
//! both skills per tool and scope against the app's own version, the places they could still go,
//! and the install plan, file by file, before anything is written.
//!
//! The page's state holds what the app's skills job reported (`Msg::Detected`, `Msg::Planned`,
//! `Msg::Done`); `build` only maps it. Which row may be acted on is decided here.

use super::{Env, PageView, Placeholder};
use crate::config::Config;
use crate::i18n::{tr, trf};
use crate::skills::{display_name, Change, Install, Inventory, Plan, ReadOnly, Scope, SkillError, Target, Tool};
use crate::snapshot::Snapshot;
use crate::table;
use crate::update::manifest::is_newer;
use std::collections::{BTreeMap, BTreeSet};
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
    CancelPlan,
    /// What came of each copy that was confirmed.
    Done(Vec<Applied>),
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

/// One copy of the review, with what the page knew of it when it was planned.
#[derive(Debug, Clone)]
pub struct Reviewed {
    pub of: Planned,
    pub at: Option<(Tool, Scope)>,
}

/// What came of one copy: the review's, or that of the install.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub copy: Reviewed,
    /// `None`: planned, and no answer came for it.
    pub result: Option<Result<usize, SkillError>>,
}

#[derive(Debug, Default)]
pub struct State {
    pub inventory: Option<Inventory>,
    /// The ticked copies, by folder. Only what is listed and can be updated counts.
    pub selected: BTreeSet<PathBuf>,
    pub busy: String,
    /// The copies under review, empty for none. One that could not be planned stays in it, so the
    /// review says so.
    pub review: Vec<Reviewed>,
    /// What came of the last update of several copies.
    pub outcomes: Vec<Outcome>,
    /// How the plan's files are shown; a new plan starts grouped, unsorted and unfiltered.
    pub table: table::Query,
    /// The last outcome, and whether it was a failure.
    pub message: Option<(String, bool)>,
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

/// A count of the plan, and the filter it sets on the table when it is clicked.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chip {
    /// "" shows every file.
    pub key: String,
    pub label: String,
    pub count: usize,
    pub on: bool,
}

/// One copy of the review.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopyView {
    /// The skill, the tool and the scope.
    pub name: String,
    pub path: String,
    /// The folder itself, for the confirmation; `path` is how people read it.
    pub place: PathBuf,
    /// What will be written, or why nothing is.
    pub summary: String,
    /// It cannot be updated; the others can.
    pub failed: bool,
    pub local_changes: usize,
    pub replace_local: bool,
}

/// What came of one copy.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutcomeView {
    pub name: String,
    pub path: String,
    pub text: String,
    pub failed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanView {
    pub title: String,
    /// The folder of the one copy; empty for several, which `copies` names.
    pub dir: String,
    pub copies: Vec<CopyView>,
    pub summary: String,
    pub files: Vec<PlanFile>,
    pub kept: Vec<String>,
    pub local_changes: usize,
    pub writes: usize,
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
    pub busy: String,
    pub plan: Option<PlanView>,
    pub message_title: String,
    pub message: String,
    pub message_error: bool,
    pub outcomes: Vec<OutcomeView>,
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
        Scope::Project => tr("This repository"),
        Scope::User => tr("All repositories"),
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
        ("", tr("All files")),
        ("yours", tr("Your changes")),
        ("replaced", tr("Replaced")),
        ("new", tr("Added")),
        ("kept", tr("Not part of this version")),
        ("same", tr("Already this version")),
    ];
    names
        .into_iter()
        .map(|(key, label)| Chip {
            key: key.into(),
            label,
            count: rows.iter().filter(|r| key.is_empty() || r.filter == key).count(),
            on: key == filter,
        })
        .filter(|c| c.count > 0 || c.on)
        .collect()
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

/// "Harness Bootstrap · Claude Code · This repository".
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

fn copy_view(c: &Reviewed) -> CopyView {
    let base = CopyView { name: copy_name(c), path: crate::paths::shown(&c.of.dir), place: c.of.dir.clone(), ..CopyView::default() };
    match &c.of.plan {
        Ok(p) => CopyView { summary: writes_text(p.writes().count()), local_changes: p.local_changes(), replace_local: p.replace_local, ..base },
        Err(e) => CopyView { summary: e.describe(), failed: true, ..base },
    }
}

/// The review: every file of every copy in one table. With several copies the group is the copy, and
/// a file says its whole path where no group does.
fn plan_view(copies: &[Reviewed], query: &table::Query) -> Option<PlanView> {
    let plans: Vec<&Plan> = copies.iter().filter_map(|c| c.of.plan.as_ref().ok()).collect();
    let first = plans.first()?;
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
            true => trf("Update {} copies to {}", &[&copies.len(), &first.version]),
            false => trf("Install {} {}", &[&display_name(&first.skill), &first.version]),
        },
        dir: if several { String::new() } else { crate::paths::shown(&first.dir) },
        copies: copies.iter().map(copy_view).collect(),
        summary: writes_text(writes),
        files,
        kept,
        local_changes: plans.iter().map(|p| p.local_changes()).sum(),
        writes,
    })
}

fn outcome_view(o: &Outcome) -> OutcomeView {
    let (text, failed) = match &o.result {
        Some(Ok(0)) => (tr("Nothing was written: every file is already this version or kept as you changed it."), false),
        Some(Ok(n)) => (trf("{} files written.", &[n]), false),
        Some(Err(e)) => (e.describe(), true),
        None => (tr("Not written: no answer came for this copy. Look again, then update it by itself."), true),
    };
    OutcomeView { name: copy_name(&o.copy), path: crate::paths::shown(&o.copy.of.dir), text, failed }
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
    let (message, message_error) = state.message.clone().unwrap_or_default();
    let several = !state.outcomes.is_empty();
    let failed = state.outcomes.iter().filter(|o| !matches!(o.result, Some(Ok(_)))).count();
    let message_title = match message_error {
        true if several && failed < state.outcomes.len() => tr("Some copies were not updated"),
        true => tr("Installation failed"),
        false if several => tr("Updated"),
        false => tr("Installed"),
    };
    let can = state.updatable();
    View {
        app_version: app.to_string(),
        loading: state.inventory.is_none(),
        installs,
        targets,
        busy: state.busy.clone(),
        plan: plan_view(&state.review, &state.table),
        message_title,
        message,
        message_error,
        outcomes: state.outcomes.iter().map(outcome_view).collect(),
        selectable: can.len(),
        selected: can.intersection(&state.selected).count(),
        can_act: state.busy.is_empty() && state.review.is_empty() && !operation_running,
        auto_update: config.skills.auto_update,
        root,
    }
}

/// The review is over: one copy says what came of it in the message, several each in a list of
/// their own, those that could not be planned included.
fn finish(state: &mut State, applied: Vec<Applied>) {
    state.busy.clear();
    let mut answers: BTreeMap<PathBuf, Result<usize, SkillError>> = applied.into_iter().map(|a| (a.dir, a.result)).collect();
    let mut outcomes: Vec<Outcome> = std::mem::take(&mut state.review)
        .into_iter()
        .map(|copy| {
            let result = match &copy.of.plan {
                Err(e) => Some(Err(e.clone())),
                Ok(_) => answers.remove(&copy.of.dir),
            };
            Outcome { copy, result }
        })
        .collect();
    // Cancelled when the writing had begun: what was written is still said.
    for (dir, result) in answers {
        let skill = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let copy = Reviewed { at: state.at(&dir), of: Planned { dir, skill, plan: Err(SkillError::NotWritable) } };
        outcomes.push(Outcome { copy, result: Some(result) });
    }
    let one = |o: &Outcome| match (&o.copy.of.plan, &o.result) {
        (Ok(p), Some(Ok(n))) => {
            let what = format!("{} {}", display_name(&p.skill), p.version);
            (trf("Installed {}: {} files written.", &[&what, n]), false)
        }
        _ => {
            let v = outcome_view(o);
            (v.text, v.failed)
        }
    };
    match &outcomes[..] {
        [] => {}
        [o] => state.message = Some(one(o)),
        all => {
            let good = all.iter().filter(|o| matches!(o.result, Some(Ok(_)))).count();
            state.message = Some((trf("{} of {} copies are done. The list below says what came of each.", &[&good, &all.len()]), good < all.len()));
            state.outcomes = outcomes;
        }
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
                state.review = copies.into_iter().map(|of| Reviewed { at: state.at(&of.dir), of }).collect();
                state.table = table::Query::grouped();
                state.busy.clear();
                state.message = None;
                state.outcomes.clear();
                // Nothing to review: say what became of each.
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
            Msg::CancelPlan => state.review.clear(),
            Msg::Done(applied) => finish(state, applied),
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
            ("loading", || preset(None, "", None, None)),
            ("empty", || preset(Some(sample(false)), "", None, None)),
            ("normal", || preset(Some(sample(true)), "", None, None)),
            ("error", || {
                let e = SkillError::Fetch(crate::update::Problem::Offline("dns error: no such host".into()));
                preset(Some(sample(true)), "", None, Some((e.describe(), true)))
            }),
            ("busy", || preset(Some(sample(true)), &tr("Downloading and verifying Harness Bootstrap..."), None, None)),
            ("plan", || preset(Some(sample(true)), "", Some(sample_large_plan()), None)),
            ("plan-small", || preset(Some(sample(true)), "", Some(sample_plan()), None)),
            ("plan-no-match", || {
                let table = table::Query { search: "no such file".into(), ..table::Query::grouped() };
                let state = State { inventory: Some(sample(true)), review: reviewed(sample_large_plan()), table, ..State::default() };
                build_view(&state, &Config::default(), PathBuf::from("/home/user/projects/example-repo"), false)
            }),
            ("selected", || {
                let mut state = State { inventory: Some(sample_several()), ..State::default() };
                state.selected = state.updatable().into_iter().take(2).collect();
                build_view(&state, &Config::default(), PathBuf::from("/home/user/projects/example-repo"), false)
            }),
            ("review", || build_view(&sample_review(), &Config::default(), PathBuf::from("/home/user/projects/example-repo"), false)),
            ("results", || {
                let mut state = sample_review();
                let dirs: Vec<PathBuf> = state.review.iter().map(|c| c.of.dir.clone()).collect();
                let applied = vec![
                    Applied { dir: dirs[0].clone(), result: Ok(97) },
                    Applied { dir: dirs[1].clone(), result: Err(SkillError::Changed("assets/root/AGENTS.md".into())) },
                ];
                finish(&mut state, applied);
                build_view(&state, &Config::default(), PathBuf::from("/home/user/projects/example-repo"), false)
            }),
        ]
    }
}

fn preset(inv: Option<Inventory>, busy: &str, plan: Option<Plan>, message: Option<(String, bool)>) -> View {
    let review = plan.map(reviewed).unwrap_or_default();
    let state = State { inventory: inv, busy: busy.to_string(), review, table: table::Query::grouped(), message, ..State::default() };
    build_view(&state, &Config::default(), PathBuf::from("/home/user/projects/example-repo"), false)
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
    vec![Reviewed { of: Planned { dir: p.dir.clone(), skill: p.skill.clone(), plan: Ok(p) }, at: None }]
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
        let v = preset(Some(sample(true)), "", None, None);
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
        let v = preset(Some(inv), "", Some(Plan { dir: real.clone(), ..sample_plan() }), None);
        let p = v.plan.unwrap();
        for (place, shown) in [(&v.installs[0].place, &v.installs[0].path), (&p.copies[0].place, &p.dir)] {
            assert_eq!(place, &real);
            assert!(shown.starts_with("C:"), "{shown}");
        }
        assert_eq!(v.installs[0].skill_id, "harness-bootstrap");
        assert_eq!(v.installs[0].skill, "Harness Bootstrap");
    }

    #[test]
    fn a_plan_names_local_changes_and_blocks_other_actions() {
        let v = preset(Some(sample(true)), "", Some(sample_plan()), None);
        let p = v.plan.clone().unwrap();
        assert_eq!((p.local_changes, p.writes), (1, 3));
        assert!(p.files.iter().any(|f| f.kind == 2 && f.change == tr("Your change is kept")));
        assert!(!v.can_act);
        let mut st = State { inventory: Some(sample(true)), review: reviewed(sample_plan()), ..State::default() };
        Page::update(&mut st, Msg::ReplaceLocal(sample_plan().dir, true), &Snapshot::empty(), &Env::new(std::sync::Arc::new(Config::default())));
        let v = build_view(&st, &Config::default(), PathBuf::new(), false);
        assert_eq!(v.plan.unwrap().writes, 4);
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
        let v = plan_view(&st.review, q).unwrap();
        for page in 0..v.table.pages {
            rows.extend(plan_view(&st.review, &table::Query { page, ..q.clone() }).unwrap().table.lines);
        }
        let mut seen = BTreeSet::new();
        rows.retain(|l| !l.group || seen.insert(l.key.clone()));
        table::View { lines: rows, ..v.table }
    }

    #[test]
    fn every_copy_has_a_result_and_a_failure_hides_none() {
        let mut st = sample_review();
        let dirs: Vec<PathBuf> = st.review.iter().map(|c| c.of.dir.clone()).collect();
        // The second failed, the third could not be planned.
        let applied = vec![
            Applied { dir: dirs[0].clone(), result: Ok(97) },
            Applied { dir: dirs[1].clone(), result: Err(SkillError::Changed("a.md".into())) },
        ];
        does(&mut st, Msg::Done(applied));
        let v = shown(&st);
        assert!(v.plan.is_none() && v.message_error && v.message.contains("1") && v.message.contains("3"), "{}", v.message);
        assert_eq!(v.outcomes.iter().map(|o| o.failed).collect::<Vec<_>>(), [false, true, true]);
        assert!(v.outcomes[1].text.contains("a.md") && v.outcomes[2].text.contains("SKILL.md"));
        // No answer for a copy is said too, never taken for a success.
        let mut st = sample_review();
        does(&mut st, Msg::Done(vec![Applied { dir: dirs[0].clone(), result: Ok(1) }]));
        assert!(shown(&st).outcomes[1].failed);
        // Nothing could be planned: no empty review, and each says why.
        let mut st = sample_review();
        let none = st.review.iter().map(|c| Planned { plan: Err(SkillError::NotWritable), ..c.of.clone() }).collect();
        does(&mut st, Msg::Planned(none));
        let v = shown(&st);
        assert!(v.plan.is_none() && v.outcomes.len() == 3 && v.outcomes.iter().all(|o| o.failed));
        // One copy by itself keeps its message, without a list.
        does(&mut st, Msg::Planned(vec![planned(sample_plan())]));
        does(&mut st, Msg::Done(vec![Applied { dir: sample_plan().dir, result: Ok(3) }]));
        let v = shown(&st);
        assert!(v.outcomes.is_empty() && !v.message_error && v.message.contains("Harness Bootstrap"));
        // Cancelled while it was written: the files are there, so it says so.
        does(&mut st, Msg::Planned(vec![planned(sample_plan())]));
        does(&mut st, Msg::CancelPlan);
        does(&mut st, Msg::Done(vec![Applied { dir: sample_plan().dir, result: Ok(3) }]));
        let v = shown(&st);
        assert!(v.message.contains('3') && !v.message_error, "{}", v.message);
    }
}
