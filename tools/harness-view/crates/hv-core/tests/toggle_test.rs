use hv_core::{scan, toggle};
use std::fs;
use std::path::{Path, PathBuf};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests").join("fixture")
}

/// Copy the fixture into a unique temp dir so tests never mutate the source.
fn temp_copy(tag: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("harness-view-test-{tag}-{}", std::process::id()));
    if dst.exists() {
        fs::remove_dir_all(&dst).unwrap();
    }
    copy_dir(&fixture(), &dst);
    dst
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        let t = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t);
        } else {
            fs::copy(&p, &t).unwrap();
        }
    }
}

#[test]
fn toggle_rule_round_trip() {
    let root = temp_copy("rule");
    toggle::toggle(&root, "rule", "testing", false, "test run", false, "").unwrap();
    assert!(!root.join(".claude/rules/testing.md").exists());
    assert!(root.join(".claude/disabled/rules/testing.md").exists());
    let g = scan::scan(&root);
    let node = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "rule:testing")
        .expect("disabled rule still appears as a node");
    assert_eq!(node["disabled"], true);
    // a quarantined rule gates nothing
    assert!(!g["edges"].as_array().unwrap().iter().any(|e| {
        e["from"] == "rule:testing" && e["type"] == "gates"
    }));
    toggle::toggle(&root, "rule", "testing", true, "", false, "").unwrap();
    assert!(root.join(".claude/rules/testing.md").exists());
    assert!(!root.join(".claude/disabled/rules/testing.md").exists());
    let disabled: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".claude/disabled.json")).unwrap())
            .unwrap();
    assert_eq!(disabled["disabled"].as_array().unwrap().len(), 0);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn toggle_command_round_trip() {
    let root = temp_copy("cmd");
    toggle::toggle(&root, "command", "deploy", false, "manual deploys only", false, "").unwrap();
    assert!(!root.join(".claude/commands/deploy.md").exists());
    assert!(root.join(".claude/disabled/commands/deploy.md").exists());
    let g = scan::scan(&root);
    // a quarantined command is not user-invokable, but its wiring stays visible
    assert!(!g["edges"].as_array().unwrap().iter().any(|e| {
        e["to"] == "cmd:deploy" && e["type"] == "invokes"
    }));
    toggle::toggle(&root, "command", "deploy", true, "", false, "").unwrap();
    assert!(root.join(".claude/commands/deploy.md").exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn toggle_hook_restores_settings_byte_exactly() {
    let root = temp_copy("hook");
    // canonical baseline first, so the round trip is byte-comparable
    toggle::canonicalize_settings(&root).unwrap();
    let before = fs::read_to_string(root.join(".claude/settings.json")).unwrap();
    // the fixture is hand-ordered: permissions before hooks, type before
    // command - canonicalization must PRESERVE that order, not sort it
    let perm_at = before.find("\"permissions\"").unwrap();
    let hooks_at = before.find("\"hooks\"").unwrap();
    assert!(perm_at < hooks_at, "settings.json key order must be preserved");

    // graph-stale is the FIRST of two hooks in its matcher group; restoring it
    // must put it back at position 0, not append it. Its own object is
    // key-sorted in the fixture because disabled.json is written with sorted
    // keys (same as harness-toggle.py), so that is the form that comes back.
    toggle::toggle(&root, "hook", "graph-stale", false, "noisy during refactor", false, "").unwrap();
    assert!(!root.join(".claude/hooks/graph-stale.sh").exists());
    assert!(root.join(".claude/disabled/hooks/graph-stale.sh").exists());
    let mid = fs::read_to_string(root.join(".claude/settings.json")).unwrap();
    assert!(!mid.contains("graph-stale"), "registration must be stripped");
    assert!(mid.contains("specs-reminder"), "other hooks in the group must survive");

    // the record carries the Python-compatible coordinates
    let disabled: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".claude/disabled.json")).unwrap())
            .unwrap();
    let reg = &disabled["disabled"][0]["registration"][0];
    assert_eq!(reg["group_index"], 0);
    assert_eq!(reg["hook_index"], 0);
    assert!(reg.get("index").is_none(), "legacy `index` key must not be written");

    toggle::toggle(&root, "hook", "graph-stale", true, "", false, "").unwrap();
    assert!(root.join(".claude/hooks/graph-stale.sh").exists());
    let after = fs::read_to_string(root.join(".claude/settings.json")).unwrap();
    assert_eq!(before, after, "enable must restore settings.json byte-exactly");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn hard_protected_items_refuse() {
    let root = temp_copy("hard");
    // every HARD item refuses with 403, whether or not its file exists in the
    // fixture (missing files must still refuse on the safety tier first)
    for (kind, name) in [
        ("hook", "protect-secrets"),
        ("hook", "guard-agent-spawn"),
        ("rule", "security-privacy"),
        ("rule", "agent-guardrails"),
        ("command", "review-changes"),
        ("command", "spec-lock"),
        // the seats the harness is built around are HARD too: only the
        // orchestrator spawns, and the review seats are the code-review gate
        ("agent", "orchestrator"),
        ("agent", "code-reviewer"),
        ("agent", "checker"),
    ] {
        let e = toggle::toggle(&root, kind, name, false, "", false, "").unwrap_err();
        assert_eq!(e.code, 403, "{kind}/{name} must refuse with 403");
        // a near miss is not the phrase: no trimming, no case folding
        for wrong in [
            format!("Disable {name}"),
            format!("disable {name} "),
            format!(" disable {name}"),
            "disable".to_string(),
            format!("disable {name}\n"),
        ] {
            let e = toggle::toggle(&root, kind, name, false, "", true, &wrong).unwrap_err();
            assert_eq!(e.code, 403, "{kind}/{name} accepted `{wrong}` as the phrase");
        }
    }
    assert!(root.join(".claude/hooks/protect-secrets.sh").exists());
    assert!(root.join(".claude/rules/agent-guardrails.md").exists());
    fs::remove_dir_all(&root).unwrap();
}

