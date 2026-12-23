//! The app's one display-bound test (ADR 0009): start it in the background on a preset, write the
//! window to a PNG, and require an image of the asked size that is not one flat colour. Runs in a
//! sandbox, so it never reads or writes the developer's real folders. On Linux CI it runs under
//! `xvfb-run`.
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
fn presets_draw_a_window_of_the_asked_size() {
    let sb = Sandbox::new();
    for (preset, lang, w, h) in [
        ("assess:normal", "en", 1024, 720),
        ("assess:empty", "ja", 375, 700),
        ("settings:normal", "en", 1440, 900),
        ("harness:normal", "en", 1440, 900),
        ("harness:trace", "ja", 375, 760),
        ("harness:selected", "en", 1024, 768),
        ("harness:toggle", "ja", 375, 760),
        ("maps:clustered", "en", 1024, 768),
        ("maps:missing", "ja", 375, 760),
    ] {
        let (pw, ph, rgba) = snapshot(&sb, preset, lang, w, h);
        assert!(is_asked_size((pw, ph), (w, h)), "{preset}: asked for {w}x{h}, the snapshot is {pw}x{ph}");
        let first = rgba.get(..4).expect("pixels").to_vec();
        assert!(rgba.chunks(4).any(|p| p != first.as_slice()), "{preset}: the window is one flat colour");
    }
}

/// Without a display the app names the commands that need none. Linux only: it is the one system
/// where a test can take the display away.
#[cfg(target_os = "linux")]
#[test]
fn without_a_display_the_app_points_to_the_command_line() {
    let _sb = Sandbox::new();
    let out = Command::new(BIN).env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env_remove("WAYLAND_SOCKET").output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("harness-view scan and harness-view assess"), "{said}");
}

/// The app itself, portable: its log goes beside it and the per-user folders stay empty.
#[test]
#[cfg_attr(not(debug_assertions), ignore = "the dev variables exist only in debug builds")]
fn a_portable_app_writes_beside_itself_and_nowhere_else() {
    use hv_core::paths::{PORTABLE_DATA, PORTABLE_MARKER};
    let sb = Sandbox::new();
    let (app, user) = (sb.dir.join("app"), sb.dir.join("user"));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&user).unwrap();
    let exe = app.join(format!("harness-view-app{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(BIN, &exe).unwrap();
    std::fs::write(app.join(PORTABLE_MARKER), "").unwrap();
    let mut c = Command::new(&exe);
    c.env_remove("HV_HOME");
    // HOME stays on Linux and macOS: the window toolkit finds the X authority and fonts through it.
    for v in ["LOCALAPPDATA", "XDG_DATA_HOME"] {
        c.env(v, &user);
    }
    let status = c
        .env("HV_DEV_BACKGROUND", "1")
        .env("HV_DEV_PRESET", "settings:portable")
        .env("HV_DEV_SNAPSHOT", sb.dir.join("p.png"))
        .status()
        .expect("start the portable copy");
    assert!(status.success(), "exited with {status}");
    assert!(app.join(PORTABLE_DATA).join("harness-view.log").is_file(), "no log beside the app");
    let left: Vec<_> = std::fs::read_dir(&user).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(!left.iter().any(|n| n == "harness-view"), "written to the per-user folder: {left:?}");
}

/// "Restart to use it" waits for this word of the program it started; nobody else gets it.
#[test]
#[cfg_attr(not(debug_assertions), ignore = "the dev variables exist only in debug builds")]
fn the_app_says_that_its_window_works_only_when_it_is_asked() {
    let sb = Sandbox::new();
    for asked in [true, false] {
        let mut c = Command::new(BIN);
        c.env("HV_DEV_BACKGROUND", "1").env("HV_DEV_PRESET", "about:normal").env("HV_DEV_SNAPSHOT", sb.dir.join("p.png"));
        if asked {
            c.env("HARNESS_VIEW_TELL_READY", "1");
        }
        let out = c.output().expect("start harness-view-app");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), if asked { "ready" } else { "" });
    }
}

/// Issue #113: picture scripts that forgot `HV_HOME` wrote into the owner's log. A development run
/// gets a folder of its own then, and takes it away again.
#[test]
#[cfg_attr(not(debug_assertions), ignore = "the dev variables exist only in debug builds")]
fn a_development_run_never_uses_the_users_data_folder() {
    let sb = Sandbox::new();
    let (user, tmp) = (sb.dir.join("user"), sb.dir.join("tmp"));
    std::fs::create_dir_all(&user).unwrap();
    std::fs::create_dir_all(&tmp).unwrap();
    let mut c = Command::new(BIN);
    for v in ["LOCALAPPDATA", "XDG_DATA_HOME"] {
        c.env(v, &user);
    }
    // Where the user's folder is not: a caller that moved it into the temp folder is left alone.
    for v in ["TEMP", "TMP", "TMPDIR"] {
        c.env(v, &tmp);
    }
    let out = c
        .env_remove("HV_HOME")
        .env("HV_DEV_BACKGROUND", "1")
        .env("HV_DEV_PRESET", "about:installed")
        .env("HV_DEV_SNAPSHOT", sb.dir.join("p.png"))
        .output()
        .expect("start harness-view-app");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && said.contains("without HV_HOME"), "exited with {}: {said}", out.status);
    assert!(!user.join("harness-view").exists(), "written to the user's folder");
    let left: Vec<_> = std::fs::read_dir(&tmp).unwrap().map(|e| e.unwrap().file_name()).filter(|n| n.to_string_lossy().starts_with("harness-view")).collect();
    assert!(left.is_empty(), "left behind: {left:?}");
}

#[test]
fn version_prints_the_workspace_version() {
    let out = Command::new(BIN).arg("--version").output().expect("start harness-view-app");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), format!("harness-view-app {}", hv_core::VERSION));
}
