//! `harness-view compare`: its output, its exit codes, and that it writes nothing.

use hv_core::testkit::{copy_as_committed, fixture, Sandbox};
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&Path]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_harness-view")).arg("compare").args(args).output().expect("run harness-view");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code().unwrap_or(-1), text(&out.stdout), text(&out.stderr))
}

fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            out.extend(tree(&e.path()));
        } else {
            out.push((e.path(), std::fs::read(e.path()).unwrap()));
        }
    }
    out.sort();
    out
}

#[test]
fn compare_prints_the_difference_and_writes_nothing() {
    let sb = Sandbox::new();
    let (a, b) = (sb.dir.join("a"), sb.dir.join("b"));
    copy_as_committed(&fixture("fixture"), &a);
    copy_as_committed(&fixture("kit-fixture"), &b);
    let before = (tree(&a), tree(&b));

    let (code, out, err) = run(&[&a, &b]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.contains("score: 97 -> 99 (+2)"), "{out}");
    assert!(out.contains("  app-dev\n    only in A: sonnet, medium, 6 tools\n"), "{out}");
    assert_eq!(run(&[&a, &b]).1, out, "two runs differ");

    let (code, json, _) = run(&[&a, &b, Path::new("--json")]);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!((code, &v["score_difference"]), (0, &serde_json::json!(2)));

    let (code, out, _) = run(&[&a, &a]);
    assert_eq!(code, 0);
    assert!(out.contains("differences: 0\n"), "{out}");
    assert_eq!((tree(&a), tree(&b)), before, "compare changed a folder");
}

#[test]
fn a_folder_that_cannot_be_scanned_exits_1_and_wrong_arguments_exit_2() {
    let sb = Sandbox::new();
    let a = sb.repo("fixture");
    let (code, out, err) = run(&[&a, &sb.home]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("has no .claude/ folder"), "{err}");
    assert!(!err.contains(r"\\?\"), "the verbatim prefix is shown: {err}");
    // `scan` and `assess` say it too, and so does a folder given in its verbatim form.
    let real = sb.home.canonicalize().unwrap();
    for command in ["scan", "assess", "watch"] {
        let out = Command::new(env!("CARGO_BIN_EXE_harness-view")).arg(command).arg(&real).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(err.contains("has no .claude/") && !err.contains(r"\\?\"), "{command}: {err}");
    }
    let (_, out, _) = run(&[&a.canonicalize().unwrap(), &a]);
    assert!(out.contains("differences: 0\n") && !out.contains("?"), "{out}");
    let (_, _, err) = run(&[&a, &real.join("nowhere")]);
    assert!(err.contains("nowhere") && !err.contains(r"\\?\"), "{err}");
    for args in [vec![a.as_path()], vec![&a, &a, &a], vec![&a, &a, Path::new("--lang")]] {
        let (code, out, err) = run(&args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}");
        assert!(err.contains("harness-view compare <folder A> <folder B> [--json]"), "{err}");
    }
}
