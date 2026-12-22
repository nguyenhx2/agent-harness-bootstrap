//! ADR 0008: `serve` and a bare launch start nothing. Each prints one line to stderr that names
//! the replacement and exits 2; a removed command that fell through to the generic usage text
//! would read as a broken install.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_harness-view");

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(BIN).args(args).output().expect("run harness-view");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn serve_exits_2_with_a_one_line_notice_pointing_to_the_app() {
    for args in [vec!["serve"], vec!["serve", ".", "--port", "7420"]] {
        let (code, stdout, stderr) = run(&args);
        assert_eq!(code, 2, "{args:?}: {stderr}");
        assert!(stdout.is_empty(), "{args:?} printed to stdout: {stdout}");
        assert_eq!(stderr.trim_end().lines().count(), 1, "{args:?}: {stderr}");
        assert!(stderr.contains("removed in 2.0.0"), "{stderr}");
        assert!(stderr.contains("harness-view-app"), "{stderr}");
    }
}

#[test]
fn a_bare_launch_gives_the_same_notice() {
    let (code, _, stderr) = run(&[]);
    assert_eq!(code, 2, "{stderr}");
    assert_eq!(stderr.trim_end().lines().count(), 1, "{stderr}");
    assert!(stderr.contains("harness-view-app"), "{stderr}");
}

#[test]
fn the_ordinary_usage_text_no_longer_offers_serve() {
    let (code, _, stderr) = run(&["--help"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("scan"), "{stderr}");
    assert!(!stderr.contains("serve [path]"), "{stderr}");
}
