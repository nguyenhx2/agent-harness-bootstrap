//! The comparison of two folders (issue #108): what it finds, what it must not call a
//! difference, and what it must not call identical.

use hv_core::compare::{diff, filter, sort, to_json, to_text, Comparison, Domain, Filter, Property, Row, Side, SortKey, State, Value};
use hv_core::testkit::Sandbox;
use hv_core::view::compare as page;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// Two copies of the fixture, `edit` applied to the second.
fn edited(sb: &Sandbox, edit: impl Fn(&Path)) -> (Side, Side) {
    let a = sb.repo("fixture");
    let b = sb.dir.join("edited");
    hv_core::testkit::copy_as_committed(&a, &b);
    edit(&b);
    (Side::scan(&a), Side::scan(&b))
}

fn replace(root: &Path, rel: &str, from: &str, to: &str) {
    let old = std::fs::read_to_string(root.join(rel)).unwrap();
    assert!(old.contains(from), "{rel} has no {from:?}");
    write(root, rel, &old.replace(from, to));
}

fn row<'a>(c: &'a Comparison, domain: Domain, object: &str, p: Option<Property>) -> &'a Row {
    let mut hits = c.rows.iter().filter(|r| r.domain == domain && r.object == object && r.property == p);
    let r = hits.next().unwrap_or_else(|| panic!("no row {object} {p:?} in {:#?}", c.rows));
    assert!(hits.next().is_none(), "{object} {p:?} has two rows");
    r
}

fn set(v: &[&str]) -> Option<Value> {
    Some(Value::Set(v.iter().map(|s| s.to_string()).collect()))
}

fn text(v: &str) -> Option<Value> {
    Some(Value::Text(v.into()))
}

fn not_identical(c: &Comparison) -> Vec<(Domain, &str, Option<Property>, State)> {
    c.rows.iter().filter(|r| r.state != State::Identical).map(|r| (r.domain, r.object.as_str(), r.property, r.state)).collect()
}

fn mirrored(c: &Comparison) -> Comparison {
    let mut m = c.clone();
    for r in &mut m.rows {
        std::mem::swap(&mut r.a, &mut r.b);
        std::mem::swap(&mut r.added, &mut r.removed);
        std::mem::swap(&mut r.place_a, &mut r.place_b);
        r.state = match r.state {
            State::OnlyA => State::OnlyB,
            State::OnlyB => State::OnlyA,
            s => s,
        };
    }
    m
}

#[test]
fn two_different_harnesses_give_every_kind_of_row() {
    let sb = Sandbox::new();
    let (a, b) = (Side::scan(&sb.repo("fixture")), Side::scan(&sb.repo("kit-fixture")));
    let c = diff(&a, &b);
    assert_eq!((c.summary.score_a, c.summary.score_b), (Some(97), Some(99)));
    assert_eq!(c.summary.score_difference, Some(2));
    assert_eq!(row(&c, Domain::Seats, "agent:app-dev", None).state, State::OnlyA);
    assert_eq!(row(&c, Domain::Seats, "agent:app-dev", None).a, text("sonnet, medium, 6 tools"));
    assert_eq!(row(&c, Domain::Seats, "agent:editor", None).state, State::OnlyB);
    assert_eq!(row(&c, Domain::Rules, "rule:agent-guardrails", Some(Property::Loads)).state, State::Identical);
    assert_eq!(row(&c, Domain::Skills, "skill:citation-style", None).state, State::OnlyB);
    // The command settings.json runs without a hook file.
    assert_eq!(row(&c, Domain::Hooks, "inline:settings:SessionStart", None).state, State::OnlyB);
    let gate = row(&c, Domain::Gates, "gate:merge-request", Some(Property::Reviewers));
    assert_eq!((gate.state, &gate.added), (State::Changed, &vec!["agent:editor".to_string()]));
    let safety = row(&c, Domain::Score, "category:Safety", Some(Property::Score));
    assert_eq!((&safety.a, &safety.b), (&Some(Value::Number(89)), &Some(Value::Number(95))));
    // Both have SAF-14, at different lines of settings.json.
    let saf14 = c.rows.iter().filter(|r| r.object.starts_with("harness-unprotected|")).collect::<Vec<_>>();
    assert!(!saf14.is_empty() && saf14.iter().all(|r| r.state == State::Identical), "{saf14:#?}");
}

