//! Slice A3 performance budget (issue #92): on a generated harness of about 2,000 nodes, a cold
//! scan takes under 500 ms and a warm one - after the watcher names one changed file - under
//! 50 ms, and the whole snapshot rebuild (scan, assessment, model) after that edit under 100 ms,
//! in a release build (`cargo test --release -p hv-core --test perf`). A debug build is too slow
//! for absolute budgets, so there the test checks what the budgets rest on: a warm rebuild reads
//! only the changed file, and is faster than a cold one. Either way the warm graph must equal a
//! clean scan, and the test runs the same edit with the cache bypassed and requires its own
//! check to turn that down.

use hv_core::testkit::Sandbox;
use std::path::Path;
use std::time::Instant;

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A harness of about 200 nodes per unit of `scale`: seats, rules (five unconditional), commands,
/// hooks registered in settings.json, scripts, skills, tasks and per-folder contracts, all
/// naming each other the way real files do.
fn generate(root: &Path, scale: usize) {
    let agents = 40 * scale;
    for i in 0..agents {
        let other = (i * 7 + 3) % agents;
        write(
            root,
            &format!(".claude/agents/seat-{i:04}.md"),
            &format!(
                "---\nname: seat-{i:04}\ndescription: Seat {i} works on part {i} of the system and hands off to seat-{other:04}.\nmodel: sonnet\neffort: medium\ntools: Read, Grep, Glob, Edit, Agent(seat-{other:04})\nskills: [skill-{s:04}]\n---\n\n# Seat {i}\n\nFollow `.claude/rules/rule-{r:04}.md` and run `/cmd-{c:04}` before handing off to `seat-{other:04}`.\nUse the `skill-{s:04}` skill. {filler}\n",
                s = i % (30 * scale),
                r = i % (30 * scale),
                c = i % (20 * scale),
                filler = "Some prose about the work that does not name anything in particular. ".repeat(20)
            ),
        );
    }
    for i in 0..30 * scale {
        let fm = if i >= 5 { "---\npaths: [\"src/**\"]\ndescription: scoped\n---\n" } else { "" };
        write(root, &format!(".claude/rules/rule-{i:04}.md"), &format!("{fm}# Rule {i}\n\nApplies to seat-{:04}. {}\n", i % agents, "Prose. ".repeat(60)));
    }
    for i in 0..20 * scale {
        write(root, &format!(".claude/commands/cmd-{i:04}.md"), &format!("---\ndescription: command {i}\n---\nRun python .claude/scripts/script-{:04}.py then ask seat-{:04}.\n", i % (10 * scale), i % agents));
    }
    let mut hooks = Vec::new();
    for i in 0..20 * scale {
        write(root, &format!(".claude/hooks/hook-{i:04}.sh"), &format!("#!/usr/bin/env bash\n# enforces rule-{:04}\nsource \"$(dirname \"$0\")/_lib.sh\"\nexit 0\n", i % (30 * scale)));
        hooks.push(format!("{{\"matcher\": \"Edit\", \"hooks\": [{{\"type\": \"command\", \"command\": \"bash .claude/hooks/hook-{i:04}.sh\"}}]}}"));
    }
    write(root, ".claude/hooks/_lib.sh", "#!/usr/bin/env bash\n");
    write(root, ".claude/settings.json", &format!("{{\"hooks\": {{\"PreToolUse\": [{}]}}}}\n", hooks.join(",")));
    for i in 0..10 * scale {
        write(root, &format!(".claude/scripts/script-{i:04}.py"), "print('x')\n");
    }
    for i in 0..30 * scale {
        write(root, &format!(".claude/skills/skill-{i:04}/SKILL.md"), &format!("---\nname: skill-{i:04}\ndescription: skill {i}\n---\n# Skill\n{}\n", "Prose. ".repeat(40)));
    }
    for i in 0..45 * scale {
        write(root, &format!("docs/tasks/active/TASK-{i:04}.md"), &format!("---\ntitle: Task {i}\nstatus: active\nowner: seat-{:04}\n---\nBody.\n", i % agents));
    }
    write(root, "AGENTS.md", &format!("# Contract\n\n| Tier | Who |\n|---|---|\n| Lead | seat-0000 |\n\nSee `.claude/rules/rule-0001.md`. {}\n", "Prose. ".repeat(200)));
    write(root, "CLAUDE.md", "@AGENTS.md\n");
    for i in 0..5 * scale {
        write(root, &format!("src/mod{i:03}/CLAUDE.md"), &format!("# Module {i}\nOwned by seat-{:04}.\n", i % agents));
        write(root, &format!("src/mod{i:03}/main.ts"), "export {};\n");
    }
}

const COLD_BUDGET_MS: u128 = 500;
const WARM_BUDGET_MS: u128 = 50;

