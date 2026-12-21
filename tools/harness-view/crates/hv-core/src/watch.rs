//! Watch mode: rebuild the harness graph whenever one of the scanner's INPUTS
//! changes, and only then.
//!
//! The inputs are what `scan::scan` reads, not a guess at it:
//!   - everything under `.claude/`, except `.claude/state/` - which is where the
//!     rebuild writes its own output, so watching it would re-trigger forever -
//!     with the one exception the scanner reads from there,
//!     `.claude/state/code-graph.json`;
//!   - `docs/` (the task board and the specs);
//!   - the orchestrator-kit board: `env.TASK_BOARD_DIR` from settings.json when
//!     it is set, else `.agent-base/tasks`;
//!   - the instruction files of `instruction::FILES`: `AGENTS.md`, `CLAUDE.md`
//!     and `GEMINI.md` at the root, their per-folder copies anywhere below it,
//!     and the rule directories (`.cursor/rules`, `.kiro/steering`, ...).
//!
//! It used to watch `.claude/`, `docs/` and `.agent-base/` only, ignore all of
//! `.claude/state/`, register only the directories that existed at start, and
//! drop watcher errors on the floor. So a new code graph, an edited AGENTS.md,
//! a custom board, a nested CLAUDE.md, a `.cursor/rules` created after start
//! all went unnoticed until something else happened to change.
//!
//! The watch set is recomputed after every batch of events, so a directory
//! created later is picked up: the root itself is watched (not recursively) and
//! so is the nearest existing ancestor of every input directory that does not
//! exist yet, which is where its creation shows up. A watcher error is reported
//! and answered with a resync and a full rebuild, never ignored. A first build
//! runs before the first wait, so the graph on disk is current from the start.
//!
//! What it still cannot see: a per-folder CLAUDE.md created in a directory that
//! held none when the watch set was last computed is picked up at the next
//! rebuild, not at once. Event-driven incremental caching is a separate item.

use crate::{instruction, scan};

/// The app's watcher: reports changed inputs instead of rebuilding the graph file.
pub mod watcher;
use notify::{recommended_watcher, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long a burst of events is collected before one rebuild answers it.
const DEBOUNCE: Duration = Duration::from_millis(300);

/// The CLI entry point: rebuild until interrupted.
pub fn watch(root: PathBuf) -> Result<(), String> {
    println!("harness-view: watching {} (Ctrl+C to stop)", root.display());
    run(
        &root,
        |r| match r {
            Ok((n, m)) => println!("harness-view: rebuilt ({n} nodes, {m} edges)"),
            Err(e) => eprintln!("harness-view: rebuild failed: {e}"),
        },
        &AtomicBool::new(false),
    )
}

/// The watch loop. `on_rebuild` is called after every rebuild (the first one
/// included) with its node and edge counts; the loop ends when `stop` is set.
pub fn run(
    root: &Path,
    mut on_rebuild: impl FnMut(Result<(usize, usize), String>),
    stop: &AtomicBool,
) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let mut watcher = recommended_watcher(tx).map_err(|e| e.to_string())?;
    let mut registered: BTreeMap<PathBuf, bool> = BTreeMap::new();
    resync(root, &mut watcher, &mut registered)?;
    on_rebuild(rebuild(root));

    while !stop.load(Ordering::Relaxed) {
        let first = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(ev) => ev,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let board = board(root);
        let mut hit = false;
        let note = |res: notify::Result<notify::Event>, hit: &mut bool| match res {
            Ok(ev) => *hit |= ev.paths.iter().any(|p| is_input(root, p, board.as_deref())),
            Err(e) => {
                // A lost event is a change nobody saw: say so, and rebuild.
                eprintln!("harness-view: watcher error ({e}) - resynchronising");
                *hit = true;
            }
        };
        note(first, &mut hit);
        let deadline = Instant::now() + DEBOUNCE;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match rx.recv_timeout(left) {
                Ok(ev) => note(ev, &mut hit),
                Err(_) => break,
            }
        }
        if !hit {
            continue;
        }
        // A batch may have created a directory that is now an input, or changed
        // where the board lives: re-register before rebuilding.
        if let Err(e) = resync(root, &mut watcher, &mut registered) {
            eprintln!("harness-view: could not re-register watches: {e}");
        }
        on_rebuild(rebuild(root));
    }
    Ok(())
}

fn rebuild(root: &Path) -> Result<(usize, usize), String> {
    scan::scan_to_file(root, None).map(|(n, m, _)| (n, m)).map_err(|e| e.to_string())
}

