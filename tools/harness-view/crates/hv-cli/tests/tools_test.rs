//! `harness-view tools`: its output, its exit codes, and that it writes nothing.

use hv_core::testkit::{golden, Sandbox};
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&Path]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_harness-view")).arg("tools").args(args).output().expect("run harness-view");
    let text = |b: &[u8]| String::from_utf8(b.to_vec()).expect("UTF-8");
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
fn tools_prints_the_recorded_report_and_writes_nothing() {
    let sb = Sandbox::new();
    let root = sb.repo("tools-fixture");
    let before = tree(&root);
    let mut wrong = Vec::new();
    for (name, args) in [("tools/en.txt", vec![]), ("tools/ja.txt", vec!["--lang", "ja"]), ("tools/report.json", vec!["--json"])] {
        let mut all = vec![root.as_path()];
        all.extend(args.iter().map(Path::new));
        let (code, out, err) = run(&all);
        assert_eq!((code, err.as_str()), (0, ""), "{name}");
        assert_eq!(run(&all).1, out, "{name}: two runs differ");
        let shown = hv_core::paths::shown(&root.canonicalize().unwrap());
        let quoted = serde_json::to_string(&shown).unwrap();
        let out = out.replace(quoted.trim_matches('"'), "<ROOT>").replace(&shown, "<ROOT>");
        assert!(out.contains("<ROOT>"), "{name}");
        wrong.extend(golden(name, out.as_bytes()));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(tree(&root), before, "tools changed the folder");
}

#[test]
fn a_folder_without_a_harness_exits_1_and_wrong_arguments_exit_2() {
    let sb = Sandbox::new();
    let root = sb.repo("tools-fixture");
    let (code, out, err) = run(&[&sb.home]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("has no .claude/ directory") && !err.contains(r"\\?\"), "{err}");
    for args in [vec!["--lang"], vec!["--lang", "fr"], vec!["--since", "x"]] {
        let mut all = vec![root.as_path()];
        all.extend(args.iter().map(Path::new));
        let (code, out, err) = run(&all);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}");
        assert!(err.contains("harness-view tools [path] [--json] [--lang ja]"), "{err}");
    }
    assert_eq!(run(&[&root, &root]).0, 2);
}