/// The phrase is the whole gate: with it, a HARD item moves like any other.
/// It still has to clear the SOFT tier as well where one applies, which is what
/// makes a HARD agent need both flags rather than either.
#[test]
fn the_exact_phrase_disables_a_hard_item() {
    let root = temp_copy("hardphrase");
    toggle::toggle(&root, "command", "review-changes", false, "rescoped",
                   false, "disable review-changes")
        .expect("the exact phrase must be accepted");
    assert!(root.join(".claude/disabled/commands/review-changes.md").exists());
    assert!(!root.join(".claude/commands/review-changes.md").exists());
    // re-enabling never needs a phrase: restoring a control is not the risk
    toggle::toggle(&root, "command", "review-changes", true, "", false, "").unwrap();
    assert!(root.join(".claude/commands/review-changes.md").exists());
    fs::remove_dir_all(&root).unwrap();
}

/// A roster seat parks and comes back like anything else. Every seat is at
/// least SOFT, because the orchestrator's routing table still names it.
#[test]
fn an_agent_seat_parks_and_returns() {
    let root = temp_copy("agenttoggle");
    let e = toggle::toggle(&root, "agent", "app-dev", false, "", false, "").unwrap_err();
    assert_eq!(e.code, 409, "every seat is at least SOFT");
    toggle::toggle(&root, "agent", "app-dev", false, "on hold", true, "").unwrap();
    assert!(root.join(".claude/disabled/agents/app-dev.md").exists());
    assert!(!root.join(".claude/agents/app-dev.md").exists());

    let led: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".claude/disabled.json")).unwrap())
            .unwrap();
    let e0 = &led["disabled"][0];
    assert_eq!(e0["kind"], "agent");
    assert_eq!(e0["name"], "app-dev");
    assert_eq!(e0["from"], ".claude/agents/app-dev.md");
    assert_eq!(e0["reason"], "on hold");

    toggle::toggle(&root, "agent", "app-dev", true, "", false, "").unwrap();
    assert!(root.join(".claude/agents/app-dev.md").exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn soft_protected_items_need_confirmation() {
    let root = temp_copy("soft");
    // stage a SOFT hook in the fixture
    fs::write(root.join(".claude/hooks/check-commit-msg.sh"), "#!/bin/sh\nexit 0\n").unwrap();
    let e = toggle::toggle(&root, "hook", "check-commit-msg", false, "", false, "").unwrap_err();
    assert_eq!(e.code, 409, "SOFT item must refuse without confirmation");
    assert!(root.join(".claude/hooks/check-commit-msg.sh").exists());
    toggle::toggle(&root, "hook", "check-commit-msg", false, "", true, "")
        .expect("SOFT item must proceed with confirm_soft");
    assert!(root.join(".claude/disabled/hooks/check-commit-msg.sh").exists());
    fs::remove_dir_all(&root).unwrap();
}

/// harness-toggle.py casefolds names. So does this: `Protect-Secrets` is the same hook on Windows
/// and macOS, and spelling it so must not get round the phrase, nor leave its registration behind.
#[test]
fn a_name_in_another_case_meets_the_same_gate() {
    let root = temp_copy("case");
    for (kind, name) in [("hook", "Protect-Secrets"), ("agent", "ORCHESTRATOR")] {
        let e = toggle::toggle(&root, kind, name, false, "", true, "").unwrap_err();
        assert_eq!(e.code, 403, "{kind}/{name}: {}", e.msg);
    }
    let e = toggle::toggle(&root, "hook", "Check-Commit-Msg", false, "", false, "").unwrap_err();
    assert_eq!(e.code, 409, "{}", e.msg);

    let settings = root.join(".claude/settings.json");
    let before = fs::read_to_string(&settings).unwrap();
    assert!(before.contains("hooks/graph-stale."));
    fs::rename(root.join(".claude/hooks/graph-stale.sh"), root.join(".claude/hooks/moved")).unwrap();
    fs::rename(root.join(".claude/hooks/moved"), root.join(".claude/hooks/Graph-Stale.sh")).unwrap();
    toggle::toggle(&root, "hook", "Graph-Stale", false, "", false, "").unwrap();
    assert!(!fs::read_to_string(&settings).unwrap().contains("hooks/graph-stale."), "the parked hook is still registered");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn error_paths() {
    let root = temp_copy("err");
    // enable of something never disabled
    let e = toggle::toggle(&root, "rule", "testing", true, "", false, "").unwrap_err();
    assert_eq!(e.code, 404);
    // unknown name
    let e = toggle::toggle(&root, "rule", "no-such-rule", false, "", false, "").unwrap_err();
    assert_eq!(e.code, 404);
    // double disable
    toggle::toggle(&root, "rule", "testing", false, "", false, "").unwrap();
    fs::write(root.join(".claude/rules/testing.md"), "resurrected\n").unwrap();
    let e = toggle::toggle(&root, "rule", "testing", false, "", false, "").unwrap_err();
    assert_eq!(e.code, 409);
    // bad names and kinds
    assert_eq!(toggle::toggle(&root, "rule", "../escape", false, "", false, "").unwrap_err().code, 400);
    assert_eq!(toggle::toggle(&root, "widget", "x", false, "", false, "").unwrap_err().code, 400);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn enable_falls_back_to_filesystem_state() {
    let root = temp_copy("fallback");
    // quarantine a rule by hand, with no disabled.json record
    let q = root.join(".claude/disabled/rules");
    fs::create_dir_all(&q).unwrap();
    fs::rename(root.join(".claude/rules/testing.md"), q.join("testing.md")).unwrap();
    toggle::toggle(&root, "rule", "testing", true, "", false, "")
        .expect("enable must work from filesystem state alone");
    assert!(root.join(".claude/rules/testing.md").exists());
    fs::remove_dir_all(&root).unwrap();
}

// ---------------------------------------------------------------------------
// Interrupted and concurrent mutations (journal.rs)
// ---------------------------------------------------------------------------

use hv_core::{agentedit, journal};
use std::collections::BTreeMap;

/// Every file under .claude/ except .claude/state/ (where the journal and the
/// lock live), as repo-relative path -> bytes.
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if rel == ".claude/state" {
                continue;
            }
            if p.is_dir() {
                walk(&p, root, out);
            } else {
                out.insert(rel, fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&root.join(".claude"), root, &mut out);
    out
}

/// A hook with two files and a registration: the longest toggle there is -
/// settings.json, two moves, disabled.json - so every step has a test.
fn hook_repo(tag: &str) -> PathBuf {
    let root = temp_copy(tag);
    fs::write(root.join(".claude/hooks/graph-stale.ps1"), "# ps1 flavour\n").unwrap();
    toggle::canonicalize_settings(&root).unwrap();
    root
}

const DISABLE_STEPS: usize = 4; // settings.json, two moves, disabled.json

#[test]
fn a_disable_interrupted_at_any_step_is_rolled_back_on_the_next_run() {
    for k in 1..=DISABLE_STEPS {
        let root = hook_repo(&format!("int-dis-{k}"));
        let before = snapshot(&root);
        journal::inject_interruption_after(Some(k));
        let e = toggle::toggle(&root, "hook", "graph-stale", false, "r", false, "").unwrap_err();
        journal::inject_interruption_after(None);
        assert!(e.msg.contains("interrupted"), "step {k}: {}", e.msg);
        assert!(root.join(journal::JOURNAL).exists(), "step {k}: no journal was left behind");
        assert_ne!(snapshot(&root), before, "step {k}: the interruption changed nothing");

        // the next run - here the start-up recovery serve performs
        let done = journal::recover(&root).unwrap();
        assert!(done.is_some(), "step {k}: recovery did nothing");
        assert_eq!(snapshot(&root), before, "step {k}: not restored to the state before the toggle");
        assert!(!root.join(journal::JOURNAL).exists(), "step {k}: journal survived recovery");
        // and the harness is usable again: the same toggle now goes through
        toggle::toggle(&root, "hook", "graph-stale", false, "r", false, "").unwrap();
        assert!(root.join(".claude/disabled/hooks/graph-stale.ps1").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn an_enable_interrupted_at_any_step_is_rolled_back_by_the_next_toggle() {
    for k in 1..=DISABLE_STEPS {
        let root = hook_repo(&format!("int-en-{k}"));
        toggle::toggle(&root, "hook", "graph-stale", false, "r", false, "").unwrap();
        let before = snapshot(&root);
        journal::inject_interruption_after(Some(k));
        let e = toggle::toggle(&root, "hook", "graph-stale", true, "", false, "").unwrap_err();
        journal::inject_interruption_after(None);
        assert!(e.msg.contains("interrupted"), "step {k}: {}", e.msg);
        // No explicit recovery: the next mutation recovers before it starts.
        // Re-run the enable, then compare against a clean enable of a fresh copy.
        toggle::toggle(&root, "hook", "graph-stale", true, "", false, "").unwrap();
        let clean = hook_repo(&format!("int-en-clean-{k}"));
        toggle::toggle(&clean, "hook", "graph-stale", false, "r", false, "").unwrap();
        assert_eq!(snapshot(&clean), before, "step {k}: fixture drifted");
        toggle::toggle(&clean, "hook", "graph-stale", true, "", false, "").unwrap();
        assert_eq!(snapshot(&root), snapshot(&clean), "step {k}: the repeated enable differs");
        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(&clean).unwrap();
    }
}

#[test]
fn an_interrupted_agent_edit_is_rolled_back() {
    let root = temp_copy("int-agent");
    let before = snapshot(&root);
    journal::inject_interruption_after(Some(1));
    let body = serde_json::json!({ "model": "haiku" });
    let e = agentedit::write_agent(&root, "app-dev", &body).unwrap_err();
    journal::inject_interruption_after(None);
    assert!(e.contains("interrupted"), "{e}");
    assert_ne!(snapshot(&root), before, "the edit was never written");
    journal::recover(&root).unwrap();
    assert_eq!(snapshot(&root), before, "the agent file was not restored");
    fs::remove_dir_all(&root).unwrap();
}

/// A journal is repository data, so a crafted one must not become a way to
/// write outside .claude/.
#[test]
fn a_journal_naming_a_path_outside_claude_is_refused_and_kept() {
    let root = temp_copy("int-bad");
    fs::create_dir_all(root.join(".claude/state")).unwrap();
    let bad = serde_json::json!({
        "version": 1, "op": "disable", "item": "x",
        "originals": { "../outside.txt": "owned" }, "moves": []
    });
    fs::write(root.join(journal::JOURNAL), bad.to_string()).unwrap();
    let e = journal::recover(&root).unwrap_err();
    assert!(e.contains("not a path under .claude/"), "{e}");
    assert!(root.join(journal::JOURNAL).exists(), "a refused journal must be kept for a human");
    assert!(!root.parent().unwrap().join("outside.txt").exists());
    // and while it is there, nothing else mutates the harness on a guess
    assert!(toggle::toggle(&root, "rule", "testing", false, "", false, "").is_err());
    fs::remove_dir_all(&root).unwrap();
}

/// Sixteen toggles at once, each on its own rule. Each one reads disabled.json,
/// adds its entry and writes it back; without the lock, two that interleave
/// lose one of the two entries.
#[test]
fn concurrent_toggles_are_serialised() {
    let root = temp_copy("concurrent");
    let n = 16;
    for i in 0..n {
        fs::write(root.join(format!(".claude/rules/r{i}.md")), format!("rule {i}\n")).unwrap();
    }
    let handles: Vec<_> = (0..n)
        .map(|i| {
            let r = root.clone();
            std::thread::spawn(move || {
                toggle::toggle(&r, "rule", &format!("r{i}"), false, "", false, "").map_err(|e| e.msg)
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap().unwrap();
    }
    let d: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".claude/disabled.json")).unwrap()).unwrap();
    let listed = d["disabled"].as_array().unwrap().len();
    assert_eq!(listed, n, "{} of {n} disabled entries survived", listed);
    for i in 0..n {
        assert!(root.join(format!(".claude/disabled/rules/r{i}.md")).exists());
    }
    assert!(!root.join(journal::JOURNAL).exists());
    fs::remove_dir_all(&root).unwrap();
}

fn symlink_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let ok = std::os::unix::fs::symlink(target, link).is_ok();
    #[cfg(windows)]
    let ok = std::os::windows::fs::symlink_dir(target, link).is_ok();
    ok
}

fn plant_journal(root: &Path, doc: &serde_json::Value) {
    fs::create_dir_all(root.join(".claude/state")).unwrap();
    fs::write(root.join(journal::JOURNAL), doc.to_string()).unwrap();
}

/// A `.claude/agents` that is a link to another directory of the repository
/// passes a check against the root, so recovery must check against `.claude/`
/// itself: otherwise a journal rewrites or deletes `docs/<anything>.md`.
#[test]
fn a_journal_cannot_reach_through_a_symlinked_item_directory() {
    for original in [serde_json::json!("owned\n"), serde_json::Value::Null] {
        let root = temp_copy("int-link");
        let elsewhere = root.join("notes");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("victim.md"), "the user's file\n").unwrap();
        fs::remove_dir_all(root.join(".claude/agents")).unwrap();
        if !symlink_dir(&elsewhere, &root.join(".claude/agents")) {
            eprintln!("SKIP: this machine refused to create a directory symlink");
            fs::remove_dir_all(&root).unwrap();
            return;
        }
        plant_journal(&root, &serde_json::json!({
            "version": 1, "op": "agent", "item": "agent/victim",
            "originals": { ".claude/agents/victim.md": original }, "moves": []
        }));
        let e = journal::recover(&root).unwrap_err();
        assert!(e.contains("symlink carries out of .claude/"), "{e}");
        assert_eq!(fs::read_to_string(elsewhere.join("victim.md")).unwrap(), "the user's file\n");
        assert!(root.join(journal::JOURNAL).exists(), "a refused journal must be kept");
        // and a toggle never journals such a path in the first place
        fs::remove_file(root.join(journal::JOURNAL)).unwrap();
        let e = toggle::toggle(&root, "agent", "victim", false, "", true, "").unwrap_err();
        assert_eq!(e.code, 403, "{}", e.msg);
        assert!(elsewhere.join("victim.md").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}

/// Only the files a mutation changes may be named, even inside `.claude/`.
#[test]
fn a_journal_naming_a_file_no_mutation_touches_is_refused() {
    for rel in [".claude/skills/x/SKILL.md", ".claude/state/harness-graph.json", ".claude/rules/sub/a.md", ".claude/hooks/x.py"] {
        let root = temp_copy("int-target");
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "keep me\n").unwrap();
        plant_journal(&root, &serde_json::json!({
            "version": 1, "op": "disable", "item": "x", "originals": { rel: null }, "moves": []
        }));
        let e = journal::recover(&root).unwrap_err();
        assert!(e.contains("no toggle or editor ever changes"), "{rel}: {e}");
        assert!(p.exists(), "{rel} was deleted");
        assert!(root.join(journal::JOURNAL).exists());
        fs::remove_dir_all(&root).unwrap();
    }
}

/// A malformed journal is reported and kept, and changes nothing: no value is
/// read as "absent" (which deletes the file), and no invalid move list is read
/// as an empty one.
#[test]
fn a_malformed_journal_changes_nothing_and_is_kept() {
    use serde_json::json;
    let rule = ".claude/rules/testing.md";
    let bad = [
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: false}, "moves": []}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: 0}, "moves": []}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: {}}, "moves": []}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: []}, "moves": []}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: null}, "moves": {}}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: null}, "moves": [{"from": rule}]}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: null}, "moves": [{"from": rule, "to": 3}]}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: null}, "moves": ["x"]}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: null}}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": [], "moves": []}),
        json!({"version": 1, "op": "disable", "item": "x", "moves": []}),
        json!({"version": 1, "op": "nuke", "item": "x", "originals": {rule: null}, "moves": []}),
        json!({"version": 1, "item": "x", "originals": {rule: null}, "moves": []}),
        json!({"version": 1, "op": "disable", "originals": {rule: null}, "moves": []}),
        json!({"version": 1, "op": "disable", "item": "x", "originals": {rule: null}, "moves": [], "extra": 1}),
        json!([1]),
    ];
    for (i, doc) in bad.iter().enumerate() {
        let root = temp_copy(&format!("int-malformed-{i}"));
        let before = snapshot(&root);
        plant_journal(&root, doc);
        let e = journal::recover(&root).unwrap_err();
        assert!(e.contains("nothing was changed"), "case {i}: {e}");
        assert_eq!(snapshot(&root), before, "case {i}: a malformed journal changed the harness");
        assert!(root.join(journal::JOURNAL).exists(), "case {i}: the journal was removed");
        fs::remove_dir_all(&root).unwrap();
    }
}

