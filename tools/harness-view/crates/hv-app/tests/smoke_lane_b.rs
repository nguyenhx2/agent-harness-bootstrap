//! Lane B's presets in the smoke harness (ADR 0009, slices B1 to B3): the Plan page, the detail
//! pane, every editor dialog and the Operations page with its dialogs start, draw a window of the
//! asked size in English and Japanese, and are not one flat colour. A separate file from tests/smoke.rs, which belongs to the skeleton.
//!
//! The dev variables exist only in debug builds, so this test runs only there.

use hv_core::testkit::Sandbox;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_harness-view-app");

fn snapshot(sb: &Sandbox, preset: &str, lang: &str, w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let out = sb.dir.join(format!("{}-{lang}-{w}.png", preset.replace(':', "-")));
    let status = Command::new(BIN)
        .env("HV_DEV_BACKGROUND", "1")
        .env("HV_DEV_PRESET", preset)
        .env("HV_DEV_LANG", lang)
        .env("HV_DEV_SIZE", format!("{w}x{h}"))
        .env("HV_DEV_SNAPSHOT", &out)
        .env("SLINT_SCALE_FACTOR", "1")
        .status()
        .expect("start harness-view-app");
    assert!(status.success(), "{preset} ({lang}, {w}x{h}) exited with {status}");
    let file = std::fs::File::open(&out).unwrap_or_else(|e| panic!("{preset}: no snapshot written ({e})"));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("buffer size")];
    let info = reader.next_frame(&mut buf).expect("a frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// The size asked for. macOS shrinks a window to fit the display, and a CI Mac's is lower than 720
/// points: there a smaller window passes, never a larger one or a sliver. Windows and Linux hold the
/// exact size.
fn is_asked_size(got: (u32, u32), asked: (u32, u32)) -> bool {
    got == asked || (cfg!(target_os = "macos") && (300..=asked.0).contains(&got.0) && (300..=asked.1).contains(&got.1))
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "the dev variables exist only in debug builds")]
fn lane_b_presets_draw_at_every_width() {
    let sb = Sandbox::new();
    let cases = [
        ("plan:normal", "en", 1440, 900),
        ("plan:no-plan", "ja", 375, 800),
        ("plan:filtered", "en", 1024, 768),
        ("plan:problems", "ja", 1024, 768),
        ("plan:task", "en", 375, 800),
        ("detail:normal", "ja", 1024, 768),
        ("editors:steps", "en", 1440, 900),
        ("editors:steps", "ja", 375, 800),
        ("editors:roster", "en", 1024, 768),
        ("editors:reference", "ja", 375, 800),
        ("editors:instruction", "en", 1440, 900),
        ("editors:error", "ja", 1024, 768),
        ("editors:toggle-hard", "en", 375, 800),
        ("editors:toggle-soft", "ja", 1440, 900),
        ("operations:normal", "en", 1440, 900),
        ("operations:plan", "ja", 375, 800),
        ("operations:running", "en", 1024, 768),
        ("operations:handoff", "ja", 1440, 900),
    ];
    for (preset, lang, w, h) in cases {
        let (pw, ph, rgba) = snapshot(&sb, preset, lang, w, h);
        assert!(is_asked_size((pw, ph), (w, h)), "{preset}: asked for {w}x{h}, the snapshot is {pw}x{ph}");
        let first = rgba[..4].to_vec();
        assert!(rgba.chunks(4).any(|p| p != first.as_slice()), "{preset}: the window is one flat colour");
    }
}