#[test]
fn a_warm_scan_is_within_budget_and_reads_only_what_changed() {
    let sb = Sandbox::new();
    let root = sb.dir.join("big");
    generate(&root, 10);
    let root = root.canonicalize().unwrap();

    // Cold: nothing read yet. The graph file bytes are part of the cost.
    let fx = hv_core::scan::Files::new(&root);
    let t = Instant::now();
    let _cold_graph = hv_core::scan::to_canonical_json(&hv_core::scan::scan_with(&fx));
    let cold = t.elapsed();
    let nodes = hv_core::scan::scan_with(&fx)["nodes"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!((1900..2200).contains(&nodes), "the generated harness has {nodes} nodes");
    let mut fx = fx;
    fx.take_counts();

    // Warm: one seat edited and reported, ten times over; the best run counts, because the
    // budget is about the work, not about what else the machine is doing.
    let mut warm = std::time::Duration::MAX;
    for i in 0..10 {
        let p = root.join(".claude/agents/seat-0005.md");
        let old = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, format!("{old}\nEdit {i}: hand off to `seat-0006`.\n")).unwrap();
        fx.changed(&[p]);
        let t = Instant::now();
        let graph = hv_core::scan::to_canonical_json(&hv_core::scan::scan_with(&fx));
        warm = warm.min(t.elapsed());
        let counts = fx.take_counts();
        assert_eq!(counts.reads, 1, "a warm scan reads only the changed file: {counts:?}");
        assert!(counts.listings <= 1, "and lists only its folder: {counts:?}");
        assert!(graph == hv_core::scan::to_canonical_json(&hv_core::scan::scan(&root)), "warm graph differs from a clean scan");
    }
    eprintln!("{nodes} nodes: cold {cold:?}, warm {warm:?}");
    if cfg!(debug_assertions) {
        assert!(warm < cold, "a warm scan ({warm:?}) is not faster than a cold one ({cold:?})");
    } else {
        assert!(cold.as_millis() < COLD_BUDGET_MS, "cold scan took {cold:?}, budget {COLD_BUDGET_MS} ms");
        assert!(warm.as_millis() < WARM_BUDGET_MS, "warm scan took {warm:?}, budget {WARM_BUDGET_MS} ms");
    }

    // The whole snapshot (scan, assessment, typed model, graph bytes) after a one-file edit: the
    // path the app takes on every save, inside the 1-second budget of S1 with a wide margin.
    let mut svc = hv_core::snapshot::SnapshotService::open(&root).unwrap();
    svc.take_counts();
    let mut snap = std::time::Duration::MAX;
    for i in 0..10 {
        let p = root.join(".claude/agents/seat-0007.md");
        let old = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, format!("{old}\nLine {i}.\n")).unwrap();
        let t = Instant::now();
        svc.rebuild(&[p]).unwrap();
        let took = t.elapsed();
        snap = snap.min(took);
        let verdict = snapshot_verdict(svc.take_counts(), took);
        // Only the read count can be held to on every run; time is held to on the best one.
        assert!(verdict.as_ref().map_or_else(|e| !e.starts_with("read"), |_| true), "{verdict:?}");
    }
    let snap_verdict = snapshot_verdict(hv_core::scan::files::Counts { reads: 1, listings: 1 }, snap);
    // The same edit with the cache bypassed (`rebuild(&[])`, what a watcher error does): the
    // check must turn it down, or it could not tell a cached rebuild from a clean one.
    let p = root.join(".claude/agents/seat-0007.md");
    let old = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, format!("{old}\nBypassed.\n")).unwrap();
    let t = Instant::now();
    let rebuilt = svc.rebuild(&[]).unwrap();
    let bypassed = snapshot_verdict(svc.take_counts(), t.elapsed());
    assert!(*rebuilt.graph_json == *hv_core::scan::to_canonical_json(&hv_core::scan::scan(&root)));
    eprintln!("warm snapshot rebuild {snap:?}; with the cache bypassed: {bypassed:?}");
    assert!(bypassed.is_err(), "a rebuild that bypassed the cache passed the check");
    if !cfg!(debug_assertions) {
        snap_verdict.unwrap();
    }
}

const SNAPSHOT_BUDGET_MS: u128 = 100;

/// A snapshot rebuild after one edit passes when it read at most two files and (in a release
/// build) took under `SNAPSHOT_BUDGET_MS`.
fn snapshot_verdict(c: hv_core::scan::files::Counts, took: std::time::Duration) -> Result<(), String> {
    if c.reads > 2 {
        return Err(format!("read {} files for a one-file edit", c.reads));
    }
    if !cfg!(debug_assertions) && took.as_millis() >= SNAPSHOT_BUDGET_MS {
        return Err(format!("took {took:?}, budget {SNAPSHOT_BUDGET_MS} ms"));
    }
    Ok(())
}
