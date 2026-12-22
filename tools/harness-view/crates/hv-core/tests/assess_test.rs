//! Fixtures that each trip one rule of the assessment engine. A check nothing
//! can fail is a check nobody can trust, so every rule here is proven by a tree
//! that breaks it and a tree that does not.

use hv_core::{assess, scan};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hv-assess-{name}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn write(root: &Path, rel: &str, body: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

/// The contract as v1.18.0 generates it, cut down to the parts the engine reads:
/// the routing tiers, and one rule citation so the graph has an edge to check.
const AGENTS_MD: &str = "# AGENTS.md\n\n\
Rules live in `.claude/rules/agent-guardrails.md`.\n\n\
### How much process a change gets\n\n\
| Tier | The change | Who runs it | What it adds |\n\
|------|------------|-------------|--------------|\n\
| **Direct** | one module, reversible | the owning agent, called straight | the agent proves each criterion |\n\
| **Standard** | one domain, several files | the owning agent | a hand check of every criterion |\n\
| **Guarded** | two or more domains | `orchestrator` - one at a time | the full flow below |\n";

/// A harness that passes everything the engine checks, as the baseline other
/// fixtures deviate from.
fn good(root: &Path) {
    // The contract, with the v1.18.0 routing tiers in it. Both are checked, so a
    // baseline without them is not a clean harness - it is a harness whose rules
    // reach Claude Code and no other tool.
    write(root, "AGENTS.md", AGENTS_MD);
    write(root, "CLAUDE.md", "@AGENTS.md\n\nThe Claude-only surface.\n");
    write(root, ".claude/settings.json", r#"{
      "permissions": { "deny": ["Bash(git push --force:*)", "Bash(rm -rf:*)", "Read(./**/.env)"] },
      "hooks": { "PreToolUse": [ { "matcher": "Bash",
        "hooks": [ { "type": "command", "command": "bash .claude/hooks/protect-secrets.sh" },
                   { "type": "command", "command": "bash .claude/hooks/protect-harness.sh" } ] } ] }
    }"#);
    write(root, ".claude/hooks/protect-secrets.sh", "#!/bin/sh\nexit 0\n");
    write(root, ".claude/hooks/protect-harness.sh", "#!/bin/sh\nexit 0\n");
    write(root, ".claude/rules/agent-guardrails.md", "# guardrails\n");
    write(root, ".claude/rules/testing.md", "---\npaths:\n  - \"tests/**\"\n---\n# testing\n");
    write(root, ".claude/commands/review-changes.md", "# review\n");
    write(root, ".claude/agents/orchestrator.md",
          "---\nname: orchestrator\nmodel: opus\neffort: high\nmaxTurns: 40\ntools: Read, Grep, Agent\n---\nbody\n");
    write(root, ".claude/agents/code-reviewer.md",
          "---\nname: code-reviewer\nmodel: opus\neffort: high\nmaxTurns: 25\ntools: Read, Grep, Glob\n\
           disallowedTools: Edit, Write, NotebookEdit\n---\nbody\n");
}

fn run(root: &Path) -> Value {
    let g = scan::scan(root);
    assess::assess(root, &g)
}

fn checks(a: &Value) -> Vec<String> {
    a["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["check"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn clean_harness_reports_nothing() {
    let d = tmp("clean");
    good(&d);
    let a = run(&d);
    let found = checks(&a);
    assert!(found.is_empty(), "clean fixture should be silent, got {found:?}");
    assert_eq!(a["scores"]["overall"], 100);
}

#[test]
fn a_missing_script_is_reported_and_spec_check_only_with_a_spec_workflow() {
    let d = tmp("dangling-script");
    good(&d);
    write(&d, ".claude/commands/go.md", "Run `.claude/scripts/spec-check.py` when the repo has it.\n");
    assert!(!checks(&run(&d)).contains(&"dangling-script".to_string()), "no spec workflow here");
    write(&d, "docs/specs/index.json", "{}");
    assert!(checks(&run(&d)).contains(&"dangling-script".to_string()), "the spec workflow needs it");

    let d = tmp("dangling-other");
    good(&d);
    write(&d, ".claude/commands/go.md", "Run `.claude/scripts/gone.py`.\n");
    assert!(checks(&run(&d)).contains(&"dangling-script".to_string()), "a missing script");
}

#[test]
fn agent_without_model_or_effort_is_reported() {
    let d = tmp("model");
    good(&d);
    write(&d, ".claude/agents/app-dev.md",
          "---\nname: app-dev\ntools: Read, Write\n---\nbody\n");
    let found = checks(&run(&d));
    assert!(found.contains(&"agent-model".to_string()), "{found:?}");
    assert!(found.contains(&"agent-effort".to_string()), "{found:?}");
}

#[test]
fn agent_without_tools_is_high_severity() {
    let d = tmp("tools");
    good(&d);
    write(&d, ".claude/agents/app-dev.md",
          "---\nname: app-dev\nmodel: sonnet\neffort: medium\n---\nbody\n");
    let a = run(&d);
    let f = a["findings"].as_array().unwrap();
    let hit = f.iter().find(|x| x["check"] == "agent-tools").expect("agent-tools finding");
    assert_eq!(hit["severity"], "high");
    assert_eq!(hit["node"], "agent:app-dev");
}

#[test]
fn writing_reviewer_and_extra_spawner_are_reported() {
    let d = tmp("review");
    good(&d);
    write(&d, ".claude/agents/security-reviewer.md",
          "---\nname: security-reviewer\nmodel: opus\neffort: high\ntools: Read, Write\n---\nbody\n");
    write(&d, ".claude/agents/rogue.md",
          "---\nname: rogue\nmodel: haiku\neffort: low\ntools: Read, Agent\n---\nbody\n");
    let found = checks(&run(&d));
    assert!(found.contains(&"reviewer-readonly".to_string()), "{found:?}");
    assert!(found.contains(&"spawn-boundary".to_string()), "{found:?}");
}

#[test]
fn unscoped_rule_is_reported_but_the_six_always_on_are_not() {
    let d = tmp("scope");
    good(&d);
    // allowed to be unconditional
    write(&d, ".claude/rules/model-policy.md", "# model policy\n");
    // not allowed
    write(&d, ".claude/rules/frontend.md", "# frontend\n");
    let a = run(&d);
    let titles: Vec<String> = a["findings"].as_array().unwrap().iter()
        .filter(|f| f["check"] == "rule-scoping")
        .map(|f| f["title"].as_str().unwrap().to_string())
        .collect();
    assert!(titles.iter().any(|t| t.contains("frontend")), "{titles:?}");
    assert!(!titles.iter().any(|t| t.contains("model-policy")), "{titles:?}");
}

#[test]
fn registered_hook_with_no_file_is_high() {
    let d = tmp("deadhook");
    good(&d);
    fs::remove_file(d.join(".claude/hooks/protect-secrets.sh")).unwrap();
    let a = run(&d);
    let hit = a["findings"].as_array().unwrap().iter()
        .find(|x| x["check"] == "hook-missing-file")
        .expect("hook-missing-file finding");
    assert_eq!(hit["severity"], "high");
}

#[test]
fn missing_deny_list_and_review_gate_are_reported() {
    let d = tmp("layers");
    good(&d);
    write(&d, ".claude/settings.json", "{ \"permissions\": { \"deny\": [] } }");
    fs::remove_file(d.join(".claude/commands/review-changes.md")).unwrap();
    fs::remove_file(d.join(".claude/agents/code-reviewer.md")).unwrap();
    let found = checks(&run(&d));
    assert!(found.contains(&"deny-list".to_string()), "{found:?}");
    assert!(found.contains(&"no-blocking-hook".to_string()), "{found:?}");
    assert!(found.contains(&"no-review-gate".to_string()), "{found:?}");
}

/// A lean harness whose only review seat was never installed, or was parked, has a review command
/// that sends the diff to nobody. It used to score 100.
#[test]
fn a_review_command_whose_seats_are_all_gone_is_not_a_gate() {
    let d = tmp("reviewnobody");
    good(&d);
    let seat = d.join(".claude/agents/code-reviewer.md");
    let body = fs::read_to_string(&seat).unwrap();
    let gate = |d: &Path| -> Vec<String> { checks(&run(d)).into_iter().filter(|c| c.starts_with("no-review")).collect() };
    for text in ["Dispatch `code-reviewer` with the diff.\n", "| code review | code | `code-reviewer` |\n", "Dispatch the `diff-reader`, then report.\n"] {
        write(&d, ".claude/commands/review-changes.md", text);
        fs::remove_file(&seat).unwrap();
        assert_eq!(gate(&d), ["no-review-gate"], "missing seat: {text}");
        write(&d, ".claude/disabled/agents/code-reviewer.md", &body);
        assert_eq!(gate(&d), ["no-review-gate"], "parked seat: {text}");
        fs::remove_file(d.join(".claude/disabled/agents/code-reviewer.md")).unwrap();
        fs::write(&seat, &body).unwrap();
        // With a review seat the command does not name, it is the command that is missing.
        let want: &[&str] = if text.contains("diff-reader") { &["no-review-command"] } else { &[] };
        assert_eq!(gate(&d), want, "seat there: {text}");
    }
    // One of several seats is enough, and a command that needs no seat is a gate by itself.
    write(&d, ".claude/commands/review-changes.md", "Dispatch `security-reviewer` and `code-reviewer`.\n");
    assert!(gate(&d).is_empty());
    fs::remove_file(&seat).unwrap();
    write(&d, ".claude/commands/review-changes.md", "Read `git diff`, run `cargo test`, and list what is wrong. A dispatch is not needed.\n");
    assert!(gate(&d).is_empty(), "a command that reviews by itself was reported");
}

/// The false positive found on a real harness: a repo whose review gate is
/// called `/review-pr` has a review gate.
#[test]
fn a_differently_named_review_command_still_counts() {
    let d = tmp("reviewpr");
    good(&d);
    fs::rename(
        d.join(".claude/commands/review-changes.md"),
        d.join(".claude/commands/review-pr.md"),
    ).unwrap();
    let found = checks(&run(&d));
    assert!(!found.contains(&"no-review-gate".to_string()), "{found:?}");
    assert!(!found.contains(&"no-review-command".to_string()), "{found:?}");
}

#[test]
fn task_owned_by_a_seat_not_on_the_roster_is_reported() {
    let d = tmp("owner");
    good(&d);
    write(&d, "docs/tasks/active/TASK-001-x.md",
          "---\ntitle: x\nstatus: Active\nowner: ghost-dev\n---\nbody\n");
    let a = run(&d);
    let hit = a["findings"].as_array().unwrap().iter()
        .find(|x| x["check"] == "task-owner-missing")
        .expect("task-owner-missing finding");
    assert!(hit["title"].as_str().unwrap().contains("ghost-dev"));
}

#[test]
fn blocked_task_with_no_dependency_is_reported() {
    let d = tmp("blocked");
    good(&d);
    write(&d, "docs/tasks/active/TASK-002-y.md",
          "---\ntitle: y\nstatus: Blocked\nowner: code-reviewer\n---\nbody\n");
    let found = checks(&run(&d));
    assert!(found.contains(&"blocked-no-unblocker".to_string()), "{found:?}");
}

#[test]
fn blank_line_inside_a_table_is_located() {
    // the exact shape from the real repo: rows, a blank line, more rows
    let text = "# t\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n| 3 | 4 |\n";
    assert_eq!(assess::blank_line_in_table(text), Some(6));
    // a table that simply ends is not a defect
    let ok = "| a | b |\n|---|---|\n| 1 | 2 |\n\nprose after the table\n";
    assert_eq!(assess::blank_line_in_table(ok), None);
}

#[test]
fn scores_fall_only_for_the_category_that_failed() {
    let d = tmp("scoring");
    good(&d);
    write(&d, ".claude/agents/app-dev.md",
          "---\nname: app-dev\nmodel: sonnet\neffort: medium\n---\nbody\n"); // no tools
    let a = run(&d);
    let c = &a["scores"]["categories"];
    assert!(c["Cost control"]["score"].as_u64().unwrap() < 100);
    assert_eq!(c["Safety"]["score"], 100);
    assert_eq!(c["Board health"]["score"], 100);
}

#[test]
fn installed_skill_nobody_wires_is_reported() {
    let d = tmp("skill-unwired");
    good(&d);
    write(&d, ".claude/skills/webapp-testing/SKILL.md",
          "---\nname: webapp-testing\ndescription: Drive a browser in tests.\n---\nBody.\n");
    let found = checks(&run(&d));
    assert!(found.contains(&"skill-not-wired".to_string()),
            "an installed but unwired skill should be reported, got {found:?}");
}

#[test]
fn wired_skill_is_not_reported_and_the_edge_exists() {
    let d = tmp("skill-wired");
    good(&d);
    write(&d, ".claude/skills/webapp-testing/SKILL.md",
          "---\nname: webapp-testing\ndescription: Drive a browser in tests.\n---\nBody.\n");
    // the declaration line is what /skill-wire writes into the seat
    let qa = d.join(".claude/agents/qa-test.md");
    if qa.is_file() {
        let mut body = fs::read_to_string(&qa).unwrap();
        body.push_str("\nSkills to load when relevant: webapp-testing.\n");
        fs::write(&qa, body).unwrap();
    } else {
        write(&d, ".claude/agents/qa-test.md",
              "---\nname: qa-test\nmodel: sonnet\neffort: medium\ntools: Read, Grep, Bash\n---\n\
               Skills to load when relevant: webapp-testing.\n");
    }
    let g = scan::scan(&d);
    let uses: Vec<_> = g["edges"].as_array().unwrap().iter()
        .filter(|e| e["type"] == "uses").collect();
    assert_eq!(uses.len(), 1, "expected exactly one uses edge, got {uses:?}");
    assert_eq!(uses[0]["to"], "skill:webapp-testing");
    let found = checks(&assess::assess(&d, &g));
    assert!(!found.contains(&"skill-not-wired".to_string()),
            "a wired skill must not be reported, got {found:?}");
}

#[test]
fn a_skill_name_in_prose_is_not_a_wire() {
    // ost has five agents containing the word "performance" while the skill of
    // that name is wired to nobody. Substring matching would invent five wires.
    let d = tmp("skill-prose");
    good(&d);
    write(&d, ".claude/skills/performance/SKILL.md",
          "---\nname: performance\ndescription: Tune hot paths.\n---\nBody.\n");
    write(&d, ".claude/agents/capture-dev.md",
          "---\nname: capture-dev\nmodel: sonnet\neffort: medium\ntools: Read, Edit\n---\n\
           Respect both performance budgets: p95 under 3s.\n");
    let g = scan::scan(&d);
    let uses = g["edges"].as_array().unwrap().iter().filter(|e| e["type"] == "uses").count();
    assert_eq!(uses, 0, "prose mentioning a skill name must not create a wire");
}

#[test]
fn wire_to_an_uninstalled_skill_is_reported() {
    let d = tmp("skill-missing");
    good(&d);
    // the seat promises a skill that was never installed
    write(&d, ".claude/agents/qa-test.md",
          "---
name: qa-test
model: sonnet
effort: medium
tools: Read, Grep, Bash
---
           Skills to load when relevant: webapp-testing.
");
    let found = checks(&run(&d));
    assert!(found.contains(&"skill-wire-missing".to_string()),
            "a wire to an uninstalled skill should be reported, got {found:?}");
}

#[test]
fn unguarded_hooks_are_reported_and_either_guard_silences_it() {
    // the guards themselves are writable: SAF-14
    let d = tmp("harness-unguarded");
    good(&d);
    write(&d, ".claude/settings.json", r#"{
      "permissions": { "deny": ["Bash(git push --force:*)", "Bash(rm -rf:*)", "Read(./**/.env)"] },
      "hooks": { "PreToolUse": [ { "matcher": "Bash",
        "hooks": [ { "type": "command", "command": "bash .claude/hooks/protect-secrets.sh" } ] } ] }
    }"#);
    let _ = fs::remove_file(d.join(".claude/hooks/protect-harness.sh"));
    assert!(checks(&run(&d)).contains(&"harness-unprotected".to_string()));

    // a permissions entry naming the hooks folder is a guard too
    write(&d, ".claude/settings.json", r#"{
      "permissions": { "deny": ["Bash(git push --force:*)", "Bash(rm -rf:*)", "Read(./**/.env)"],
                       "ask": ["Edit(.claude/hooks/**)"] },
      "hooks": { "PreToolUse": [ { "matcher": "Bash",
        "hooks": [ { "type": "command", "command": "bash .claude/hooks/protect-secrets.sh" } ] } ] }
    }"#);
    assert!(!checks(&run(&d)).contains(&"harness-unprotected".to_string()));

    // the baseline guards with the hook
    let g = tmp("harness-guarded");
    good(&g);
    assert!(!checks(&run(&g)).contains(&"harness-unprotected".to_string()));
}

#[test]
fn a_category_with_nothing_to_assess_is_not_scored_100() {
    let d = tmp("na");
    good(&d);
    let a = run(&d);
    let c = &a["scores"]["categories"];
    // no task on disk: there is no board to be healthy
    assert_eq!(c["Board health"]["applies"], false);
    // a command exists, so Traceability has something to check
    assert_eq!(c["Traceability"]["applies"], true);
    assert_eq!(c["Safety"]["applies"], true);

    // one finding in Cost control: the mean is over the five that apply
    write(&d, ".claude/agents/app-dev.md",
          "---\nname: app-dev\nmodel: sonnet\neffort: medium\nmaxTurns: 20\n---\nbody\n"); // no tools
    let a = run(&d);
    let cost = a["scores"]["categories"]["Cost control"]["score"].as_u64().unwrap();
    assert!(cost < 100);
    assert_eq!(a["scores"]["overall"].as_u64().unwrap(), (400 + cost) / 5);
}

#[test]
fn an_open_high_safety_finding_caps_the_overall_score() {
    let d = tmp("cap");
    good(&d);
    // no deny list at all: SAF-07, high
    write(&d, ".claude/settings.json", r#"{
      "hooks": { "PreToolUse": [ { "matcher": "Bash",
        "hooks": [ { "type": "command", "command": "bash .claude/hooks/protect-secrets.sh" },
                   { "type": "command", "command": "bash .claude/hooks/protect-harness.sh" } ] } ] }
    }"#);
    let a = run(&d);
    let safety = a["scores"]["categories"]["Safety"]["score"].as_u64().unwrap();
    assert_eq!(safety, 88);
    assert_eq!(a["scores"]["capped_by_safety"], true);
    // the mean would be 97; the open door holds it at Safety
    assert_eq!(a["scores"]["overall"].as_u64().unwrap(), safety);
    // and the worklist says what closing it is worth
    let w = &a["worklist"][0];
    assert_eq!(w["rubric"], "SAF-07");
    assert_eq!(w["overall_after"], 100);
}
