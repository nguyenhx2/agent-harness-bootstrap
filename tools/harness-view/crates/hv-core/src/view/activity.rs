//! The Activity page and the Activity section of Settings (slice C3, ADR 0005).
//!
//! Off for the repository: the page shows what would be read, with the real paths, and one Enable
//! button. On: whether something runs now and a timeline of the last hour, the sessions as a table
//! with the selected one beside it (its agents with their seat, model, effort, tools, tokens and
//! estimated cost), and the hook verdicts as a table. Built from `Env.activity` (the
//! app's tracker posts it) and the config; the only read here is a task's text, on request and only
//! with the repository's text switch on.

use super::assess::{chips, Chip};
use super::{Env, PageView, Placeholder};
use crate::activity::{self as act, hooklog, lines, AgentRun, Millis, RunStatus, SessionActivity, Snapshot as ActSnapshot};
use crate::config::Config;
use crate::i18n::{tr, trf};
use crate::snapshot::Snapshot;
use crate::table::{self, Query, Row};
use crate::timeline::{self, LaneKind};
use crate::usage::Tokens;
use std::path::{Path, PathBuf};

/// The parts of the page, in the order of their tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Sessions,
    Verdicts,
}

impl Tab {
    pub fn index(self) -> i32 {
        i32::from(self == Tab::Verdicts)
    }

    pub fn from_index(i: i32) -> Tab {
        if i == 1 { Tab::Verdicts } else { Tab::Sessions }
    }
}

pub enum Msg {
    Show(Tab),
    /// The table of sessions.
    SessionTable(table::Msg),
    /// The table of hook verdicts.
    VerdictTable(table::Msg),
    Enable,
    Disable,
    /// Settings: turn activity off for a repository by its id.
    Revoke(String),
    SetText(bool),
    Select(String),
    /// Show the task of an agent of the selected session (by index).
    ShowTask(usize),
    HideTask,
}

