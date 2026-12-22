//! The edge-case harness tree and the graph `scan` must write for it, byte for byte.
//!
//! The two fixtures under `tests/` do not reach these inputs: a BOM and CRLF frontmatter, folded
//! and literal block scalars, `Agent(a, "b")` beside other tools, a frontmatter hook with a stray
//! `hooks/` argument and a prompt hook, a README among the agents, an empty `paths:`, a script
//! referenced with backslashes, a sourced library hook, a hook registered on PermissionRequest
//! with an empty matcher, an inline settings hook, a code graph with a junk module and duplicate
//! edges, a board whose folder, status and TASKS.md disagree, an index row with no file, a doubled
//! `.md.md`, a translated tier table, a `checker` seat a skills line behind a non-ASCII label,
//! and a review checklist a seat names by path beside one that is only named by its bare slug.
//!
//! `tests/golden/edge-cases/graph.json` was recorded from the 1.x Python scanner before it was
//! removed (H19b, #95), so it holds what the two implementations agreed on, plus the review checklists added since (#96). The tree is written
//! by the test rather than committed, so no checkout can rewrite its CRLF and BOM bytes.
//! Re-record a deliberate change with `HV_GOLDEN_BLESS=1` and say why in the changelog.

use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_harness-view");

const TREE: &[(&str, &[u8])] = &[
    (
        ".claude/agents/lead.md",
        b"\xef\xbb\xbf---\r\nname: lead\r\ndescription: >\r\n  folded text\r\nmodel: sonnet # pick\r\nmaxTurns: +5\r\ntools: [Agent(writer, \"Plan\"), Read]\r\nskills:\r\n  - pdf\r\nbackground: maybe\r\nmcpServers:\r\n  - drive\r\n  - local:\r\n      command: x\r\ninitialPrompt: |\r\n  line one\r\n  line two\r\nhooks:\r\n  PreToolUse:\r\n    - matcher: \"Bash\"\r\n      hooks:\r\n        - type: command\r\n          command: bash .claude/hooks/guard.sh .claude/hooks/data\r\n  Stop:\r\n    - hooks:\r\n        - type: prompt\r\n          prompt: \"check it\"\r\n---\r\nSkills available: pdf, nothing.\r\n",
    ),
    (
        ".claude/agents/qa-checker.md",
        b"---\ntools: Agent\n---\nI am the qa-checker\n",
    ),
    (
        ".claude/agents/checker.md",
        b"---\nmodel: opus\ntools:\n  - Read\n  - Grep\n---\nRead `.claude/review/code-quality-review.md` before the diff, not `security-review`.\n",
    ),
    (
        ".claude/agents/writer.md",
        b"---\nmodel: haiku\n---\n\xc4\xb0\xc4\xb0\xc4\xb0\xc4\xb0\xc4\xb0\xc4\xb0\xc4\xb0\xc4\xb0 Skills to load: `pdf`\n",
    ),
    (
        ".claude/agents/README.md",
        b"readme\n",
    ),
    (
        ".claude/rules/empty-paths.md",
        b"---\npaths:\n---\nrule\n",
    ),
    (
        ".claude/rules/scoped.md",
        b"---\npaths: [\"src/**\", 'b/*']\ndescription: \"quoted\"\n---\n",
    ),
    (
        ".claude/review/README.md",
        b"readme\n",
    ),
    (
        ".claude/review/code-quality-review.md",
        b"# Code quality\nThe write-time rule is `.claude/rules/scoped.md`; `writer` answers it.\n",
    ),
    (
        ".claude/review/security-review.md",
        b"---\ndescription: read by nobody\n---\n",
    ),
    (
        ".claude/commands/go.md",
        b"run .claude/scripts/foo.py and .claude\\scripts\\bar.py and .claude/scripts/\n",
    ),
    (
        ".claude/hooks/guard.sh",
        b"#!/bin/sh\n. \"$(dirname \"$0\")/lib.sh\"\ncat spawn-allowlist\n",
    ),
    (
        ".claude/hooks/lib.sh",
        b"#!/bin/sh\n",
    ),
    (
        ".claude/disabled/hooks/old.ps1",
        b"x\n",
    ),
    (
        ".claude/hooks/spawn-allowlist",
        b"Explore # built-in\n\nPlan\n",
    ),
    (
        ".claude/scripts/foo.py",
        b"print(1)\n",
    ),
    (
        ".claude/scripts/foo.sh",
        b"x",
    ),
    (
        ".claude/skills/pdf/SKILL.md",
        b"---\ndescription: pdf skill\n---\n",
    ),
    (
        ".claude/settings.json",
        b"{\"hooks\":{\"SessionStart\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"echo hi\"}]}],\"PermissionRequest\":[{\"matcher\":\"\",\"hooks\":[{\"command\":\"bash .claude/hooks/guard.sh\"}]}]},\"env\":{\"TASK_BOARD_DIR\":\".agent-base/tasks\"}}",
    ),
    (
        ".claude/state/code-graph.json",
        b"{\"modules\":{\"src/app\":{\"files\":3,\"owner\":\"\"},\"lib\":\"junk\",\"src/x\":{\"files\":[1,2],\"owner\":\"writer\"}},\"edges\":[[\"src/app\",\"src/x\"],{\"from\":\"src/x\",\"to\":\"src/app\",\"refs\":0},{\"from\":\"src/x\",\"to\":\"src/app\",\"refs\":4}]}",
    ),
    (
        ".agent-base/tasks/active/TASK-002-x.md",
        b"---\nagent: writer+lead\nstatus: active\ndepends_on: -\nmission: \"m\"\n---\nsrc/app\n",
    ),
    (
        ".agent-base/tasks/pending/TASK-003.md",
        b"---\nstatus: active # nope\n---\n",
    ),
    (
        ".agent-base/tasks/TASKS.md",
        b"| ID | task | agent | state | deps | mission |\n|---|---|---|---|---|---|\n| TASK-002 | x | writer | pending | - | m |\n| TASK-009 | ghost | qa-checker | pending | - | - |\n",
    ),
    (
        "docs/tasks/sub/TASK-1.md.md",
        b"---\ntitle: \" spaced \"\nowner: lead\n---\n",
    ),
    (
        "AGENTS.md",
        b"# Contract\r\n\r\n| \xe5\x8c\xba\xe5\x88\x86 | \xe5\xa4\x89\xe6\x9b\xb4\xe3\x81\xae\xe5\x86\x85\xe5\xae\xb9 | \xe8\xaa\xb0\xe3\x81\x8c\xe8\xa1\x8c\xe3\x81\x86\xe3\x81\x8b |\r\n|---|---|---|\r\n| Direct | typo | owning agent |\r\n| **Standard** | feature | writer |\r\n| Guarded | release | lead, checker |\r\n\r\nSee .claude/rules/scoped.md and `lead`.\r\n",
    ),
    (
        "CLAUDE.md",
        b"@AGENTS.md\n",
    ),
];

