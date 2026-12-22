//! `harness-view prompt`: what it prints, its exit codes, and that it writes nothing.

use hv_core::prompt::{build, Options, Pick, MIN_CHARS};
use hv_core::testkit::Sandbox;
use hv_core::{assess, scan};
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_harness-view")).arg("prompt").args(args).output().expect("run harness-view");
    let text = |b: &[u8]| String::from_utf8(b.to_vec()).expect("UTF-8");
    (out.status.code().unwrap_or(-1), text(&out.stdout), text(&out.stderr))
}

fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            out.extend(files(&e.path()));
        } else {
            out.push((e.path(), std::fs::read(e.path()).unwrap()));
        }
    }
    out.sort();
    out
}

#[test]
fn it_prints_the_prompt_of_the_core_and_writes_nothing() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    std::fs::write(root.join(".claude/settings.json"), "{}").unwrap();
    let before = files(&root);
    let a = assess::assess(&root, &scan::scan(&root));
    let path = root.to_str().unwrap();
    // The program names itself for an agent that has none on its PATH.
    let core = |pick: Pick, ja: bool| {
        let program = Some(PathBuf::from(env!("CARGO_BIN_EXE_harness-view")).canonicalize().unwrap());
        build(&a, &pick, &Options { ja, program, ..Options::default() }).text
    };
    let all = || Pick::Shown { severity: String::new() };
    let high = || Pick::Shown { severity: "high".into() };
    let key = a["findings"][0]["key"].as_str().unwrap();
    let wide = [path, "--severity", "HIGH, medium,low", "--severity", "info"];
    let cases: [(&[&str], String); 6] = [
        (&[path], core(all(), false)),
        (&wide, core(all(), false)),
        (&[path, "--lang", "ja"], core(all(), true)),
        (&["--severity", "high", path], core(high(), false)),
        (&[path, "--rule", "saf-07", "--lang", "en"], core(Pick::Rule("SAF-07".into()), false)),
        (&[path, "--key", key], core(Pick::One(key.into()), false)),
    ];
    for (args, want) in cases {
        let (code, out, err) = run(args);
        assert_eq!((code, err.as_str()), (0, ""), "{args:?}");
        assert!(!out.is_empty() && out == want, "{args:?}: {out}");
    }
    assert_ne!(core(high(), false), core(all(), false));
    assert_eq!(files(&root), before, "prompt changed the folder");
}

#[test]
fn nothing_to_fix_prints_nothing_and_a_wrong_argument_is_not_nothing_to_fix() {
    let sb = Sandbox::new();
    let root = sb.repo("kit-fixture");
    let path = root.to_str().unwrap();
    let (code, out, err) = run(&[path, "--rule", "SAF-07"]);
    assert_eq!((code, out.as_str(), err.trim_end()), (0, "", "harness-view: no findings match"));

    let (code, out, err) = run(&[sb.home.to_str().unwrap()]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("has no .claude/ directory"), "{err}");

    for args in [
        vec!["--rule"], vec!["--rule", "SAF-99"], vec!["--severity", "severe"], vec!["--lang", "fr"], vec!["--max-chars", "many"],
        vec!["--max-chars", "100"], vec!["--json"], vec![path, path],
    ] {
        let (code, out, err) = run(&args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}: {err}");
        assert!(!err.is_empty());
    }
}

#[test]
fn a_prompt_cut_by_the_limit_says_so_beside_the_text() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    for i in 0..60 {
        std::fs::write(root.join(format!(".claude/agents/seat-number-{i}.md")), "---\nname: x\n---\n").unwrap();
    }
    let limit = (MIN_CHARS + 1000).to_string();
    let (code, out, err) = run(&[root.to_str().unwrap(), "--max-chars", &limit]);
    assert_eq!(code, 0);
    assert!(out.chars().count() <= MIN_CHARS + 1000 && out.contains("Not in this prompt: "), "{out}");
    assert!(err.contains(&format!("did not fit in {limit} characters")), "{err}");
}
