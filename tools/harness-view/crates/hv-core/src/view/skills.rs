//! The Skills page and the Skills section of Settings (slice C2, ADR 0004 point 8): every copy of
//! both skills per tool and scope against the app's own version, the places they could still go,
//! and the install plan, file by file, before anything is written.
//!
//! The page's state holds what the app's skills job reported (`Msg::Detected`, `Msg::Planned`,
//! `Msg::Done`); `build` only maps it. Which row may be acted on is decided here.

use super::{Env, PageView, Placeholder};
use crate::config::Config;
use crate::i18n::{tr, trf};
use crate::skills::{Change, Install, Inventory, Plan, ReadOnly, Scope, SkillError, Target, Tool};
use crate::snapshot::Snapshot;
use crate::update::manifest::is_newer;
use std::path::PathBuf;

pub enum Msg {
    /// The job is fetching, planning or installing; the text says which.
    Busy(String),
    Detected(Inventory),
    Planned(Result<Plan, SkillError>),
    /// The plan's "replace my changes too" choice.
    ReplaceLocal(bool),
    CancelPlan,
    Done(Result<usize, SkillError>),
    /// Settings: update installed copies automatically.
    SetAutoUpdate(bool),
}

#[derive(Debug, Default)]
pub struct State {
    pub inventory: Option<Inventory>,
    pub busy: String,
    pub plan: Option<Plan>,
    /// The last outcome, and whether it was a failure.
    pub message: Option<(String, bool)>,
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
    pub version: String,
    pub status: Status,
    pub status_text: String,
    /// The button, empty when there is none.
    pub action: String,
    /// Shown instead of a button: the plugin command, or why the copy is left alone.
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanFile {
    pub rel: String,
    /// 0 add, 1 replace, 2 local change, 3 same.
    pub kind: i32,
    pub change: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanView {
    pub title: String,
    pub dir: String,
    pub summary: String,
    pub files: Vec<PlanFile>,
    pub kept: Vec<String>,
    pub local_changes: usize,
    pub replace_local: bool,
    pub writes: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub app_version: String,
    pub loading: bool,
    pub installs: Vec<Row>,
    pub targets: Vec<Row>,
    pub busy: String,
    pub plan: Option<PlanView>,
    pub message: String,
    pub message_error: bool,
    /// Buttons work: nothing is running and no plan is open.
    pub can_act: bool,
    pub auto_update: bool,
    /// The repository root the inventory is for; the app detects again when it changes.
    pub root: PathBuf,
}

/// A path or command for display: its hyphens become non-breaking ones (U+2011), so a line
/// breaks between path parts and never inside a name like `harness-bootstrap`.
pub fn unbroken(s: &str) -> String {
    s.replace('-', "\u{2011}")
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

fn install_row(n: usize, i: &Install, app: &str) -> Row {
    let (status, status_text) = status_of(i.version.as_deref(), app);
    let (action, note) = match (i.read_only, status) {
        (Some(ReadOnly::Plugin), _) => (String::new(), trf("Update it in {}: {}", &[&i.tool.label(), &unbroken(&crate::skills::plugin_command(i.tool, &i.skill))])),
        (Some(ReadOnly::Linked), _) => (String::new(), tr("A linked folder; harness-view does not write through links.")),
        (None, Status::Newer | Status::Current) => (String::new(), String::new()),
        (None, Status::Older | Status::Unknown) => (trf("Update to {}", &[&app]), String::new()),
    };
    Row {
        key: format!("i{n}"),
        skill: i.skill.clone(),
        tool: i.tool.label().to_string(),
        scope: scope_text(i.scope),
        path: unbroken(&i.path.display().to_string()),
        version: i.version.clone().unwrap_or_else(|| tr("unknown")),
        status,
        status_text,
        action,
        note,
    }
}

fn target_row(n: usize, t: &Target, app: &str) -> Row {
    Row {
        key: format!("t{n}"),
        skill: t.skill.clone(),
        tool: t.tool.label().to_string(),
        scope: scope_text(t.scope),
        path: unbroken(&t.path.display().to_string()),
        version: String::new(),
        status: Status::Unknown,
        status_text: tr("Not installed"),
        action: trf("Install {}", &[&app]),
        note: String::new(),
    }
}

fn plan_view(p: &Plan) -> PlanView {
    let files: Vec<PlanFile> = p
        .files
        .iter()
        .map(|f| {
            let (kind, change) = match f.change {
                Change::Add => (0, tr("Added")),
                Change::Replace => (1, tr("Replaced")),
                Change::LocalChange if p.replace_local => (2, tr("Your change is replaced")),
                Change::LocalChange => (2, tr("Your change is kept")),
                Change::Same => (3, tr("Already this version")),
            };
            PlanFile { rel: unbroken(&f.rel), kind, change }
        })
        .collect();
    let writes = p.writes().count();
    let summary = if writes == 0 {
        tr("Nothing to write: every file is already this version or kept as you changed it.")
    } else {
        trf("{} files will be written. Nothing is deleted.", &[&writes])
    };
    PlanView {
        title: trf("Install {} {}", &[&p.skill, &p.version]),
        dir: unbroken(&p.dir.display().to_string()),
        summary,
        files,
        kept: p.kept.iter().map(|k| unbroken(k)).collect(),
        local_changes: p.local_changes(),
        replace_local: p.replace_local,
        writes,
    }
}

pub fn build_view(state: &State, config: &Config, root: PathBuf, operation_running: bool) -> View {
    let app = crate::VERSION;
    let (installs, targets) = match &state.inventory {
        Some(inv) => (
            inv.installs.iter().enumerate().map(|(n, i)| install_row(n, i, app)).collect(),
            inv.targets.iter().enumerate().map(|(n, t)| target_row(n, t, app)).collect(),
        ),
        None => (Vec::new(), Vec::new()),
    };
    let (message, message_error) = state.message.clone().unwrap_or_default();
    View {
        app_version: app.to_string(),
        loading: state.inventory.is_none(),
        installs,
        targets,
        busy: state.busy.clone(),
        plan: state.plan.as_ref().map(plan_view),
        message,
        message_error,
        can_act: state.busy.is_empty() && state.plan.is_none() && !operation_running,
        auto_update: config.skills.auto_update,
        root,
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
                state.inventory = Some(inv);
                state.busy.clear();
            }
            Msg::Planned(Ok(plan)) => {
                state.plan = Some(plan);
                state.busy.clear();
                state.message = None;
            }
            Msg::Planned(Err(e)) | Msg::Done(Err(e)) => {
                state.plan = None;
                state.busy.clear();
                state.message = Some((e.describe(), true));
            }
            Msg::ReplaceLocal(on) => {
                if let Some(p) = &mut state.plan {
                    p.replace_local = on;
                }
            }
            Msg::CancelPlan => state.plan = None,
            Msg::Done(Ok(n)) => {
                let what = state.plan.take().map(|p| format!("{} {}", p.skill, p.version)).unwrap_or_default();
                state.busy.clear();
                state.message = Some((trf("Installed {}: {} files written.", &[&what, &n]), false));
            }
            Msg::SetAutoUpdate(on) => {
                if let Err(e) = Config::update(|c| c.skills.auto_update = on) {
                    crate::log::error(format!("skills: could not save: {e:#}"));
                }
            }
        }
    }

    fn build(snap: &Snapshot, state: &State, env: &Env) -> View {
        build_view(state, &env.config, snap.root.clone(), env.operation.is_some())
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
            ("busy", || preset(Some(sample(true)), &tr("Downloading and verifying harness-bootstrap..."), None, None)),
            ("plan", || preset(Some(sample(true)), "", Some(sample_plan()), None)),
        ]
    }
}

