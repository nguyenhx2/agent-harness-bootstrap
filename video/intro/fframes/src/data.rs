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
#[serde(rename_all = "camelCase")]
pub struct Mix {
    pub music_low: f32,
    pub music_high: f32,
    pub music_trim: Vec<f32>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Timing {
    pub total: f32,
    pub mix: Mix,
    pub scenes: Vec<Scene>,
    pub cues: Vec<Cue>,
    pub segments: Vec<Segment>,
    pub speech: Vec<[f32; 2]>,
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
    pub finding: String,
    pub finding_ja: String,
    pub fix: String,
    pub fix_ja: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct CategoryScore {
    pub name: String,
    pub name_ja: String,
    pub score: u32,
    pub findings: u32,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Rubric {
    pub rules: u32,
    pub categories: u32,
    pub weight_high: u32,
    pub worklist: Vec<WorkItem>,
    pub overall: u32,
    pub scores: Vec<CategoryScore>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Tier {
    pub name: String,
    pub who: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Figures {
    pub eval_cases: u32,
    pub hooks: u32,
    pub roster_min: u32,
    pub roster_max: u32,
    pub seats: u32,
    pub review_rounds: u32,
    pub spawn_depth: u32,
    pub max_subagents: u32,
    pub spec_core: u32,
    pub spec_optional: u32,
    pub rubric: Rubric,
    pub profiles: Vec<String>,
    pub tiers: Vec<Tier>,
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

/// A quoted question cue: it opens with a straight or a Japanese quote.
pub fn is_question(text: &str) -> bool {
    text.starts_with('"') || text.starts_with('「')
}

impl Timing {
    /// The n-th cue of a scene, counted from its question: n = 0 is the quoted question, 1 the first
    /// line of the answer, -1 the lead-in before the question. A scene with no question counts from
    /// its first cue. Every visual beat hangs off a spoken line.
    pub fn cue(&self, scene: &str, n: i32) -> Option<&Cue> {
        let cs: Vec<&Cue> = self.cues.iter().filter(|c| c.scene == scene).collect();
        let base = cs.iter().position(|c| is_question(&c.text)).unwrap_or(0) as i32;
        let i = base + n;
        if i < 0 {
            return None;
        }
        cs.get(i as usize).copied()
    }

    /// The start of a cue (see `cue`). A cue the script does not have is a script that no longer
    /// matches the scene; the timing build refuses such scripts, so this only guards the arithmetic.
    pub fn at(&self, scene: &str, n: i32) -> f32 {
        self.cue(scene, n).map(|c| c.start).unwrap_or(f32::MAX)
    }

    /// A moment a fraction of the way through a cue: for a beat on a word inside a long line.
    pub fn frac(&self, scene: &str, n: i32, frac: f32) -> f32 {
        self.cue(scene, n)
            .map(|c| c.start + (c.end - c.start) * frac)
            .unwrap_or(f32::MAX)
    }

    pub fn scene(&self, id: &str) -> &Scene {
        self.scenes.iter().find(|s| s.id == id).unwrap_or(&self.scenes[0])
    }
}
