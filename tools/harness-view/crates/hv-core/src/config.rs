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
    /// The themes of previewed files (`themes`), for the light and for the dark look of the window.
    pub preview_light: String,
    pub preview_dark: String,
    /// Line numbers beside a previewed file, and long lines broken to the width there is.
    pub preview_numbers: bool,
    pub preview_wrap: bool,
    /// "default" or "software".
    pub renderer: String,
    /// Most recent first, at most `MAX_RECENT`.
    pub recent_roots: Vec<PathBuf>,
    /// The folder of the active tab, kept in step with it for an older version, which opens this
    /// one; read only when there is no `open_tabs` (`Config::session`).
    pub last_root: Option<PathBuf>,
    /// The open folders in tab order. `None`: written by a version without tabs; empty: the user
    /// closed every tab.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_tabs: Option<Vec<TabPrefs>>,
    /// The active one, by its place in `open_tabs`.
    pub active_tab: usize,
    pub window: Option<WindowGeometry>,
    /// The page of the active tab, or the last one shown with no folder open.
    pub last_page: String,
    pub update: UpdatePrefs,
    pub skills: SkillPrefs,
    /// How every graph draws its lines: "curved", "elbow", "rounded" or "straight".
    pub graph_lines: String,
    /// Every link of a harness graph at once, or only those of the node pointed at or selected.
    /// Not chosen yet (`None`): every link, but for the software renderer (`layout::quiet`).
    pub graph_all_lines: Option<bool>,
    /// How the harness list groups its nodes: "folder" or "kind".
    pub list_by: String,
    /// The language of the prompts copied for an AI agent: "en" or "ja", whatever the window's is.
    pub prompt_lang: String,
    /// Keyed by `paths::root_id`.
    pub repos: BTreeMap<String, RepoPrefs>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            language: "system".into(),
            theme: "system".into(),
            preview_light: crate::themes::LIGHT.into(),
            preview_dark: crate::themes::DARK.into(),
            preview_numbers: true,
            preview_wrap: true,
            renderer: "default".into(),
            recent_roots: Vec::new(),
            last_root: None,
            open_tabs: None,
            active_tab: 0,
            window: None,
            last_page: String::new(),
            update: UpdatePrefs::default(),
            skills: SkillPrefs::default(),
            graph_lines: "curved".into(),
            graph_all_lines: None,
            list_by: "folder".into(),
            prompt_lang: "en".into(),
            repos: BTreeMap::new(),
        }
    }
}

/// One open folder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabPrefs {
    pub root: PathBuf,
    /// `PageId::as_str`.
    pub page: String,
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
    /// The Plan page (ADR 0018): how its tasks are grouped and sorted ("" until chosen), what the user
    /// opened and closed (`view::plan::tree::Folds`), and the width of the preview, 0 until it was moved.
    pub plan_group: String,
    pub plan_sort: String,
    pub plan_open: BTreeSet<String>,
    pub plan_closed: BTreeSet<String>,
    pub plan_pane: u32,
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
            plan_group: String::new(),
            plan_sort: String::new(),
            plan_open: BTreeSet::new(),
            plan_closed: BTreeSet::new(),
            plan_pane: 0,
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
    /// Whether the window is drawn by the software renderer: chosen in the settings, or asked for
    /// with `HV_RENDERER=software`.
    pub fn software_renderer(&self) -> bool {
        self.renderer == "software" || std::env::var("HV_RENDERER").is_ok_and(|v| v == "software")
    }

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

    /// The folders to open at start and which one is active. A config with no tab list (an older
    /// version wrote it last) gives its last folder and page as the one tab.
    pub fn session(&self) -> (Vec<TabPrefs>, usize) {
        let listed = match &self.open_tabs {
            Some(tabs) => tabs.clone(),
            None => self.last_root.iter().map(|r| TabPrefs { root: r.clone(), page: self.last_page.clone() }).collect(),
        };
        let wanted = listed.get(self.active_tab).map(|t| t.root.clone());
        let mut tabs: Vec<TabPrefs> = Vec::new();
        for t in listed {
            if !t.root.as_os_str().is_empty() && !tabs.iter().any(|x| x.root == t.root) {
                tabs.push(t);
            }
        }
        let active = tabs.iter().position(|t| Some(&t.root) == wanted.as_ref()).unwrap_or(0);
        (tabs, active)
    }

    /// Keep the open folders, and the active one under the keys an older version reads.
    pub fn set_session(&mut self, tabs: Vec<TabPrefs>, active: usize) {
        self.last_root = tabs.get(active).map(|t| t.root.clone());
        if let Some(t) = tabs.get(active) {
            self.last_page = t.page.clone();
        }
        self.active_tab = active;
        self.open_tabs = Some(tabs);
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

    fn tab(root: &str, page: &str) -> TabPrefs {
        TabPrefs { root: root.into(), page: page.into() }
    }

    #[test]
    fn the_open_tabs_survive_a_round_trip() {
        let d = std::env::temp_dir().join(format!("hv-config-t-{}", std::process::id()));
        let p = d.join("config.json");
        let tabs = vec![tab("/a", "harness"), tab("/b", "plan"), tab("/c", "assess")];
        Config::update_at(&p, |c| c.set_session(tabs.clone(), 1)).unwrap();
        let c = Config::load_from(&p);
        assert_eq!(c.session(), (tabs, 1));
        // Every tab closed is not the same as a config from before tabs.
        Config::update_at(&p, |c| c.set_session(Vec::new(), 0)).unwrap();
        assert_eq!(Config::load_from(&p).session(), (Vec::new(), 0));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_config_of_2_0_becomes_one_tab_and_2_0_still_reads_ours() {
        let old = r#"{"language": "ja", "last_root": "/work/a", "last_page": "maps", "recent_roots": ["/work/a", "/work/b"]}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert_eq!(c.session(), (vec![tab("/work/a", "maps")], 0));
        assert_eq!((c.language.as_str(), c.recent_roots.len()), ("ja", 2));
        assert_eq!(Config::default().session(), (Vec::new(), 0));

        // What 2.0 knows of the file: it ignores the rest and opens the active folder.
        #[derive(Deserialize)]
        struct Before {
            last_root: Option<PathBuf>,
            last_page: String,
            recent_roots: Vec<PathBuf>,
        }
        let mut now = c.clone();
        now.set_session(vec![tab("/work/a", "maps"), tab("/work/b", "plan")], 1);
        let text = serde_json::to_string(&now).unwrap();
        let b: Before = serde_json::from_str(&text).unwrap();
        assert_eq!((b.last_root, b.last_page.as_str(), b.recent_roots.len()), (Some("/work/b".into()), "plan", 2));
        // 2.0 saves without the keys it does not know, so its own last folder counts again.
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let o = v.as_object_mut().unwrap();
        o.remove("open_tabs");
        o.remove("active_tab");
        o.insert("last_root".into(), "/work/c".into());
        let back: Config = serde_json::from_value(v).unwrap();
        assert_eq!(back.session(), (vec![tab("/work/c", "plan")], 0));
    }

    #[test]
    fn a_damaged_tab_list_is_repaired() {
        let mut c = Config { open_tabs: Some(vec![tab("/a", ""), tab("", "plan"), tab("/a", "plan"), tab("/b", "")]), active_tab: 3, ..Config::default() };
        assert_eq!(c.session(), (vec![tab("/a", ""), tab("/b", "")], 1));
        c.active_tab = 99;
        assert_eq!(c.session().1, 0);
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