fn work(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hv-edge-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("a tree file has a folder")).expect("mkdir");
    std::fs::write(path, bytes).expect("write tree file");
}

fn write_tree(root: &Path) {
    for (rel, bytes) in TREE {
        write(root, rel, bytes);
    }
}

fn scan(dir: &Path) -> Vec<u8> {
    let out = dir.join("graph.json");
    let status = Command::new(BIN)
        .arg("scan")
        .arg(dir.join("repo"))
        .arg("-o")
        .arg(&out)
        .status()
        .expect("run harness-view");
    assert!(status.success(), "scan failed: {status}");
    std::fs::read(out).expect("scan wrote the graph")
}

fn golden() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/edge-cases/graph.json")
}

#[test]
fn the_edge_case_tree_scans_to_the_golden_graph() {
    let dir = work("golden");
    write_tree(&dir.join("repo"));
    let actual = scan(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    if std::env::var_os("HV_GOLDEN_BLESS").is_some() {
        std::fs::write(golden(), &actual).expect("write golden file");
        return;
    }
    let want = std::fs::read(golden()).expect("read golden file");
    assert!(
        want == actual,
        "edge-cases/graph.json differs: {} bytes recorded, {} bytes now:\n{}",
        want.len(),
        actual.len(),
        String::from_utf8_lossy(&actual)
    );
}

/// The comparison must be able to fail: one more seat in the tree is not the golden graph.
#[test]
fn one_more_seat_is_not_the_golden_graph() {
    let dir = work("mutant");
    write_tree(&dir.join("repo"));
    write(
        &dir.join("repo"),
        ".claude/agents/extra.md",
        b"---\nmodel: haiku\n---\n",
    );
    let actual = scan(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    let want = std::fs::read(golden()).expect("read golden file");
    assert!(want != actual, "an added seat did not change the graph");
}

/// A code graph that is not JSON narrows the graph; it never fails the scan.
#[test]
fn a_malformed_code_graph_does_not_fail_the_scan() {
    let dir = work("malformed");
    write_tree(&dir.join("repo"));
    write(
        &dir.join("repo"),
        ".claude/state/code-graph.json",
        b"{ not valid json",
    );
    let graph = scan(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    let v: serde_json::Value = serde_json::from_slice(&graph).expect("the graph is JSON");
    let ids: Vec<&str> = v["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|n| n["id"].as_str())
        .collect();
    assert!(ids.contains(&"agent:writer"), "{ids:?}");
    assert!(!ids.iter().any(|i| i.starts_with("mod:")), "{ids:?}");
}
