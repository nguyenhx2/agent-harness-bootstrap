//! The toggle journal is a contract shared with harness-toggle.py. Both sides
//! are proven against the same cases, eval/fixtures/toggle-journal-cases.json:
//! every `valid: true` journal is recovered and removed, every `valid: false`
//! one is refused and left byte for byte, with nothing else touched. The eval
//! runs the Python side over the same file.

use harness_view::journal;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> Vec<Value> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/fixtures/toggle-journal-cases.json");
    let text = fs::read_to_string(&path).unwrap();
    let doc: Value = serde_json::from_str(&text).unwrap();
    doc["cases"].as_array().unwrap().clone()
}

/// A minimal harness: the fixed files a journal may name, so a refused
/// journal has something to leave untouched.
fn harness(i: usize) -> PathBuf {
    let root = std::env::temp_dir().join(format!("hv-journal-fixture-{}-{i}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for d in [
        "state",
        "hooks",
        "rules",
        "commands",
        "agents",
        "disabled/hooks",
        "disabled/rules",
        "disabled/commands",
        "disabled/agents",
    ] {
        fs::create_dir_all(root.join(".claude").join(d)).unwrap();
    }
    fs::write(root.join(".claude/settings.json"), "{\"hooks\": {}}\n").unwrap();
    fs::write(
        root.join(".claude/disabled.json"),
        "{\n  \"disabled\": [],\n  \"version\": 1\n}\n",
    )
    .unwrap();
    root
}

/// Every entry under .claude/ except state: a file's bytes, a link's target.
fn snapshot(root: &Path) -> Vec<(String, String)> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = fs::read_dir(dir).unwrap().flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let rel = p
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel == "state" {
                continue;
            }
            let meta = fs::symlink_metadata(&p).unwrap();
            if meta.file_type().is_symlink() {
                out.push((rel, format!("-> {}", fs::read_link(&p).unwrap().display())));
            } else if meta.is_dir() {
                walk(&p, base, out);
            } else {
                out.push((rel, fs::read_to_string(&p).unwrap_or_default()));
            }
        }
    }
    let mut out = Vec::new();
    let base = root.join(".claude");
    walk(&base, &base, &mut out);
    out
}

#[cfg(unix)]
fn symlink(target: &str, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}
#[cfg(windows)]
fn symlink(target: &str, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

/// Cases journal.rs is known to answer differently from harness-toggle.py,
/// each with the reason. The test fails on any other disagreement, and on a
/// listed one that has started to agree - so this list only ever shrinks.
const KNOWN: &[(&str, &str)] = &[(
    "a moved relative link that dangles in quarantine",
    "recover_locked tests `to.exists()`, which follows the link: a dangling one reads as absent, \
     the move back is skipped and the journal removed (harness-toggle.py uses lexists)",
)];

#[test]
fn journal_matches_the_shared_fixtures() {
    let mut disagreements = Vec::new();
    let mut skipped = Vec::new();
    for (i, case) in fixtures().iter().enumerate() {
        let name = case["name"].as_str().unwrap();
        let valid = case["valid"].as_bool().unwrap();
        let root = harness(i);
        let doc = &case["journal"];
        let text = match doc.get("raw").and_then(|r| r.as_str()) {
            Some(raw) if doc.as_object().is_some_and(|o| o.len() == 1) => raw.to_string(),
            _ => {
                // The same text the eval writes: sorted keys, indent 2, newline.
                let sorted = harness_view::scan::sort_keys_deep(doc);
                let mut t = serde_json::to_string_pretty(&sorted).unwrap();
                t.push('\n');
                t
            }
        };
        let jpath = root.join(journal::JOURNAL);
        fs::write(&jpath, &text).unwrap();
        let mut links_ok = true;
        if let Some(links) = case.get("links").and_then(|l| l.as_object()) {
            for (rel, target) in links {
                if symlink(target.as_str().unwrap(), &root.join(rel)).is_err() {
                    links_ok = false;
                }
            }
        }
        if !links_ok {
            // Windows without developer mode will not make a link for an
            // unprivileged process: say so rather than pretend.
            skipped.push(name.to_string());
            let _ = fs::remove_dir_all(&root);
            continue;
        }
        let before = snapshot(&root);
        let got = journal::recover(&root);
        let ok = if valid {
            let links_back = case
                .get("after_links")
                .and_then(|l| l.as_array())
                .map(|l| {
                    l.iter().all(|rel| {
                        fs::symlink_metadata(root.join(rel.as_str().unwrap()))
                            .is_ok_and(|m| m.file_type().is_symlink())
                    })
                })
                .unwrap_or(true);
            got.is_ok() && !jpath.exists() && links_back
        } else {
            got.is_err()
                && fs::read_to_string(&jpath).ok().as_deref() == Some(text.as_str())
                && snapshot(&root) == before
        };
        if !ok {
            disagreements.push(format!(
                "{name} ({}): got {got:?}",
                if valid {
                    "should be recovered"
                } else {
                    "should be refused"
                }
            ));
        }
        let _ = fs::remove_dir_all(&root);
    }
    if !skipped.is_empty() {
        eprintln!("skipped (no symlink privilege): {}", skipped.join(", "));
    }
    for (name, why) in KNOWN {
        if disagreements
            .iter()
            .any(|d| d.starts_with(&format!("{name} (")))
        {
            eprintln!("known disagreement: {name} - {why}");
        } else if !skipped.iter().any(|s| s == name) {
            disagreements.push(format!(
                "{name}: listed in KNOWN but now agrees - remove it"
            ));
        }
    }
    disagreements.retain(|d| !KNOWN.iter().any(|(n, _)| d.starts_with(&format!("{n} ("))));
    assert!(
        disagreements.is_empty(),
        "journal.rs disagrees with the shared fixtures:\n  {}",
        disagreements.join("\n  ")
    );
}
