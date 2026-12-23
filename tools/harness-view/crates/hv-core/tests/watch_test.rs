//! Watch mode, end to end: a real watcher on a real directory. Each scanner
//! input kind is edited in turn and must produce a rebuild; a write to the
//! rebuild's own output and to a file the scanner never reads must not.
//!
//! Timing is the only fragile part of a test like this, so every wait is a
//! deadline on a channel rather than a fixed sleep: a rebuild that arrives early
//! ends the wait at once, and the generous ceiling only matters on failure.

use hv_core::watch;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

fn repo() -> PathBuf {
    let d = std::env::temp_dir().join(format!("hv-watch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    for sub in [".claude/agents", ".claude/state", "docs/tasks", "work/board/pending", "src/mod", "src/plain", "dist", ".cursor/rules"] {
        fs::create_dir_all(d.join(sub)).unwrap();
    }
    fs::write(d.join(".claude/agents/app.md"), "---\nname: app\n---\n").unwrap();
    fs::write(
        d.join(".claude/settings.json"),
        "{\"env\": {\"TASK_BOARD_DIR\": \"work/board\"}}\n",
    )
    .unwrap();
    fs::write(d.join(".claude/state/code-graph.json"), "{\"modules\":[],\"edges\":[]}").unwrap();
    fs::write(d.join("AGENTS.md"), "# contract\n").unwrap();
    fs::write(d.join("src/mod/CLAUDE.md"), "# module contract\n").unwrap();
    fs::write(d.join(".cursor/rules/x.mdc"), "rule\n").unwrap();
    fs::write(d.join("docs/tasks/TASK-1.md"), "# t\n").unwrap();
    fs::write(d.join("work/board/pending/T-1.md"), "# t\n").unwrap();
    fs::write(d.join("src/main.rs"), "fn main() {}\n").unwrap();
    d.canonicalize().unwrap()
}

/// Wait for the next rebuild, draining any that are already queued first so a
/// late echo of an earlier edit cannot satisfy this one.
fn expect_rebuild(rx: &mpsc::Receiver<()>, what: &str, edit: impl FnOnce()) {
    while rx.recv_timeout(Duration::from_millis(400)).is_ok() {}
    edit();
    assert!(
        rx.recv_timeout(Duration::from_secs(10)).is_ok(),
        "editing {what} did not trigger a rebuild"
    );
}

fn expect_quiet(rx: &mpsc::Receiver<()>, what: &str, edit: impl FnOnce()) {
    // Longer than a debounce and a rebuild on a slow machine: a late echo of the edit before this one
    // would look like the answer to this one.
    while rx.recv_timeout(Duration::from_millis(2000)).is_ok() {}
    edit();
    assert!(
        rx.recv_timeout(Duration::from_millis(1500)).is_err(),
        "writing {what} triggered a rebuild, but the scanner does not read it"
    );
}

#[test]
fn every_watched_input_kind_triggers_a_rebuild() {
    let root = repo();
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (r, s) = (root.clone(), stop.clone());
    let worker = std::thread::spawn(move || {
        watch::run(&r, move |res| {
            res.unwrap();
            let _ = tx.send(());
        }, &s)
    });
    // the first build happens before any event
    assert!(rx.recv_timeout(Duration::from_secs(10)).is_ok(), "no initial build");
    assert!(root.join(".claude/state/harness-graph.json").is_file());

    let w = |p: &str, s: &str| {
        let path: &Path = &root.join(p);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, s).unwrap();
    };
    expect_rebuild(&rx, "an agent under .claude/", || w(".claude/agents/app.md", "---\nname: app\nmodel: x\n---\n"));
    expect_rebuild(&rx, "a checklist in a new .claude/review/", || w(".claude/review/security-review.md", "# c\n"));
    expect_rebuild(&rx, ".claude/settings.json", || w(".claude/settings.json", "{\"env\": {\"TASK_BOARD_DIR\": \"work/board\"}, \"x\": 1}\n"));
    expect_rebuild(&rx, ".claude/state/code-graph.json", || w(".claude/state/code-graph.json", "{\"modules\":[{\"id\":\"src\"}],\"edges\":[]}"));
    expect_rebuild(&rx, "the root AGENTS.md", || w("AGENTS.md", "# contract, edited\n"));
    expect_rebuild(&rx, "a per-folder CLAUDE.md", || w("src/mod/CLAUDE.md", "# module contract, edited\n"));
    expect_rebuild(&rx, "a .cursor/rules file", || w(".cursor/rules/x.mdc", "rule, edited\n"));
    expect_rebuild(&rx, "a docs/tasks file", || w("docs/tasks/TASK-1.md", "# t, edited\n"));
    expect_rebuild(&rx, "a task on the custom TASK_BOARD_DIR board", || w("work/board/pending/T-1.md", "# t, edited\n"));
    // two levels that did not exist when the watch started
    expect_rebuild(&rx, "a .kiro/steering file created after start", || w(".kiro/steering/p.md", "steer\n"));
    expect_rebuild(&rx, "an edit inside that new directory", || w(".kiro/steering/p.md", "steer, edited\n"));

    // per-folder instruction files in folders that held none when the watch began
    expect_rebuild(&rx, "an AGENTS.md in an existing folder that had none", || w("src/plain/AGENTS.md", "# plain\n"));
    expect_rebuild(&rx, "an edit to it", || w("src/plain/AGENTS.md", "# plain, edited\n"));
    expect_rebuild(&rx, "an AGENTS.md in a folder created with it", || w("src/module/AGENTS.md", "# module\n"));
    expect_rebuild(&rx, "a CLAUDE.md two new folders deep", || w("lib/a/b/CLAUDE.md", "# b\n"));
    expect_rebuild(&rx, "an edit to it", || w("lib/a/b/CLAUDE.md", "# b, edited\n"));
    expect_quiet(&rx, "an AGENTS.md in a build tree the scanner skips", || w("dist/AGENTS.md", "# built\n"));

    // a file of another AI tool, in a folder made with it
    expect_rebuild(&rx, "a .codex/hooks.json", || w(".codex/hooks.json", "{}\n"));

    expect_quiet(&rx, "the rebuild's own harness-graph.json", || w(".claude/state/harness-graph.json", "{}"));
    expect_quiet(&rx, "a source file", || w("src/main.rs", "fn main() { }\n"));

    stop.store(true, Ordering::Relaxed);
    worker.join().unwrap().unwrap();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_input_predicate_matches_the_scanner() {
    let root = Path::new("/r");
    let yes = |p: &str| watch::is_input(root, &root.join(p), Some("work/board"));
    for p in [
        ".claude/agents/a.md", ".claude/review/a.md", ".claude/settings.json", ".claude/state/code-graph.json",
        "AGENTS.md", "CLAUDE.md", "GEMINI.md", "src/deep/CLAUDE.md", ".cursor/rules/x.mdc",
        ".cursor", ".kiro/steering/p.md", ".agents/rules/x.md", ".agent/rules/x.md",
        "docs/specs/x.md", "docs", "work/board/pending/T.md", "work", ".claude",
        "a/b/c/d/e/f/g/AGENTS.md", ".codex/hooks.json", ".agents/skills/x/SKILL.md", "opencode.json",
    ] {
        assert!(yes(p), "{p} is a scanner input");
    }
    for p in [
        ".claude/state/harness-graph.json", ".claude/state/toggle-journal.json", ".claude/state",
        "src/main.rs", "README.md", ".git/index", ".github/CLAUDE.md", "node_modules/x/AGENTS.md",
        ".agent-base/tasks/x.md", "dist/AGENTS.md", "build/x/CLAUDE.md", "venv/AGENTS.md",
        // deeper than the scanner's nested search reads
        "a/b/c/d/e/f/g/h/AGENTS.md",
    ] {
        assert!(!yes(p), "{p} is not a scanner input");
    }
}
