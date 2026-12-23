//! Fixtures the size of a real repository, for the pages of 2.1 (issue #108): made by code, the
//! same on every run and every machine, and only in test builds (ADR 0009).
//!
//! `snapshot` is one repository: its 200 nodes and 600 edges hold the 100 tasks of
//! `plan_markdown`, and its 60 findings are about those nodes. Each fixture has the texts that
//! break a layout: a name of 80 characters, Japanese names, a path of 300 characters.

use crate::activity::{hooklog::Verdict, AgentRun, Millis, RunStatus, SessionActivity, TextRef};
use crate::assess::{self, Finding};
use crate::compare::Side;
use crate::model::Graph;
use crate::skills::{Change, FileChange, Plan};
use crate::snapshot::Snapshot;
use crate::usage::{Tokens, Usage};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Never read: every fixture says it is about this folder.
pub const ROOT: &str = "/home/user/projects/large-repo";

const JA_SEAT: &str = "\u{8acb}\u{6c42}\u{66f8}\u{7167}\u{5408}\u{62c5}\u{5f53}";
const JA_TITLE: &str = "\u{8acb}\u{6c42}\u{66f8}\u{306e}\u{7167}\u{5408}\u{7d50}\u{679c}\u{3092}\u{691c}\u{8a3c}\u{3057}\u{3001}\u{5dee}\u{7570}\u{3092}\u{5831}\u{544a}\u{3059}\u{308b}";

/// `start` drawn out to exactly 80 characters.
pub fn name_80(start: &str) -> String {
    start.chars().chain("-with-a-name-nobody-would-choose".chars().cycle()).take(79).chain(['x']).collect()
}

/// A repository path of exactly 300 characters that ends in `file`.
pub fn path_300(file: &str) -> String {
    let folder = |n: usize| "deeply-nested-folder-".chars().cycle().take(n - 1).chain(['x']).collect::<String>();
    // "src/" + 100 + "/" + 100 + "/" + the rest + "/" + file
    let rest = 300 - 4 - 101 - 101 - 1 - file.chars().count();
    format!("src/{}/{}/{}/{file}", folder(100), folder(100), folder(rest))
}

/// Entry `i` of a kind: the first has 80 characters, the second is Japanese.
fn name(kind: &str, i: usize) -> String {
    match i {
        0 => name_80(kind),
        1 => format!("{JA_SEAT}-{kind}"),
        _ => format!("{kind}-{i:03}"),
    }
}

// ------------------------------------------------------------------------------ one repository

const SEATS: usize = 28;
const RULES: usize = 24;
/// The first rules load in every session.
const ALWAYS_ON: usize = 10;
const HOOKS: usize = 12;
/// The last hooks are registered nowhere.
const REGISTERED: usize = 8;
const TASKS: usize = 100;
pub const NODES: usize = 200;
pub const EDGES: usize = 600;

fn seat(i: usize) -> String {
    name("seat", i % SEATS)
}

fn task_stem(i: usize) -> String {
    format!("TASK-{:03}-{}", i + 1, if i == 0 { name_80("task") } else { format!("part-{i:03}") })
}

fn task_title(i: usize) -> String {
    match i % 10 {
        0 => format!("{} {i}", name_80("Reconcile the imported invoices")),
        1 => format!("{JA_TITLE} {i}"),
        _ => format!("Move part {i} of the billing import behind the review gate"),
    }
}

/// The status of a task in its own file.
fn task_status(i: usize) -> &'static str {
    ["Done", "Active", "Planned", "Pending", "Blocked"][i % 5]
}

