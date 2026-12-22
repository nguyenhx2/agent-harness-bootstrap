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

/// Double-clicked in Explorer, the program is alone in a console of its own: it opens the app
/// instead of printing a line nobody can read. Windows' own `hostname` stands for the app here.
#[cfg(windows)]
#[test]
fn a_bare_launch_in_its_own_console_starts_the_app_beside_it() {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    let sb = hv_core::testkit::Sandbox::new();
    let cli = sb.dir.join("harness-view.exe");
    std::fs::copy(BIN, &cli).unwrap();
    let bare = |flags: u32| {
        let out = Command::new(&cli).creation_flags(flags).stdin(std::process::Stdio::null()).output().unwrap();
        // The app inherits stdout, so what it prints shows that it ran.
        (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout))
    };
    let (code, said) = bare(CREATE_NEW_CONSOLE);
    assert_eq!(code, Some(2), "{said}");
    assert!(said.contains("could not be started") && said.contains("harness-view-app.exe"), "{said}");
    let hostname = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("hostname.exe");
    std::fs::copy(&hostname, sb.dir.join("harness-view-app.exe")).unwrap();
    let name = Command::new(&hostname).output().unwrap().stdout;
    assert_eq!(bare(CREATE_NEW_CONSOLE), (Some(0), String::from_utf8_lossy(&name).into_owned()));
    // The same copy from a terminal keeps the notice.
    let (code, said) = bare(0);
    assert!(code == Some(2) && said.contains("removed in 2.0.0"), "{said}");
}

#[test]
fn the_ordinary_usage_text_no_longer_offers_serve() {
    let (code, _, stderr) = run(&["--help"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("scan"), "{stderr}");
    assert!(!stderr.contains("serve [path]"), "{stderr}");
}