#[test]
fn equal_folders_have_no_difference() {
    let sb = Sandbox::new();
    for name in ["fixture", "kit-fixture"] {
        let root = sb.repo(name);
        let copy = sb.dir.join("copy").join(name);
        hv_core::testkit::copy_as_committed(&root, &copy);
        let c = diff(&Side::scan(&root), &Side::scan(&copy));
        assert!(c.rows.len() > 50, "{name}: {} rows", c.rows.len());
        assert_eq!(not_identical(&c), vec![], "{name}");
        assert_eq!(c.summary.differences(), 0);
        assert_eq!(c.summary.score_difference, Some(0));
    }
}

#[test]
fn swapping_the_folders_mirrors_the_result() {
    let sb = Sandbox::new();
    let (a, b) = (Side::scan(&sb.repo("fixture")), Side::scan(&sb.repo("kit-fixture")));
    let (ab, ba) = (diff(&a, &b), diff(&b, &a));
    assert_eq!(mirrored(&ab).rows, ba.rows);
    assert_eq!(ab.summary.score_difference.map(|d| -d), ba.summary.score_difference);
    assert_eq!(ab.summary.total(State::OnlyA), ba.summary.total(State::OnlyB));
    assert_eq!(ab.summary.differences(), ba.summary.differences());
    // One side failed, both ways round.
    let bad = Side::Failed("no".into());
    assert_eq!(mirrored(&diff(&a, &bad)).rows, diff(&bad, &a).rows);
}

#[test]
fn a_seat_is_compared_property_by_property() {
    let sb = Sandbox::new();
    let (a, b) = edited(&sb, |r| {
        let f = ".claude/agents/app-dev.md";
        replace(r, f, "model: sonnet", "model: opus # the hard cases");
        replace(r, f, "effort: medium\n", "");
        let old = std::fs::read_to_string(r.join(f)).unwrap();
        let tools = old.lines().find(|l| l.starts_with("tools:")).unwrap().to_string();
        replace(r, f, &tools, "tools: Glob, Grep, Read, WebFetch, Agent(b-seat, a-seat)");
    });
    let c = diff(&a, &b);
    let get = |p| row(&c, Domain::Seats, "agent:app-dev", Some(p));
    assert_eq!((&get(Property::Model).a, &get(Property::Model).b), (&text("sonnet"), &text("opus")));
    assert_eq!((get(Property::Effort).state, &get(Property::Effort).b), (State::Changed, &None));
    let tools = get(Property::Tools);
    assert_eq!(tools.state, State::Changed);
    assert_eq!(tools.added, ["Agent", "WebFetch"]);
    assert_eq!(tools.removed, ["Bash", "Edit", "Write"]);
    assert_eq!(get(Property::Spawns).b, set(&["a-seat", "b-seat"]));
    assert_eq!(get(Property::MaxTurns).state, State::Identical);
    assert_eq!(c.summary.domains[&Domain::Seats].of(State::Changed), 1);
}

/// The graph keeps 300 characters of a description and eight paths of a rule; a difference after
/// that is still a difference.
#[test]
fn what_the_graph_cuts_off_is_compared_in_full() {
    let sb = Sandbox::new();
    let make = |name: &str, end: &str| {
        let r = sb.dir.join(name);
        let paths: Vec<String> = (0..9).map(|i| format!("\"p{i}{}\"", if i == 8 { end } else { "" })).collect();
        write(&r, ".claude/agents/dev.md", &format!("---\ndescription: {}{end}\n---\n", "x".repeat(400)));
        write(&r, ".claude/rules/r.md", &format!("---\npaths: [{}]\n---\n", paths.join(", ")));
        Side::scan(&r)
    };
    let c = diff(&make("a", "1"), &make("b", "2"));
    assert_eq!(row(&c, Domain::Seats, "agent:dev", Some(Property::Description)).state, State::Changed);
    assert_eq!(row(&c, Domain::Rules, "rule:r", Some(Property::Paths)).added, ["p82"]);
}

