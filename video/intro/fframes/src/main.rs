//! The 00-intro clip of Agent Harness Bootstrap, rendered with fframes.
//!
//!   cargo run --release -- --lang en render -o out/en/raw.mp4
//!   cargo run --release -- --lang ja frame 42s -o out/frames
//!
//! `render.sh` drives it: it derives the figures, builds the timing, fetches the fonts, renders both
//! languages and encodes the README GIF and poster. Everything the clip shows is read at start-up
//! from data/ (timing and figures, both generated) and audio/ (the cached ElevenLabs audio).

mod anim;
mod app;
mod audio;
mod data;
mod fonts;
mod icons;
mod scenes;
mod strings;
mod ui;

use audio::Stem;
use fframes::{
    CombinedMediaProvider, Duration, EncoderOptions, FFramesContext, Frame, MediaDirectory, MediaProvider,
    RenderOptions, Svgr, Video, YuvMatrix, cli,
};
use scenes::{BG, Cx, GREEN_DEEP, LINE, TEXT};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use strings::Lang;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum LangArg {
    En,
    Ja,
}

/// Flags of this clip, next to the standard ones of `fframes::cli`.
#[derive(Debug, clap::Args)]
struct IntroArgs {
    /// Which clip: the English one or the Japanese one.
    #[arg(long, value_enum, default_value = "en", global = true)]
    lang: LangArg,
    /// Render one layer of the soundtrack alone (scripts/measure-mix.mjs reads the two stems).
    #[arg(long, value_enum, default_value = "all", global = true)]
    stem: Stem,
}

const FPS: usize = 30;
const W: usize = 1920;
const H: usize = 1080;
/// A scene fades out over this long after its end while the next fades in.
const FADE: f32 = 0.35;

struct Intro {
    lang: Lang,
    tm: data::Timing,
    figures: data::Figures,
    stem: Stem,
    background: String,
}

/// Deliberately still. A moving background changes every pixel of every frame, which reads as
/// texture in the MP4 but more than doubles the README GIF, and carries no meaning either way.
/// A 64 px grid of hairlines, faded out from the centre (the Remotion clip's radial mask, drawn here
/// as the lines' own gradient), under a soft green glow above the centre.
fn background() -> String {
    let mut h = String::new();
    let mut v = String::new();
    for y in (0..H).step_by(64) {
        h += &format!("M0 {y}h{W}v1h-{W}z");
    }
    for x in (0..W).step_by(64) {
        v += &format!("M{x} 0v{H}h1v-{H}z");
    }
    // `ellipse at center` reaching the corners: radii (W/2, H/2) times sqrt 2.
    let r = (W as f32 / 2.0) * std::f32::consts::SQRT_2;
    let k = H as f32 / W as f32;
    format!(
        "<rect width=\"{W}\" height=\"{H}\" fill=\"{BG}\"/>\
         <defs>\
         <radialGradient id=\"grid\" gradientUnits=\"userSpaceOnUse\" cx=\"960\" cy=\"540\" r=\"{r}\" gradientTransform=\"translate(960 540) scale(1 {k}) translate(-960 -540)\">\
         <stop offset=\"0.3\" stop-color=\"{LINE}\" stop-opacity=\"0.3333\"/><stop offset=\"0.75\" stop-color=\"{LINE}\" stop-opacity=\"0\"/></radialGradient>\
         <radialGradient id=\"glow\" gradientUnits=\"userSpaceOnUse\" cx=\"960\" cy=\"460\" r=\"900\" gradientTransform=\"translate(960 460) scale(1 0.66667) translate(-960 -460)\">\
         <stop offset=\"0\" stop-color=\"{GREEN_DEEP}\" stop-opacity=\"0.2\"/><stop offset=\"0.7\" stop-color=\"{GREEN_DEEP}\" stop-opacity=\"0\"/></radialGradient>\
         </defs>\
         <path d=\"{h}\" fill=\"url(#grid)\"/><path d=\"{v}\" fill=\"url(#grid)\"/>\
         <rect width=\"{W}\" height=\"{H}\" fill=\"url(#glow)\"/>"
    )
}

