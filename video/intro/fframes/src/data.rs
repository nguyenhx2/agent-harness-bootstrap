//! The two generated inputs the clip is drawn from, read once at start-up:
//!
//! - `data/timing.<lang>.json`, written by `scripts/build-timing.mjs` from the script and the cached
//!   narration: when every scene starts, when every caption cue is spoken, which piece of which
//!   audio file plays when, and the music levels.
//! - `data/figures.json`, written by `derive_figures.py`: every figure on screen. None is typed here.

use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize, Debug, Clone)]
pub struct Scene {
    pub id: String,
    pub start: f32,
    pub end: f32,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Cue {
    pub scene: String,
    pub text: String,
    pub start: f32,
    pub end: f32,
    pub out: f32,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Segment {
    pub file: String,
    pub from: f32,
    pub to: f32,
    pub at: f32,
    pub gain: f32,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Timing {
    pub total: f32,
    pub scenes: Vec<Scene>,
    pub cues: Vec<Cue>,
    pub segments: Vec<Segment>,
    pub beats: std::collections::HashMap<String, f32>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct WorkItem {
    pub id: String,
    pub severity: String,
    pub effort: u32,
    /// The overall score once this rule is clear.
    pub after: u32,
    /// The line of the finding's evidence; only the first item is shown with one.
    #[serde(default)]
    pub line: u32,
    pub full: String,
    pub full_ja: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct CategoryScore {
    pub name: String,
    pub name_ja: String,
    /// Nothing for a category with nothing to assess.
    pub score: Option<u32>,
    pub findings: u32,
}

/// The shipped reviewer's frontmatter, as the fixes restore it.
#[derive(Deserialize, Debug, Clone)]
pub struct Seat {
    pub tools: String,
    pub denied: String,
    pub model: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Rubric {
    pub worklist: Vec<WorkItem>,
    pub overall: u32,
    /// The score after the first fix and after the second.
    pub steps: [u32; 2],
    pub seat: Seat,
    pub scores: Vec<CategoryScore>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Figures {
    pub rubric: Rubric,
}

fn read<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load_timing(dir: &Path, lang: &str) -> Result<Timing, String> {
    read(&dir.join(format!("timing.{lang}.json")))
}

pub fn load_figures(dir: &Path) -> Result<Figures, String> {
    read(&dir.join("figures.json"))
}

impl Timing {
    /// A named moment (scripts/beats.json). The timing build writes them all, so a missing one is a
    /// misspelt name in scenes.rs, and the render stops on it.
    pub fn beat(&self, name: &str) -> f32 {
        self.beats
            .get(name)
            .copied()
            .unwrap_or_else(|| panic!("timing has no beat called {name}"))
    }

    pub fn scene(&self, id: &str) -> &Scene {
        self.scenes.iter().find(|s| s.id == id).unwrap_or(&self.scenes[0])
    }
}