fn preset(inv: Option<Inventory>, busy: &str, plan: Option<Plan>, message: Option<(String, bool)>) -> View {
    let state = State { inventory: inv, busy: busy.to_string(), plan, message };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_offer_only_what_may_be_done() {
        let v = preset(Some(sample(true)), "", None, None);
        let by_path = |s: &str| v.installs.iter().find(|r| r.path.contains(&unbroken(s))).unwrap().clone();
        let older = by_path("example-repo/.claude");
        assert_eq!((older.status, older.action.is_empty()), (Status::Older, false));
        let current = by_path(".claude/skills/spec-builder");
        assert_eq!((current.status, current.action.as_str()), (Status::Current, ""));
        let linked = by_path(".agents");
        assert!(linked.action.is_empty() && !linked.note.is_empty());
        let plugin = by_path("plugins/cache");
        assert!(plugin.action.is_empty() && plugin.note.contains(&unbroken("/plugin update harness-bootstrap@agent-harness-bootstrap")));
        assert!(v.targets.iter().all(|t| !t.action.is_empty()));
        assert!(v.can_act);
    }

    #[test]
    fn a_plan_names_local_changes_and_blocks_other_actions() {
        let v = preset(Some(sample(true)), "", Some(sample_plan()), None);
        let p = v.plan.clone().unwrap();
        assert_eq!((p.local_changes, p.writes), (1, 3));
        assert!(p.files.iter().any(|f| f.kind == 2 && f.change == tr("Your change is kept")));
        assert!(!v.can_act);
        let mut st = State { inventory: Some(sample(true)), plan: Some(sample_plan()), ..State::default() };
        Page::update(&mut st, Msg::ReplaceLocal(true), &Snapshot::empty(), &Env::new(std::sync::Arc::new(Config::default())));
        let v = build_view(&st, &Config::default(), PathBuf::new(), false);
        assert_eq!(v.plan.unwrap().writes, 4);
    }
}