/// A move never lands on an existing file: rename would replace it, and the
/// journal records only the moved file, so the one replaced would be gone.
#[test]
fn a_toggle_never_moves_onto_an_existing_file() {
    // disable, with a quarantined copy already there
    let root = temp_copy("occupied-dis");
    fs::create_dir_all(root.join(".claude/disabled/rules")).unwrap();
    fs::write(root.join(".claude/disabled/rules/testing.md"), "an older quarantined copy\n").unwrap();
    let before = snapshot(&root);
    let e = toggle::toggle(&root, "rule", "testing", false, "", false, "").unwrap_err();
    assert_eq!(e.code, 409, "{}", e.msg);
    assert!(e.msg.contains("already exists"), "{}", e.msg);
    assert_eq!(snapshot(&root), before, "a refused disable changed the harness");
    assert!(!root.join(journal::JOURNAL).exists());
    fs::remove_dir_all(&root).unwrap();

    // enable, with the active file recreated since the disable - for a rule and
    // for the second file of a two-file hook
    for (kind, name, active) in [
        ("rule", "testing", ".claude/rules/testing.md"),
        ("hook", "graph-stale", ".claude/hooks/graph-stale.ps1"),
    ] {
        let root = hook_repo(&format!("occupied-en-{kind}"));
        toggle::toggle(&root, kind, name, false, "", false, "").unwrap();
        fs::write(root.join(active), "written by hand after the disable\n").unwrap();
        let before = snapshot(&root);
        let e = toggle::toggle(&root, kind, name, true, "", false, "").unwrap_err();
        assert_eq!(e.code, 409, "{kind}: {}", e.msg);
        assert_eq!(snapshot(&root), before, "{kind}: a refused enable changed the harness");
        assert_eq!(fs::read_to_string(root.join(active)).unwrap(), "written by hand after the disable\n");
        fs::remove_dir_all(&root).unwrap();
    }
}

