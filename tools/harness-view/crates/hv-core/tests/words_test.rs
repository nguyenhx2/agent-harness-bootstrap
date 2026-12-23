//! What a user reads says "agent"; "seat" is a word of the source only.

use hv_core::rubric;

fn says_seat(text: &str) -> Vec<&str> {
    let word = |w: &str| matches!(w.to_lowercase().as_str(), "seat" | "seats");
    text.lines().filter(|l| l.split(|c: char| !c.is_alphanumeric()).any(word)).collect()
}

#[test]
fn a_user_reads_agent_and_never_seat() {
    assert_eq!(says_seat("Edit seat\nseated"), ["Edit seat"]);
    let tool = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |f: &str| std::fs::read_to_string(tool.join(f)).unwrap();
    // The lines with `#:` name source files.
    let pot: String = read("i18n/harness-view-app.pot").lines().filter(|l| !l.starts_with('#')).map(|l| format!("{l}\n")).collect();
    assert!(pot.contains("Edit agent"));
    assert_eq!(says_seat(&pot), Vec::<&str>::new());
    assert_eq!(says_seat(&rubric::markdown("en")), Vec::<&str>::new());
    assert_eq!(says_seat(&read("tests/golden/prompt/all.en.txt")), Vec::<&str>::new());
    for ja in [read("i18n/ja/LC_MESSAGES/harness-view-app.po"), rubric::markdown("ja"), read("tests/golden/prompt/all.ja.txt")] {
        assert!(!ja.contains('席'));
    }
}
