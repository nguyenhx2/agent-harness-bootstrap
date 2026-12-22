//! The soundtrack: the narration line by line, and the score (music and effects together,
//! synthesised by scripts/score.py against the same beats the picture uses). Every time comes from
//! data/timing.<lang>.json. A draft has no narration, so it plays the score alone.

use crate::data::Timing;
use fframes::{AudioMap, AudioTimestamp::Second, AudioTrack, Ducking};

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Stem {
    /// The finished mix.
    All,
    /// The voice alone.
    Voice,
    /// The score alone.
    Music,
}

/// The voice is a mono file, and the mixer plays a mono file at full level on both channels, 3 LU
/// louder than the file measures on its own.
const MONO_TO_STEREO_DB: f32 = -3.01;
/// How far the score drops while a line is spoken: down over 0.3 s, back over half a second.
const DUCK_DB: f32 = -10.0;

pub fn map<'a>(tm: &'a Timing, stem: Stem, score: Option<&'a str>) -> AudioMap<'a> {
    let mut tracks: Vec<AudioTrack> = Vec::new();
    for g in &tm.segments {
        let level = if stem == Stem::Music {
            -150.0
        } else {
            20.0 * g.gain.max(1e-6).log10() + MONO_TO_STEREO_DB
        };
        tracks.push(
            AudioTrack::new(&g.file, Second(g.at)..Second(g.at + (g.to - g.from)))
                .offset(g.from)
                .gain_db(level)
                .voice(),
        );
    }
    if stem != Stem::Voice
        && let Some(file) = score
    {
        tracks.push(AudioTrack::new(file, Second(0.0)..Second(tm.total)).duck(Ducking {
            depth_db: DUCK_DB,
            attack: 0.3,
            hold: 0.1,
            release: 0.5,
            merge_gap: 0.4,
        }));
    }
    AudioMap::from(tracks)
}