/// 200 nodes of every kind and 600 edges, as `scan::scan` writes them.
pub fn graph() -> Value {
    let mut nodes: BTreeMap<String, Value> = BTreeMap::new();
    let mut add = |id: String, kind: &str, label: String, file: Option<String>, meta: Value| {
        let mut n = Map::new();
        n.insert("id".into(), json!(id));
        n.insert("type".into(), json!(kind));
        n.insert("label".into(), json!(label));
        // One in eleven is switched off.
        let off = matches!(kind, "agent" | "rule" | "hook" | "command") && nodes.len() % 11 == 10;
        n.insert("disabled".into(), json!(off));
        if let Some(f) = file {
            n.insert("file".into(), json!(f));
        }
        if meta.is_object() {
            n.insert("meta".into(), meta);
        }
        nodes.insert(id, Value::Object(n));
    };
    for i in 0..SEATS {
        let mut meta = json!({"description": if i % 9 == 1 { JA_TITLE.to_string() } else { format!("Owns part {i} of the import and hands it to the reviewer.") }});
        // The gaps are the ones `assessment` reports.
        if !(0..4).contains(&i) {
            meta["tools"] = json!(["Read", "Grep", "Glob", "Edit", "Write", "Bash"][..3 + i % 4]);
        }
        if !(4..12).contains(&i) {
            meta["model"] = json!(["sonnet", "opus", "haiku", "fable"][i % 4]);
        }
        if !(8..16).contains(&i) {
            meta["effort"] = json!(["low", "medium", "high"][i % 3]);
        }
        if !(12..20).contains(&i) {
            meta["maxTurns"] = json!(20 + i);
        }
        let n = seat(i);
        add(format!("agent:{n}"), "agent", n.clone(), Some(format!(".claude/agents/{n}.md")), meta);
    }
    for i in 0..RULES {
        let n = name("rule", i);
        let meta = if i < ALWAYS_ON { json!({"scoped": false}) } else { json!({"scoped": true, "paths": [format!("src/part-{i}/**"), "tests/**"]}) };
        add(format!("rule:{n}"), "rule", n.clone(), Some(format!(".claude/rules/{n}.md")), meta);
    }
    for i in 0..14 {
        let n = name("command", i);
        add(format!("cmd:{n}"), "command", format!("/{n}"), Some(format!(".claude/commands/{n}.md")), json!({"description": format!("Runs step {i}.")}));
    }
    for i in 0..HOOKS {
        let n = name("hook", i);
        let meta = if i < REGISTERED {
            let event = ["PreToolUse", "PostToolUse", "Stop", "PermissionRequest"][i % 4];
            json!({"registered": true, "event": event, "matcher": "Edit|Write", "blocking": matches!(i % 4, 0 | 3)})
        } else {
            json!({"registered": false})
        };
        add(format!("hook:{n}"), "hook", n.clone(), Some(format!(".claude/hooks/{n}.sh")), meta);
    }
    for i in 0..8 {
        let n = name("skill", i);
        add(format!("skill:{n}"), "skill", n.clone(), Some(format!(".claude/skills/{n}/SKILL.md")), json!({"description": format!("Procedure {i}.")}));
    }
    for i in 0..4 {
        let n = name("script", i);
        add(format!("script:{n}"), "script", format!("{n}.py"), Some(format!(".claude/scripts/{n}.py")), Value::Null);
    }
    for i in 0..2 {
        let n = name("review", i);
        add(format!("review:{n}"), "review", n.clone(), Some(format!(".claude/review/{n}.md")), Value::Null);
    }
    let long = path_300("CLAUDE.md");
    for (id, file) in [("instr:agents", "AGENTS.md"), ("instr:claude", "CLAUDE.md"), ("instr:gemini", "GEMINI.md"), (&format!("instr:claude/{long}"), long.as_str())] {
        add(id.to_string(), "instruction", file.to_string(), Some(file.to_string()), json!({"bytes": 4000, "tools": ["Claude Code"]}));
    }
    add("mod:src/billing".into(), "module", "src/billing".into(), None, json!({"files": 48, "owner": seat(3)}));
    add("settings".into(), "settings", "settings.json".into(), Some(".claude/settings.json".into()), Value::Null);
    add("gate:merge-request".into(), "gate", "Merge request".into(), None, Value::Null);
    add("human".into(), "human", "Human".into(), None, Value::Null);
    for i in 0..TASKS {
        let n = task_stem(i);
        let meta = json!({"title": task_title(i), "status": task_status(i), "owner": seat(i), "priority": format!("P{}", i % 4), "phase": (i / 25 + 1).to_string()});
        add(format!("task:{n}"), "task", n.clone(), Some(format!("docs/tasks/active/{n}.md")), meta);
    }

    let mut edges: BTreeSet<(String, String, &str)> = BTreeSet::new();
    let of = |prefix: &str, kind: &str, i: usize| format!("{prefix}:{}", name(kind, i));
    let agent = |i: usize| format!("agent:{}", seat(i));
    for i in 0..TASKS {
        edges.insert((agent(i), format!("task:{}", task_stem(i)), "owns"));
    }
    for i in 0..SEATS {
        edges.insert(("instr:agents".into(), agent(i), "briefs"));
        edges.insert((agent(i), of("skill", "skill", i % 4), "uses"));
        edges.insert((agent(i), agent(i + 5), "delegates"));
        for r in 0..ALWAYS_ON {
            edges.insert((of("rule", "rule", r), agent(i), "gates"));
        }
    }
    for i in 0..14 {
        edges.insert(("human".into(), of("cmd", "command", i), "invokes"));
        edges.insert((of("cmd", "command", i), of("script", "script", i % 4), "runs"));
    }
    for i in 0..HOOKS {
        edges.insert((of("hook", "hook", i), of("rule", "rule", i), "enforces"));
        if i < REGISTERED {
            edges.insert(("settings".into(), of("hook", "hook", i), "triggers"));
        }
    }
    for i in 0..3 {
        edges.insert((agent(i), "gate:merge-request".into(), "reviews"));
    }
    edges.insert(("gate:merge-request".into(), "human".into(), "escalates"));
    edges.insert(("instr:claude".into(), "instr:agents".into(), "imports"));
    // The rest: seats citing the rules that load by path.
    'fill: for r in ALWAYS_ON..RULES {
        for i in 0..SEATS {
            if edges.len() >= EDGES {
                break 'fill;
            }
            edges.insert((agent(i), of("rule", "rule", r), "refers"));
        }
    }
    let edges: Vec<Value> = edges.into_iter().map(|(from, to, ty)| json!({"from": from, "to": to, "type": ty})).collect();
    json!({"version": 1, "nodes": nodes.into_values().collect::<Vec<_>>(), "edges": edges})
}

