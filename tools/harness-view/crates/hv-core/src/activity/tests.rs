//! The acceptance tests of slice C3 (IMPLEMENTATION.md section 10), against transcripts written
//! into a sandboxed `$CLAUDE_CONFIG_DIR`.

use super::store::{cache_file, ActivityStore};
use super::tracker::{self, set_enabled, Tracker, TrackerOptions};
use super::*;
use crate::testkit::Sandbox;
use serde_json::json;

const MARKERS: [&str; 6] = ["PROMPT-MARKER", "REPLY-MARKER", "DESC-MARKER", "TASKPROMPT-MARKER", "CMD-MARKER", "RESULT-MARKER"];

struct World {
    sb: Sandbox,
    root: PathBuf,
    transcript: PathBuf,
    model: String,
}

fn line(v: serde_json::Value) -> String {
    format!("{v}\n")
}

impl World {
    fn new() -> World {
        let sb = Sandbox::new();
        let root = sb.dir.join("repo");
        std::fs::create_dir_all(root.join(".claude/state")).unwrap();
        let slug = crate::paths::encode_project_dir(&root.to_string_lossy());
        let transcript = sb.claude.join("projects").join(&slug).join("s1.jsonl");
        std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        let model = crate::usage::prices()[0].id.clone();
        // Another repository whose folder name starts like this one's: excluded by its cwd.
        let other = sb.claude.join("projects").join(format!("{slug}-other")).join("s9.jsonl");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, line(json!({"type": "user", "cwd": sb.dir.join("elsewhere").to_string_lossy(), "timestamp": "2026-12-22T04:00:00Z"}))).unwrap();
        World { sb, root, transcript, model }
    }

    fn cwd(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    fn opening(&self) -> String {
        let m = &self.model;
        let cwd = self.cwd();
        [
            line(json!({"type": "user", "cwd": cwd, "timestamp": "2026-12-22T04:00:00Z", "message": {"content": "PROMPT-MARKER"}})),
            line(json!({"type": "assistant", "cwd": cwd, "timestamp": "2026-12-22T04:00:05Z", "message": {"id": "m1", "model": m,
                "usage": {"input_tokens": 100, "output_tokens": 10, "cache_read_input_tokens": 1000},
                "content": [{"type": "text", "text": "REPLY-MARKER"},
                    {"type": "tool_use", "id": "tu1", "name": "Agent", "input": {"subagent_type": "reviewer", "description": "DESC-MARKER", "prompt": "TASKPROMPT-MARKER"}}]}})),
            // The same reply continued on a second line: its tokens count once.
            line(json!({"type": "assistant", "cwd": cwd, "timestamp": "2026-12-22T04:00:06Z", "message": {"id": "m1", "model": m,
                "usage": {"input_tokens": 100, "output_tokens": 10, "cache_read_input_tokens": 1000},
                "content": [{"type": "tool_use", "id": "tu2", "name": "Bash", "input": {"command": "CMD-MARKER"}}]}})),
            line(json!({"type": "user", "cwd": cwd, "timestamp": "2026-12-22T04:01:00Z", "toolUseResult": {"agentId": "a1", "status": "completed"},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "tu1", "content": "RESULT-MARKER"}]}})),
            line(json!({"type": "a-record-type-from-the-future", "cwd": cwd})),
            "not json at all\n".to_string(),
        ]
        .concat()
    }

    fn write_agent(&self) {
        let p = self.transcript.with_extension("").join("subagents").join("agent-a1.jsonl");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            line(json!({"type": "assistant", "timestamp": "2026-12-22T04:00:30Z", "message": {"id": "r1", "model": self.model,
                "usage": {"input_tokens": 7, "output_tokens": 3},
                "content": [{"type": "tool_use", "id": "x", "name": "Read", "input": {"file_path": "CMD-MARKER"}}]}})),
        )
        .unwrap();
    }

    fn tick(&self, store: &mut ActivityStore) -> Option<Snapshot> {
        tracker::tick(store, &self.root)
    }
}

fn under(paths: &[PathBuf], dir: &Path) -> Vec<PathBuf> {
    paths.iter().filter(|p| p.starts_with(dir)).cloned().collect()
}

