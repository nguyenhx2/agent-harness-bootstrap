//! Slice A3 acceptance (issue #92): a snapshot rebuilt from the paths the watcher reports gives
//! the same bytes as a clean scan, across a scripted sequence of edits, renames and deletes; and
//! a watcher error (no list) makes the next rebuild a full rescan.

use hv_core::snapshot::SnapshotService;
use hv_core::testkit::Sandbox;
use hv_core::{assess, scan, tools};
use std::fs;
use std::path::{Path, PathBuf};

/// The clean answer: a scan from nothing, and its assessment.
fn clean(root: &Path) -> (String, String) {
    let g = scan::scan(root);
    let a = assess::assess(root, &g);
    (scan::to_canonical_json(&g), scan::to_canonical_json(&a))
}

/// Rebuild after `changed` (repository-relative) and compare with a clean scan.
fn step(svc: &mut SnapshotService, what: &str, changed: &[&str]) {
    let root = svc.root().to_path_buf();
    let paths: Vec<PathBuf> = changed.iter().map(|c| root.join(c)).collect();
    let snap = svc.rebuild(&paths).unwrap();
    let (graph, assessment) = clean(&root);
    assert!(*snap.graph_json == *graph, "{what}: the incremental graph differs from a clean scan");
    assert_eq!(scan::to_canonical_json(&snap.assessment), assessment, "{what}: the assessment differs");
    let report = tools::to_json(&tools::detect(&scan::Files::new(&root)));
    assert!(*snap.tools == report, "{what}: the report about tools differs");
}

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