/// 60 findings about the nodes of `graph`, as `assess --json` prints them, with real scores.
pub fn assessment() -> Value {
    let mut out: Vec<Finding> = Vec::new();
    let mut add = |check: &'static str, name: String, extra: String, node: Option<String>, file: String, line: usize| {
        out.push(Finding { check, name, extra, node, file: Some(file), line: Some(line), action: None });
    };
    for (check, seats) in [("agent-tools", 0..4), ("agent-model", 4..12), ("agent-effort", 8..16), ("agent-maxturns", 12..20)] {
        for i in seats {
            let n = seat(i);
            add(check, n.clone(), String::new(), Some(format!("agent:{n}")), format!(".claude/agents/{n}.md"), 6);
        }
    }
    for i in 0..ALWAYS_ON {
        let n = name("rule", i);
        add("rule-scoping", n.clone(), String::new(), Some(format!("rule:{n}")), format!(".claude/rules/{n}.md"), 1);
    }
    for i in REGISTERED..HOOKS {
        let n = name("hook", i);
        add("hook-unregistered", n.clone(), String::new(), Some(format!("hook:{n}")), format!(".claude/hooks/{n}.sh"), 1);
    }
    for i in 4..8 {
        let n = name("skill", i);
        add("skill-not-wired", n.clone(), String::new(), Some(format!("skill:{n}")), format!(".claude/skills/{n}/SKILL.md"), 1);
    }
    // Every fifth task is blocked.
    for i in [4, 9, 14, 19, 24] {
        let n = task_stem(i);
        add("blocked-no-unblocker", n.clone(), String::new(), Some(format!("task:{n}")), format!("docs/tasks/active/{n}.md"), 4);
    }
    for i in 0..4 {
        let file = format!("docs/tasks/active/{}.md", task_stem(i));
        add("table-blank-line", file.clone(), (20 + i).to_string(), Some(format!("task:{}", task_stem(i))), file, 20 + i);
    }
    for (label, entry) in [("force push", "Bash(git push --force *)"), ("recursive delete", "Bash(rm -rf *)"), ("secret read", "Read(./**/.env)")] {
        add("deny-coverage", label.into(), entry.into(), Some("settings".into()), ".claude/settings.json".into(), 3);
    }
    let long = path_300("CLAUDE.md");
    add("instruction-nested-stub", long.clone(), String::new(), Some(format!("instr:claude/{long}")), long, 1);
    add("instruction-length", String::new(), "412".into(), Some("instr:agents".into()), "AGENTS.md".into(), 1);
    assess::report_of(Path::new(ROOT), &graph(), out)
}

/// The repository of `graph` and `assessment`, as a page is built from it.
pub fn snapshot() -> Snapshot {
    let graph = graph();
    Snapshot {
        generation: 1,
        root: PathBuf::from(ROOT),
        graph_json: Arc::from(crate::scan::to_canonical_json(&graph)),
        model: Arc::new(Graph::from_value(&graph)),
        graph: Arc::new(graph),
        assessment: Arc::new(assessment()),
        tools: Arc::new(Value::Null),
        diagnostics: Vec::new(),
    }
}

