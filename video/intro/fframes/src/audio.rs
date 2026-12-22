//! The soundtrack: the narration piece by piece, the questions in the second voice, the music bed
//! a fixed distance under the voice, and three sound effects. Every level and every time comes from
//! data/timing.<lang>.json, where the timing build derived them from the cached audio.

use crate::data::Timing;
use fframes::{AudioMap, AudioTimestamp::Second, AudioTrack, Ducking, FadeCurve};

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Stem {
    /// The finished mix.
    All,
    /// The voices alone, for scripts/measure-mix.mjs.
    Voice,
    /// The music alone, for scripts/measure-mix.mjs.
    Music,
}

const DUCK_RAMP: f32 = 0.3;
/// The voices are mono files, and the mixer plays a mono file at full level on both channels,
/// 3 LU louder than the file measures on its own. The levels in timing.<lang>.json are relative
/// to those measurements (scripts/build-timing.mjs), so the voices come down by that much.
const MONO_TO_STEREO_DB: f32 = -3.01;
/// The music is drawn as overlapping pieces this long, cross-faded linearly, so its level can
/// follow the bed's own build and fall (`musicTrim`, one value per second) without a step.
const MUSIC_STEP: f32 = 0.5;

fn db(gain: f32) -> f32 {
    20.0 * gain.max(1e-6).log10()
}

/// The music level at time t before ducking: `musicHigh`, the per-second trim (linear between
/// seconds), a short fade in at the open and a fade out over the last 2.5 s.
fn music_level(tm: &Timing, t: f32) -> f32 {
    let trim = &tm.mix.music_trim;
    let last = trim.len().saturating_sub(1);
    let i = (t.floor().max(0.0) as usize).min(last);
    let j = (i + 1).min(last);
    let d = trim[i] + (trim[j] - trim[i]) * (t - i as f32).clamp(0.0, 1.0);
    let fade_in = crate::anim::lerp_clamped(t, 0.0, 0.8, 0.35, 1.0);
    let fade_out = crate::anim::lerp_clamped(t, tm.total - 2.5, tm.total, 1.0, 0.0);
    tm.mix.music_high * 10f32.powf(d / 20.0) * fade_in * fade_out
}

pub fn map(tm: &Timing, stem: Stem) -> AudioMap<'_> {
    let mut tracks: Vec<AudioTrack> = Vec::new();
    {
        // The narration, piece by piece: each piece of the cached file plays at the time the timing
        // build placed it, so trimmed pauses and scene gaps never touch a word. A question is a
        // piece of its own file, in the asker's voice, at a matched gain.
        for g in &tm.segments {
            tracks.push(
                AudioTrack::new(&g.file, Second(g.at)..Second(g.at + (g.to - g.from)))
                    .offset(g.from)
                    .gain_db(if stem == Stem::Music {
                        -150.0
                    } else {
                        db(g.gain) + MONO_TO_STEREO_DB
                    }),
            );
        }
        // The music ducks under the words, not under the pieces: a piece carries the pause after
        // its last word, so the ducking is keyed by silent tracks spanning just the speech.
        let key = tm
            .segments
            .iter()
            .max_by(|a, b| (a.to - a.from).total_cmp(&(b.to - b.from)))
            .map(|g| g.file.as_str());
        if let Some(key) = key {
            for &[a, b] in &tm.speech {
                tracks.push(AudioTrack::new(key, Second(a)..Second(b)).gain_db(-150.0).voice());
            }
        }
    }
    if stem != Stem::Voice {
        // Under speech the music drops from musicHigh to musicLow: down over the 0.3 s before a
        // voice starts, back up over 0.48 s after it ends.
        let duck = Ducking {
            depth_db: db(tm.mix.music_low / tm.mix.music_high),
            attack: DUCK_RAMP,
            hold: 0.0,
            release: DUCK_RAMP * 1.6,
            merge_gap: 0.0,
        };
        let n = (tm.total / MUSIC_STEP).ceil() as usize;
        for i in 0..=n {
            let c = i as f32 * MUSIC_STEP;
            let from = (c - MUSIC_STEP).max(0.0);
            let to = (c + MUSIC_STEP).min(tm.total);
            if to <= from {
                continue;
            }
            let mut tr = AudioTrack::new("music.mp3", Second(from)..Second(to))
                .offset(from)
                .gain_db(db(music_level(tm, c)))
                .fade_curve(FadeCurve::Linear);
            if c > 0.0 {
                tr = tr.fade_in(c - from);
            }
            if c + MUSIC_STEP <= tm.total {
                tr = tr.fade_out(to - c);
            }
            tracks.push(tr.duck(duck));
        }
    }
    if stem == Stem::All {
        for q in crate::scenes::QUESTIONS {
            tracks.push(
                AudioTrack::new(
                    "sfx-whoosh.mp3",
                    Second(tm.scene(q).start + 0.05)..fframes::AudioTimestamp::Eof,
                )
                .gain_db(db(0.22)),
            );
        }
        tracks.push(
            AudioTrack::new(
                "sfx-block.mp3",
                Second(tm.at("safe", 2) + 1.2)..fframes::AudioTimestamp::Eof,
            )
            .gain_db(db(0.55)),
        );
        tracks.push(
            AudioTrack::new(
                "sfx-chime.mp3",
                Second(tm.scene("close").start + 0.2)..fframes::AudioTimestamp::Eof,
            )
            .gain_db(db(0.4)),
        );
    }
    AudioMap::from(tracks)
}