/// settings.json that is valid JSON but not an object (or not JSON at all) is
/// refused on both sides of a hook toggle: enabling used to panic indexing an
/// array by key, and disabling used to move the hook out while its
/// registration stayed behind.
#[test]
fn a_hook_toggle_refuses_a_settings_file_that_is_not_an_object() {
    for (i, bad) in ["[]", "[1, 2]", "\"text\"", "3", "null", "true", "{ not json"].iter().enumerate() {
        for enable in [false, true] {
            let root = hook_repo(&format!("settings-shape-{i}-{enable}"));
            if enable {
                toggle::toggle(&root, "hook", "graph-stale", false, "r", false, "").unwrap();
            }
            fs::write(root.join(".claude/settings.json"), bad).unwrap();
            let before = snapshot(&root);
            let r = std::panic::catch_unwind(|| {
                toggle::toggle(&root, "hook", "graph-stale", enable, "r", false, "")
            });
            let e = r
                .unwrap_or_else(|_| panic!("settings.json `{bad}` panicked (enable={enable})"))
                .unwrap_err();
            assert_eq!(e.code, 400, "`{bad}` enable={enable}: {}", e.msg);
            assert!(e.msg.contains("settings.json"), "{}", e.msg);
            assert_eq!(snapshot(&root), before, "`{bad}` enable={enable}: the harness changed");
            assert!(!root.join(journal::JOURNAL).exists());
            fs::remove_dir_all(&root).unwrap();
        }
    }
}