#[test]
fn a_failed_or_missing_scan_is_unavailable_never_identical_or_removed() {
    let sb = Sandbox::new();
    let a = Side::scan(&sb.repo("fixture"));
    let no_harness = sb.dir.join("plain");
    std::fs::create_dir_all(&no_harness).unwrap();
    let failed = Side::scan(&no_harness);
    assert!(matches!(&failed, Side::Failed(why) if why.contains("has no .claude/ folder")), "{failed:?}");
    for bad in [failed, Side::Missing, Side::scan(&sb.dir.join("nowhere"))] {
        for c in [diff(&a, &bad), diff(&bad, &a)] {
            assert!(!c.rows.is_empty());
            assert!(c.rows.iter().all(|r| r.state == State::Unavailable), "{:?}", not_identical(&c));
            assert_eq!(c.summary.score_difference, None);
            assert_eq!(c.summary.differences(), 0);
        }
        assert_eq!(diff(&bad, &bad), Comparison::default());
    }
}

/// A snapshot that kept the build before a failed one says so, and is not compared.
#[test]
fn a_snapshot_whose_last_rebuild_failed_counts_as_failed() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let mut svc = hv_core::snapshot::SnapshotService::open(&root).unwrap();
    assert!(matches!(Side::of(&svc.current()), Side::Ready(_)));
    std::fs::remove_dir_all(root.join(".claude")).unwrap();
    assert!(svc.rebuild(&[]).is_err());
    assert!(matches!(Side::of(&svc.current()), Side::Failed(_)));
    assert_eq!(Side::of(&hv_core::snapshot::Snapshot::empty()), Side::Missing);
}

#[test]
fn a_moved_line_does_not_make_a_finding_new() {
    let sb = Sandbox::new();
    let table = "| a |\n|---|\n| 1 |\n\n| 2 |\n";
    let make = |name: &str, before: &str| {
        let r = sb.dir.join(name);
        write(&r, ".claude/agents/dev.md", &format!("---\n{before}name: dev\n---\nskills: gone\n"));
        write(&r, "docs/tasks/active/TASK-1.md", &format!("---\nstatus: active\n---\n{}{table}", before.replace("color: red", "Prose.")));
        write(&r, "AGENTS.md", &"line\n".repeat(200 + before.len()));
        Side::scan(&r)
    };
    let (a, b) = (make("a", ""), make("b", "color: red\n"));
    let c = diff(&a, &b);
    let findings: Vec<&Row> = c.rows.iter().filter(|r| r.domain == Domain::Findings).collect();
    for check in ["table-blank-line|", "instruction-length|", "agent-model|"] {
        assert!(findings.iter().any(|r| r.object.starts_with(check)), "no {check} finding: {findings:#?}");
    }
    assert!(findings.iter().all(|r| r.state == State::Identical), "{findings:#?}");
    // They did move, and each folder still knows its own line.
    let t = findings.iter().find(|r| r.object.starts_with("table-blank-line|")).unwrap();
    assert_ne!(t.place_a.as_ref().unwrap().file, t.place_b.as_ref().unwrap().file);
}

