//! The repository as the app sees it at one moment: the graph, its typed model and the
//! assessment, built together so every page reads one consistent state (IMPLEMENTATION.md
//! sections 3.2 and 8).
//!
//! `SnapshotService` owns the current snapshot. A rebuild that fails keeps the previous snapshot
//! and records why in `diagnostics`, so a half-written file never blanks the window.
//!
//! The service keeps what the scan read (`scan::Files`) between builds. `rebuild` with the paths
//! the watcher reported reads those again and trusts the rest; with no paths (a watcher error, a
//! Reload) it starts from nothing. Either way the graph is the bytes a clean scan gives
//! (`tests/incremental.rs`). The assessment is computed whole every time.

use crate::model::Graph;
use crate::scan::Files;
use crate::{assess, scan, tools};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Snapshot {
    /// Increases with every successful build of this service.
    pub generation: u64,
    pub root: PathBuf,
    pub graph: Arc<Value>,
    /// The graph exactly as `harness-view scan` writes it.
    pub graph_json: Arc<str>,
    pub model: Arc<Graph>,
    /// Exactly what `harness-view assess --json` prints for this root.
    pub assessment: Arc<Value>,
    /// Which AI tools the harness works with: exactly what `harness-view tools --json` prints.
    pub tools: Arc<Value>,
    /// Why the last rebuild failed, when it did; the data above is then the previous build's.
    pub diagnostics: Vec<String>,
}

impl Snapshot {
    /// The snapshot of no repository: generation 0, an empty graph and no assessment. Pages that
    /// do not need a repository are built from it.
    pub fn empty() -> Snapshot {
        Snapshot {
            generation: 0,
            root: PathBuf::new(),
            graph: Arc::new(Value::Null),
            graph_json: Arc::from(""),
            model: Arc::new(Graph::default()),
            assessment: Arc::new(Value::Null),
            tools: Arc::new(Value::Null),
            diagnostics: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CoreError {
    /// The folder does not exist or cannot be read.
    NotFound(PathBuf),
    /// The folder has no `.claude/`: not a harness.
    NoHarness(PathBuf),
    /// The scanner or the assessor panicked on this repository's content.
    Failed(String),
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CoreError::NotFound(p) => write!(f, "{} does not exist or cannot be read", crate::paths::shown(p)),
            CoreError::NoHarness(p) => write!(f, "{} has no .claude/ folder", crate::paths::shown(p)),
            CoreError::Failed(e) => write!(f, "the scan failed: {e}"),
        }
    }
}

impl std::error::Error for CoreError {}

/// The canonical form of `root` when it can be opened: a folder that is there and holds `.claude/`.
pub fn check_root(root: &Path) -> Result<PathBuf, CoreError> {
    let real = root.canonicalize().map_err(|_| CoreError::NotFound(root.to_path_buf()))?;
    if !real.is_dir() {
        return Err(CoreError::NotFound(root.to_path_buf()));
    }
    if !real.join(".claude").is_dir() {
        return Err(CoreError::NoHarness(root.to_path_buf()));
    }
    Ok(real)
}

pub struct SnapshotService {
    root: PathBuf,
    current: Arc<Snapshot>,
    files: Files,
}

impl SnapshotService {
    /// Open `root` and build its first snapshot.
    pub fn open(root: &Path) -> Result<SnapshotService, CoreError> {
        // The same root the CLI uses, so the assessment is the same bytes.
        let root = root.canonicalize().map_err(|_| CoreError::NotFound(root.to_path_buf()))?;
        let mut files = Files::new(&root);
        let snap = build(&root, 1, &mut files)?;
        Ok(SnapshotService { root, current: Arc::new(snap), files })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What the builds since the last call read from disk.
    pub fn take_counts(&mut self) -> scan::files::Counts {
        self.files.take_counts()
    }

    pub fn current(&self) -> Arc<Snapshot> {
        self.current.clone()
    }

    /// Build again after `changed` (absolute paths; empty means "everything", as after a watcher
    /// error or a Reload, and nothing read before is trusted). On failure the previous snapshot
    /// stays current with the reason added to its diagnostics, and the error is returned.
    pub fn rebuild(&mut self, changed: &[PathBuf]) -> Result<Arc<Snapshot>, CoreError> {
        // False when the list cannot be trusted; the cache is then empty and the scan clean.
        self.files.changed(changed);
        match build(&self.root, self.current.generation + 1, &mut self.files) {
            Ok(s) => {
                self.current = Arc::new(s);
                Ok(self.current.clone())
            }
            Err(e) => {
                let mut kept = (*self.current).clone();
                kept.diagnostics = vec![e.to_string()];
                self.current = Arc::new(kept);
                Err(e)
            }
        }
    }
}

fn build(root: &Path, generation: u64, files: &mut Files) -> Result<Snapshot, CoreError> {
    if !root.is_dir() {
        return Err(CoreError::NotFound(root.to_path_buf()));
    }
    if !root.join(".claude").is_dir() {
        return Err(CoreError::NoHarness(root.to_path_buf()));
    }
    // Repository text reaches every line of the scanner; a panic there must cost one rebuild,
    // not the window.
    let fx = &*files;
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let graph = scan::scan_with(fx);
        let assessment = assess::assess_cached(fx, &graph, None);
        let tools = tools::to_json(&tools::detect(fx));
        (graph, assessment, tools)
    }));
    if built.is_err() {
        // Whatever the scan held may be half of a state; the next build starts from nothing.
        files.clear();
    }
    let (graph, assessment, tools) = built.map_err(|p| {
        let msg = p
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".into());
        CoreError::Failed(msg)
    })?;
    let graph_json: Arc<str> = Arc::from(scan::to_canonical_json(&graph));
    Ok(Snapshot {
        generation,
        root: root.to_path_buf(),
        model: Arc::new(Graph::from_value(&graph)),
        graph: Arc::new(graph),
        graph_json,
        assessment: Arc::new(assessment),
        tools: Arc::new(tools),
        diagnostics: Vec::new(),
    })
}