/// `docs/tasks/master-plan.md` with the 100 tasks of `graph` in one table. Every 17th row
/// disagrees with its task file.
pub fn plan_markdown() -> String {
    let mut s = String::from("# Master plan - large repository\n\n## Task index\n\n| Task | Title | Owner | Deps | Priority | Phase | Status |\n|---|---|---|---|---|---|---|\n");
    for i in 0..TASKS {
        let status = if i % 17 == 16 { task_status(i + 1) } else { task_status(i) };
        let deps = if i % 5 == 4 || i == 0 { "-".to_string() } else { format!("TASK-{i:03}") };
        s.push_str(&format!("| TASK-{:03} | {} | {} | {deps} | P{} | {} | {status} |\n", i + 1, task_title(i), seat(i), i % 4, i / 25 + 1));
    }
    s
}

// ------------------------------------------------------------------------- tools and models

/// A models and tools reference in the shape of the shipped one: four vendors, 30 models, and
/// 47 tools by name. Claude Code has every tool; the others have some of the same ones.
pub fn reference() -> Value {
    const CATEGORIES: [&str; 8] = ["read", "search", "write", "execute", "agent", "task", "web", "other"];
    let tool = |i: usize| {
        let name = match i {
            0 => name_80("mcp__billing__reconcile"),
            1 => format!("{JA_SEAT}\u{30c4}\u{30fc}\u{30eb}"),
            _ => format!("Tool{i:02}"),
        };
        json!({"name": name, "desc": if i % 7 == 1 { JA_TITLE.to_string() } else { format!("Does job {i} inside the sandbox and returns what it found.") },
               "category": CATEGORIES[i % 8], "permission": if i.is_multiple_of(3) { "yes" } else { "no" }, "verified": !i.is_multiple_of(5)})
    };
    let mut vendors = Map::new();
    let all_efforts = json!(["low", "medium", "high", "xhigh", "max"]);
    let table = [
        ("claude-code", "Claude Code", "claude", 9, 47, all_efforts),
        ("openai-codex", "OpenAI Codex", "gpt", 8, 23, json!([])),
        ("gemini-cli", "Google Gemini CLI", "gemini", 7, 27, json!([])),
        ("zai-glm", "Z.AI GLM Coding Plan", "glm", 6, 0, json!([])),
    ];
    for (id, label, family, models, tools, efforts) in table {
        let models: Vec<Value> = (0..models)
            .map(|i| {
                let label = match i {
                    0 => name_80(&format!("{label} flagship")),
                    1 => format!("{label} {JA_SEAT}"),
                    _ => format!("{label} {i}"),
                };
                json!({"id": format!("{family}-{i}"), "label": label, "note": format!("Tier {i}."), "verified": i % 4 != 3})
            })
            .collect();
        vendors.insert(
            id.into(),
            json!({"label": label, "source": "https://example.com/models", "notes": [], "models": models, "efforts": efforts, "tools": (0..tools).map(tool).collect::<Vec<_>>()}),
        );
    }
    json!({"version": 1, "comment": "", "overrides": false, "vendors": vendors})
}

// ------------------------------------------------------------------------------ skill install

/// The plan of installing a skill of 130 files over a copy with 73 local changes.
pub fn skill_plan() -> Plan {
    const FOLDERS: [&str; 6] = ["assets/root", "assets/hooks", "assets/agents", "assets/references", "assets/scripts/checks", "references"];
    let files = (0..130)
        .map(|i| {
            let rel = match i {
                0 => "SKILL.md".to_string(),
                1 => path_300("notes.md"),
                2 => format!("references/{}.md", name_80("reference")),
                3 => format!("references/{JA_SEAT}.md"),
                _ => format!("{}/file-{i:03}.md", FOLDERS[i % FOLDERS.len()]),
            };
            // 73 changed here, 30 to replace, 17 new, 10 the same; spread over the folders.
            let change = match i * 53 % 130 {
                0..73 => Change::LocalChange,
                73..103 => Change::Replace,
                103..120 => Change::Add,
                _ => Change::Same,
            };
            let hash = |n: usize| format!("{n:064x}");
            let have = match change {
                Change::Add => None,
                Change::Same => Some(hash(i)),
                _ => Some(hash(i + 1000)),
            };
            FileChange { rel, change, have, want: hash(i) }
        })
        .collect();
    Plan {
        skill: "harness-bootstrap".into(),
        dir: PathBuf::from(format!("{ROOT}/.claude/skills/harness-bootstrap")),
        version: crate::VERSION.into(),
        files,
        kept: vec!["notes-for-our-team.md".into(), format!("{JA_SEAT}.md")],
        replace_local: false,
    }
}