impl Intro {
    fn strings(&self) -> &'static strings::Strings {
        match self.lang {
            Lang::En => &strings::EN,
            Lang::Ja => &strings::JA,
        }
    }

    /// The frame at second t, as SVG.
    fn draw(&self, t: f32, width: usize, height: usize) -> String {
        let cx = Cx {
            lang: self.lang,
            tm: &self.tm,
            s: self.strings(),
            f: &self.figures,
        };
        let mut root = ui::div().relative().w(W as f32).h(H as f32);
        let n = self.tm.scenes.len();
        for (i, s) in self.tm.scenes.iter().enumerate() {
            let last = i == n - 1;
            if t < s.start - 0.01 || t > s.end + FADE {
                continue;
            }
            // `lean` continues `safe`'s question, so the docked bubble must not blink across the cut.
            let fade_in = if i == 0 { 1.0 } else { anim::ramp(t, s.start, FADE) };
            let fade_out = if last {
                1.0
            } else {
                anim::lerp_clamped(t, s.end, s.end + FADE, 1.0, 0.0)
            };
            root = root.kid(ui::fill().op(fade_in.min(fade_out)).kids(scenes::scene(&cx, &s.id, t)));
        }
        root = root.opt(scenes::captions(&cx, t));
        let body = ui::render(&root, W as f32, H as f32, &ui::Tc::root(TEXT));
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {W} {H}\">{}{body}</svg>",
            self.background
        )
    }
}

impl Video for Intro {
    const FPS: usize = FPS;
    const WIDTH: usize = W;
    const HEIGHT: usize = H;

    fn duration(&self) -> Duration<'_> {
        Duration::Frames((self.tm.total * FPS as f32).ceil() as usize)
    }

    fn audio(&self) -> fframes::AudioMap<'_> {
        audio::map(&self.tm, self.stem)
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let t = frame.global_index as f32 / frame.fps as f32;
        Svgr::from(self.draw(t, ctx.current_video_size.width, ctx.current_video_size.height))
    }
}

fn main() -> ExitCode {
    let args = cli::parse::<IntroArgs>();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let intro = here.parent().unwrap_or(here);
    let lang = match args.app.lang {
        LangArg::En => Lang::En,
        LangArg::Ja => Lang::Ja,
    };
    let fail = |e: String| {
        eprintln!("harness-intro: {e}");
        ExitCode::FAILURE
    };
    if let Err(e) = fonts::load(&here.join("fonts")) {
        return fail(e);
    }
    let tm = match data::load_timing(&intro.join("data"), lang.code()) {
        Ok(t) => t,
        Err(e) => return fail(e),
    };
    let figures = match data::load_figures(&intro.join("data")) {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    let (audio_dir, font_dir) = match (
        MediaDirectory::read_folder(intro.join("audio")),
        MediaDirectory::read_folder(here.join("fonts")),
    ) {
        (Ok(a), Ok(f)) => (a, f),
        (Err(e), _) | (_, Err(e)) => return fail(e.to_string()),
    };
    let (audio_media, font_media) = match (audio_dir.process_media_source(), font_dir.process_media_source()) {
        (Ok(a), Ok(f)) => (a, f),
        (Err(e), _) | (_, Err(e)) => return fail(e.to_string()),
    };
    let media = CombinedMediaProvider::from([&audio_media as &dyn MediaProvider, &font_media]);
    let video = Intro {
        lang,
        tm,
        figures,
        stem: args.app.stem,
        background: background(),
    };
    let tmp =
        PathBuf::from(std::env::var("FFRAMES_TMP").unwrap_or_else(|_| here.join("target-tmp").display().to_string()));
    cli::new(
        &video,
        RenderOptions {
            media: Some(&media),
            load_system_fonts: false,
            default_font: "Inter",
            tmp_files_directory: Some(&tmp),
            // A keyframe every ten seconds, as x264 places them by default: the picture is mostly
            // still, so the default of one a second would nearly double the file.
            video_encoder_options: EncoderOptions {
                preferred_encoder: Some("libx264"),
                color_matrix: YuvMatrix::Bt709,
                gop_size: 300,
                segment_frames: Some(300),
                codec_params: Some(&[("crf", "22"), ("preset", "slow")]),
                ..Default::default()
            },
            audio_encoder_options: EncoderOptions {
                sample_rate: 48000,
                bitrate: Some(160_000),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .args(args)
    .run()
}