fn symlink_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let ok = std::os::unix::fs::symlink(target, link).is_ok();
    #[cfg(windows)]
    let ok = std::os::windows::fs::symlink_file(target, link).is_ok();
    ok
}

/// Replace `rel` with a link to a file elsewhere in the repository holding the
/// same bytes. Returns the target, or None where links cannot be made.
fn link_out(root: &Path, rel: &str) -> Option<PathBuf> {
    let p = root.join(rel);
    let target = root.join("notes").join(p.file_name().unwrap());
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    if p.exists() {
        fs::copy(&p, &target).unwrap();
        fs::remove_file(&p).unwrap();
    } else {
        fs::write(&target, "{\"disabled\": [], \"version\": 1}\n").unwrap();
    }
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    if !symlink_file(&target, &p) {
        return None;
    }
    Some(target)
}

/// Every harness file write refuses a link at the destination rather than
/// writing through it: settings.json, disabled.json, the reference overlay, an
/// agent, an instruction file. The file the link points to is left exactly as
/// it was, and so is the link.
#[test]
fn no_harness_write_goes_through_a_symlink() {
    use serde_json::json;
    type Write = fn(&Path) -> Result<(), String>;
    let cases: [(&str, &str, Write); 6] = [
        ("settings.json, by a hook toggle", ".claude/settings.json", |r| {
            toggle::toggle(r, "hook", "graph-stale", false, "", false, "").map(|_| ()).map_err(|e| e.msg)
        }),
        ("disabled.json, by a rule toggle", ".claude/disabled.json", |r| {
            toggle::toggle(r, "rule", "testing", false, "", false, "").map(|_| ()).map_err(|e| e.msg)
        }),
        ("an agent file, by the agent editor", ".claude/agents/app-dev.md", |r| {
            agentedit::write_agent(r, "app-dev", &json!({ "model": "haiku" })).map(|_| ())
        }),
        ("references.json, by the reference editor", ".claude/state/references.json", |r| {
            agentedit::write_override(r, &json!({ "op": "upsert", "kind": "model", "vendor": "claude-code",
                "entry": { "id": "x-1", "label": "X" } })).map(|_| ())
        }),
        ("CLAUDE.md, by the instruction editor", "CLAUDE.md", |r| {
            hv_core::instruction::write(r, "claude", "", "# rewritten\n").map(|_| ())
        }),
        ("settings.json, by the instruction editor", ".claude/settings.json", |r| {
            hv_core::instruction::write(r, "settings", "", "{}\n").map(|_| ())
        }),
    ];
    for (i, (what, rel, write)) in cases.iter().enumerate() {
        let root = temp_copy(&format!("link-{i}"));
        if *rel == ".claude/state/references.json" {
            fs::create_dir_all(root.join(".claude/state")).unwrap();
            fs::write(root.join(rel), "{\"vendors\": {}, \"version\": 1}\n").unwrap();
        }
        let Some(target) = link_out(&root, rel) else {
            eprintln!("SKIP: this machine refused to create a file symlink");
            fs::remove_dir_all(&root).unwrap();
            return;
        };
        let before = fs::read(&target).unwrap();
        let e = write(&root).expect_err(&format!("{what}: a write through a link was accepted"));
        assert!(e.contains("symbolic link"), "{what}: {e}");
        assert_eq!(fs::read(&target).unwrap(), before, "{what}: the link's target was written");
        assert!(fs::symlink_metadata(root.join(rel)).unwrap().file_type().is_symlink(), "{what}: the link was replaced");
        assert!(!root.join(journal::JOURNAL).exists(), "{what}: a journal was left behind");
        fs::remove_dir_all(&root).unwrap();
    }
}

