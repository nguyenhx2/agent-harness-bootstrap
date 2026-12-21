//! Slice A3 performance budget (issue #92): on a generated harness of about 2,000 nodes, a cold
//! scan takes under 500 ms and a warm one - after the watcher names one changed file - under
//! 50 ms, in a release build (`cargo test --release -p hv-core --test perf`). A debug build is
//! too slow for absolute budgets, so there the test checks what the budget rests on: a warm
//! scan reads only the changed file, and is faster than a cold one. Either way
//! the warm graph must equal a clean scan, and bypassing the cache turns the test red.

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

    // The whole snapshot (scan, assessment, typed model), for the record: the assessment is not
    // cached and is reported, not budgeted, here.
    let mut svc = hv_core::snapshot::SnapshotService::open(&root).unwrap();
    let p = root.join(".claude/agents/seat-0007.md");
    let old = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, format!("{old}\nOne more line.\n")).unwrap();
    let t = Instant::now();
    svc.rebuild(&[p]).unwrap();
    let snap = t.elapsed();
    let g = hv_core::scan::scan(&root);
    let t = Instant::now();
    let _ = hv_core::assess::assess(&root, &g);
    eprintln!("warm snapshot rebuild {snap:?}, of which the assessment about {:?}", t.elapsed());
}