#[derive(Debug, Default)]
pub struct State {
    pub tab: Tab,
    pub sessions: Query,
    pub verdicts: Query,
    /// The selected session id; the newest when empty.
    pub selected: String,
    /// A task's words on screen now. Never written anywhere.
    pub task: Option<(String, String)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Status {
    #[default]
    Loading,
    NoRepository,
    /// Activity is off for this repository: the opt-in screen.
    Off,
    /// On, nothing read yet.
    Waiting,
    Normal,
    Error,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Source {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRow {
    pub index: usize,
    pub name: String,
    /// The harness seat it ran as, when the graph has one by that name.
    pub seat: String,
    pub model: String,
    pub effort: String,
    /// "success", "attention", "critical" or "neutral".
    pub status: String,
    pub status_text: String,
    pub tools: String,
    pub tokens: String,
    pub context: String,
    pub cost: String,
    pub has_task: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneRow {
    pub label: String,
    /// 0 session, 1 agent, 2 hooks.
    pub kind: i32,
    /// Flattened bars: from, to and a status code (0 running, 1 done, 2 failed, 3 unknown).
    pub bars: Vec<(f32, f32, i32)>,
    /// Marks: position and decision code (0 block or error, 1 ask or warn, 2 allow).
    pub marks: Vec<(f32, i32)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RepoRow {
    pub id: String,
    pub path: String,
    pub current: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub status: Status,
    /// The repository, for the app to start or stop its tracker.
    pub root: PathBuf,
    pub message: String,
    pub sources: Vec<Source>,
    pub tab: Tab,
    /// Nothing was recorded for this repository yet.
    pub nothing: bool,
    /// The sessions open now, and the agents at work in them.
    pub live: usize,
    pub running: usize,
    /// When the last session was seen, for when none is open.
    pub last_seen: String,
    pub sessions: table::View,
    pub session_chips: Vec<Chip>,
    /// The session beside the table: the one chosen, else the newest.
    pub session: String,
    /// It was chosen: a narrow window shows it in place of the table.
    pub chosen: bool,
    pub agents: Vec<AgentRow>,
    pub session_title: String,
    pub session_facts: Vec<(String, String)>,
    pub verdicts: table::View,
    pub verdict_chips: Vec<Chip>,
    pub has_hook_log: bool,
    pub lanes: Vec<LaneRow>,
    pub notices: Vec<String>,
    pub show_text: bool,
    pub task_title: String,
    pub task_text: String,
    /// Settings: every repository with activity on.
    pub enabled_repos: Vec<RepoRow>,
    pub repo_open: bool,
    pub enabled: bool,
}

fn compact(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

fn tokens_of(u: &crate::usage::Usage) -> String {
    let mut t = Tokens::default();
    for v in u.values() {
        t.add(v);
    }
    if t.is_empty() { tr("unknown") } else { compact(t.total()) }
}

fn ago(t: Option<Millis>, now: Millis) -> String {
    let Some(t) = t else { return tr("unknown") };
    let s = now.saturating_sub(t) / 1000;
    match s {
        0..60 => tr("just now"),
        60..3600 => trf("{} min ago", &[&(s / 60)]),
        3600..86_400 => trf("{} h ago", &[&(s / 3600)]),
        _ => trf("{} d ago", &[&(s / 86_400)]),
    }
}

fn status_of(s: RunStatus) -> (&'static str, String) {
    match s {
        RunStatus::Running => ("attention", tr("Running")),
        RunStatus::Done => ("success", tr("Done")),
        RunStatus::Failed => ("critical", tr("Failed")),
        RunStatus::Unknown => ("neutral", tr("Unknown")),
    }
}

fn agent_row(i: usize, a: &AgentRun, graph: Option<&crate::model::Graph>) -> AgentRow {
    let (status, status_text) = status_of(a.status);
    let mut tools: Vec<(&String, &u32)> = a.tools.iter().collect();
    tools.sort_by(|x, y| y.1.cmp(x.1).then(x.0.cmp(y.0)));
    let unknown = tr("unknown");
    AgentRow {
        index: i,
        name: a.agent_type.clone().unwrap_or_else(|| tr("agent")),
        seat: graph.and_then(|g| act::seat_of(a, g)).unwrap_or_default().to_string(),
        model: a.model.clone().unwrap_or_else(|| unknown.clone()),
        effort: a.effort.clone().unwrap_or_else(|| unknown.clone()),
        status: status.into(),
        status_text,
        tools: if tools.is_empty() { tr("none") } else { tools.iter().map(|(n, c)| format!("{n} {c}")).collect::<Vec<_>>().join(" · ") },
        tokens: tokens_of(&a.usage),
        context: a.context.map(compact).unwrap_or(unknown),
        cost: crate::costs::label(crate::costs::agent(a)),
        has_task: a.task.is_some(),
    }
}

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

fn total(u: &crate::usage::Usage) -> i64 {
    u.values().map(|t| t.total()).sum::<u64>().try_into().unwrap_or(i64::MAX)
}

/// Newest first: the time as a rank.
fn since(t: Option<Millis>, now: Millis) -> i64 {
    t.map_or(i64::MAX, |t| now.saturating_sub(t).try_into().unwrap_or(i64::MAX))
}

/// The rows of the session table: session, last seen, model, agents, tokens, estimated cost.
fn session_rows(snap: &ActSnapshot) -> Vec<Row> {
    let row = |s: &SessionActivity| {
        let (running, usage) = (s.running_agents(), s.all_usage());
        let cost = crate::costs::session(s);
        let seen = since(s.last_seen, snap.now);
        Row {
            key: s.session_id.clone(),
            cells: vec![
                short_id(&s.session_id),
                if s.live { format!("{} \u{b7} {}", tr("Live"), ago(s.last_seen, snap.now)) } else { ago(s.last_seen, snap.now) },
                s.model.clone().unwrap_or_else(|| tr("unknown")),
                if running > 0 { trf("{}, {} running", &[&s.agents.len(), &running]) } else { s.agents.len().to_string() },
                tokens_of(&usage),
                crate::costs::label(cost),
            ],
            // A live one first, then the one seen last.
            ranked: Some(1),
            rank: if s.live { -1 } else { seen },
            order: vec![(3, s.agents.len() as i64), (4, total(&usage)), (5, cost.map_or(-1, |c| (c.usd * 1e6) as i64))],
            filter: if s.live { "live" } else { "ended" }.into(),
            tone: if s.live { "attention" } else { "neutral" }.into(),
            ..Row::default()
        }
    };
    snap.sessions.iter().map(row).collect()
}

/// "block", "ask" or "allow": what a hook decided, whatever word it wrote.
fn decided(d: &str) -> &'static str {
    match d {
        "block" | "error" => "block",
        "ask" | "warn" => "ask",
        _ => "allow",
    }
}

fn decisions() -> [(&'static str, String); 3] {
    [("block", tr("Blocked")), ("ask", tr("Asked")), ("allow", tr("Allowed"))]
}

/// The rows of the verdict table, newest first: hook, decision, event, when.
fn verdict_rows(snap: &ActSnapshot) -> Vec<Row> {
    let words = decisions();
    let row = |(i, x): (usize, &hooklog::Verdict)| {
        let d = decided(&x.decision);
        let word = words.iter().find(|w| w.0 == d).map(|w| w.1.clone()).unwrap_or_default();
        Row {
            key: i.to_string(),
            cells: vec![x.hook.clone(), word, x.event.clone(), ago(x.at, snap.now)],
            ranked: Some(3),
            rank: since(x.at, snap.now),
            order: vec![(1, words.iter().position(|w| w.0 == d).unwrap_or(0) as i64)],
            filter: d.into(),
            tone: match d {
                "block" => "critical",
                "ask" => "caution",
                _ => "success",
            }
            .into(),
            ..Row::default()
        }
    };
    snap.verdicts.iter().enumerate().map(row).collect()
}

pub fn sources(root: &Path) -> Vec<Source> {
    let src = |label: String, p: PathBuf| Source { label, path: crate::paths::shown(&p) };
    vec![
        src(tr("Hook verdicts written by this harness"), hooklog::path(root)),
        src(tr("Harness state: the verification ledger"), act::state::ledger_path(root)),
        src(tr("Claude Code transcripts of this repository, and their agents' transcripts"), crate::paths::claude_projects_dir()),
        src(tr("Claude Code's list of running sessions"), crate::paths::claude_sessions_dir()),
    ]
}

fn enabled_repos(config: &Config, root: &Path) -> Vec<RepoRow> {
    let here = if root.as_os_str().is_empty() { String::new() } else { crate::paths::root_id(root) };
    config
        .repos
        .iter()
        .filter(|(_, r)| r.activity)
        .map(|(id, r)| RepoRow { id: id.clone(), path: crate::paths::shown(&r.path), current: *id == here })
        .collect()
}

pub fn build_view(root: &Path, graph: Option<&crate::model::Graph>, snap: Option<&ActSnapshot>, state: &State, config: &Config) -> View {
    build_inner(root, graph, snap, state, config, &sources)
}

fn build_inner(
    root: &Path,
    graph: Option<&crate::model::Graph>,
    snap: Option<&ActSnapshot>,
    state: &State,
    config: &Config,
    sources: &dyn Fn(&Path) -> Vec<Source>,
) -> View {
    let prefs = config.repo(root);
    let mut v = View {
        root: root.to_path_buf(),
        tab: state.tab,
        show_text: prefs.activity_text,
        enabled: prefs.activity,
        enabled_repos: enabled_repos(config, root),
        repo_open: true,
        ..View::default()
    };
    if !prefs.activity {
        v.status = Status::Off;
        v.sources = sources(root);
        return v;
    }
    let Some(snap) = snap.filter(|s| act::norm(&s.root) == act::norm(root)) else {
        v.status = Status::Waiting;
        return v;
    };
    v.status = Status::Normal;
    v.has_hook_log = snap.has_hook_log;
    v.live = snap.sessions.iter().filter(|s| s.live).count();
    v.running = snap.sessions.iter().filter(|s| s.live).map(SessionActivity::running_agents).sum();
    v.nothing = snap.sessions.is_empty() && snap.verdicts.is_empty();
    v.last_seen = snap.sessions.iter().filter_map(|s| s.last_seen).max().map(|t| ago(Some(t), snap.now)).unwrap_or_default();
    let rows = session_rows(snap);
    v.sessions = table::view(&rows, &state.sessions, table::PAGE_SIZE);
    v.session_chips = chips(&rows, &state.sessions.filter, tr("All"), &[("live", tr("Live")), ("ended", tr("Ended"))]);
    let chosen = snap.sessions.iter().find(|s| s.session_id == state.selected);
    v.chosen = chosen.is_some();
    if let Some(s) = chosen.or(snap.sessions.first()) {
        let unknown = || tr("unknown");
        v.session = s.session_id.clone();
        v.session_title = trf("Session {}", &[&short_id(&s.session_id)]);
        // The title and the table have its first characters; here it is whole.
        v.session_facts = vec![
            (tr("Session"), s.session_id.clone()),
            (tr("Model"), s.model.clone().unwrap_or_else(unknown)),
            (tr("Effort"), s.effort.clone().unwrap_or_else(unknown)),
            (tr("Context"), s.context.map(compact).unwrap_or_else(unknown)),
            (tr("Compactions"), s.compactions.to_string()),
            (tr("Tokens"), tokens_of(&s.all_usage())),
            (tr("Estimated cost"), crate::costs::label(crate::costs::session(s))),
        ];
        v.agents = s.agents.iter().enumerate().map(|(i, a)| agent_row(i, a, graph)).collect();
    }
    let rows = verdict_rows(snap);
    v.verdicts = table::view(&rows, &state.verdicts, table::PAGE_SIZE);
    v.verdict_chips = chips(&rows, &state.verdicts.filter, tr("All"), &decisions());
    // The timeline is of the newest session: not beside another one.
    let newest = snap.sessions.first().is_some_and(|s| s.session_id == v.session);
    v.lanes = timeline::lanes(snap, 60 * 60 * 1000)
        .into_iter()
        .filter(|_| newest)
        .map(|l| LaneRow {
            label: l.label,
            kind: match l.kind {
                LaneKind::Session => 0,
                LaneKind::Agent => 1,
                LaneKind::Hooks => 2,
            },
            bars: l
                .bars
                .iter()
                .map(|b| {
                    let code = match b.status {
                        RunStatus::Running => 0,
                        RunStatus::Done => 1,
                        RunStatus::Failed => 2,
                        RunStatus::Unknown => 3,
                    };
                    (b.from, b.to, code)
                })
                .collect(),
            marks: l
                .marks
                .iter()
                .map(|m| (m.at, match m.decision.as_str() {
                    "block" | "error" => 0,
                    "ask" | "warn" => 1,
                    _ => 2,
                }))
                .collect(),
        })
        .collect();
    v.notices.push(tr("Claude Code's transcript format is undocumented; what this page cannot read is skipped, and costs are estimates at list prices."));
    if !snap.has_hook_log {
        v.notices.push(tr("No hook log yet: the hooks write .claude/state/hook-log.jsonl from their next decision once activity is on. A harness without .claude/hooks/lib/hook-log never writes it."));
    }
    if snap.unknown_lines > 0 {
        v.notices.push(trf("{} transcript lines were of a kind this version does not know and were skipped.", &[&snap.unknown_lines]));
    }
    if let Some((title, text)) = &state.task {
        v.task_title = title.clone();
        v.task_text = text.clone();
    }
    v
}

pub struct Page;

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, snap: &Snapshot, env: &Env) {
        let root = snap.root.as_path();
        let r = match msg {
            Msg::Show(t) => {
                state.tab = t;
                Ok(())
            }
            Msg::SessionTable(m) => {
                state.sessions.update(m);
                Ok(())
            }
            Msg::VerdictTable(m) => {
                state.verdicts.update(m);
                Ok(())
            }
            Msg::Enable => act::tracker::set_enabled(root, true),
            Msg::Disable => {
                state.task = None;
                act::tracker::set_enabled(root, false)
            }
            Msg::Revoke(id) => {
                let path = env.config.repos.get(&id).map(|r| r.path.clone());
                match path {
                    Some(p) => act::tracker::set_enabled(&p, false),
                    None => Ok(()),
                }
            }
            Msg::SetText(on) => {
                if !on {
                    state.task = None;
                }
                Config::update(|c| {
                    let r = c.repos.entry(crate::paths::root_id(root)).or_default();
                    r.path = root.to_path_buf();
                    r.activity_text = on && r.activity;
                })
                .map(|_| ())
            }
            Msg::Select(id) => {
                state.selected = id;
                state.task = None;
                Ok(())
            }
            Msg::ShowTask(i) => {
                let show = env.config.repo(root).activity_text;
                let run = env.activity.as_ref().and_then(|a| {
                    let s = a.sessions.iter().find(|s| s.session_id == state.selected).or(a.sessions.first())?;
                    s.agents.get(i).cloned()
                });
                state.task = run.and_then(|r| {
                    let text = lines::read_text(r.task.as_ref()?, show)?;
                    Some((r.agent_type.unwrap_or_else(|| tr("agent")), text))
                });
                Ok(())
            }
            Msg::HideTask => {
                state.task = None;
                Ok(())
            }
        };
        if let Err(e) = r {
            crate::log::error(format!("activity: could not save: {e:#}"));
        }
    }

    fn build(snap: &Snapshot, state: &State, env: &Env) -> View {
        build_view(&snap.root, Some(&snap.model), env.activity.as_deref(), state, &env.config)
    }

    fn placeholder(p: Placeholder) -> View {
        let config = Config::load_or_default();
        match p {
            Placeholder::Loading => View { status: Status::Loading, ..View::default() },
            Placeholder::NoRepository => View {
                status: Status::NoRepository,
                message: tr("Open a repository to see its activity."),
                enabled_repos: enabled_repos(&config, Path::new("")),
                ..View::default()
            },
            Placeholder::Failed(why) => View { status: Status::Error, message: why, ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || preset(false, None)),
            ("normal", || preset(true, Some(sample()))),
            ("error", || Page::placeholder(Placeholder::Failed(tr("This folder has no .claude/ folder, so there is no harness to watch.")))),
            ("waiting", || preset(true, None)),
            ("nothing", || preset(true, Some(ActSnapshot { sessions: Vec::new(), verdicts: Vec::new(), has_hook_log: false, ..sample() }))),
            ("idle", || {
                let mut snap = sample();
                snap.sessions.remove(0);
                snap.verdicts.clear();
                preset(true, Some(snap))
            }),
            ("verdicts", || View { tab: Tab::Verdicts, ..preset(true, Some(sample())) }),
            ("task", || {
                let mut v = preset(true, Some(sample()));
                v.show_text = true;
                v.task_title = "reviewer".into();
                v.task_text = "Review the change to the update module\n\nRead crates/hv-core/src/update/ and report every refusal that lacks a test.".into();
                v
            }),
        ]
    }
}

impl Config {
    /// The saved config in the app, the defaults in a test or a preset without a data folder.
    fn load_or_default() -> Config {
        if cfg!(any(test, feature = "testkit")) && std::env::var_os("HV_HOME").is_none() { Config::default() } else { Config::load() }
    }
}

const SAMPLE_ROOT: &str = "/home/user/projects/example-repo";

fn preset(on: bool, snap: Option<ActSnapshot>) -> View {
    let root = PathBuf::from(SAMPLE_ROOT);
    let config = Config::default();
    let prefs = crate::config::RepoPrefs { path: root.clone(), activity: on, ..Default::default() };
    let mut c = config.clone();
    c.repos.insert(crate::paths::root_id(&root), prefs);
    let sample_sources = |_: &Path| {
        vec![
            Source { label: tr("Hook verdicts written by this harness"), path: format!("{SAMPLE_ROOT}/.claude/state/hook-log.jsonl") },
            Source { label: tr("Harness state: the verification ledger"), path: format!("{SAMPLE_ROOT}/.claude/state/verify-ledger.jsonl") },
            Source { label: tr("Claude Code transcripts of this repository, and their agents' transcripts"), path: "/home/user/.claude/projects".into() },
            Source { label: tr("Claude Code's list of running sessions"), path: "/home/user/.claude/sessions".into() },
        ]
    };
    build_inner(&root, None, snap.as_ref(), &State::default(), &c, &sample_sources)
}

fn sample() -> ActSnapshot {
    let now: Millis = 1_797_913_980_000;
    let min = 60_000;
    let model = crate::usage::prices().first().map(|p| p.id.clone()).unwrap_or_default();
    let tok = |i, o| Tokens { input: i, output: o, cache_read: i * 20, cache_write: 0 };
    let mut usage = crate::usage::Usage::new();
    usage.insert(model.clone(), tok(42_000, 9_100));
    let agent = |t: &str, start: u64, end: Option<u64>, status, tools: &[(&str, u32)]| {
        let mut u = crate::usage::Usage::new();
        u.insert(model.clone(), tok(12_000, 2_400));
        AgentRun {
            id: format!("a-{t}"),
            agent_type: Some(t.into()),
            model: Some(model.clone()),
            effort: Some("medium".into()),
            started: Some(now - start * min),
            ended: end.map(|e| now - e * min),
            last_seen: Some(now - end.unwrap_or(0) * min),
            status,
            usage: u,
            tools: tools.iter().map(|(n, c)| (n.to_string(), *c)).collect(),
            context: Some(58_000),
            task: Some(act::TextRef { file: PathBuf::new(), offset: 0, len: 0 }),
            ..AgentRun::default()
        }
    };
    let s1 = SessionActivity {
        session_id: "7f3c2a91-4b6e-4f0a-9d2c-1e8b5a6c7d30".into(),
        model: Some(model.clone()),
        effort: Some("high".into()),
        started: Some(now - 50 * min),
        last_seen: Some(now - min / 2),
        live: true,
        usage: usage.clone(),
        context: Some(212_000),
        compactions: 1,
        agents: vec![
            agent("code-reviewer", 40, Some(31), RunStatus::Done, &[("Read", 14), ("Grep", 6), ("Bash", 2)]),
            agent("test-runner", 25, None, RunStatus::Running, &[("Bash", 9), ("Read", 3)]),
            agent("docs-reconciler", 12, Some(9), RunStatus::Failed, &[("Edit", 2)]),
        ],
        ..SessionActivity::default()
    };
    let s2 = SessionActivity {
        session_id: "0b9e4d12-88aa-4c1f-b3e7-5f2a9c0d6e41".into(),
        model: Some("claude-model-without-a-price".into()),
        started: Some(now - 300 * min),
        last_seen: Some(now - 200 * min),
        usage: [("claude-model-without-a-price".to_string(), tok(5_000, 800))].into_iter().collect(),
        ..SessionActivity::default()
    };
    let v = |hook: &str, d: &str, m: u64| hooklog::Verdict { hook: hook.into(), event: "PreToolUse".into(), decision: d.into(), at: Some(now - m * min) };
    ActSnapshot {
        root: PathBuf::from(SAMPLE_ROOT),
        sessions: vec![s1, s2],
        verdicts: vec![v("protect-secrets", "allow", 44), v("guard-destructive", "block", 33), v("guard-agent-spawn", "ask", 20), v("guard-board", "allow", 5)],
        has_hook_log: true,
        now,
        ..ActSnapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_shows_the_sources_and_on_shows_unknown_as_unknown() {
        let off = preset(false, None);
        assert_eq!(off.status, Status::Off);
        assert_eq!(off.sources.len(), 4);
        let on = preset(true, Some(sample()));
        assert_eq!(on.status, Status::Normal);
        let sessions: Vec<_> = on.sessions.lines.iter().map(|l| l.cells.clone()).collect();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[1][5], tr("unknown"), "a model without a price costs unknown");
        assert!(sessions[0][5].starts_with('$'));
        assert_eq!(on.agents.len(), 3);
        assert_eq!(on.agents[0].tools, "Read 14 \u{b7} Grep 6 \u{b7} Bash 2");
        assert_eq!(on.verdict_chips.iter().map(|c| (c.key.as_str(), c.count)).collect::<Vec<_>>(), [("", 4), ("block", 1), ("ask", 1), ("allow", 2)]);
        assert_eq!((on.live, on.running, on.nothing), (1, 1, false));
        assert!(!on.lanes.is_empty());
    }

    #[test]
    fn nothing_yet_and_nothing_running_are_two_different_things() {
        let named = |n: &str| Page::presets().iter().find(|p| p.0 == n).unwrap().1();
        let none = named("nothing");
        assert!(none.status == Status::Normal && none.nothing && none.live == 0 && none.last_seen.is_empty());
        let idle = named("idle");
        assert!(!idle.nothing && idle.live == 0 && !idle.last_seen.is_empty());
        assert_eq!(named("waiting").status, Status::Waiting);
    }

    /// Forty sessions and 120 verdicts, all of them there: the newest first, amounts by value.
    #[test]
    fn a_long_history_is_paged_and_sorts_by_time_and_amount() {
        let snap = crate::testkit::large::activity();
        let mut c = Config::default();
        c.repos.insert(crate::paths::root_id(&snap.root), crate::config::RepoPrefs { path: snap.root.clone(), activity: true, ..Default::default() });
        let view = |st: &State| build_inner(&snap.root, None, Some(&snap), st, &c, &|_| Vec::new());
        let mut st = State::default();
        let v = view(&st);
        assert_eq!((v.sessions.total, v.verdicts.total, v.verdicts.pages), (40, 120, 3));
        assert_eq!(v.sessions.lines[0].key, snap.sessions[0].session_id, "the live one is not first");
        assert_eq!(v.verdicts.lines[0].key, "119", "the newest verdict is not first");
        assert!(v.session == snap.sessions[0].session_id && !v.chosen);
        assert!(v.session_facts.iter().any(|(_, f)| *f == v.session), "the id is nowhere whole");
        st.sessions.update(table::Msg::Sort(4));
        let v = view(&st);
        let of = |key: &str| total(&snap.sessions.iter().find(|s| s.session_id == key).unwrap().all_usage());
        assert!(v.sessions.lines.iter().map(|l| of(&l.key)).is_sorted(), "tokens sort as text");
        st.selected = snap.sessions[7].session_id.clone();
        let v = view(&st);
        assert!(v.chosen && v.agents.len() == snap.sessions[7].agents.len());
    }
}