// ----------------------------------------------------------------------------------- activity

/// 40 sessions, newest first and the newest one live, their agents running as seats of `graph`,
/// and 120 hook verdicts.
pub fn activity() -> crate::activity::Snapshot {
    const MIN: Millis = 60_000;
    let now: Millis = 1_797_913_980_000;
    let mut models: Vec<String> = crate::usage::prices().iter().map(|p| p.id.clone()).take(4).collect();
    models.push("claude-model-without-a-price".into());
    let usage = |i: usize| -> Usage {
        let n = i as u64 + 1;
        [(models[i % models.len()].clone(), Tokens { input: 9_000 * n, output: 700 * n, cache_read: 160_000 * n, cache_write: 0 })].into()
    };
    let sessions = (0..40usize)
        .map(|i| {
            let start = now - (i as Millis * 95 + 80) * MIN;
            let live = i == 0;
            let last = if live { now - MIN / 2 } else { start + 70 * MIN };
            let agents = (0..if live { 12 } else { i * 7 % 9 })
                .map(|k| {
                    let from = start + (k as Millis * 5 + 2) * MIN;
                    let status = match k % 6 {
                        0 if live => RunStatus::Running,
                        5 => RunStatus::Failed,
                        4 => RunStatus::Unknown,
                        _ => RunStatus::Done,
                    };
                    AgentRun {
                        id: format!("agent-{i:02}-{k:02}"),
                        agent_type: Some(seat(i + k)),
                        model: Some(models[k % models.len()].clone()),
                        effort: (k % 3 > 0).then(|| "medium".to_string()),
                        background: k % 4 == 3,
                        started: Some(from),
                        ended: matches!(status, RunStatus::Done | RunStatus::Failed).then_some(from + 4 * MIN),
                        last_seen: Some(from + 4 * MIN),
                        status,
                        usage: usage(k),
                        tools: [("Read".to_string(), k as u32 + 3), ("Bash".to_string(), k as u32 + 1)].into(),
                        context: Some(20_000 + k as u64 * 9_000),
                        task: Some(TextRef { file: PathBuf::new(), offset: 0, len: 0 }),
                        ..AgentRun::default()
                    }
                })
                .collect();
            SessionActivity {
                session_id: format!("{:08x}-0000-4000-8000-{i:012x}", 0x1000_0000 + i * 0x0101_0101),
                cwd: Some(if i == 3 { format!("{ROOT}/{}", path_300("app")) } else { ROOT.into() }),
                model: Some(models[i % models.len()].clone()),
                effort: Some("high".into()),
                started: Some(start),
                last_seen: Some(last),
                live,
                agents,
                usage: usage(i),
                tools: [("Agent".to_string(), 4), ("Edit".to_string(), i as u32)].into(),
                context: Some(40_000 + i as u64 * 4_000),
                compactions: i as u32 % 3,
                ..SessionActivity::default()
            }
        })
        .collect();
    // Newest last.
    let verdicts = (0..120usize)
        .map(|i| Verdict {
            hook: name("hook", i % REGISTERED),
            event: "PreToolUse".into(),
            decision: ["allow", "allow", "ask", "block"][i % 4].into(),
            at: Some(now - (120 - i as Millis) * MIN),
        })
        .collect();
    crate::activity::Snapshot { root: PathBuf::from(ROOT), sessions, verdicts, has_hook_log: true, now, ..Default::default() }
}

// --------------------------------------------------------------------------------- comparison

/// Write two harnesses of about 200 nodes below `dir` that differ in every domain of a comparison,
/// and return their folders. Of ten entries of a kind three differ, one is only in the first
/// folder and one only in the second. There is also something of each harder state: findings the
/// second folder is not held to (it has no tasks), a seat file in it that is not text, and inline
/// hook commands that cannot be paired.
pub fn write_two_folders(dir: &Path) -> std::io::Result<(PathBuf, PathBuf)> {
    let (a, b) = (dir.join("billing-api"), dir.join(format!("billing-api-{JA_SEAT}")));
    write_folder(&a, false)?;
    write_folder(&b, true)?;
    Ok((a, b))
}

