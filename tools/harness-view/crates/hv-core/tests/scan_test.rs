use hv_core::scan;
use serde_json::Value;
use std::path::PathBuf;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests").join("fixture")
}

fn ids(graph: &Value, key: &str) -> Vec<String> {
    graph[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string())
        .collect()
}

fn has_edge(graph: &Value, from: &str, to: &str, ty: &str) -> bool {
    graph["edges"].as_array().unwrap().iter().any(|e| {
        e["from"] == from && e["to"] == to && e["type"] == ty
    })
}

/// The detail pane shows what the graph holds, so the graph holds the whole text.
#[test]
fn the_graph_cuts_no_text_and_no_list_of_a_file() {
    let sb = hv_core::testkit::Sandbox::new();
    let long = format!("{} end", "word ".repeat(300).trim_end());
    let write = |tail: &str, text: String| {
        let p = sb.dir.join(".claude").join(tail);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write("agents/dev.md", format!("---\ndescription: {long}\ninitialPrompt: |\n  # {long}\n\n  {long}\nhooks:\n  Stop:\n    - hooks:\n        - type: command\n          command: echo {long}\n---\n"));
    let paths: Vec<String> = (0..12).map(|i| format!("src/{i}/**")).collect();
    write("rules/r.md", format!("---\npaths: [{}]\n---\n", paths.join(", ")));
    let g = scan::scan(&sb.dir);
    let meta = |id: &str| g["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap()["meta"].clone();
    let dev = meta("agent:dev");
    assert_eq!(dev["description"], long.as_str());
    assert_eq!(dev["initialPrompt"], format!("# {long}\n\n{long}"));
    assert_eq!(dev["hooks"], serde_json::json!([format!("Stop -> echo {long}")]));
    assert_eq!(meta("rule:r")["paths"], serde_json::json!(paths));
}

#[test]
fn scan_finds_expected_nodes() {
    let g = scan::scan(&fixture());
    let node_ids = ids(&g, "nodes");
    for expected in [
        "agent:orchestrator",
        "agent:code-reviewer",
        "agent:app-dev",
        "rule:agent-guardrails",
        "rule:testing",
        "cmd:review-changes",
        "cmd:deploy",
        "hook:protect-secrets",
        "hook:graph-stale",
        "settings",
        "script:code-graph",
        "mod:src/app",
        "mod:src/lib",
        "task:TASK-01",
        "gate:merge-request",
        "human",
    ] {
        assert!(node_ids.contains(&expected.to_string()), "missing node {expected}");
    }
    assert_eq!(g["version"], 1);
}

#[test]
fn scan_builds_expected_edges() {
    let g = scan::scan(&fixture());
    assert!(has_edge(&g, "settings", "hook:protect-secrets", "triggers"));
    assert!(has_edge(&g, "settings", "hook:graph-stale", "triggers"));
    assert!(has_edge(&g, "rule:agent-guardrails", "agent:app-dev", "gates"));
    // path-scoped rules gate nobody
    assert!(!has_edge(&g, "rule:testing", "agent:app-dev", "gates"));
    assert!(has_edge(&g, "agent:orchestrator", "agent:code-reviewer", "spawns"));
    assert!(has_edge(&g, "agent:code-reviewer", "gate:merge-request", "reviews"));
    assert!(has_edge(&g, "gate:merge-request", "human", "escalates"));
    assert!(has_edge(&g, "human", "cmd:deploy", "invokes"));
    // one command referencing two scripts emits two runs edges
    assert!(has_edge(&g, "cmd:review-changes", "script:code-graph", "runs"));
    assert!(has_edge(&g, "cmd:review-changes", "script:graph-html", "runs"));
    assert!(has_edge(&g, "agent:app-dev", "mod:src/app", "owns"));
    assert!(has_edge(&g, "mod:src/app", "mod:src/lib", "references"));
    assert!(has_edge(&g, "task:TASK-01", "mod:src/app", "references"));
}

#[test]
fn scan_reads_frontmatter_meta() {
    let g = scan::scan(&fixture());
    let orch = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "agent:orchestrator")
        .unwrap();
    assert_eq!(orch["meta"]["model"], "opus");
    assert_eq!(orch["meta"]["maxTurns"], 40);
    let tools: Vec<&str> = orch["meta"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    assert!(tools.contains(&"Agent"));
    let hook = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "hook:protect-secrets")
        .unwrap();
    assert_eq!(hook["meta"]["event"], "PreToolUse");
    assert_eq!(hook["meta"]["blocking"], true);
    assert_eq!(hook["meta"]["registered"], true);
    // .sh flavor preferred as the representative file
    assert_eq!(hook["file"], ".claude/hooks/protect-secrets.sh");
}

#[test]
fn every_node_carries_label_and_disabled() {
    let g = scan::scan(&fixture());
    for n in g["nodes"].as_array().unwrap() {
        let id = n["id"].as_str().unwrap();
        assert!(n.get("label").and_then(|l| l.as_str()).is_some(), "{id} lacks label");
        assert!(n.get("disabled").and_then(|d| d.as_bool()).is_some(), "{id} lacks disabled");
    }
    let by_id = |id: &str| {
        g["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap().clone()
    };
    // canonical label forms
    assert_eq!(by_id("cmd:review-changes")["label"], "/review-changes");
    assert_eq!(by_id("gate:merge-request")["label"], "Merge request");
    assert_eq!(by_id("human")["label"], "Human");
    assert_eq!(by_id("settings")["label"], "settings.json");
    assert_eq!(by_id("script:code-graph")["label"], "code-graph.py");
    assert_eq!(by_id("mod:src/app")["label"], "src/app");
    assert_eq!(by_id("rule:testing")["label"], "testing");
    // module meta carries both files and owner, owner "-" when unknown
    assert_eq!(by_id("mod:src/app")["meta"]["files"], 3);
    assert_eq!(by_id("mod:src/app")["meta"]["owner"], "app-dev");
    assert_eq!(by_id("mod:src/lib")["meta"]["files"], 2);
    assert_eq!(by_id("mod:src/lib")["meta"]["owner"], "-");
    // rule paths are unquoted
    let paths = by_id("rule:testing")["meta"]["paths"].clone();
    assert_eq!(paths[0], "tests/**");
    // settings node has no meta
    assert!(by_id("settings").get("meta").is_none());
}

#[test]
fn scan_is_deterministic() {
    let a = scan::to_canonical_json(&scan::scan(&fixture()));
    let b = scan::to_canonical_json(&scan::scan(&fixture()));
    assert_eq!(a, b, "two scans of the same tree must be byte-identical");
    assert!(!a.contains("generated"), "no timestamps or run metadata allowed");
}

// ------------------------------------------------- references read from content

fn node<'a>(g: &'a Value, id: &str) -> &'a Value {
    g["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap()
}

#[test]
fn references_written_in_the_files_become_edges() {
    let g = scan::scan(&fixture());
    // an agent's table: a rule by path, a command by its slash form
    assert!(has_edge(&g, "agent:app-dev", "rule:testing", "cites"));
    assert!(has_edge(&g, "agent:app-dev", "cmd:review-changes", "invokes"));
    // a hyphenated seat name in prose is a name
    assert!(has_edge(&g, "agent:app-dev", "agent:code-reviewer", "delegates"));
    // a command naming a command and a seat; a seat naming a non-Python script
    assert!(has_edge(&g, "cmd:deploy", "cmd:review-changes", "invokes"));
    assert!(has_edge(&g, "cmd:deploy", "agent:code-reviewer", "delegates"));
    assert!(has_edge(&g, "agent:app-dev", "script:check-env", "runs"));
    assert!(has_edge(&g, "cmd:deploy", "rule:agent-guardrails", "cites"));
    // a hook citing its rule in its header, and sourcing the shared helper
    assert!(has_edge(&g, "hook:protect-secrets", "rule:agent-guardrails", "enforces"));
    assert!(has_edge(&g, "hook:protect-secrets", "hook:_lib", "sources"));
}

#[test]
fn a_single_word_in_prose_is_not_a_reference() {
    // app-dev says "the testing rule" and "the word testing" in prose. Only the
    // backticked path is a reference, and it is counted once, as one edge.
    let g = scan::scan(&fixture());
    let n = g["edges"].as_array().unwrap().iter()
        .filter(|e| e["from"] == "agent:app-dev" && e["to"] == "rule:testing").count();
    assert_eq!(n, 1);
    // no static table: a hook that names no rule enforces none
    assert!(!g["edges"].as_array().unwrap().iter()
        .any(|e| e["from"] == "hook:specs-reminder" && e["type"] == "enforces"));
}

#[test]
fn a_sourced_unregistered_hook_is_a_library() {
    let g = scan::scan(&fixture());
    let lib = node(&g, "hook:_lib");
    assert_eq!(lib["meta"]["registered"], false);
    assert_eq!(lib["meta"]["library"], true);
    // a registered hook is never a library, even when something sources it
    assert!(node(&g, "hook:protect-secrets")["meta"].get("library").is_none());
}

#[test]
fn shell_scripts_are_script_nodes() {
    let g = scan::scan(&fixture());
    assert_eq!(node(&g, "script:check-env")["label"], "check-env.sh");
    assert_eq!(node(&g, "script:check-env")["file"], ".claude/scripts/check-env.sh");
}

#[test]
fn paths_outside_the_harness_tree_are_not_harness_references() {
    let d = std::env::temp_dir().join(format!("hv-refs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    for (p, body) in [
        (".claude/rules/style.md", "---\ndescription: x\n---\nx\n"),
        (".claude/skills/lint/SKILL.md", "---\nname: lint\n---\nx\n"),
        (".claude/scripts/build.py", "print()\n"),
        (".claude/agents/dev.md",
         "---\nname: dev\n---\nSee .cursor/rules/style.md and .claude/skills/other/scripts/build.py.\n\
          Run the lint step, then **lint**.\n"),
    ] {
        let f = d.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, body).unwrap();
    }
    let g = scan::scan(&d);
    let from_dev: Vec<_> = g["edges"].as_array().unwrap().iter()
        .filter(|e| e["from"] == "agent:dev")
        .map(|e| (e["to"].as_str().unwrap().to_string(), e["type"].as_str().unwrap().to_string()))
        .collect();
    // only the bold span names the skill; the other tree's style.md and the
    // skill-private build.py are not this harness's rule and script
    assert_eq!(from_dev, vec![("skill:lint".to_string(), "uses".to_string())], "{from_dev:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// Lower-casing changes the UTF-8 length of some characters. Each of these
/// lines used to slice the folded copy with an index found in the original and
/// panic (or read the wrong span); now each is parsed from the string it came
/// from. The declarations stay recognised and the value is the original text.
#[test]
fn skill_declarations_survive_case_folding_that_changes_byte_length() {
    // U+023A grows from 2 bytes to 3 when lower-cased, so the colon index of the
    // original lands inside a character of the folded copy.
    assert_eq!(
        scan::skill_decl_value("Skills available \u{023A}: webapp-testing"),
        Some(" webapp-testing")
    );
    // U+1E9E shrinks from 3 bytes to 2: the index runs past the folded copy.
    assert_eq!(
        scan::skill_decl_value("\u{1E9E}\u{1E9E}\u{1E9E} Skills to load:x"),
        Some("x")
    );
    // U+0130 expands to two characters.
    assert_eq!(
        scan::skill_decl_value("\u{0130}\u{0130} Skills in use: a, b"),
        Some(" a, b")
    );
    // Japanese and emoji around a real declaration.
    assert_eq!(
        scan::skill_decl_value("読み込む Skills available \u{1F680}: 日本語-skill, webapp-testing"),
        Some(" 日本語-skill, webapp-testing")
    );
    // Not declarations: no keyword before the colon, no colon, no mark, empty.
    assert_eq!(scan::skill_decl_value("スキル: webapp-testing"), None);
    assert_eq!(scan::skill_decl_value("Skills available \u{1F680} webapp-testing"), None);
    assert_eq!(scan::skill_decl_value("Skills \u{1F680}\u{023A}: x"), None);
    assert_eq!(scan::skill_decl_value("note: skills available later"), None);
    assert_eq!(scan::skill_decl_value(""), None);
    assert_eq!(scan::skill_decl_value(":"), None);
}

/// A whole repository in Japanese and emoji: names, descriptions, bodies,
/// task files and the code graph. Scanning and assessing it must complete and
/// keep every multi-byte name intact rather than unwinding half way through.
#[test]
fn multibyte_names_and_content_scan_and_assess_without_panicking() {
    let root = std::env::temp_dir().join(format!("hv-scan-unicode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in [".claude/agents", ".claude/rules", ".claude/commands", ".claude/hooks", ".claude/state", "docs/tasks"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let w = |p: &str, s: &str| std::fs::write(root.join(p), s).unwrap();
    w(
        ".claude/agents/日本語-dev.md",
        "---\nname: 日本語-dev\ndescription: 実装担当 \u{1F680} \u{023A}\u{1E9E}\u{0130}\nmodel: sonnet\ntools: Read, Edit\n---\n\
         # 日本語の担当\n\nSkills available \u{023A}: webapp-testing, 絵文字-skill \u{1F680}\n\
         \u{0130}\u{0130} Skills to load when relevant: 日本語\n",
    );
    w(
        ".claude/agents/orchestrator.md",
        "---\nname: orchestrator\ndescription: ルーティング \u{1F9ED}\ntools: Agent, Read\n---\n\
         | タスク | 担当 |\n|---|---|\n| 実装 | 日本語-dev |\n",
    );
    w(".claude/rules/テスト.md", "---\ndescription: テスト規約 \u{2705}\npaths: [\"src/**\"]\n---\n本文 \u{023A}\n");
    w(".claude/commands/レビュー.md", "---\ndescription: レビュー \u{1F50D}\n---\n1. `.claude/rules/テスト.md` を読む\n");
    w(".claude/hooks/絵文字.sh", "#!/bin/sh\n# \u{1F680} \u{1E9E}\nexit 0\n");
    w(
        ".claude/settings.json",
        "{\"hooks\":{\"PreToolUse\":[{\"matcher\":\"Edit\",\"hooks\":[{\"type\":\"command\",\"command\":\"bash .claude/hooks/絵文字.sh\"}]}]}}",
    );
    w("docs/tasks/TASK-日本.md", "---\nstatus: 完了 # \u{023A}\nowner: 日本語-dev\n---\n# \u{1F680}\n");
    w(".claude/state/code-graph.json", "{\"modules\":[{\"id\":\"src/日本\",\"files\":3}],\"edges\":[]}");
    w("CLAUDE.md", "# 契約 \u{1F680}\n\n| Tier | 内容 | Who runs it |\n|---|---|---|\n| Direct | \u{023A} | 日本語-dev |\n");

    let g = scan::scan(&root);
    let node_ids = ids(&g, "nodes");
    assert!(node_ids.contains(&"agent:日本語-dev".to_string()), "{node_ids:?}");
    assert!(node_ids.contains(&"rule:テスト".to_string()), "{node_ids:?}");
    assert!(node_ids.contains(&"cmd:レビュー".to_string()), "{node_ids:?}");
    let n = node(&g, "agent:日本語-dev");
    let desc = n["meta"]["description"].as_str().or(n["description"].as_str()).unwrap_or("").to_string();
    assert!(desc.contains("\u{1F680}"), "description lost its emoji: {desc:?}");
    // the canonical form is still valid JSON after the round trip
    let text = scan::to_canonical_json(&g);
    assert!(serde_json::from_str::<Value>(&text).is_ok());
    let report = hv_core::assess::assess(&root, &g);
    assert!(report["findings"].is_array(), "assess produced no findings list");
    let _ = std::fs::remove_dir_all(&root);
}

fn scratch_copy(tag: &str) -> (PathBuf, PathBuf) {
    fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let (p, t) = (e.path(), to.join(e.file_name()));
            if p.is_dir() { copy_dir(&p, &t) } else { std::fs::copy(&p, &t).unwrap(); }
        }
    }
    let base = std::env::temp_dir().join(format!("harness-view-out-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (root, outside) = (base.join("repo"), base.join("outside"));
    copy_dir(&fixture(), &root);
    std::fs::create_dir_all(&outside).unwrap();
    let _ = std::fs::remove_dir_all(root.join(".claude/state"));
    (root, outside)
}

/// The default graph output is written unattended by watch mode, so a link in
/// the scanned repository must not redirect it: a `.claude/state` linking out
/// is refused, and a `harness-graph.json` linking anywhere is replaced by the
/// graph rather than written through.
#[test]
fn the_default_graph_output_cannot_be_redirected_by_a_link() {
    let (root, outside) = scratch_copy("dir");
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, root.join(".claude/state")).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&outside, root.join(".claude/state")).is_ok();
    if !linked {
        eprintln!("SKIP: this machine refused to create a symlink");
        return;
    }
    let e = scan::scan_to_file(&root, None).unwrap_err();
    assert!(e.to_string().contains("outside the repository"), "{e}");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "something was written outside");
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();

    let (root, outside) = scratch_copy("file");
    std::fs::create_dir_all(root.join(".claude/state")).unwrap();
    let victims = [outside.join("victim.txt"), root.join("README.md")];
    std::fs::write(&victims[0], "not a graph\n").unwrap();
    for victim in &victims {
        let before = std::fs::read(victim).unwrap();
        let link = root.join(".claude/state/harness-graph.json");
        let _ = std::fs::remove_file(&link);
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(victim, &link).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(victim, &link).is_ok();
        if !linked {
            eprintln!("SKIP: this machine refused to create a file symlink");
            return;
        }
        scan::scan_to_file(&root, None).unwrap();
        assert_eq!(std::fs::read(victim).unwrap(), before, "{} was written through the link", victim.display());
        let meta = std::fs::symlink_metadata(&link).unwrap();
        assert!(meta.is_file(), "the link was not replaced by the graph");
        let g: Value = serde_json::from_str(&std::fs::read_to_string(&link).unwrap()).unwrap();
        assert!(g["nodes"].as_array().is_some_and(|n| !n.is_empty()));
    }
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}