#[test]
fn with_activity_off_no_file_under_the_claude_folder_is_opened() {
    let w = World::new();
    std::fs::write(&w.transcript, w.opening()).unwrap();
    std::fs::create_dir_all(w.sb.claude.join("sessions")).unwrap();
    std::fs::write(w.sb.claude.join("sessions/1.json"), json!({"sessionId": "s1", "cwd": w.cwd()}).to_string()).unwrap();
    fs::take_touched();

    assert!(Tracker::start(TrackerOptions { root: w.root.clone() }, |_| {}).is_none(), "off by default: no tracker");
    let mut store = ActivityStore::load(&w.root);
    assert_eq!(w.tick(&mut store), None);
    assert_eq!(under(&fs::take_touched(), &w.sb.claude), Vec::<PathBuf>::new());

    // The recording sees reads when there are some: on, the transcript is opened.
    set_enabled(&w.root, true).unwrap();
    assert!(w.tick(&mut store).is_some());
    assert!(under(&fs::take_touched(), &w.sb.claude).contains(&w.transcript));
}

#[test]
fn transcripts_are_tailed_across_appends_truncation_and_replacement() {
    let w = World::new();
    set_enabled(&w.root, true).unwrap();
    let mut text = w.opening();
    text.push_str("{\"type\": \"user\", \"cwd\": \"half a line");
    std::fs::write(&w.transcript, &text).unwrap();
    w.write_agent();
    let mut store = ActivityStore::load(&w.root);
    let snap = w.tick(&mut store).unwrap();
    assert_eq!(snap.sessions.len(), 1, "the other repository's session is not shown");
    let s = &snap.sessions[0];
    assert_eq!(s.usage[&w.model].output, 10, "one reply on two lines counts once");
    assert_eq!(s.tools.get("Agent"), Some(&1));
    assert_eq!(s.tools.get("Bash"), Some(&1));
    assert_eq!((s.unknown_lines, s.bad_lines), (1, 1), "the half line waits for its newline");
    let a = &s.agents[0];
    assert_eq!((a.id.as_str(), a.agent_type.as_deref(), a.status), ("a1", Some("reviewer"), RunStatus::Done));
    assert_eq!(a.usage[&w.model].input, 7, "the agent's own transcript is read");
    assert_eq!(a.tools.get("Read"), Some(&1));

    // Append: the half line completes, a new reply arrives.
    text.push_str("\"}\n");
    text.push_str(&line(json!({"type": "assistant", "cwd": w.cwd(), "timestamp": "2026-12-22T04:02:00Z", "message": {"id": "m2", "model": w.model, "usage": {"output_tokens": 5}}})));
    std::fs::write(&w.transcript, &text).unwrap();
    let s = w.tick(&mut store).unwrap().sessions.remove(0);
    assert_eq!(s.usage[&w.model].output, 15);
    assert_eq!(s.bad_lines, 1, "the completed line parsed");

    // Truncated to its opening: counted again from the start, not added twice.
    std::fs::write(&w.transcript, w.opening()).unwrap();
    let s = w.tick(&mut store).unwrap().sessions.remove(0);
    assert_eq!(s.usage[&w.model].output, 10);

    // Replaced by a file with another head: read from the start.
    let replaced = line(json!({"type": "assistant", "cwd": w.cwd(), "timestamp": "2026-12-22T05:00:00Z", "message": {"id": "z", "model": w.model, "usage": {"output_tokens": 1}}}));
    std::fs::write(&w.transcript, format!("{replaced}{}", w.opening())).unwrap();
    let s = w.tick(&mut store).unwrap().sessions.remove(0);
    assert_eq!(s.usage[&w.model].output, 11);
}

