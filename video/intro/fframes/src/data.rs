//! The generated input the clip is drawn from, read once at start-up: `data/timing.<lang>.json`,
//! written by `scripts/build-timing.mjs` from the script and the cached narration. It says when every
//! scene starts, when every caption cue is spoken, which piece of the recording plays when, and at
//! what level.

use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize, Debug, Clone)]
pub struct Scene {
    pub id: String,
    pub start: f32,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Cue {
    pub text: String,
    pub start: f32,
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

fn read<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load_timing(dir: &Path, lang: &str) -> Result<Timing, String> {
    read(&dir.join(format!("timing.{lang}.json")))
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
