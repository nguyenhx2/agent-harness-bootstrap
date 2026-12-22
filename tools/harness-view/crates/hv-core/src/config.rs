//! The app's settings, `config.json` in the data folder (IMPLEMENTATION.md section 3.2).
//!
//! Complete from the first slice, so no later slice edits this file: every section a later page
//! needs is here already. Every field has a default and unknown keys are ignored, so a config
//! written by a newer or older version still loads. Per-repository choices (the activity opt-in
//! above all) live here, keyed by `paths::root_id`, and never in the repository: one person's
//! choice must not travel through git to a colleague (ADR 0005).

use crate::{paths, store};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// "system", "en" or "ja".
    pub language: String,
    /// "system", "light" or "dark".
    pub theme: String,
    /// "default" or "software".
    pub renderer: String,
    /// Most recent first, at most `MAX_RECENT`.
    pub recent_roots: Vec<PathBuf>,
    pub last_root: Option<PathBuf>,
    pub window: Option<WindowGeometry>,
    pub last_page: String,
    pub update: UpdatePrefs,
    pub skills: SkillPrefs,
    /// How every graph draws its lines: "curved", "elbow", "rounded" or "straight".
    pub graph_lines: String,
    /// Every link of a harness graph at once, or only those of the node pointed at or selected.
    /// Not chosen yet (`None`): by the number of links (`layout::quiet`).
    pub graph_all_lines: Option<bool>,
    /// How the harness list groups its nodes: "folder" or "kind".
    pub list_by: String,
    /// Keyed by `paths::root_id`.
    pub repos: BTreeMap<String, RepoPrefs>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            language: "system".into(),
            theme: "system".into(),
            renderer: "default".into(),
            recent_roots: Vec::new(),
            last_root: None,
            window: None,
            last_page: String::new(),
            update: UpdatePrefs::default(),
            skills: SkillPrefs::default(),
            graph_lines: "curved".into(),
            graph_all_lines: None,
            list_by: "folder".into(),
            repos: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatePrefs {
    pub enabled: bool,
    /// A version the user chose to skip; empty for none.
    pub skipped: String,
    /// Unix seconds; 0 for none.
    pub remind_after: u64,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        UpdatePrefs { enabled: true, skipped: String::new(), remind_after: 0 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillPrefs {
    /// Off by default (ADR 0004).
    pub auto_update: bool,
}

/// What the app remembers about one repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepoPrefs {
    pub path: PathBuf,
    /// Activity is off until enabled for this repository (ADR 0005).
    pub activity: bool,
    /// Showing prompt or task text on request; off by default.
    pub activity_text: bool,
    /// Kinds left off the harness graph. A board of a hundred tasks buries the wiring, so modules,
    /// scripts and tasks start hidden, as in 1.x.
    pub hidden_kinds: Vec<String>,
    /// Kinds folded into one card with a count. Read it through `folds`.
    pub folded_kinds: Vec<String>,
    /// The user folded or opened a kind here, so `folded_kinds` is their choice, empty or not.
    pub folds_chosen: bool,
    /// Groups of the harness list the user closed, and those they opened although they start closed
    /// (`view::tree`): folders with a trailing slash, or a name after a colon.
    pub collapsed_folders: BTreeSet<String>,
    pub expanded_folders: BTreeSet<String>,
    /// "organized", "hierarchical", "mind-map", "graph" or "free".
    pub arrangement: String,
}

impl Default for RepoPrefs {
    fn default() -> Self {
        RepoPrefs {
            path: PathBuf::new(),
            activity: false,
            activity_text: false,
            hidden_kinds: HIDDEN_AT_FIRST.map(String::from).to_vec(),
            folded_kinds: Vec::new(),
            folds_chosen: false,
            collapsed_folders: BTreeSet::new(),
            expanded_folders: BTreeSet::new(),
            arrangement: "organized".into(),
        }
    }
}

impl RepoPrefs {
    /// The kinds the user folded; `None` until they fold or open one.
    pub fn folds(&self) -> Option<&[String]> {
        (self.folds_chosen || !self.folded_kinds.is_empty()).then_some(&self.folded_kinds)
    }

    pub fn set_folds(&mut self, kinds: impl IntoIterator<Item = String>) {
        self.folded_kinds = kinds.into_iter().collect();
        self.folds_chosen = true;
    }
}

/// The kinds a repository's graph hides until the user turns them on.
pub const HIDDEN_AT_FIRST: [&str; 3] = ["module", "script", "task"];

pub const MAX_RECENT: usize = 10;

impl Config {
    /// The saved config, or the defaults when there is none or it does not parse.
    pub fn load() -> Config {
        Self::load_from(&paths::config_file())
    }

    pub fn load_from(path: &Path) -> Config {
        store::read_json(path).unwrap_or_default()
    }

    /// Load, change and save in one step. Returns the saved config.
    pub fn update(f: impl FnOnce(&mut Config)) -> anyhow::Result<Config> {
        Self::update_at(&paths::config_file(), f)
    }

    pub fn update_at(path: &Path, f: impl FnOnce(&mut Config)) -> anyhow::Result<Config> {
        let mut c = Self::load_from(path);
        f(&mut c);
        let mut bytes = serde_json::to_vec_pretty(&c)?;
        bytes.push(b'\n');
        store::write_atomic(path, &bytes)?;
        Ok(c)
    }

    /// Put `root` first in the recent list and make it the last root.
    pub fn remember_root(&mut self, root: &Path) {
        self.recent_roots.retain(|r| r != root);
        self.recent_roots.insert(0, root.to_path_buf());
        self.recent_roots.truncate(MAX_RECENT);
        self.last_root = Some(root.to_path_buf());
        let prefs = self.repos.entry(paths::root_id(root)).or_default();
        prefs.path = root.to_path_buf();
    }

    /// The preferences of `root`, or the defaults.
    pub fn repo(&self, root: &Path) -> RepoPrefs {
        self.repos.get(&paths::root_id(root)).cloned().unwrap_or_else(|| RepoPrefs {
            path: root.to_path_buf(),
            ..RepoPrefs::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_broken_files_give_defaults_and_unknown_keys_are_ignored() {
        let d = std::env::temp_dir().join(format!("hv-config-{}", std::process::id()));
        let p = d.join("config.json");
        assert_eq!(Config::load_from(&p), Config::default());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(&p, b"{\"language\": \"ja\", \"from_the_future\": 1}").unwrap();
        let c = Config::load_from(&p);
        assert_eq!(c.language, "ja");
        assert_eq!(c.theme, "system");
        assert!(c.update.enabled);
        assert!(!c.skills.auto_update);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn update_saves_and_recent_roots_stay_unique_and_bounded() {
        let d = std::env::temp_dir().join(format!("hv-config-u-{}", std::process::id()));
        let p = d.join("config.json");
        let c = Config::update_at(&p, |c| {
            for i in 0..12 {
                c.remember_root(Path::new(&format!("/r{i}")));
            }
            c.remember_root(Path::new("/r3"));
        })
        .unwrap();
        assert_eq!(c.recent_roots.len(), MAX_RECENT);
        assert_eq!(c.recent_roots[0], PathBuf::from("/r3"));
        assert_eq!(c.recent_roots.iter().filter(|r| r.as_path() == Path::new("/r3")).count(), 1);
        assert_eq!(Config::load_from(&p), c);
        assert!(!c.repo(Path::new("/r3")).activity, "activity must be off by default");
        let _ = std::fs::remove_dir_all(&d);
    }
}
