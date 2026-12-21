//! The editors of slice B2 against the fixture, through the view model the app drives: a steps
//! save that changes nothing is refused and an untouched command serialises byte for byte; a
//! roster edit writes only the keys that changed and keeps CRLF; a HARD toggle needs the typed
//! phrase; an interrupted roster write is rolled back by the journal; and a file changed on disk
//! after the editor opened it is never overwritten.

use hv_core::config::Config;
use hv_core::journal;
use hv_core::snapshot::{Snapshot, SnapshotService};
use hv_core::testkit::Sandbox;
use hv_core::view::editors::{DiffKind, Msg, Open, Page, State, Tier};
use hv_core::view::{Env, PageView};
use std::fs;
use std::path::Path;
use std::sync::Arc;

fn env() -> Env {
    Env::new(Arc::new(Config::default()))
}

fn snap(root: &Path) -> Arc<Snapshot> {
    SnapshotService::open(root).unwrap().current()
}

fn send(st: &mut State, s: &Snapshot, msg: Msg) -> hv_core::view::editors::View {
    Page::update(st, msg, s, &env());
    Page::build(s, st, &env())
}

#[test]
fn an_untouched_command_serialises_byte_for_byte_and_an_empty_save_is_refused() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    for entry in fs::read_dir(root.join(".claude/commands")).unwrap() {
        let p = entry.unwrap().path();
        let text = fs::read_to_string(&p).unwrap();
        for t in [text.clone(), text.replace('\n', "\r\n")] {
            assert_eq!(hv_core::steps::serialize(&hv_core::steps::parse(&t)), t, "{}", p.display());
        }
    }
    let s = snap(&root);
    let mut st = State::default();
    let v = send(&mut st, &s, Msg::OpenSteps("cmd:deploy".into()));
    assert_eq!(v.open, Open::Steps, "{}", v.problem);
    assert!(!v.changed && v.diff.is_empty());
    let before = fs::read(root.join(".claude/commands/deploy.md")).unwrap();
    let v = send(&mut st, &s, Msg::Save);
    assert!(!v.problem.is_empty(), "a save that changes nothing must say so");
    assert_eq!(fs::read(root.join(".claude/commands/deploy.md")).unwrap(), before);
}

#[test]
fn a_reordered_step_is_saved_and_shown_as_a_diff_first() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let s = snap(&root);
    let mut st = State::default();
    let v = send(&mut st, &s, Msg::OpenSteps("cmd:deploy".into()));
    let g = v.steps.groups.iter().find(|g| g.steps.len() > 1).expect("deploy has a list");
    let (group, first, second) = (g.steps[0].group, g.steps[0].text.clone(), g.steps[1].text.clone());
    let v = send(&mut st, &s, Msg::StepMove { group, from: 0, to: 1 });
    assert!(v.changed);
    assert!(v.diff.iter().any(|l| l.kind == DiffKind::Added) && v.diff.iter().any(|l| l.kind == DiffKind::Removed));
    let v = send(&mut st, &s, Msg::Save);
    assert!(v.problem.is_empty(), "{}", v.problem);
    assert!(v.notice.contains("deploy.md"), "{}", v.notice);
    let again = hv_core::steps::parse(&fs::read_to_string(root.join(".claude/commands/deploy.md")).unwrap());
    let g2 = &again.groups[group];
    assert_eq!((g2.steps[0].text_body.as_str(), g2.steps[1].text_body.as_str()), (second.as_str(), first.as_str()));
}

#[test]
fn a_roster_edit_changes_only_the_edited_key_and_keeps_crlf() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let path = root.join(".claude/agents/app-dev.md");
    let crlf = fs::read_to_string(&path).unwrap().replace('\n', "\r\n");
    fs::write(&path, &crlf).unwrap();
    let s = snap(&root);
    let mut st = State::default();
    let v = send(&mut st, &s, Msg::OpenRoster("agent:app-dev".into()));
    assert_eq!(v.open, Open::Roster, "{}", v.problem);
    assert!(!v.changed, "opening the editor must not propose a change: {:?}", v.diff);
    let v = send(&mut st, &s, Msg::RosterModel("opus".into()));
    assert!(v.changed);
    let v = send(&mut st, &s, Msg::Save);
    assert!(v.problem.is_empty(), "{}", v.problem);
    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(after, crlf.replace("model: sonnet\r\n", "model: opus\r\n"));
}

#[test]
fn a_hard_toggle_needs_the_typed_phrase() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let s = snap(&root);
    let mut st = State::default();
    let v = send(&mut st, &s, Msg::Toggle("hook:protect-secrets".into()));
    let t = v.toggle.expect("a plan");
    assert_eq!(t.tier, Tier::Hard);
    assert_eq!(t.phrase, "disable protect-secrets");
    assert!(t.files.iter().any(|f| f.contains(".claude/hooks/protect-secrets.sh")), "{:?}", t.files);
    for typed in ["", "disable protect", "Disable protect-secrets"] {
        let v = send(&mut st, &s, Msg::ToggleConfirm(typed.into()));
        assert!(!v.toggle.as_ref().unwrap().problem.is_empty(), "`{typed}` was accepted");
        assert!(root.join(".claude/hooks/protect-secrets.sh").is_file(), "`{typed}` moved the hook");
    }
    let v = send(&mut st, &s, Msg::ToggleConfirm("disable protect-secrets".into()));
    assert!(v.toggle.is_none(), "{:?}", v.toggle);
    assert!(!root.join(".claude/hooks/protect-secrets.sh").exists());
    assert!(root.join(".claude/disabled/hooks/protect-secrets.sh").is_file());
}

