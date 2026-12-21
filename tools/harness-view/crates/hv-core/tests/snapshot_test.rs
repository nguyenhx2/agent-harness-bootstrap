//! The snapshot service, the library watcher and the Assess view against the fixtures: the app
//! must show what `assess --json` prints, follow a file change within a second, and keep the last
//! good state when a rebuild fails.

use hv_core::config::Config;
use hv_core::snapshot::{CoreError, SnapshotService};
use hv_core::testkit::Sandbox;
use hv_core::view::assess::{self, Status};
use hv_core::view::{Env, PageView};
use serde_json::Value;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

fn env() -> Env {
    Env::new(Arc::new(Config::default()))
}

#[test]
fn the_assessment_is_the_cli_output_and_the_view_shows_it() {
    let sb = Sandbox::new();
    for name in ["fixture", "kit-fixture"] {
        let root = sb.repo(name);
        let svc = SnapshotService::open(&root).unwrap();
        let snap = svc.current();
        let printed = snap.assessment["root"].as_str().unwrap().to_string();
        let json = serde_json::to_string_pretty(&*snap.assessment).unwrap() + "\n";
        let want = std::fs::read_to_string(hv_core::testkit::fixture("golden").join(name).join("assess.json")).unwrap();
        assert_eq!(json.replace(&printed, "<ROOT>"), want, "{name}: snapshot assessment differs from assess --json");

        let v = assess::Page::build(&snap, &assess::State::default(), &env());
        assert_eq!(v.status, Status::Normal);
        let golden: Value = serde_json::from_str(&want).unwrap();
        assert_eq!(v.overall, golden["scores"]["overall"].as_i64(), "{name}: overall score");
        let ids: Vec<&str> = golden["findings"].as_array().unwrap().iter().map(|f| f["rubric"].as_str().unwrap()).collect();
        let shown: Vec<&str> = v.findings.iter().map(|f| f.rubric.as_str()).collect();
        assert_eq!(shown, ids, "{name}: findings and their order");
        assert_eq!(v.counts.high, golden["counts"]["high"].as_i64().unwrap());
    }
}

#[test]
fn a_file_change_reaches_a_new_snapshot_within_a_second() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let mut svc = SnapshotService::open(&root).unwrap();
    let before = svc.current();
    let (tx, rx) = mpsc::channel();
    let _w = hv_core::watch::watcher::Watcher::start(svc.root(), move |paths| {
        let _ = tx.send(paths);
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    // A new agent: the graph gains a node.
    let t0 = Instant::now();
    std::fs::write(
        root.join(".claude/agents/new-seat.md"),
        "---\nname: new-seat\ndescription: a seat added while watching\nmodel: haiku\n---\nBody.\n",
    )
    .unwrap();
    let changed = rx.recv_timeout(Duration::from_secs(5)).expect("the watcher reported nothing");
    let after = svc.rebuild(&changed).unwrap();
    let took = t0.elapsed();
    assert!(after.generation > before.generation);
    assert!(after.model.node("agent:new-seat").is_some(), "the new agent is not in the snapshot");
    assert!(took < Duration::from_secs(1), "a change took {took:?} to reach the snapshot");
}

#[test]
fn a_failed_rebuild_keeps_the_previous_snapshot() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let mut svc = SnapshotService::open(&root).unwrap();
    let before = svc.current();
    std::fs::remove_dir_all(root.join(".claude")).unwrap();
    let e = svc.rebuild(&[]).unwrap_err();
    assert!(matches!(e, CoreError::NoHarness(_)));
    let kept = svc.current();
    assert_eq!(kept.generation, before.generation);
    assert_eq!(kept.assessment, before.assessment);
    assert_eq!(kept.diagnostics.len(), 1);
    let v = assess::Page::build(&kept, &assess::State::default(), &env());
    assert_eq!(v.diagnostics, kept.diagnostics, "the page must say the data is from before");
    assert!(matches!(SnapshotService::open(&sb.dir.join("missing")), Err(CoreError::NotFound(_))));
}

#[test]
fn the_view_follows_the_language() {
    let sb = Sandbox::new();
    let svc = SnapshotService::open(&sb.repo("fixture")).unwrap();
    let snap = svc.current();
    hv_core::i18n::set_language("ja");
    let ja = assess::Page::build(&snap, &assess::State::default(), &env());
    hv_core::i18n::set_language("en");
    let en = assess::Page::build(&snap, &assess::State::default(), &env());
    let safety = |v: &assess::View| v.categories.iter().find(|c| c.name == "Safety").unwrap().label.clone();
    assert_eq!(safety(&en), "Safety");
    assert_eq!(safety(&ja), snap.assessment["scores"]["categories"]["Safety"]["label_ja"].as_str().unwrap());
    assert_ne!(en.findings[0].title, ja.findings[0].title);
}