#[test]
fn a_finding_the_other_folder_is_not_held_to_is_not_assessed_there() {
    let sb = Sandbox::new();
    let (a, b) = edited(&sb, |r| std::fs::remove_dir_all(r.join("docs/tasks")).unwrap());
    let c = diff(&a, &b);
    let r = c.rows.iter().find(|r| r.object.starts_with("task-no-status|")).unwrap();
    assert_eq!((r.state, &r.b), (State::NotAssessed, &Some(Value::NotAssessed)));
    assert_eq!(row(&c, Domain::Score, "category:Board health", Some(Property::Score)).state, State::NotAssessed);
}

#[test]
fn one_name_in_two_kinds_is_two_objects() {
    let sb = Sandbox::new();
    let (a, b) = (sb.dir.join("a"), sb.dir.join("b"));
    write(&a, ".claude/agents/review.md", "---\nmodel: opus\n---\n");
    write(&a, ".claude/rules/review.md", "# Review\n");
    write(&b, ".claude/commands/review.md", "Review.\n");
    write(&b, ".claude/rules/review.md", "# Review\n");
    let c = diff(&Side::scan(&a), &Side::scan(&b));
    assert_eq!(row(&c, Domain::Seats, "agent:review", None).state, State::OnlyA);
    assert_eq!(row(&c, Domain::Commands, "cmd:review", None).state, State::OnlyB);
    assert_eq!(row(&c, Domain::Rules, "rule:review", Some(Property::Content)).state, State::Identical);
}

const SETTINGS: &str = r#"{"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "bash .claude/hooks/guard.sh"}]}]}}"#;

/// The same harness checked out on Windows (CRLF, `\` in what people typed) and on Unix.
#[test]
fn a_windows_checkout_equals_a_unix_one() {
    let sb = Sandbox::new();
    let make = |name: &str, windows: bool| {
        let r = sb.dir.join(name);
        let t = |s: &str| if windows { s.replace('\n', "\r\n") } else { s.to_string() };
        let command = if windows { SETTINGS.replace(".claude/hooks/", r".claude\\hooks\\") } else { SETTINGS.to_string() };
        write(&r, ".claude/settings.json", &command);
        write(&r, ".claude/hooks/guard.sh", &t("#!/bin/sh\nexit 0\n"));
        write(&r, ".claude/agents/dev.md", &t("---\nmodel: opus\ntools: Read, Grep\n---\nBody.\n"));
        write(&r, ".claude/rules/r.md", &t(if windows { "---\npaths: [src\\app\\**]\n---\n" } else { "---\npaths: [src/app/**]\n---\n" }));
        write(&r, "src/api/CLAUDE.md", &t("Short.\n"));
        Side::scan(&r)
    };
    let c = diff(&make("unix", false), &make("windows", true));
    // The two files a person typed a path into are different files; nothing else is.
    let differs: Vec<_> = not_identical(&c).into_iter().filter(|r| r.3.is_difference()).collect();
    assert_eq!(
        differs,
        vec![
            (Domain::Rules, "rule:r", Some(Property::Content), State::Changed),
            (Domain::Settings, "settings", Some(Property::Content), State::Changed),
        ]
    );
    assert_eq!(row(&c, Domain::Hooks, "hook:guard", Some(Property::Command)).b, set(&["bash .claude/hooks/guard.sh"]));
}

#[test]
fn settings_that_cannot_be_read_are_unavailable_not_removed() {
    let sb = Sandbox::new();
    let (a, b) = edited(&sb, |r| write(r, ".claude/settings.json", "{ half a fi"));
    let c = diff(&a, &b);
    assert_eq!(row(&c, Domain::Settings, "settings", Some(Property::Deny)).state, State::Unavailable);
    assert_eq!(row(&c, Domain::Hooks, "hook:protect-secrets", Some(Property::Events)).state, State::Unavailable);
    assert_eq!(row(&c, Domain::Gates, "tool:PreToolUse", None).state, State::Unavailable);
    // What does not come from settings.json is still compared.
    assert_eq!(row(&c, Domain::Hooks, "hook:protect-secrets", Some(Property::Content)).state, State::Identical);
}