fn write_folder(root: &Path, b: bool) -> std::io::Result<()> {
    let write = |rel: &str, bytes: &[u8]| -> std::io::Result<()> {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap_or(root))?;
        std::fs::write(p, bytes)
    };
    // The entries of a kind this folder has, and whether each is one that differs.
    let entries = |n: usize| (0..n).filter(move |i| i % 10 != if b { 7 } else { 8 }).map(move |i| (i, b && i % 10 < 3));

    for (i, differs) in entries(60) {
        let n = name("seat", i);
        // Which property differs goes round, so that every column has something to show.
        let is = |k: usize| differs && i / 10 % 3 == k;
        let model = if is(0) { "opus" } else { "sonnet" };
        let effort = if is(1) { "high" } else { "medium" };
        let tools = if is(2) { "Read, WebFetch, Agent" } else { "Read, Edit, Bash" };
        let text = format!("---\nname: {n}\ndescription: Owns part {i} of the import.\nmodel: {model}\neffort: {effort}\nmaxTurns: 30\ntools: {tools}\n---\nBody of seat {i}.\n");
        if b && i == 12 {
            write(&format!(".claude/agents/{n}.md"), &[0xff, 0xfe, 0x00])?;
        } else {
            write(&format!(".claude/agents/{n}.md"), text.as_bytes())?;
        }
    }
    if !b {
        write(".claude/agents/code-reviewer.md", b"---\nmodel: opus\neffort: high\nmaxTurns: 20\ntools: Read, Grep\ndisallowedTools: Edit, Write\n---\nReviews.\n")?;
    }
    for (i, differs) in entries(40) {
        let paths = if differs { "src/new/**" } else { "src/**" };
        write(&format!(".claude/rules/{}.md", name("rule", i)), format!("---\npaths: [{paths}]\n---\n# Rule {i}\n").as_bytes())?;
    }
    let version = |differs: bool| if differs { 2 } else { 1 };
    for (i, d) in entries(30) {
        write(&format!(".claude/commands/{}.md", name("command", i)), format!("---\ndescription: Runs step {i}, version {}.\n---\nStep {i}.\n", version(d)).as_bytes())?;
    }
    let mut hooks = Vec::new();
    for (i, d) in entries(20) {
        // A hook is found by its name in the command line, which has to be ASCII.
        let n = if i == 1 { "hook-001".to_string() } else { name("hook", i) };
        write(&format!(".claude/hooks/{n}.sh"), format!("#!/bin/sh\n# version {}\nexit 0\n", version(d)).as_bytes())?;
        hooks.push(json!({"matcher": if d { "Bash" } else { "Edit|Write" }, "hooks": [{"type": "command", "command": format!("bash .claude/hooks/{n}.sh")}]}));
    }
    for (i, d) in entries(20) {
        write(&format!(".claude/skills/{}/SKILL.md", name("skill", i)), format!("---\ndescription: Procedure {i}, version {}.\n---\n", version(d)).as_bytes())?;
        write(&format!(".claude/scripts/{}.py", name("script", i)), format!("print({})\n", version(d)).as_bytes())?;
        write(&format!(".claude/review/{}.md", name("review", i)), format!("# Checklist {i}, version {}\n", version(d)).as_bytes())?;
    }
    let inline: Vec<Value> = if b { ["echo three", "echo four"] } else { ["echo one", "echo two"] }.iter().map(|c| json!({"type": "command", "command": c})).collect();
    let deny = if b { json!(["Bash(rm -rf *)", "Read(./**/.env)"]) } else { json!(["Read(./**/.env)"]) };
    let settings = json!({"permissions": {"deny": deny}, "hooks": {"PreToolUse": hooks, "Stop": [{"hooks": inline}]}});
    write(".claude/settings.json", settings.to_string().as_bytes())?;
    write("AGENTS.md", format!("# Contract\n\nVersion {}.\n", version(b)).as_bytes())?;
    write(if b { "GEMINI.md" } else { "CLAUDE.md" }, b"@AGENTS.md\n")?;
    write(&path_300("CLAUDE.md"), b"This folder keeps the generated import tables. Change the generator, never a table by hand, and run the import check after it.\n")?;
    if !b {
        write("docs/tasks/active/TASK-001.md", b"---\ntitle: A task without a status\n---\n")?;
    }
    Ok(())
}

