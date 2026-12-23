//! The editors of slice B2 against the fixture, through the view model the app drives: a steps
//! save that changes nothing is refused and an untouched command serialises byte for byte; a
//! roster edit writes only the keys that changed and keeps CRLF; a HARD toggle needs the typed
//! phrase; an interrupted roster write is rolled back by the journal; and a file changed on disk
//! after the editor opened it is never overwritten.

use hv_core::code::Mark;
use hv_core::config::Config;
use hv_core::journal;
use hv_core::snapshot::{Snapshot, SnapshotService};
use hv_core::testkit::Sandbox;
use hv_core::view::editors::{Msg, Open, Page, State, Tier, StepMsg};
use hv_core::stepedit::Do;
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
    let row = |n: usize| &v.steps.rows[n].row;
    let (group, first, second) = (row(0).group, row(0).text.clone(), row(1).text.clone());
    let down = Msg::Step { seq: 1, what: StepMsg::Do { id: row(0).key, what: Do::Down } };
    let v = send(&mut st, &s, down);
    assert!(v.changed);
    let has = |m| (0..v.diff.len()).any(|i| v.diff.mark(i) == m);
    assert!(has(Mark::Added) && has(Mark::Removed));
    let v = send(&mut st, &s, Msg::Save);
    assert!(v.problem.is_empty(), "{}", v.problem);
    assert!(v.notice.contains("deploy.md"), "{}", v.notice);
    let again = hv_core::steps::parse(&fs::read_to_string(root.join(".claude/commands/deploy.md")).unwrap());
    let g2 = &again.groups[group];
    assert_eq!((g2.steps[0].text_body.as_str(), g2.steps[1].text_body.as_str()), (second.as_str(), first.as_str()));
}

/// Another program wrote the file while the editor was open: it is said at once, the draft stays,
/// and nothing is written over it.
#[test]
fn a_file_that_changes_under_the_step_editor_is_said_and_never_overwritten() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let file = root.join(".claude/commands/deploy.md");
    let s = snap(&root);
    let mut st = State::default();
    send(&mut st, &s, Msg::OpenSteps("cmd:deploy".into()));
    let v = send(&mut st, &s, Msg::Step { seq: 1, what: StepMsg::Do { id: 1, what: Do::Delete } });
    assert!(v.changed && !v.steps.stale);
    let theirs = fs::read_to_string(&file).unwrap() + "More.\n";
    fs::write(&file, &theirs).unwrap();
    let v = Page::build(&s, &st, &env());
    assert!(v.steps.stale && !v.changed && v.steps.rows.len() == 7, "the change is not said, or took the draft with it");
    // What a save would take out of the new file is there to be seen before the choice.
    assert!((0..v.diff.len()).any(|i| v.diff.mark(i) == Mark::Removed && v.diff.line(i) == "More."), "{:?}", v.diff);
    let v = send(&mut st, &s, Msg::Save);
    assert!(!v.problem.is_empty() && v.open == Open::Steps);
    assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
    // Kept: the steps and their history stay, and the save is the one the diff shows.
    let v = send(&mut st, &s, Msg::StepsKeep);
    assert!(!v.steps.stale && v.changed && v.steps.can_undo);
    assert!((0..v.diff.len()).any(|i| v.diff.mark(i) == Mark::Removed && v.diff.line(i) == "More."));
    // It changes once more, and this time the new one is taken.
    fs::write(&file, theirs.replace("More.", "Even more.")).unwrap();
    assert!(Page::build(&s, &st, &env()).steps.stale);
    let v = send(&mut st, &s, Msg::StepsAgain);
    assert!(!v.steps.stale && !v.changed && !v.steps.can_undo && v.steps.rows.len() == 8);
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
        // In any case: on Windows and macOS another spelling reaches the same file.
        for name in [name.to_string(), name.to_uppercase()] {
            let e = hv_core::toggle::toggle(&root, kind, &name, false, "", true, "").unwrap_err();
            assert_eq!(e.code, 403, "{kind}/{name}: {}", e.msg);
        }
    }
}

/// The user is told what a protected item does before it is switched off, not only that it is a
/// click away; an ordinary item and switching something on say nothing.
#[test]
fn a_soft_protected_item_says_what_it_protects() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    fs::write(root.join(".claude/hooks/Check-Commit-Msg.sh"), "#!/bin/sh\nexit 0\n").unwrap();
    let s = snap(&root);
    let plan = |id: &str| send(&mut State::default(), &s, Msg::Toggle(id.into())).toggle.expect("a plan");
    let t = plan("hook:Check-Commit-Msg");
    assert_eq!((t.tier, t.protects.as_str()), (Tier::Soft, "It enforces the conventional-commit contract."));
    assert!(plan("agent:app-dev").protects.contains("routing table"));
    assert_eq!(plan("rule:testing").protects, "");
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
    // Reopened, once the refused draft is given up, the same edit lands.
    send(&mut st, &s, Msg::Discard);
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

// The roster editor's model, in Rust since 2.0.0. These carry over what the 1.x page's
// ui-agent.js tests checked under node (removed with `serve`, 0f07e7c), for the parts the app's
// editor has: the seat's tools read in file order and kept when the reference does not know them,
// the vendor inferred from the model, the vendor's own effort levels, the tool order a save keeps,
// and only the changed keys written. (The page's vendor picker and provenance marks have no
// counterpart in the app.)