#[test]
fn every_hard_item_the_plan_names_is_hard_at_the_gate() {
    for (kind, name) in hv_core::view::editors::HARD {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        let dir = match *kind {
            "hook" => "hooks",
            "rule" => "rules",
            "command" => "commands",
            _ => "agents",
        };
        let ext = if *kind == "hook" { "sh" } else { "md" };
        fs::create_dir_all(root.join(".claude").join(dir)).unwrap();
        fs::write(root.join(".claude").join(dir).join(format!("{name}.{ext}")), "x\n").unwrap();
        let e = hv_core::toggle::toggle(&root, kind, name, false, "", true, "").unwrap_err();
        assert_eq!(e.code, 403, "{kind}/{name}: {}", e.msg);
    }
}

#[test]
fn a_soft_toggle_is_one_click_after_the_plan() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let s = snap(&root);
    let mut st = State::default();
    let v = send(&mut st, &s, Msg::Toggle("rule:testing".into()));
    assert_eq!(v.toggle.as_ref().unwrap().tier, Tier::Soft);
    send(&mut st, &s, Msg::ToggleReason("not used\nhere".into()));
    let v = send(&mut st, &s, Msg::ToggleConfirm(String::new()));
    assert!(v.toggle.is_none());
    assert!(root.join(".claude/disabled/rules/testing.md").is_file());
    let reg = fs::read_to_string(root.join(".claude/disabled.json")).unwrap();
    assert!(reg.contains("not used here"), "{reg}");
}

#[test]
fn an_interrupted_roster_write_is_rolled_back_by_the_journal() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let path = root.join(".claude/agents/app-dev.md");
    let before = fs::read(&path).unwrap();
    let s = snap(&root);
    let mut st = State::default();
    send(&mut st, &s, Msg::OpenRoster("agent:app-dev".into()));
    send(&mut st, &s, Msg::RosterEffort("high".into()));
    journal::inject_interruption_after(Some(1));
    let v = send(&mut st, &s, Msg::Save);
    journal::inject_interruption_after(None);
    assert!(v.problem.contains("interrupted"), "{}", v.problem);
    assert_ne!(fs::read(&path).unwrap(), before, "the interruption changed nothing");
    assert!(root.join(journal::JOURNAL).is_file());
    journal::recover(&root).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(!root.join(journal::JOURNAL).exists());
}

#[test]
fn a_file_changed_on_disk_after_opening_is_not_overwritten() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let s = snap(&root);
    let mut st = State::default();
    send(&mut st, &s, Msg::OpenInstruction("instr:agents".into()));
    let v = send(&mut st, &s, Msg::InstructionText("# Replaced\n".into()));
    assert!(v.changed);
    fs::write(root.join("AGENTS.md"), "# Someone else\n").unwrap();
    let v = send(&mut st, &s, Msg::Save);
    assert!(!v.problem.is_empty());
    assert_eq!(fs::read_to_string(root.join("AGENTS.md")).unwrap(), "# Someone else\n");
    // Reopened, the same edit lands.
    send(&mut st, &s, Msg::OpenInstruction("instr:agents".into()));
    send(&mut st, &s, Msg::InstructionText("# Replaced\n".into()));
    let v = send(&mut st, &s, Msg::Save);
    assert!(v.problem.is_empty(), "{}", v.problem);
    assert_eq!(fs::read_to_string(root.join("AGENTS.md")).unwrap(), "# Replaced\n");
}

#[test]
fn a_reference_change_is_shown_then_written_to_the_overlay() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let s = snap(&root);
    let mut st = State::default();
    send(&mut st, &s, Msg::OpenReference);
    for (f, v) in [("vendor", "claude-code"), ("kind", "model"), ("id", "sonnet-next"), ("label", "Sonnet next")] {
        send(&mut st, &s, Msg::ReferenceField { field: f.into(), value: v.into() });
    }
    let v = Page::build(&s, &st, &env());
    assert!(v.reference.change.contains("sonnet-next"), "{}", v.reference.change);
    let v = send(&mut st, &s, Msg::Save);
    assert!(v.problem.is_empty(), "{}", v.problem);
    let merged = hv_core::agentedit::merged(&root).unwrap();
    let ids: Vec<&str> = merged["vendors"]["claude-code"]["models"].as_array().unwrap().iter().filter_map(|m| m["id"].as_str()).collect();
    assert!(ids.contains(&"sonnet-next"), "{ids:?}");
}
