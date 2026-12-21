//! The scan's view of the disk: file texts and directory listings, kept between scans of one
//! repository (IMPLEMENTATION.md section 8, issue #92).
//!
//! A clean scan reads everything, and the files the collectors are known to read are read first
//! by a bounded pool of worker threads. An incremental scan (`Files::changed`) is told which
//! paths the watcher saw change:
//!
//! - a path named by the watcher is always read again, whatever its size and time say;
//! - under a named directory (a folder created, renamed or deleted), a file is read again only
//!   when its size or modification time differ from what was read;
//! - every other entry is trusted: the watcher covers every input the scan reads.
//!
//! A path outside the root, or no list at all (a watcher error, a Reload), means nothing is
//! trusted and the next scan is clean. Only these two kinds of call are cached; a single `is_file`
//! or `is_dir` stays a live call, which is always right.

use crate::instruction::Spec;
use crate::refs;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Worker threads for the first read of a clean scan.
pub const MAX_WORKERS: usize = 8;

/// One directory entry. `is_file` and `is_dir` follow links, like `Path::is_file`.
#[derive(Debug, Clone)]
pub struct Entry {
    /// None when the name is not UTF-8.
    pub name: Option<String>,
    pub path: PathBuf,
    pub is_file: bool,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
struct Text {
    /// Whether `fs::metadata` answered when the file was read.
    exists: bool,
    size: u64,
    time: Option<SystemTime>,
    /// None when the file cannot be read as UTF-8 text (what `read_to_string` refuses).
    text: Option<Arc<str>>,
}

/// The instruction files `instruction::found` lists.
pub type Found = Vec<(&'static Spec, String, String)>;
type RefSet = std::collections::BTreeSet<(&'static str, String)>;
/// Per source file: the text read, the inventory key, and the references found.
type RefMemo = HashMap<String, (Arc<str>, u64, Arc<RefSet>)>;

/// Per file and parser: the text parsed and what the parser made of it.
type ParseMemo = HashMap<(String, &'static str), (Arc<str>, Arc<dyn Any + Send + Sync>)>;

/// What one scan read, for the tests and the log.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub reads: usize,
    pub listings: usize,
}

pub struct Files {
    root: PathBuf,
    texts: RefCell<HashMap<String, Text>>,
    dirs: RefCell<HashMap<String, Option<Arc<Vec<Entry>>>>>,
    found: RefCell<Option<Arc<Found>>>,
    /// Per source file: the text the references were read from, the inventory they were
    /// resolved against, and the result.
    refs: RefCell<RefMemo>,
    parsed: RefCell<ParseMemo>,
    /// The known inputs have been read once; until `clear`, new ones are read as they are met.
    primed: Cell<bool>,
    counts: Cell<Counts>,
}

/// The key of an absolute path under `root`: relative, `/`-separated. None outside the root.
fn key_of(root: &Path, p: &Path) -> Option<String> {
    let rel = match p.strip_prefix(root) {
        Ok(r) => r.to_string_lossy().replace('\\', "/"),
        Err(_) => {
            // The watcher may report `C:\x` for a root canonicalised as `\\?\C:\x`, or the reverse.
            let plain = |q: &Path| q.to_str().map(|s| s.strip_prefix(r"\\?\").unwrap_or(s).replace('\\', "/"));
            let (r, q) = (plain(root)?, plain(p)?);
            let rest = q.strip_prefix(r.trim_end_matches('/'))?;
            if !rest.is_empty() && !rest.starts_with('/') {
                return None;
            }
            rest.trim_start_matches('/').to_string()
        }
    };
    Some(rel.trim_end_matches('/').to_string())
}

fn stat(p: &Path) -> (u64, Option<SystemTime>) {
    match std::fs::metadata(p) {
        Ok(m) => (m.len(), m.modified().ok()),
        Err(_) => (0, None),
    }
}

fn read(p: &Path) -> Text {
    let (exists, size, time) = match std::fs::metadata(p) {
        Ok(m) => (true, m.len(), m.modified().ok()),
        Err(_) => (false, 0, None),
    };
    let text = std::fs::read_to_string(p).ok().map(Arc::from);
    Text { exists, size, time, text }
}

fn list(dir: &Path) -> Option<Arc<Vec<Entry>>> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut out = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        let (is_file, is_dir) = match e.file_type() {
            // A link is followed, as `Path::is_file` follows it.
            Ok(t) if !t.is_symlink() => (t.is_file(), t.is_dir()),
            _ => match std::fs::metadata(&path) {
                Ok(m) => (m.is_file(), m.is_dir()),
                Err(_) => (false, false),
            },
        };
        out.push(Entry { name: e.file_name().to_str().map(String::from), path, is_file, is_dir });
    }
    Some(Arc::new(out))
}

impl Files {
    pub fn new(root: &Path) -> Files {
        Files {
            root: root.to_path_buf(),
            texts: RefCell::default(),
            dirs: RefCell::default(),
            found: RefCell::default(),
            refs: RefCell::default(),
            parsed: RefCell::default(),
            primed: Cell::new(false),
            counts: Cell::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What was read from disk since the last `take_counts`.
    pub fn take_counts(&self) -> Counts {
        self.counts.take()
    }

    fn key(&self, p: &Path) -> String {
        key_of(&self.root, p).unwrap_or_else(|| p.to_string_lossy().into_owned())
    }

    /// `fs::read_to_string(p).ok()`, from the cache when it can be trusted.
    pub fn text(&self, p: &Path) -> Option<Arc<str>> {
        let k = self.key(p);
        if let Some(t) = self.texts.borrow().get(&k) {
            return t.text.clone();
        }
        let t = read(p);
        let mut c = self.counts.get();
        c.reads += 1;
        self.counts.set(c);
        let out = t.text.clone();
        self.texts.borrow_mut().insert(k, t);
        out
    }

    /// The size of `p` as it was when its text was read (`fs::metadata(p).len()`), None when
    /// it does not exist.
    pub fn size(&self, p: &Path) -> Option<u64> {
        self.text(p);
        self.texts.borrow().get(&self.key(p)).and_then(|t| t.exists.then_some(t.size))
    }

    /// `fs::read_dir(dir)`, every entry, from the cache when it can be trusted.
    pub fn list(&self, dir: &Path) -> Option<Arc<Vec<Entry>>> {
        let k = self.key(dir);
        if let Some(l) = self.dirs.borrow().get(&k) {
            return l.clone();
        }
        let l = list(dir);
        let mut c = self.counts.get();
        c.listings += 1;
        self.counts.set(c);
        self.dirs.borrow_mut().insert(k, l.clone());
        l
    }

    /// `instruction::found(root)`, kept until an instruction file or a folder changes.
    pub fn found(&self) -> Arc<Found> {
        if let Some(f) = self.found.borrow().as_ref() {
            return f.clone();
        }
        let f = Arc::new(crate::instruction::found(&self.root));
        *self.found.borrow_mut() = Some(f.clone());
        f
    }

    /// `refs::references(text, inv)` for the file at `key`, kept while neither the text nor
    /// the inventory (`inv_key`) changes.
    pub fn references(&self, key: &str, text: &Arc<str>, inv: &refs::Inventory, inv_key: u64) -> Arc<RefSet> {
        if let Some((t, k, r)) = self.refs.borrow().get(key) {
            if *k == inv_key && Arc::ptr_eq(t, text) {
                return r.clone();
            }
        }
        let r = Arc::new(refs::references(text, inv));
        self.refs.borrow_mut().insert(key.to_string(), (text.clone(), inv_key, r.clone()));
        r
    }

    /// `parse(text)` for the file at `p`, kept while its text does not change. `tag` names the
    /// parser; one file can be read by several.
    pub fn parsed<T: Any + Send + Sync>(&self, tag: &'static str, p: &Path, parse: fn(&str) -> T) -> (Arc<str>, Arc<T>) {
        let text = self.text(p).unwrap_or_else(|| Arc::from(""));
        let k = (self.key(p), tag);
        if let Some((t, v)) = self.parsed.borrow().get(&k) {
            if Arc::ptr_eq(t, &text) {
                if let Ok(v) = v.clone().downcast::<T>() {
                    return (text, v);
                }
            }
        }
        let v = Arc::new(parse(&text));
        self.parsed.borrow_mut().insert(k, (text.clone(), v.clone()));
        (text, v)
    }

    /// Whether the known inputs were read since the cache was last emptied; `prime` records it.
    pub fn primed(&self) -> bool {
        self.primed.get()
    }

    pub fn prime(&self) {
        self.primed.set(true);
    }

    /// Read `paths` (absolute) with up to `MAX_WORKERS` threads and keep them. Only for files not
    /// cached yet.
    pub fn prefetch(&self, paths: Vec<PathBuf>) {
        let todo: Vec<(String, PathBuf)> = {
            let texts = self.texts.borrow();
            let mut seen = BTreeSet::new();
            paths
                .into_iter()
                .map(|p| (self.key(&p), p))
                .filter(|(k, _)| !texts.contains_key(k) && seen.insert(k.clone()))
                .collect()
        };
        if todo.is_empty() {
            return;
        }
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, MAX_WORKERS);
        let chunk = todo.len().div_ceil(workers).max(16);
        let read_all: Vec<(String, Text)> = std::thread::scope(|s| {
            let handles: Vec<_> = todo
                .chunks(chunk)
                .map(|part| s.spawn(move || part.iter().map(|(k, p)| (k.clone(), read(p))).collect::<Vec<_>>()))
                .collect();
            handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        });
        let mut c = self.counts.get();
        c.reads += read_all.len();
        self.counts.set(c);
        self.texts.borrow_mut().extend(read_all);
    }

    /// Forget everything: the next scan is clean.
    pub fn clear(&mut self) {
        self.texts.get_mut().clear();
        self.dirs.get_mut().clear();
        *self.found.get_mut() = None;
        self.refs.get_mut().clear();
        self.parsed.get_mut().clear();
        self.primed.set(false);
    }

    /// The watcher saw `paths` (absolute) change. Returns false, after clearing everything, when
    /// the list cannot be trusted to be complete: empty, or naming a path outside the root.
    pub fn changed(&mut self, paths: &[PathBuf]) -> bool {
        if paths.is_empty() {
            self.clear();
            return false;
        }
        let mut keys = Vec::new();
        for p in paths {
            match key_of(&self.root, p) {
                Some(k) => keys.push(k),
                None => {
                    self.clear();
                    return false;
                }
            }
        }
        let instruction_names: Vec<&str> =
            crate::instruction::FILES.iter().filter(|s| s.kind == "instruction" && s.ext.is_empty()).map(|s| s.path).collect();
        let instruction_dirs: Vec<&str> =
            crate::instruction::FILES.iter().filter(|s| s.kind == "instruction" && !s.ext.is_empty()).map(|s| s.path).collect();
        for k in keys {
            if k.is_empty() {
                // The root itself: nothing can be trusted.
                self.clear();
                return false;
            }
            let under = |x: &str| x == k || x.starts_with(&format!("{k}/"));
            let abs = self.root.join(&k);
            // The named path is always read again.
            self.texts.get_mut().remove(&k);
            // Below a named folder, size and time decide.
            let root = self.root.clone();
            self.texts.get_mut().retain(|x, t| {
                if !under(x) {
                    return true;
                }
                let (size, time) = stat(&root.join(x));
                size == t.size && time.is_some() && time == t.time
            });
            let texts = self.texts.get_mut();
            self.parsed.get_mut().retain(|(x, _), _| texts.contains_key(x));
            self.refs.get_mut().retain(|x, _| texts.contains_key(x));
            // A listing of the path, of anything under it, and of its parent.
            let parent = match k.rsplit_once('/') {
                Some((p, _)) => p.to_string(),
                None => String::new(),
            };
            self.dirs.get_mut().retain(|x, _| !under(x) && *x != parent);
            // A folder created or removed on the way, when the watcher named only the file in it:
            // an ancestor's listing that disagrees with the disk about its child goes too.
            let mut child = parent.clone();
            while let Some((up, name)) = child.rsplit_once('/') {
                let (up, name) = (up.to_string(), name.to_string());
                let stale = self.dirs.get_mut().get(&up).is_some_and(|l| {
                    let listed = l.as_ref().is_some_and(|l| l.iter().any(|e| e.name.as_deref() == Some(name.as_str())));
                    listed != std::fs::symlink_metadata(self.root.join(&child)).is_ok()
                });
                if stale {
                    self.dirs.get_mut().remove(&up);
                }
                child = up;
            }
            if !child.is_empty() {
                let stale = self.dirs.get_mut().get("").is_some_and(|l| {
                    let listed = l.as_ref().is_some_and(|l| l.iter().any(|e| e.name.as_deref() == Some(child.as_str())));
                    listed != std::fs::symlink_metadata(self.root.join(&child)).is_ok()
                });
                if stale {
                    self.dirs.get_mut().remove("");
                }
            }
            let name = k.rsplit('/').next().unwrap_or(&k);
            let is_file = abs.is_file();
            if !is_file
                || instruction_names.contains(&name)
                || instruction_dirs.iter().any(|d| k == *d || k.starts_with(&format!("{d}/")) || d.starts_with(&format!("{k}/")))
            {
                *self.found.get_mut() = None;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_relative_and_slashed() {
        let root = Path::new(r"C:\repo");
        assert_eq!(key_of(root, &root.join(".claude").join("agents").join("a.md")).as_deref(), Some(".claude/agents/a.md"));
        assert_eq!(key_of(root, Path::new(r"D:\other\x.md")), None);
        assert_eq!(key_of(root, Path::new(r"C:\repository\x.md")), None);
        if cfg!(windows) {
            assert_eq!(key_of(Path::new(r"\\?\C:\repo"), Path::new(r"C:\repo\docs\a.md")).as_deref(), Some("docs/a.md"));
            assert_eq!(key_of(root, Path::new(r"\\?\C:\repo\docs\a.md")).as_deref(), Some("docs/a.md"));
        }
    }
}
