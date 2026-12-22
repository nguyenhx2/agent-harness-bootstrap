//! The Activity page and the Activity section of Settings (slice C3, ADR 0005).
//!
//! Off for the repository: the page shows what would be read, with the real paths, and one Enable
//! button. On: live sessions, the agents of the selected session with their seat, model, effort,
//! tools, tokens and estimated cost, hook verdicts, and a timeline. Built from `Env.activity` (the
//! app's tracker posts it) and the config; the only read here is a task's text, on request and only
//! with the repository's text switch on.

use super::{Env, PageView, Placeholder};
use crate::activity::{self as act, hooklog, lines, AgentRun, Millis, RunStatus, SessionActivity, Snapshot as ActSnapshot};
use crate::config::Config;
use crate::i18n::{tr, trf};
use crate::snapshot::Snapshot;
use crate::timeline::{self, LaneKind};
use crate::usage::Tokens;
use std::path::{Path, PathBuf};

pub enum Msg {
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
pub struct SessionRow {
    pub id: String,
    pub short: String,
    pub selected: bool,
    pub live: bool,
    pub model: String,
    pub when: String,
    pub agents: String,
    pub tokens: String,
    pub cost: String,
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
pub struct VerdictRow {
    pub hook: String,
    pub event: String,
    pub decision: String,
    pub when: String,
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
    pub sessions: Vec<SessionRow>,
    pub agents: Vec<AgentRow>,
    pub session_title: String,
    pub session_summary: String,
    pub verdicts: Vec<VerdictRow>,
    pub verdict_summary: String,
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

fn session_row(s: &SessionActivity, selected: bool, now: Millis) -> SessionRow {
    let running = s.running_agents();
    SessionRow {
        id: s.session_id.clone(),
        short: s.session_id.chars().take(8).collect(),
        selected,
        live: s.live,
        model: s.model.clone().unwrap_or_else(|| tr("unknown")),
        when: ago(s.last_seen, now),
        agents: if running > 0 { trf("{} agents, {} running", &[&s.agents.len(), &running]) } else { trf("{} agents", &[&s.agents.len()]) },
        tokens: tokens_of(&s.all_usage()),
        cost: crate::costs::label(crate::costs::session(s)),
    }
}

pub fn sources(root: &Path) -> Vec<Source> {
    let src = |label: String, p: PathBuf| Source { label, path: p.display().to_string() };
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
        .map(|(id, r)| RepoRow { id: id.clone(), path: r.path.display().to_string(), current: *id == here })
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
    let selected = snap.sessions.iter().find(|s| s.session_id == state.selected).or(snap.sessions.first());
    v.sessions = snap.sessions.iter().map(|s| session_row(s, selected.is_some_and(|x| x.session_id == s.session_id), snap.now)).collect();
    if let Some(s) = selected {
        v.session_title = trf("Session {}", &[&s.session_id.chars().take(8).collect::<String>()]);
        let ctx = s.context.map(compact).unwrap_or_else(|| tr("unknown"));
        let effort = s.effort.clone().unwrap_or_else(|| tr("unknown"));
        v.session_summary = trf(
            "{} · effort {} · context {} · compactions {} · estimated {}",
            &[&s.model.clone().unwrap_or_else(|| tr("unknown")), &effort, &ctx, &s.compactions, &crate::costs::label(crate::costs::session(s))],
        );
        v.agents = s.agents.iter().enumerate().map(|(i, a)| agent_row(i, a, graph)).collect();
    }
    let (b, a, ok) = snap.verdicts.iter().fold((0, 0, 0), |(b, a, ok), x| match x.decision.as_str() {
        "block" => (b + 1, a, ok),
        "ask" => (b, a + 1, ok),
        _ => (b, a, ok + 1),
    });
    v.verdict_summary = trf("{} blocked · {} asked · {} allowed", &[&b, &a, &ok]);
    v.verdicts = snap
        .verdicts
        .iter()
        .rev()
        .take(20)
        .map(|x| VerdictRow { hook: x.hook.clone(), event: x.event.clone(), decision: x.decision.clone(), when: ago(x.at, snap.now) })
        .collect();
    v.lanes = timeline::lanes(snap, 60 * 60 * 1000)
        .into_iter()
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
        assert_eq!(on.sessions.len(), 2);
        assert_eq!(on.sessions[1].cost, tr("unknown"), "a model without a price costs unknown");
        assert!(on.sessions[0].cost.starts_with('$'));
        assert_eq!(on.agents.len(), 3);
        assert_eq!(on.agents[0].tools, "Read 14 · Grep 6 · Bash 2");
        assert_eq!(on.verdict_summary, trf("{} blocked · {} asked · {} allowed", &[&1, &1, &2]));
        assert!(!on.lanes.is_empty());
    }
}
