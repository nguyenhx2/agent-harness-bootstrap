//! The words of the Tools page in both languages. A program of its own: the language is one for the
//! whole process.

use hv_core::scan::Files;
use hv_core::testkit::Sandbox;
use hv_core::tools;
use hv_core::view::PageView;
use hv_core::view::tools::{Page, State, View, from_report};
use serde_json::Value;

/// Every text the page shows of `r`, with each tool opened in turn.
fn texts(r: &Value) -> Vec<String> {
    let page = |id: &str| from_report(r, &State { open: id.into(), ..State::default() });
    let View { has, lacks, no_guards, table, chips, .. } = page("");
    let mut out = vec![has, lacks, no_guards.title, no_guards.text];
    out.extend(chips.into_iter().map(|c| c.label));
    for l in table.lines {
        out.extend(l.cells);
        let d = page(&l.key).detail.expect("the tool opens");
        out.extend(d.reasons.into_iter().chain(d.machine).chain([d.state, d.guards.title, d.guards.text, d.docs_read]));
        out.extend(d.facts.into_iter().flat_map(|f| [f.0, f.1]));
        for p in d.parts {
            out.extend(p.warnings.into_iter().chain(p.files.into_iter().map(|f| f.note)).chain([p.name, p.state, p.limit, p.condition, p.read]));
        }
    }
    out.retain(|t| !t.is_empty());
    out
}

/// Every text of the changes the presets show, and what stands above the table.
fn of_changes() -> Vec<String> {
    let mut out = Vec::new();
    for v in Page::presets().iter().filter(|p| p.0.starts_with("add-") || p.0.starts_with("undo-")).map(|p| p.1()) {
        out.push(v.earlier.text);
        out.extend(v.detail.map(|d| d.offer.why));
        let Some(c) = v.change else { continue };
        out.extend([c.title, c.subtitle, c.said, c.said_text, c.action]);
        out.extend(c.cautions.into_iter().chain(c.sections.iter().flat_map(|s| s.lines.clone())).flat_map(|(a, b)| [a, b]));
        out.extend(c.sections.into_iter().map(|s| s.title));
        out.extend(c.chips.into_iter().map(|c| c.label));
        out.extend(c.table.lines.into_iter().flat_map(|l| l.cells));
    }
    out.retain(|t| !t.is_empty());
    assert!(out.len() > 100, "only {} texts", out.len());
    out
}

/// The window says folder, names no script the user has not heard of, and offers nothing the page
/// cannot do.
#[test]
fn the_page_says_folder_and_promises_nothing_in_both_languages() {
    let sb = Sandbox::new();
    let made = sb.dir.join("made");
    for (rel, text) in [("AGENTS.md", "# A\n"), (".claude/rules/api.md", "# r\n"), (".claude/settings.json", r#"{"permissions":{"deny":["Read(./.env)"]}}"#)] {
        let p = made.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let reports: Vec<Value> = [sb.repo("tools-fixture"), sb.repo("fixture"), made].iter().map(|r| tools::to_json(&tools::detect(&Files::new(r)))).collect();
    for lang in ["en", "ja"] {
        hv_core::i18n::set_language(lang);
        for t in of_changes() {
            for bad in ["repositor", "リポジトリ", "porter", "移植", " seat", "席", "refused: ", "拒否: ", "`"] {
                assert!(!t.contains(bad), "{lang}: {t}");
            }
            assert!(lang == "en" || t.split_whitespace().count() <= 3 || !t.is_ascii() || t.contains("denied"), "not in Japanese: {t}");
        }
        for r in &reports {
            for t in texts(r) {
                for bad in ["repositor", "リポジトリ", "can add", "追加できます", "not written yet", "まだ作成", "porter", "移植", " seat", "席", "`"] {
                    assert!(!t.contains(bad), "{lang}: {t}");
                }
                // A name, a number or a version is the same in both; a sentence is not.
                let sentence = t.split_whitespace().count() > 3 && !t.contains('\u{b7}');
                assert!(lang == "en" || !sentence || !t.is_ascii(), "not in Japanese: {t}");
            }
        }
    }
}