#[test]
fn hooks_and_permissions() {
    let sb = Sandbox::new();
    let (a, b) = edited(&sb, |r| {
        replace(r, ".claude/settings.json", "\"Read|Edit|Write|Bash\"", "\"Bash\"");
        replace(r, ".claude/settings.json", "\"deny\": [", "\"ask\": [\"Bash(git push *)\"], \"deny\": [\"Bash(rm -rf *)\",");
        write(r, ".claude/disabled.json", r#"{"disabled": [{"kind": "hook", "name": "specs-reminder"}]}"#);
    });
    let c = diff(&a, &b);
    let events = row(&c, Domain::Hooks, "hook:protect-secrets", Some(Property::Events));
    assert_eq!((&events.added, &events.removed), (&vec!["PreToolUse Bash".to_string()], &vec!["PreToolUse Read|Edit|Write|Bash".to_string()]));
    assert_eq!(row(&c, Domain::Hooks, "hook:specs-reminder", Some(Property::Enabled)).b, Some(Value::Flag(false)));
    let get = |p| row(&c, Domain::Settings, "settings", Some(p));
    assert_eq!(get(Property::Deny).added, ["Bash(rm -rf *)"]);
    assert_eq!((&get(Property::Ask).a, &get(Property::Ask).b), (&None, &set(&["Bash(git push *)"])));
}

#[test]
fn inline_commands_that_cannot_be_paired_are_ambiguous() {
    let sb = Sandbox::new();
    let make = |name: &str, commands: &[&str]| {
        let r = sb.dir.join(name);
        let hooks: Vec<_> = commands.iter().map(|c| serde_json::json!({"type": "command", "command": c})).collect();
        write(&r, ".claude/settings.json", &serde_json::json!({"hooks": {"Stop": [{"hooks": hooks}]}}).to_string());
        Side::scan(&r)
    };
    let state = |a: &[&str], b: &[&str]| {
        let c = diff(&make("a", a), &make("b", b));
        row(&c, Domain::Hooks, "inline:settings:Stop", Some(Property::Command)).state
    };
    assert_eq!(state(&["one", "two"], &["two", "one"]), State::Identical);
    assert_eq!(state(&["one", "two"], &["one"]), State::Changed);
    assert_eq!(state(&["one", "two"], &["one", "three"]), State::Changed);
    assert_eq!(state(&["one", "two"], &["three", "four"]), State::Ambiguous);
}

#[test]
fn rows_filter_and_sort() {
    let sb = Sandbox::new();
    let c = diff(&Side::scan(&sb.repo("fixture")), &Side::scan(&sb.repo("kit-fixture")));
    let seats = filter(&c.rows, &Filter { domain: Some(Domain::Seats), ..Filter::default() });
    assert!(!seats.is_empty() && seats.iter().all(|r| r.domain == Domain::Seats));
    let hit = filter(&c.rows, &Filter { search: "APP-DEV".into(), ..Filter::default() });
    assert!(!hit.is_empty() && hit.len() < c.rows.len());
    assert!(filter(&c.rows, &Filter { only_differences: true, ..Filter::default() }).iter().all(|r| r.state != State::Identical));
    let mut rows: Vec<&Row> = c.rows.iter().rev().collect();
    sort(&mut rows, SortKey::Object, false);
    assert!(rows.iter().copied().eq(c.rows.iter()), "`diff` gives the order of SortKey::Object");
    sort(&mut rows, SortKey::State, true);
    assert!(rows.windows(2).all(|w| w[0].state >= w[1].state));
}

#[test]
fn the_output_is_the_same_bytes_and_no_control_character_reaches_the_terminal() {
    let sb = Sandbox::new();
    let (a, b) = edited(&sb, |r| replace(r, ".claude/agents/app-dev.md", "model: sonnet", "model: \u{1b}[31mred"));
    let c = diff(&a, &b);
    let out = to_text(&a, &b, &c);
    assert!(out.contains("model: sonnet ->  [31mred"), "{out}");
    assert!(!out.contains('\u{1b}'));
    assert_eq!(out, to_text(&a, &b, &diff(&a, &b)));
    let j = to_json(&a, &b, &c);
    assert_eq!(j["domains"]["seats"]["changed"], 1);
    assert_eq!(j["rows"].as_array().unwrap().len(), c.rows.len());
}

#[test]
fn the_page_shows_a_section_and_ignores_a_late_digest() {
    let sb = Sandbox::new();
    let (a, b) = (sb.repo("fixture"), sb.repo("kit-fixture"));
    let load = |p: &PathBuf| page::Msg::Loaded(p.clone(), Box::new(Side::scan(p)));
    let mut s = page::State::default();
    page::update(&mut s, page::Msg::Choose(page::Which::A, a.clone()));
    page::update(&mut s, page::Msg::Choose(page::Which::B, sb.dir.join("other")));
    page::update(&mut s, page::Msg::Choose(page::Which::B, b.clone()));
    page::update(&mut s, page::Msg::Loaded(sb.dir.join("other"), Box::new(Side::Missing)));
    page::update(&mut s, load(&a));
    let v = page::build(&s);
    assert_eq!((v.a.status, v.b.status), (page::SourceStatus::Ready, page::SourceStatus::Loading));
    assert!(v.rows.is_empty());
    page::update(&mut s, load(&b));
    page::update(&mut s, page::Msg::Section(Some(Domain::Seats)));
    let v = page::build(&s);
    assert_eq!((v.a.score, v.b.score, v.score_difference), (Some(97), Some(99), Some(2)));
    assert!(!v.rows.is_empty() && v.rows.len() < v.total_rows);
    assert!(v.rows.iter().all(|r| r.domain == Domain::Seats && r.state != State::Identical));
    assert_eq!(v.rows[0].node_a, "agent:app-dev");
    page::update(&mut s, page::Msg::Swap);
    assert_eq!(page::build(&s).score_difference, Some(-2));
}

/// About 200 nodes on each side. The time is printed; the bound is wide enough for a loaded CI
/// machine and a debug build, and catches a comparison that went quadratic or rescans.
#[test]
fn two_hundred_nodes_compare_quickly() {
    let sb = Sandbox::new();
    let make = |name: &str, model: &str| {
        let r = sb.dir.join(name);
        for i in 0..70 {
            write(&r, &format!(".claude/agents/seat-{i:03}.md"), &format!("---\ndescription: Seat {i}\nmodel: {model}\neffort: low\ntools: Read, Grep\nmaxTurns: 9\n---\n{}\n", "Prose. ".repeat(200)));
            write(&r, &format!(".claude/rules/rule-{i:03}.md"), &"Rule. ".repeat(200));
            write(&r, &format!(".claude/commands/cmd-{i:03}.md"), &"Command. ".repeat(100));
        }
        r
    };
    let (a, b) = (make("a", "sonnet"), make("b", "opus"));
    let snap = |r: &Path| hv_core::snapshot::SnapshotService::open(r).unwrap().current();
    let (a, b) = (snap(&a), snap(&b));
    assert!(a.model.nodes.len() >= 200);
    let t = Instant::now();
    let (a, b) = (Side::of(&a), Side::of(&b));
    let digest = t.elapsed();
    let t = Instant::now();
    let c = diff(&a, &b);
    let took = t.elapsed();
    eprintln!("{} rows: two digests {digest:?}, diff {took:?}", c.rows.len());
    let by_state: BTreeMap<State, usize> = c.rows.iter().fold(BTreeMap::new(), |mut m, r| {
        *m.entry(r.state).or_insert(0) += 1;
        m
    });
    // Model and content of every seat.
    assert_eq!(by_state.get(&State::Changed), Some(&140), "{by_state:?}");
    assert!(took.as_millis() < 1000 && digest.as_secs() < 10, "digest {digest:?}, diff {took:?}");
}
