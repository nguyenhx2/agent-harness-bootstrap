//! Portable mode (ADR 0010 point 11) with the real executable, copied into a folder of its own and
//! started as a user would start it. `update --rollback` is the command that writes the data
//! folder without a network: it takes the update lock and saves its state, then says there is
//! nothing to go back to.
//!
//! Every per-user location points into an empty folder of the sandbox, which must stay empty.

use hv_core::paths::{PORTABLE_DATA, PORTABLE_MARKER};
use hv_core::testkit::Sandbox;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_harness-view");

/// A copy of the program in `<sandbox>/app`, both executables present, portable when `marker`.
fn copy(sb: &Sandbox, marker: bool) -> PathBuf {
    let app = sb.dir.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let x = std::env::consts::EXE_SUFFIX;
    std::fs::copy(BIN, app.join(format!("harness-view{x}"))).unwrap();
    std::fs::write(app.join(format!("harness-view-app{x}")), "app").unwrap();
    if marker {
        std::fs::write(app.join(PORTABLE_MARKER), "").unwrap();
    }
    app
}

fn run(sb: &Sandbox, exe: &Path, hv_home: Option<&Path>) -> Output {
    let user = sb.dir.join("user");
    std::fs::create_dir_all(&user).unwrap();
    let mut c = Command::new(exe);
    c.args(["update", "--rollback"]).current_dir(&sb.dir).env_remove("HV_HOME").env_remove("HARNESS_VIEW_NO_UPDATE");
    for v in ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        c.env(v, &user);
    }
    if let Some(h) = hv_home {
        c.env("HV_HOME", h);
    }
    c.output().unwrap()
}

fn exe_in(app: &Path) -> PathBuf {
    app.join(format!("harness-view{}", std::env::consts::EXE_SUFFIX))
}

fn untouched(sb: &Sandbox) {
    let left: Vec<_> = std::fs::read_dir(sb.dir.join("user")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(left.is_empty(), "written to the per-user folder: {left:?}");
}

#[test]
fn a_portable_copy_writes_beside_itself_and_nowhere_else() {
    let sb = Sandbox::new();
    let app = copy(&sb, true);
    let out = run(&sb, &exe_in(&app), None);
    assert_eq!(out.status.code(), Some(1), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(app.join(PORTABLE_DATA).join("update").join("state.json").is_file(), "no data beside the app");
    untouched(&sb);
}

#[test]
fn hv_home_wins_over_the_marker() {
    let sb = Sandbox::new();
    let app = copy(&sb, true);
    let home = sb.dir.join("chosen");
    run(&sb, &exe_in(&app), Some(&home));
    assert!(home.join("update").join("state.json").is_file(), "HV_HOME was not used");
    assert!(!app.join(PORTABLE_DATA).exists(), "HV_HOME is set, yet the portable folder was made");
    untouched(&sb);
}

/// Without the marker nothing appears beside the app. The per-user default itself is the unit
/// test's in `paths`: a test build refuses to use it.
#[test]
fn a_copy_without_the_marker_makes_no_folder_beside_itself() {
    let sb = Sandbox::new();
    let app = copy(&sb, false);
    let home = sb.dir.join("chosen");
    run(&sb, &exe_in(&app), Some(&home));
    assert!(home.join("update").join("state.json").is_file());
    assert!(!app.join(PORTABLE_DATA).exists());
}

#[test]
fn a_portable_folder_that_cannot_be_written_is_reported_with_no_fallback() {
    let sb = Sandbox::new();
    let app = copy(&sb, true);
    // A file where the folder should be: it cannot be created on any system, whoever runs this.
    std::fs::write(app.join(PORTABLE_DATA), "").unwrap();
    let out = run(&sb, &exe_in(&app), None);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(err.contains("This portable copy cannot write its data folder") && err.contains(PORTABLE_DATA), "{err}");
    untouched(&sb);
}

/// A link to the program (`~/bin/harness-view`) is the same copy: the marker beside the file counts.
#[cfg(unix)]
#[test]
fn a_link_to_a_portable_copy_is_still_portable() {
    let sb = Sandbox::new();
    let app = copy(&sb, true);
    let link = sb.dir.join("harness-view-link");
    std::os::unix::fs::symlink(exe_in(&app), &link).unwrap();
    run(&sb, &link, None);
    assert!(app.join(PORTABLE_DATA).join("update").join("state.json").is_file());
    untouched(&sb);
}