/// The board directory, repo-relative, as the scanner resolves it.
fn board(root: &Path) -> Option<String> {
    let settings = std::fs::read_to_string(root.join(".claude").join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let from_env = settings
        .as_ref()
        .and_then(|v| v.get("env"))
        .and_then(|e| e.get("TASK_BOARD_DIR"))
        .is_some();
    // scan::board_dir answers only for a directory that exists; the watch also
    // needs to know where a configured one WILL be, so it can see it appear.
    scan::board_dir(root, settings.as_ref()).or_else(|| {
        if from_env {
            settings
                .as_ref()
                .and_then(|v| v["env"]["TASK_BOARD_DIR"].as_str())
                .map(|d| d.replace('\\', "/").trim_matches('/').to_string())
                .filter(|d| !d.is_empty() && !d.contains(':') && !d.split('/').any(|s| s == ".."))
        } else {
            Some(".agent-base/tasks".to_string())
        }
    })
}

/// Directories (repo-relative) whose whole subtree is input.
fn input_dirs(board: Option<&str>) -> Vec<String> {
    let mut dirs = vec![".claude".to_string(), "docs".to_string()];
    for s in instruction::FILES {
        if !s.ext.is_empty() {
            dirs.push(s.path.to_string());
        }
    }
    if let Some(b) = board {
        dirs.push(b.to_string());
    }
    dirs
}

/// Instruction file names that count wherever they sit (root or per-folder).
fn instruction_names() -> Vec<&'static str> {
    instruction::FILES
        .iter()
        .filter(|s| s.kind == "instruction" && s.ext.is_empty())
        .map(|s| s.path)
        .collect()
}

/// Is this changed path something the scanner reads (or a directory on the way
/// to one)? `path` is absolute, as the watcher reports it.
pub fn is_input(root: &Path, path: &Path, board: Option<&str>) -> bool {
    let Ok(rel) = path.strip_prefix(root) else { return false };
    let rel = rel.to_string_lossy().replace('\\', "/");
    if rel.is_empty() {
        return false;
    }
    // The rebuild's own output, the journal and the lock live here.
    if rel == ".claude/state" || rel.starts_with(".claude/state/") {
        return rel == ".claude/state/code-graph.json";
    }
    for d in input_dirs(board) {
        // inside an input dir, the dir itself, or a directory on the way to it
        if rel == d || rel.starts_with(&format!("{d}/")) || d.starts_with(&format!("{rel}/")) {
            return true;
        }
    }
    // AGENTS.md / CLAUDE.md / GEMINI.md, at the root or in a project folder -
    // not inside tool state (a dot-directory) and not in vendored trees.
    let parts: Vec<&str> = rel.split('/').collect();
    let file = parts.last().copied().unwrap_or("");
    instruction_names().contains(&file)
        && !parts[..parts.len() - 1]
            .iter()
            .any(|p| p.starts_with('.') || matches!(*p, "node_modules" | "target" | "vendor"))
}

/// Make the registered watches match what the inputs need right now.
fn resync(
    root: &Path,
    watcher: &mut RecommendedWatcher,
    registered: &mut BTreeMap<PathBuf, bool>,
) -> Result<(), String> {
    let board = board(root);
    // path -> recursive
    let mut want: BTreeMap<PathBuf, bool> = BTreeMap::new();
    // The root, flat: top-level instruction files, and the creation of docs/,
    // .cursor/ and the like.
    want.insert(root.to_path_buf(), false);
    for d in input_dirs(board.as_deref()) {
        let mut p = root.to_path_buf();
        for part in d.split('/') {
            p.push(part);
        }
        if p.is_dir() {
            want.insert(p, true);
            continue;
        }
        // Not there yet: watch the nearest ancestor that is, flat, to see it made.
        let mut a = p.parent().map(Path::to_path_buf);
        while let Some(dir) = a {
            if dir == root || !dir.starts_with(root) {
                break;
            }
            if dir.is_dir() {
                want.entry(dir).or_insert(false);
                break;
            }
            a = dir.parent().map(Path::to_path_buf);
        }
    }
    // Per-folder instruction copies: their folders, flat.
    for (_, _, rel) in instruction::found(root) {
        if let Some((dir, _)) = rel.rsplit_once('/') {
            let mut p = root.to_path_buf();
            for part in dir.split('/') {
                p.push(part);
            }
            if p.is_dir() {
                want.entry(p).or_insert(false);
            }
        }
    }
    // Drop what is gone or changed mode, add what is new.
    let stale: Vec<PathBuf> = registered
        .iter()
        .filter(|(p, rec)| want.get(*p) != Some(*rec) || !p.is_dir())
        .map(|(p, _)| p.clone())
        .collect();
    for p in stale {
        let _ = watcher.unwatch(&p);
        registered.remove(&p);
    }
    for (p, rec) in want {
        if registered.contains_key(&p) {
            continue;
        }
        let mode = if rec { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
        watcher.watch(&p, mode).map_err(|e| format!("watch {}: {e}", p.display()))?;
        registered.insert(p, rec);
    }
    Ok(())
}
