//! The three typefaces of the clip and how wide a run of text set in them is.
//!
//! The faces are the Google Fonts variable fonts (Inter, JetBrains Mono, Noto Sans JP), fetched by
//! `render.sh` into `fonts/` with their sha256 pinned in `fonts.lock`. fframes registers the same
//! files for drawing; this module measures with the same shaper the renderer uses (rustybuzz, with
//! the weight set on the `wght` axis and Inter's optical size held at its text default), so a box
//! sized from a measurement is the box the glyphs land in.

use rustybuzz::{Face, UnicodeBuffer, Variation};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face3 {
    Inter,
    Mono,
    Jp,
}

impl Face3 {
    pub fn family(self) -> &'static str {
        match self {
            Face3::Inter => "Inter",
            Face3::Mono => "JetBrains Mono",
            Face3::Jp => "Noto Sans JP",
        }
    }
    fn file(self) -> &'static str {
        match self {
            Face3::Inter => "Inter.ttf",
            Face3::Mono => "JetBrainsMono.ttf",
            Face3::Jp => "NotoSansJP.ttf",
        }
    }
    /// The weight a browser would pick among the weights the Remotion clip loaded: Inter 400-800,
    /// JetBrains Mono 400 and 600, Noto Sans JP 400, 500 and 700 (CSS font matching: above 500 the
    /// next heavier weight, else the closest lighter one).
    pub fn weight(self, want: u16) -> u16 {
        match self {
            Face3::Inter => want.clamp(400, 800),
            Face3::Mono => {
                if want >= 600 {
                    600
                } else {
                    400
                }
            }
            Face3::Jp => match want {
                0..=449 => 400,
                450..=550 => 500,
                _ => 700,
            },
        }
    }
}

pub struct Fonts {
    faces: HashMap<Face3, Face<'static>>,
    /// (ascent, descent) in em, from the metrics a browser lays a line out with.
    metrics: HashMap<Face3, (f32, f32)>,
    widths: RwLock<HashMap<(Face3, u16, String), f32>>,
}

static FONTS: OnceLock<Fonts> = OnceLock::new();

pub fn fonts() -> &'static Fonts {
    FONTS.get().expect("fonts::load runs before the first frame")
}

pub fn load(dir: &Path) -> Result<(), String> {
    let mut data = HashMap::new();
    let mut metrics = HashMap::new();
    for f in [Face3::Inter, Face3::Mono, Face3::Jp] {
        let path = dir.join(f.file());
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("{}: {e} - run render.sh, which fetches the fonts", path.display()))?;
        // Read once and kept for the life of the process, like the media fframes loads.
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let face = Face::from_slice(bytes, 0).ok_or_else(|| format!("{}: not a font", path.display()))?;
        let upem = face.units_per_em() as f32;
        // Chrome takes the typo metrics when USE_TYPO_METRICS is set (Inter, JetBrains Mono) and
        // hhea otherwise (Noto Sans JP); for these three both give the same line.
        let (a, d) = if face.tables().os2.map(|o| o.use_typographic_metrics()).unwrap_or(false) {
            let o = face.tables().os2.unwrap();
            (o.typographic_ascender() as f32, -(o.typographic_descender() as f32))
        } else {
            (face.ascender() as f32, -(face.descender() as f32))
        };
        metrics.insert(f, (a / upem, d / upem));
        data.insert(f, face);
    }
    FONTS
        .set(Fonts {
            faces: data,
            metrics,
            widths: RwLock::new(HashMap::new()),
        })
        .map_err(|_| "fonts loaded twice".to_string())
}

impl Fonts {
    /// Does the face have a glyph for `c`? Inter has no kana or kanji; those runs fall to Noto.
    pub fn has(&self, f: Face3, c: char) -> bool {
        self.faces[&f].glyph_index(c).is_some()
    }

    /// Ascent and descent at `size` px, rounded the way Chrome rounds them for a line box.
    pub fn ascent_descent(&self, f: Face3, size: f32) -> (f32, f32) {
        let (a, d) = self.metrics[&f];
        ((a * size).round(), (d * size).round())
    }

    /// Advance width of `text` set in `f` at `weight`, for a 1 px em. Cached per run.
    pub fn em_width(&self, f: Face3, weight: u16, text: &str) -> f32 {
        let key = (f, weight, text.to_string());
        if let Some(w) = self.widths.read().unwrap().get(&key) {
            return *w;
        }
        let w = self.shape(f, weight, text);
        self.widths.write().unwrap().insert(key, w);
        w
    }

    fn shape(&self, f: Face3, weight: u16, text: &str) -> f32 {
        let mut face = self.faces[&f].clone();
        let mut vars = vec![Variation {
            tag: rustybuzz::ttf_parser::Tag::from_bytes(b"wght"),
            value: weight as f32,
        }];
        if f == Face3::Inter {
            vars.push(Variation {
                tag: rustybuzz::ttf_parser::Tag::from_bytes(b"opsz"),
                value: 14.0,
            });
        }
        face.set_variations(&vars);
        let mut buf = UnicodeBuffer::new();
        buf.push_str(text);
        let out = rustybuzz::shape(&face, &[], buf);
        let upem = face.units_per_em() as f32;
        out.glyph_positions().iter().map(|p| p.x_advance as f32).sum::<f32>() / upem
    }
}