/// The two folders of `write_two_folders` as a comparison reads them. They are written to a temp
/// folder, scanned and removed; the digests name folders that are the same on every machine.
pub fn compare_sides() -> (Side, Side) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("hv-two-folders-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (a, b) = write_two_folders(&dir).expect("write the two folders");
    let side = |p: &Path| {
        let mut s = Side::scan(p);
        if let Side::Ready(d) = &mut s {
            d.root = format!("/home/user/projects/{}", d.name);
        }
        s
    };
    let out = (side(&a), side(&b));
    let _ = std::fs::remove_dir_all(&dir);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::{diff, Domain, State};
    use crate::model::NodeKind;
    use crate::view::plan;

    fn chars(s: &str) -> usize {
        s.chars().count()
    }

    fn japanese(s: &str) -> bool {
        s.chars().any(|c| ('\u{4e00}'..'\u{9fff}').contains(&c))
    }

    #[test]
    fn the_long_texts_have_the_length_they_say() {
        assert_eq!(chars(&name_80("seat")), 80);
        assert_eq!(chars(&name_80(&"x".repeat(200))), 80);
        for file in ["CLAUDE.md", "app"] {
            let p = path_300(file);
            assert_eq!(chars(&p), 300);
            assert!(p.ends_with(&format!("/{file}")) && !p.contains("//"), "{p}");
        }
    }

    #[test]
    fn the_graph_has_200_nodes_of_every_kind_and_600_edges_between_them() {
        let s = snapshot();
        let g = &s.model;
        assert_eq!((g.nodes.len(), g.edges.len()), (NODES, EDGES));
        assert_eq!((NODES, EDGES), (200, 600));
        let kinds: BTreeSet<&NodeKind> = g.nodes.iter().map(|n| &n.kind).collect();
        assert_eq!(kinds.len(), 13, "{kinds:?}");
        assert_eq!(g.nodes.iter().filter(|n| n.kind == NodeKind::Task).count(), 100);
        let ids: BTreeSet<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
        assert!(g.edges.iter().all(|e| ids.contains(e.from.as_str()) && ids.contains(e.to.as_str())), "an edge dangles");
        assert!(g.nodes.iter().any(|n| chars(&n.label) == 80) && g.nodes.iter().any(|n| japanese(&n.label)));
        assert!(g.nodes.iter().any(|n| n.file.as_deref().is_some_and(|f| chars(f) == 300)));
        assert!(g.nodes.iter().any(|n| n.disabled));
        assert_eq!(s.graph_json, snapshot().graph_json, "two builds differ");
    }

    #[test]
    fn the_assessment_has_60_findings_about_nodes_that_are_there() {
        let s = snapshot();
        let f = s.assessment["findings"].as_array().unwrap();
        assert_eq!(f.len(), 60);
        let keys: BTreeSet<&str> = f.iter().map(|x| x["key"].as_str().unwrap()).collect();
        assert_eq!(keys.len(), 60, "a finding is there twice");
        assert!(f.iter().all(|x| s.model.node(x["node"].as_str().unwrap()).is_some()));
        for sev in ["high", "medium", "low"] {
            assert!(s.assessment["counts"][sev].as_u64().unwrap() > 0, "no {sev} finding");
        }
        assert!(s.assessment["scores"]["overall"].as_u64().unwrap() < 100);
        assert_eq!(s.assessment["root"], ROOT);
        assert_eq!(*s.assessment, assessment(), "two builds differ");
    }

    #[test]
    fn the_plan_has_100_tasks_linked_to_the_graph() {
        let s = snapshot();
        let p = crate::preview::from_bytes(plan::FILE, plan_markdown().into_bytes());
        let parts = plan::Parts { plan: &p, graph: &s.model, assessment: &s.assessment, prefs: &Default::default(), homes: &Arc::default, read: &|f| crate::preview::Preview::Missing(f.into()) };
        let v = plan::from_parts(&parts, &plan::State::default());
        assert_eq!(v.tasks.len(), 100);
        assert!(v.tasks.iter().all(|t| !t.node.is_empty()), "a row without its task file");
        assert_eq!(v.tasks.iter().filter(|t| t.drift).count(), 5);
        assert_eq!(v.counts.len(), plan::STATES.len());
        assert!(v.tasks.iter().any(|t| japanese(&t.title)) && v.tasks.iter().any(|t| chars(&t.owner) == 80));
        assert_eq!(v.board.len(), 5);
    }

    #[test]
    fn the_reference_has_47_tools_and_30_models_of_four_vendors() {
        let r = reference();
        let vendors = r["vendors"].as_object().unwrap();
        let shipped = crate::agentedit::seed_value().unwrap();
        assert!(vendors.keys().eq(shipped["vendors"].as_object().unwrap().keys()), "not the shipped vendors");
        let all = |list: &str, key: &str| -> Vec<String> {
            vendors.values().flat_map(|v| v[list].as_array().unwrap()).map(|x| x[key].as_str().unwrap().to_string()).collect()
        };
        let models = all("models", "id");
        assert_eq!((models.len(), models.iter().collect::<BTreeSet<_>>().len()), (30, 30));
        assert_eq!(all("tools", "name").iter().collect::<BTreeSet<_>>().len(), 47);
        assert_eq!(vendors["claude-code"]["tools"].as_array().unwrap().len(), 47);
        for texts in [all("tools", "name"), all("models", "label")] {
            assert!(texts.iter().any(|t| chars(t) == 80) && texts.iter().any(|t| japanese(t)));
        }
        assert_eq!(r, reference());
    }

    #[test]
    fn the_skill_plan_has_130_files_and_73_local_changes() {
        let p = skill_plan();
        assert_eq!((p.files.len(), p.local_changes(), p.writes().count()), (130, 73, 47));
        assert_eq!(p.files.iter().map(|f| &f.rel).collect::<BTreeSet<_>>().len(), 130);
        assert!(p.files.iter().any(|f| chars(&f.rel) == 300) && p.files.iter().any(|f| japanese(&f.rel)));
        assert!(p.files.iter().any(|f| f.rel.split(['/', '.']).any(|c| chars(c) == 80)));
        for c in [Change::Add, Change::Replace, Change::Same] {
            assert!(p.files.iter().any(|f| f.change == c), "no {c:?}");
        }
        assert_eq!(p, skill_plan());
    }

    #[test]
    fn the_activity_has_40_sessions_with_agents_of_the_graph() {
        let a = activity();
        assert_eq!(a.sessions.len(), 40);
        assert_eq!(a.sessions.iter().map(|s| &s.session_id).collect::<BTreeSet<_>>().len(), 40);
        assert!(a.sessions.windows(2).all(|w| w[0].last_seen > w[1].last_seen), "not newest first");
        assert_eq!(a.sessions.iter().filter(|s| s.live).count(), 1);
        assert!(a.sessions.iter().all(|s| s.started <= s.last_seen && s.last_seen <= Some(a.now)));
        let g = Graph::from_value(&graph());
        let runs: Vec<_> = a.sessions.iter().flat_map(|s| &s.agents).collect();
        assert!(runs.len() > 100 && runs.iter().all(|r| crate::activity::seat_of(r, &g).is_some()));
        assert!(runs.iter().all(|r| r.started <= r.ended.or(r.last_seen) && r.last_seen <= Some(a.now)), "an agent in the future");
        assert_eq!(a.verdicts.len(), 120);
        assert!(a.verdicts.windows(2).all(|w| w[0].at < w[1].at), "not newest last");
        assert_eq!(a, activity());
    }

    #[test]
    fn the_two_folders_differ_in_every_domain_and_show_every_state() {
        let (a, b) = compare_sides();
        let c = diff(&a, &b);
        for d in Domain::ALL {
            assert!(c.summary.domains.get(&d).is_some_and(|n| n.differences() > 0), "{} does not differ", d.as_str());
        }
        for s in State::ALL {
            assert!(c.rows.iter().any(|r| r.state == s), "no row is {}", s.as_str());
        }
        assert!(c.rows.len() > 500, "{} rows", c.rows.len());
        assert!(c.rows.iter().any(|r| chars(&r.label[0]) == 80) && c.rows.iter().any(|r| japanese(&r.label[0])));
        assert!(c.rows.iter().any(|r| chars(&r.label[0]) == 300), "the path of 300 characters was not scanned");
        for s in [&a, &b] {
            let d = s.digest().unwrap();
            assert!(d.root.starts_with("/home/user/projects/billing-api"), "{}", d.root);
            assert!(d.objects.len() > 180, "{} objects", d.objects.len());
        }
        assert_eq!((a, b), compare_sides(), "two builds differ");
    }
}
