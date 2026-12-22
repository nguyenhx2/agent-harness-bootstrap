//! The 00-intro clip of Agent Harness Bootstrap, rendered with fframes.
//!
//!   cargo run --release -- --lang en render -o out/en/raw.mp4
//!   cargo run --release -- --lang ja frame 42s -o out/frames
//!
//! `render.sh` drives it: it builds the timing, fetches the fonts, renders both languages and encodes
//! the README GIF and poster. What the clip is made of is read at start-up: data/ (the generated
//! timing), audio/ (the narration and the score) and docs/assets/hero/key-visual.jpg.

mod anim;
mod app;
mod audio;
mod data;
mod fonts;
mod icons;
mod scenes;
mod space;
mod strings;
#[allow(dead_code)] // a small layout kit: not every helper is in use in every cut
mod ui;

use audio::Stem;
use fframes::{
    CombinedMediaProvider, Duration, DynamicMediaProvider, EncoderOptions, FFramesContext, Frame, MediaDirectory,
    MediaProvider, RenderOptions, Svgr, Video, YuvMatrix, cli, media::ImageData,
};
use scenes::Cx;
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
    /// Put the project's mark in the corner: for a still that stands on its own, such as the poster.
    #[arg(long, global = true)]
    mark: bool,
}

const FPS: usize = 30;
const W: usize = 1920;
const H: usize = 1080;

struct Intro {
    lang: Lang,
    tm: data::Timing,
    stem: Stem,
    mark: bool,
    score: Option<String>,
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
        };
        let mut body = scenes::frame(&cx, t);
        if self.mark {
            body += &scenes::corner_mark();
        }
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {W} {H}\">{body}</svg>"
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
        audio::map(&self.tm, self.stem, self.score.as_deref())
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
    let picture = intro.join("../../docs/assets/hero/key-visual.jpg");
    let horse = match std::fs::read(&picture) {
        Ok(b) => b,
        Err(e) => return fail(format!("{}: {e}", picture.display())),
    };
    let pictures = match ImageData::new_from_bytes(scenes::KEY_VISUAL, &horse) {
        Ok(i) => DynamicMediaProvider::default().with_image(scenes::KEY_VISUAL, i),
        Err(e) => return fail(format!("{}: {e:?}", picture.display())),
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
    let media = CombinedMediaProvider::from([&audio_media as &dyn MediaProvider, &font_media, &pictures]);
    // scripts/score.py writes one score per language, because the two are timed to their own speech.
    let score = Some(format!("score.{}.wav", lang.code())).filter(|f| intro.join("audio").join(f).exists());
    let video = Intro {
        lang,
        tm,
        stem: args.app.stem,
        mark: args.app.mark,
        score,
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