/// A hook file that is itself a link is quarantined as a link: the file it
/// points to stays put. Resolving the link first used to move the target.
#[test]
fn a_linked_item_file_moves_as_a_link() {
    let root = temp_copy("link-move");
    let Some(target) = link_out(&root, ".claude/rules/testing.md") else {
        eprintln!("SKIP: this machine refused to create a file symlink");
        fs::remove_dir_all(&root).unwrap();
        return;
    };
    toggle::toggle(&root, "rule", "testing", false, "", false, "").unwrap();
    assert!(target.is_file(), "the link's target was moved");
    let q = root.join(".claude/disabled/rules/testing.md");
    assert!(fs::symlink_metadata(&q).unwrap().file_type().is_symlink(), "the link was not what moved");
    toggle::toggle(&root, "rule", "testing", true, "", false, "").unwrap();
    assert!(fs::symlink_metadata(root.join(".claude/rules/testing.md")).unwrap().file_type().is_symlink());
    assert!(target.is_file());
    fs::remove_dir_all(&root).unwrap();
}

/// Recovery never restores an original through a link either.
#[test]
fn a_journal_never_restores_through_a_link() {
    let root = temp_copy("link-journal");
    let Some(target) = link_out(&root, ".claude/settings.json") else {
        eprintln!("SKIP: this machine refused to create a file symlink");
        fs::remove_dir_all(&root).unwrap();
        return;
    };
    let before = fs::read(&target).unwrap();
    plant_journal(&root, &serde_json::json!({
        "version": 1, "op": "disable", "item": "x",
        "originals": { ".claude/settings.json": "owned\n" }, "moves": []
    }));
    let e = journal::recover(&root).unwrap_err();
    assert!(e.contains("symbolic link"), "{e}");
    assert_eq!(fs::read(&target).unwrap(), before);
    assert!(root.join(journal::JOURNAL).exists());
    fs::remove_dir_all(&root).unwrap();
}
