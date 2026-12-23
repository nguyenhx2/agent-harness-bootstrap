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
//!     and the rule directories (`.cursor/rules`, `.kiro/steering`, ...);
//!   - the files of other AI tools that `tools::detect` reads (`.codex/hooks.json`,
//!     `.agents/skills/`, ...), as the table of tools lists them.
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
//! exist yet, which is where its creation shows up. Per-folder instruction files
//! can appear in ANY project folder, so every folder the scanner's nested search
//! reads (`instruction::nest_dirs`: no dot-directories, no vendored or build
//! trees, the same depth cap) is watched flat - not only the folders that held
//! one when the watch started. A folder created or moved in triggers a resync,
//! and a rebuild when it already holds an instruction file by the time its watch
//! is registered, so a quick `mkdir -p a/b && echo > a/b/AGENTS.md` is not lost
//! in the gap. A watcher error is reported and answered with a resync and a full
//! rebuild, never ignored. A first build runs before the first wait, so the
//! graph on disk is current from the start.
//!
//! At most NEST_WATCH_MAX folders are watched this way; past that (a huge
//! monorepo), folders beyond the cap are seen at the next rebuild instead.
//! Event-driven incremental caching is a separate item.

use crate::{instruction, scan, tools};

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

/// The most project folders watched for new per-folder instruction files. On
/// Linux each one is an inotify watch, a per-user budget shared with every other
/// program, so the viewer takes a bounded share of it.
const NEST_WATCH_MAX: usize = 4096;

/// The CLI entry point: rebuild until interrupted.
pub fn watch(root: PathBuf) -> Result<(), String> {
    println!("harness-view: watching {} (Ctrl+C to stop)", crate::paths::shown(&root));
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
        // A project folder created or moved in: it needs a watch of its own
        // before an instruction file inside it can be seen.
        let mut new_dir = false;
        let mut note = |res: notify::Result<notify::Event>, hit: &mut bool| match res {
            Ok(ev) => {
                *hit |= ev.paths.iter().any(|p| is_input(root, p, board.as_deref()));
                let made = matches!(
                    ev.kind,
                    notify::EventKind::Create(_)
                        | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                );
                new_dir |= made && ev.paths.iter().any(|p| is_nest_dir(root, p));
            }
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
        if !hit && !new_dir {
            continue;
        }
        // A batch may have created a directory that is now an input, or changed
        // where the board lives: re-register before rebuilding.
        let added = match resync(root, &mut watcher, &mut registered) {
            Ok(added) => added,
            Err(e) => {
                eprintln!("harness-view: could not re-register watches: {e}");
                Vec::new()
            }
        };
        // A file written into a new folder before its watch existed raised no
        // event of its own: look for it now.
        let names = instruction_names();
        let missed = added.iter().any(|d| names.iter().any(|n| d.join(n).is_file()));
        if hit || missed {
            on_rebuild(rebuild(root));
        }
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
    if tools::is_input(&rel) {
        return true;
    }
    // AGENTS.md / CLAUDE.md / GEMINI.md, at the root or in a project folder -
    // not inside tool state (a dot-directory) and not in vendored trees.
    // The folders are the ones the scanner's nested search reads.
    let parts: Vec<&str> = rel.split('/').collect();
    let file = parts.last().copied().unwrap_or("");
    let folders = &parts[..parts.len() - 1];
    instruction_names().contains(&file)
        && folders.len() < instruction::NEST_MAX_DEPTH
        && !folders.iter().any(|p| instruction::nest_skips(p))
}

/// Is `path` a real directory (not a link) that the nested instruction search
/// reads? Then it needs a watch of its own.
fn is_nest_dir(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else { return false };
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    !parts.is_empty()
        && parts.len() < instruction::NEST_MAX_DEPTH
        && !parts.iter().any(|p| instruction::nest_skips(p))
        && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// Make the registered watches match what the inputs need right now. Returns
/// the directories newly registered.
fn resync(
    root: &Path,
    watcher: &mut RecommendedWatcher,
    registered: &mut BTreeMap<PathBuf, bool>,
) -> Result<Vec<PathBuf>, String> {
    let board = board(root);
    // path -> recursive
    let mut want: BTreeMap<PathBuf, bool> = BTreeMap::new();
    // The root, flat: top-level instruction files, and the creation of docs/,
    // .cursor/ and the like.
    want.insert(root.to_path_buf(), false);
    let whole = input_dirs(board.as_deref()).into_iter().map(|d| (d, true));
    for (d, recursive) in whole.chain(tools::watch_dirs()) {
        let mut p = root.to_path_buf();
        for part in d.split('/') {
            p.push(part);
        }
        if p.is_dir() {
            *want.entry(p).or_default() |= recursive;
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
    // Every folder a per-folder instruction file may appear in, flat - whether
    // or not it holds one yet. One already under a recursive watch needs none.
    let recursive: Vec<PathBuf> = want.iter().filter(|(_, r)| **r).map(|(p, _)| p.clone()).collect();
    for dir in instruction::nest_dirs(root, NEST_WATCH_MAX) {
        if !recursive.iter().any(|r| dir.starts_with(r)) {
            want.entry(dir).or_insert(false);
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
    let mut added = Vec::new();
    for (p, rec) in want {
        if registered.contains_key(&p) {
            continue;
        }
        let mode = if rec { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
        watcher.watch(&p, mode).map_err(|e| format!("watch {}: {e}", crate::paths::shown(&p)))?;
        registered.insert(p.clone(), rec);
        added.push(p);
    }
    Ok(added)
}