#[test]
fn an_incremental_snapshot_equals_a_clean_scan_byte_for_byte() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let mut svc = SnapshotService::open(&root).unwrap();
    let root = svc.root().to_path_buf();
    let nodes = |svc: &SnapshotService| svc.current().model.nodes.len();
    let start = nodes(&svc);

    // An edit that changes a seat's frontmatter and what it names.
    let p = ".claude/agents/app-dev.md";
    let text = fs::read_to_string(root.join(p)).unwrap();
    write(&root, p, &(text.replace("model:", "model: opus\nformer-model:") + "\nHand off to `code-reviewer` and run `/deploy`.\n"));
    step(&mut svc, "edit a seat", &[p]);

    // A new seat, which changes the inventory every reference is resolved against.
    write(&root, ".claude/agents/docs-writer.md", "---\nname: docs-writer\ndescription: writes the docs\nmodel: haiku\n---\nFollow `.claude/rules/testing.md`.\n");
    step(&mut svc, "add a seat", &[".claude/agents/docs-writer.md"]);
    assert_eq!(nodes(&svc), start + 1);

    // A rule renamed: the watcher reports both names.
    fs::rename(root.join(".claude/rules/testing.md"), root.join(".claude/rules/tests-first.md")).unwrap();
    step(&mut svc, "rename a rule", &[".claude/rules/testing.md", ".claude/rules/tests-first.md"]);

    // A review checklist: added in a new folder, read by a seat, then deleted.
    let r = ".claude/review/security-review.md";
    write(&root, r, "# Checklist\n");
    step(&mut svc, "add a checklist", &[".claude/review", r]);
    assert!(svc.current().graph_json.contains("\"review:security-review\""));
    write(&root, ".claude/agents/docs-writer.md", "---\nname: docs-writer\n---\nRead `.claude/review/security-review.md`.\n");
    step(&mut svc, "read the checklist", &[".claude/agents/docs-writer.md"]);
    fs::remove_file(root.join(r)).unwrap();
    step(&mut svc, "delete the checklist", &[r]);
    assert!(!svc.current().graph_json.contains("review:security-review"));

    // A command deleted.
    fs::remove_file(root.join(".claude/commands/deploy.md")).unwrap();
    step(&mut svc, "delete a command", &[".claude/commands/deploy.md"]);

    // A skill folder created with its SKILL.md: the folder and the file are reported.
    write(&root, ".claude/skills/release-notes/SKILL.md", "---\nname: release-notes\ndescription: drafts release notes\n---\nBody.\n");
    step(&mut svc, "add a skill", &[".claude/skills/release-notes", ".claude/skills/release-notes/SKILL.md"]);
    // ... and a seat that declares it.
    write(&root, ".claude/agents/docs-writer.md", "---\nname: docs-writer\ndescription: writes the docs\nskills: [release-notes]\n---\nSkills available: release-notes.\n");
    step(&mut svc, "declare the skill", &[".claude/agents/docs-writer.md"]);

    // settings.json: a hook registered, then the hook file moved to the quarantine.
    let settings = fs::read_to_string(root.join(".claude/settings.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&settings).unwrap();
    v["hooks"]["Stop"] = serde_json::json!([{"hooks": [{"type": "command", "command": "bash .claude/hooks/graph-stale.sh"}]}]);
    write(&root, ".claude/settings.json", &serde_json::to_string_pretty(&v).unwrap());
    step(&mut svc, "register a hook", &[".claude/settings.json"]);
    fs::create_dir_all(root.join(".claude/disabled/hooks")).unwrap();
    fs::rename(root.join(".claude/hooks/specs-reminder.sh"), root.join(".claude/disabled/hooks/specs-reminder.sh")).unwrap();
    step(
        &mut svc,
        "park a hook",
        &[".claude/hooks/specs-reminder.sh", ".claude/disabled", ".claude/disabled/hooks", ".claude/disabled/hooks/specs-reminder.sh"],
    );

    // A whole folder renamed, reported by its two names only.
    fs::rename(root.join(".claude/commands"), root.join(".claude/commands-old")).unwrap();
    step(&mut svc, "rename a folder", &[".claude/commands", ".claude/commands-old"]);
    // ... and deleted.
    fs::remove_dir_all(root.join(".claude/commands-old")).unwrap();
    step(&mut svc, "delete a folder", &[".claude/commands-old"]);

    // Instruction files: a new per-folder contract, an edit of AGENTS.md, a deleted one.
    write(&root, "src/web/CLAUDE.md", "# Web\nOwned by app-dev.\n");
    step(&mut svc, "add a nested contract", &["src/web", "src/web/CLAUDE.md"]);
    let agents_md = fs::read_to_string(root.join("AGENTS.md")).unwrap();
    write(&root, "AGENTS.md", &(agents_md + "\nSee `.claude/rules/tests-first.md` and brief `docs-writer`.\n"));
    step(&mut svc, "edit AGENTS.md", &["AGENTS.md"]);
    fs::remove_file(root.join("src/api/CLAUDE.md")).unwrap();
    step(&mut svc, "delete a nested contract", &["src/api/CLAUDE.md"]);
    fs::remove_file(root.join(".cursor/rules/agent-guardrails.mdc")).unwrap();
    step(&mut svc, "delete a tool rule", &[".cursor/rules/agent-guardrails.mdc"]);

    // The code graph and a task.
    let cg = fs::read_to_string(root.join(".claude/state/code-graph.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&cg).unwrap();
    v["modules"]["src/web"] = serde_json::json!({"files": 3, "owner": "app-dev"});
    write(&root, ".claude/state/code-graph.json", &v.to_string());
    step(&mut svc, "edit the code graph", &[".claude/state/code-graph.json"]);
    write(&root, "docs/tasks/active/TASK-02.md", "---\ntitle: Web\nstatus: active\nowner: docs-writer\n---\nTouches src/web.\n");
    step(&mut svc, "add a task", &["docs/tasks/active/TASK-02.md"]);
    // A task in a new folder, with only the file reported.
    write(&root, "docs/tasks/backlog/TASK-03.md", "---\ntitle: Later\n---\nBody.\n");
    step(&mut svc, "add a task in a new folder", &["docs/tasks/backlog/TASK-03.md"]);
    // ... and that folder removed, with only the file reported.
    fs::remove_dir_all(root.join("docs/tasks/backlog")).unwrap();
    step(&mut svc, "remove the folder", &["docs/tasks/backlog/TASK-03.md"]);

    // An edit that keeps the size and the modification time (a coarse clock, a tool that restores
    // times): a reported path is read again whatever its stamp says.
    let p = root.join(".claude/agents/docs-writer.md");
    let before = fs::metadata(&p).unwrap().modified().unwrap();
    let text = fs::read_to_string(&p).unwrap();
    fs::write(&p, text.replace("writes the docs", "drafts the docs")).unwrap();
    fs::File::options().write(true).open(&p).unwrap().set_modified(before).unwrap();
    assert_eq!(fs::metadata(&p).unwrap().len() as usize, text.len());
    step(&mut svc, "same size, same time", &[".claude/agents/docs-writer.md"]);
    assert!(svc.current().graph_json.contains("drafts the docs"));

    // disabled.json switches a rule off.
    write(&root, ".claude/disabled.json", "{\"disabled\": [{\"kind\": \"rule\", \"name\": \"agent-guardrails\"}]}\n");
    step(&mut svc, "list a rule in disabled.json", &[".claude/disabled.json"]);
}

#[test]
fn the_kit_board_follows_moves_between_state_folders() {
    let sb = Sandbox::new();
    let root = sb.repo("kit-fixture");
    let mut svc = SnapshotService::open(&root).unwrap();
    let root = svc.root().to_path_buf();
    let from = ".agent-base/tasks/pending/TASK-003-review-the-draft.md";
    let to = ".agent-base/tasks/active/TASK-003-review-the-draft.md";
    fs::rename(root.join(from), root.join(to)).unwrap();
    step(&mut svc, "move a task", &[from, to]);
    let index = fs::read_to_string(root.join(".agent-base/tasks/TASKS.md")).unwrap();
    write(&root, ".agent-base/tasks/TASKS.md", &index.replace("| pending |", "| active |"));
    step(&mut svc, "update the index", &[".agent-base/tasks/TASKS.md"]);
    let allow = fs::read_to_string(root.join(".claude/hooks/spawn-allowlist")).unwrap();
    write(&root, ".claude/hooks/spawn-allowlist", &(allow + "general-purpose\n"));
    step(&mut svc, "edit the spawn allowlist", &[".claude/hooks/spawn-allowlist"]);
}

#[test]
fn a_watcher_error_makes_the_next_rebuild_a_full_rescan() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let mut svc = SnapshotService::open(&root).unwrap();
    let root = svc.root().to_path_buf();
    // A change the watcher never reported.
    let p = root.join(".claude/agents/orchestrator.md");
    let text = fs::read_to_string(&p).unwrap();
    fs::write(&p, text.replace("effort: high", "effort: high\ndescription: Unreported edit.")).unwrap();
    // Reporting something else trusts what was read before: the change is not seen yet. This is
    // what makes the cache worth having, and why an incomplete list must not be trusted.
    let snap = svc.rebuild(&[root.join(".claude/rules/testing.md")]).unwrap();
    assert!(!snap.graph_json.contains("Unreported edit."));
    // A watcher error arrives as no list at all: everything is read again.
    let snap = svc.rebuild(&[]).unwrap();
    assert!(snap.graph_json.contains("Unreported edit."));
    assert!(*snap.graph_json == *clean(&root).0);
    // So does a path the cache cannot place under the root.
    fs::write(&p, text.replace("effort: high", "effort: high\ndescription: Second edit.")).unwrap();
    let elsewhere = std::env::temp_dir().join("hv-not-in-this-repository.md");
    let snap = svc.rebuild(&[elsewhere]).unwrap();
    assert!(snap.graph_json.contains("Second edit."));
}