fn roster_of(root: &Path, front: &str) -> (State, Arc<Snapshot>, hv_core::view::editors::View) {
    let path = root.join(".claude/agents/app-dev.md");
    let text = fs::read_to_string(&path).unwrap().replace('\r', "");
    let body = text.splitn(3, "---\n").nth(2).unwrap().to_string();
    fs::write(&path, format!("---\nname: app-dev\ndescription: d\n{front}---\n{body}")).unwrap();
    let s = snap(root);
    let mut st = State::default();
    let v = send(&mut st, &s, Msg::OpenRoster("agent:app-dev".into()));
    assert_eq!(v.open, Open::Roster, "{}", v.problem);
    assert!(!v.changed, "opening the editor must not propose a change: {:?}", v.diff);
    (st, s, v)
}

fn on(list: &[hv_core::view::editors::Choice]) -> Vec<&str> {
    list.iter().filter(|c| c.on).map(|c| c.value.as_str()).collect()
}

#[test]
fn the_roster_reads_the_seats_tools_in_file_order_and_keeps_unknown_ones() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let (_, _, v) = roster_of(&root, "model: sonnet\neffort: high\ntools: Bash, Read, Mystery\n");
    assert_eq!(v.roster.vendor, "claude-code", "the vendor is inferred from the model");
    assert_eq!(on(&v.roster.models), ["sonnet"]);
    assert_eq!(on(&v.roster.efforts), ["high"]);
    // Ticked exactly what the file named, in its order; a tool the reference has never heard of
    // is kept, not silently stripped.
    assert_eq!(on(&v.roster.tools), ["Bash", "Read", "Mystery"]);
    assert_eq!(v.roster.tools.iter().take(3).map(|c| c.value.as_str()).collect::<Vec<_>>(), ["Bash", "Read", "Mystery"]);
    assert!(v.roster.tools.iter().any(|c| c.value == "Agent" && !c.on), "the rest of the catalogue is offered, unticked");

    let (_, _, v) = roster_of(&root, "model: sonnet\ntools: [Read, Grep]\n");
    assert_eq!(on(&v.roster.tools), ["Read", "Grep"], "a YAML list reads the same as a string");
    let (_, _, v) = roster_of(&root, "model: sonnet\n");
    assert!(on(&v.roster.tools).is_empty() && on(&v.roster.efforts).is_empty());
}

#[test]
fn the_vendor_follows_the_model_and_offers_its_own_effort_levels() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let (_, _, v) = roster_of(&root, "model: glm-4.5-air\ntools: Read\n");
    assert_eq!(v.roster.vendor, "zai-glm");
    assert!(v.roster.efforts.is_empty(), "a vendor with no efforts does not offer the field");
    assert_eq!(on(&v.roster.models), ["glm-4.5-air"]);
    // A model no vendor lists: Claude Code, with the seat's model kept as its own option.
    let (_, _, v) = roster_of(&root, "model: who-knows\n");
    assert_eq!(v.roster.vendor, "claude-code");
    assert_eq!(on(&v.roster.models), ["who-knows"]);
    // `fable` and `max` (#66): recognised, preselected, offered.
    let (mut st, s, v) = roster_of(&root, "model: fable\neffort: max\n");
    assert_eq!((on(&v.roster.models), on(&v.roster.efforts)), (vec!["fable"], vec!["max"]));
    send(&mut st, &s, Msg::RosterModel("opus".into()));
    let v = send(&mut st, &s, Msg::RosterEffort("high".into()));
    let changed: Vec<&str> = (0..v.diff.len()).filter(|i| v.diff.mark(*i) == Mark::Added).map(|i| v.diff.line(i)).collect();
    assert_eq!(changed, ["model: opus", "effort: high"], "{:?}", v.diff);
}

#[test]
fn a_tool_edit_keeps_the_seats_order_and_sends_only_what_changed() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let path = root.join(".claude/agents/app-dev.md");
    let (mut st, s, _) = roster_of(&root, "model: sonnet\neffort: high\ntools: Bash, Read\n");
    // Picking the model the seat already has changes nothing.
    let v = send(&mut st, &s, Msg::RosterModel("sonnet".into()));
    assert!(!v.changed && v.diff.is_empty());
    // A new pick appends after the seat's own tools; unticking removes only what was unticked.
    send(&mut st, &s, Msg::RosterTool { name: "Agent".into(), on: true });
    let v = send(&mut st, &s, Msg::RosterTool { name: "Bash".into(), on: false });
    assert!(v.changed);
    let v = send(&mut st, &s, Msg::Save);
    assert!(v.problem.is_empty(), "{}", v.problem);
    let after = fs::read_to_string(&path).unwrap();
    let tools_line = after.lines().find(|l| l.starts_with("tools:")).unwrap();
    assert_eq!(tools_line, "tools: Read, Agent", "{after}");
    assert!(after.contains("\nmodel: sonnet\n") && after.contains("\neffort: high\n"), "an untouched key moved: {after}");
}
