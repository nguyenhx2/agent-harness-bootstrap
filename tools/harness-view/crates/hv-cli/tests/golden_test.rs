//! Golden files for the byte-stable outputs (ADR 0008): `scan`, `assess --json`, the human
//! `assess` text in English and Japanese, and `rubric` in both languages, for every fixture.
//!
//! They were recorded from the last single-crate build, before the 2.0 workspace split, and every
//! later commit must reproduce them exactly. The binary is run for real, so the comparison covers
//! argument parsing and stdout as a user sees them, not only the library functions.
//!
//! Two things are normalised, both properties of the checkout rather than of the binary:
//! - The fixture is copied to a temp folder with CRLF turned back into LF. Every fixture blob is LF;
//!   a Windows checkout with `core.autocrlf` rewrites some of them, and the graph records file
//!   sizes, so without this the same commit would give different bytes on different systems.
//! - The absolute repository root, which `assess` prints, is replaced by `<ROOT>`.
//!
//! A deliberate output change is a schema decision, not a side effect. Re-record with
//! `HV_GOLDEN_BLESS=1 cargo test --test golden_test` and say why in the changelog.

use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_harness-view");

fn tool_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn golden_dir() -> PathBuf {
    tool_dir().join("tests").join("golden")
}

const FIXTURES: &[&str] = &["fixture", "kit-fixture"];

fn run(args: &[&str]) -> (i32, Vec<u8>) {
    let out = Command::new(BIN)
        .args(args)
        .output()
        .expect("run harness-view");
    (out.status.code().unwrap_or(-1), out.stdout)
}

/// The root exactly as `assess --json` prints it, taken from the output itself so the test does
/// not re-derive the formatting rules of the binary.
fn printed_root(json: &[u8]) -> String {
    let v: serde_json::Value = serde_json::from_slice(json).expect("assess --json is JSON");
    v["root"].as_str().expect("assess --json has a root").to_string()
}

fn normalise(bytes: &[u8], root: &str) -> Vec<u8> {
    let s = String::from_utf8(bytes.to_vec()).expect("output is UTF-8");
    s.replace(root, "<ROOT>").into_bytes()
}

fn check(name: &str, actual: &[u8], failures: &mut Vec<String>) {
    let path = golden_dir().join(name);
    if std::env::var_os("HV_GOLDEN_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().expect("golden file has a folder")).expect("mkdir");
        std::fs::write(&path, actual).expect("write golden file");
        return;
    }
    match std::fs::read(&path) {
        Ok(want) if want == actual => {}
        Ok(want) => {
            let w = String::from_utf8_lossy(&want);
            let a = String::from_utf8_lossy(actual);
            let line = w
                .lines()
                .zip(a.lines())
                .position(|(x, y)| x != y)
                .map(|i| i + 1)
                .unwrap_or_else(|| w.lines().count().min(a.lines().count()) + 1);
            failures.push(format!(
                "{name}: differs from the golden file (first difference at line {line}; {} bytes recorded, {} bytes now)",
                want.len(),
                actual.len()
            ));
        }
        Err(e) => failures.push(format!("{name}: no golden file ({e})")),
    }
}

/// Copy a fixture as its committed bytes: every fixture blob is LF, so CRLF in the working tree
/// can only have come from the checkout, and a file `.gitignore` lists under `tests/` (an output
/// an older tool wrote into the fixture) is not part of it. As `hv_core::testkit::copy_as_committed`.
fn copy_as_committed(src: &Path, dst: &Path) {
    let ignore = std::fs::read_to_string(tool_dir().join(".gitignore")).unwrap_or_default();
    let skip: Vec<PathBuf> = ignore
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("tests/"))
        .filter_map(|l| tool_dir().join(l).canonicalize().ok())
        .collect();
    copy_tree(src, dst, &skip);
}

fn copy_tree(src: &Path, dst: &Path, skip: &[PathBuf]) {
    std::fs::create_dir_all(dst).expect("mkdir");
    for entry in std::fs::read_dir(src).expect("read fixture") {
        let entry = entry.expect("dir entry");
        let to = dst.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_tree(&entry.path(), &to, skip);
        } else if entry.path().canonicalize().is_ok_and(|p| skip.contains(&p)) {
            continue;
        } else {
            let bytes = std::fs::read(entry.path()).expect("read fixture file");
            let mut out = Vec::with_capacity(bytes.len());
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                    continue;
                }
                out.push(bytes[i]);
                i += 1;
            }
            std::fs::write(&to, out).expect("write fixture copy");
        }
    }
}

fn fixture_outputs(fixture: &str, failures: &mut Vec<String>) {
    let work = std::env::temp_dir().join(format!("hv-golden-{}", std::process::id()));
    let root = work.join(fixture);
    let _ = std::fs::remove_dir_all(&root);
    copy_as_committed(&tool_dir().join("tests").join(fixture), &root);
    let root_s = root.to_str().expect("fixture path is UTF-8");

    let (code, json) = run(&["assess", root_s, "--json"]);
    let printed = printed_root(&json);
    check(&format!("{fixture}/assess.json"), &normalise(&json, &printed), failures);
    check(&format!("{fixture}/assess.exit"), format!("{code}\n").as_bytes(), failures);

    let (_, en) = run(&["assess", root_s]);
    check(&format!("{fixture}/assess.en.txt"), &normalise(&en, &printed), failures);
    let (_, ja) = run(&["assess", root_s, "--lang", "ja"]);
    check(&format!("{fixture}/assess.ja.txt"), &normalise(&ja, &printed), failures);

    let out = work.join(format!("{fixture}.graph.json"));
    let out_s = out.to_str().expect("temp path is UTF-8");
    let (code, _) = run(&["scan", root_s, "-o", out_s]);
    assert_eq!(code, 0, "scan of {fixture} failed");
    let graph = std::fs::read(&out).expect("scan wrote the graph");
    let _ = std::fs::remove_file(&out);
    check(&format!("{fixture}/graph.json"), &normalise(&graph, &printed), failures);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn byte_stable_outputs_match_the_golden_files() {
    let mut failures = Vec::new();
    for f in FIXTURES {
        fixture_outputs(f, &mut failures);
    }
    let (_, en) = run(&["rubric"]);
    check("rubric.en.md", &en, &mut failures);
    let (_, ja) = run(&["rubric", "--lang", "ja"]);
    check("rubric.ja.md", &ja, &mut failures);
    assert!(failures.is_empty(), "golden mismatch:\n  {}", failures.join("\n  "));
}

/// The comparison must be able to fail: a changed byte in a recorded output is reported.
#[test]
fn a_changed_byte_is_reported() {
    let mut failures = Vec::new();
    let path: &Path = &golden_dir().join("rubric.en.md");
    if std::env::var_os("HV_GOLDEN_BLESS").is_some() || !path.exists() {
        return;
    }
    let mut bytes = std::fs::read(path).expect("read golden");
    bytes.push(b'\n');
    check("rubric.en.md", &bytes, &mut failures);
    assert_eq!(failures.len(), 1, "an appended byte went unnoticed");
}