#[test]
fn the_cache_never_holds_prompt_text_and_text_is_read_only_on_request() {
    let w = World::new();
    set_enabled(&w.root, true).unwrap();
    std::fs::write(&w.transcript, w.opening()).unwrap();
    w.write_agent();
    let mut store = ActivityStore::load(&w.root);
    let snap = w.tick(&mut store).unwrap();
    store.save(&w.root);
    let cache = std::fs::read_to_string(cache_file(&w.root)).unwrap();
    assert!(cache.contains("reviewer"), "the cache was written");
    for m in MARKERS {
        assert!(!cache.contains(m), "{m} reached the cache");
    }
    let task = snap.sessions[0].agents[0].task.clone().unwrap();
    assert_eq!(lines::read_text(&task, false), None, "the text switch is off");
    let text = lines::read_text(&task, true).unwrap();
    assert!(text.contains("DESC-MARKER") && text.contains("TASKPROMPT-MARKER"));
    // A long task is shown to its end.
    let long = format!("{}THE-END", "word ".repeat(2000));
    std::fs::write(&w.transcript, w.opening().replace("TASKPROMPT-MARKER", &long)).unwrap();
    let mut store = ActivityStore::default();
    let task = w.tick(&mut store).unwrap().sessions[0].agents[0].task.clone().unwrap();
    assert!(lines::read_text(&task, true).unwrap().ends_with(&long));
}

#[test]
fn turning_activity_off_deletes_the_cache_and_stops_reading() {
    let w = World::new();
    set_enabled(&w.root, true).unwrap();
    std::fs::write(&w.transcript, w.opening()).unwrap();
    let mut store = ActivityStore::load(&w.root);
    w.tick(&mut store).unwrap();
    store.save(&w.root);
    assert!(cache_file(&w.root).is_file());
    set_enabled(&w.root, false).unwrap();
    assert!(!cache_file(&w.root).exists());
    fs::take_touched();
    assert_eq!(w.tick(&mut store), None);
    assert_eq!(under(&fs::take_touched(), &w.sb.claude), Vec::<PathBuf>::new());
}

#[test]
fn hook_verdicts_and_the_ledger_are_read_from_the_repository() {
    let w = World::new();
    set_enabled(&w.root, true).unwrap();
    std::fs::write(
        hooklog::path(&w.root),
        [
            line(json!({"ts": "2026-12-22T04:00:00Z", "hook": "guard-destructive", "event": "PreToolUse", "decision": "block", "reason": "CMD-MARKER"})),
            line(json!({"ts": "2026-12-22T04:00:01Z", "hook": "protect-secrets", "event": "PreToolUse", "decision": "allow"})),
        ]
        .concat(),
    )
    .unwrap();
    std::fs::write(state::ledger_path(&w.root), line(json!({"ts": "2026-12-22T04:00:02Z", "task": "T1"}))).unwrap();
    let mut store = ActivityStore::load(&w.root);
    let snap = w.tick(&mut store).unwrap();
    assert!(snap.has_hook_log);
    assert_eq!(snap.verdicts.iter().map(|v| v.decision.as_str()).collect::<Vec<_>>(), ["block", "allow"]);
    assert_eq!(snap.ledger.entries, 1);
    store.save(&w.root);
    assert!(!std::fs::read_to_string(cache_file(&w.root)).unwrap().contains("CMD-MARKER"));
}

#[test]
fn the_activity_setting_turns_the_hook_log_switch_on_and_off() {
    let w = World::new();
    let switch = hooklog::switch_path(&w.root);
    set_enabled(&w.root, true).unwrap();
    assert!(!switch.exists(), "no .claude/hooks/: nothing reads a switch, so none is written");
    std::fs::create_dir_all(w.root.join(".claude/hooks")).unwrap();
    set_enabled(&w.root, true).unwrap();
    assert!(switch.is_file(), "on: the hooks log");
    std::fs::write(hooklog::path(&w.root), "{}\n").unwrap();
    set_enabled(&w.root, false).unwrap();
    assert!(!switch.exists(), "off: the hooks stop logging");
    assert!(hooklog::path(&w.root).is_file(), "the log the hooks wrote is theirs to keep");
    set_enabled(&w.root, false).unwrap();
}

#[test]
fn an_unpriced_model_costs_unknown() {
    let w = World::new();
    set_enabled(&w.root, true).unwrap();
    let text = w.opening().replace(&w.model, "claude-not-in-the-pricing-file");
    std::fs::write(&w.transcript, text).unwrap();
    let mut store = ActivityStore::load(&w.root);
    let s = w.tick(&mut store).unwrap().sessions.remove(0);
    assert!(!s.usage.is_empty());
    assert_eq!(crate::costs::session(&s), None);
}
