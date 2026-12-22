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
use std::path::PathBuf;

pub enum Msg {
    /// The job is fetching, planning or installing; the text says which.
    Busy(String),
    Detected(Inventory),
    Planned(Result<Plan, SkillError>),
    /// The plan's "replace my changes too" choice.
    ReplaceLocal(bool),
    /// The plan's table of files: search, filter, sort, fold, page.
    PlanTable(table::Msg),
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
    /// How the plan's files are shown; a new plan starts grouped, unsorted and unfiltered.
    pub table: table::Query,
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

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanView {
    pub title: String,
    pub dir: String,
    /// The folder itself, for the confirmation; `dir` is how people read it.
    pub place: PathBuf,
    pub summary: String,
    pub files: Vec<PlanFile>,
    pub kept: Vec<String>,
    pub local_changes: usize,
    pub replace_local: bool,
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
    pub message: String,
    pub message_error: bool,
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

fn install_row(n: usize, i: &Install, app: &str) -> Row {
    let (status, status_text) = status_of(i.version.as_deref(), app);
    let (action, note) = match (i.read_only, status) {
        (Some(ReadOnly::Plugin), _) => (String::new(), trf("Update it in {}: {}", &[&i.tool.label(), &crate::skills::plugin_command(i.tool, &i.skill)])),
        (Some(ReadOnly::Linked), _) => (String::new(), tr("A linked folder; Harness View does not write through links.")),
        (None, Status::Newer | Status::Current) => (String::new(), String::new()),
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

fn plan_view(p: &Plan, query: &table::Query) -> PlanView {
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
            PlanFile { rel: f.rel.clone(), kind, change }
        })
        .collect();
    let writes = p.writes().count();
    let summary = if writes == 0 {
        tr("Nothing to write: every file is already this version or kept as you changed it.")
    } else {
        trf("{} files will be written. Nothing is deleted.", &[&writes])
    };
    let rows = plan_rows(&files, &p.kept);
    PlanView {
        table: table::view(&rows, query, table::PAGE_SIZE),
        chips: plan_chips(&rows, &query.filter),
        title: trf("Install {} {}", &[&display_name(&p.skill), &p.version]),
        dir: crate::paths::shown(&p.dir),
        place: p.dir.clone(),
        summary,
        files,
        kept: p.kept.clone(),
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
        plan: state.plan.as_ref().map(|p| plan_view(p, &state.table)),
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
                state.table = table::Query::grouped();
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
            Msg::PlanTable(m) => state.table.update(m),
            Msg::CancelPlan => state.plan = None,
            Msg::Done(Ok(n)) => {
                let what = state.plan.take().map(|p| format!("{} {}", display_name(&p.skill), p.version)).unwrap_or_default();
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
                let state = State { inventory: Some(sample(true)), plan: Some(sample_large_plan()), table, ..State::default() };
                build_view(&state, &Config::default(), PathBuf::from("/home/user/projects/example-repo"), false)
            }),
        ]
    }
}

fn preset(inv: Option<Inventory>, busy: &str, plan: Option<Plan>, message: Option<(String, bool)>) -> View {
    let state = State { inventory: inv, busy: busy.to_string(), plan, table: table::Query::grouped(), message };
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
        for (place, shown) in [(&v.installs[0].place, &v.installs[0].path), (&p.place, &p.dir)] {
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
        let mut st = State { inventory: Some(sample(true)), plan: Some(sample_plan()), ..State::default() };
        Page::update(&mut st, Msg::ReplaceLocal(true), &Snapshot::empty(), &Env::new(std::sync::Arc::new(Config::default())));
        let v = build_view(&st, &Config::default(), PathBuf::new(), false);
        assert_eq!(v.plan.unwrap().writes, 4);
    }

    #[test]
    fn a_large_plan_shows_your_changes_first_and_every_file_once() {
        let env = Env::new(std::sync::Arc::new(Config::default()));
        let mut st = State { inventory: Some(sample(true)), ..State::default() };
        Page::update(&mut st, Msg::Planned(Ok(sample_large_plan())), &Snapshot::empty(), &env);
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
        Page::update(&mut st, Msg::Planned(Ok(sample_plan())), &Snapshot::empty(), &env);
        assert_eq!(plan(&st).table.filter, "");
    }
}
