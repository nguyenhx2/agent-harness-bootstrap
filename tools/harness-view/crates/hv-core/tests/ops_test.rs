//! Slice B3's acceptance: the allow-list's self-test refuses an unknown id, a root escape, a
//! leading `-` in a typed slot and a tampered bundled script; a script operation runs against a
//! sandbox repository from the bundled copy with a rebuilt environment; Cancel ends a child that
//! started a child; a repository that changed after the plan is refused; and every flag an
//! operation passes is one its script's argparse declares; harness-check never runs the repository's
//! own spec-check.py.

use hv_core::ops::{self, run, Cancel, Catalog, Confirm, Kind, RunState};
use hv_core::testkit::Sandbox;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

fn args(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn python() -> &'static ops::Python {
    ops::python().expect("Python 3 is needed by the script operations and by this test")
}

#[test]
fn the_self_test_refuses_what_it_must() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    let dead = ops::self_test(&root);
    assert!(dead.is_empty(), "{dead:#?}");
}

#[test]
fn every_flag_an_operation_passes_is_declared_by_its_script() {
    // Each folder is its own literal so scripts/ci_scope.py sees exactly what this test reads.
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let hb_scripts = crate_dir.join("../../../../harness-bootstrap/assets/scripts");
    let sb_scripts = crate_dir.join("../../../../spec-builder/assets/scripts");
    for op in Catalog::embedded().operations.iter().filter(|o| o.kind == Kind::Script) {
        let src = ops::bundle::FILES.iter().find(|(n, _)| *n == op.script).map(|(_, b)| String::from_utf8_lossy(b).into_owned()).unwrap();
        let parts: Vec<&String> = op.argv.iter().flatten().collect();
        for (i, part) in parts.iter().enumerate().filter(|(_, p)| !p.starts_with('{')) {
            let declared = if part.starts_with("--") {
                src.contains(&format!("add_argument(\"{part}\""))
            } else if i > 0 && parts[i - 1].starts_with("--") {
                continue; // a literal value of the flag before it
            } else {
                src.contains(&format!("add_parser(\"{part}\")"))
            };
            assert!(declared, "{}: `{part}` is not declared by {}", op.id, op.script);
        }
        for a in &op.args {
            if let ops::ArgType::Enum(values) = &a.ty {
                // The enums mirror the script's own choices.
                for v in values {
                    assert!(src.contains(&format!("\"{v}\"")), "{}: {} is not a value {} knows", op.id, v, op.script);
                }
            }
        }
    }
    // The bundle is the skill's bytes, not a stale copy.
    for (name, bytes) in ops::bundle::FILES {
        let a = hb_scripts.join(name);
        let b = sb_scripts.join(name);
        let on = std::fs::read(if a.is_file() { a } else { b }).unwrap();
        assert_eq!(&on[..], *bytes, "{name}");
    }
    // File by file, not the folder: the scaffolder beside them is not part of the app.
    let porter = ["../../../../harness-bootstrap/scripts/port.py", "../../../../harness-bootstrap/scripts/scaffold_engine.py"];
    for path in porter {
        let name = path.rsplit('/').next().unwrap();
        let (_, bytes) = ops::bundle::PORTER.iter().find(|(n, _)| *n == name).unwrap();
        assert_eq!(&std::fs::read(crate_dir.join(path)).unwrap()[..], *bytes, "{name}");
    }
}

#[test]
fn a_script_operation_runs_the_bundled_copy_against_the_sandbox() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    // A planted board-check.py in the repository must not be what runs.
    std::fs::create_dir_all(root.join(".claude/scripts")).unwrap();
    std::fs::write(root.join(".claude/scripts/board-check.py"), "print('PLANTED')\n").unwrap();
    let plan = ops::plan(Catalog::embedded(), &root, "board-check", &BTreeMap::new()).unwrap();
    assert_eq!(plan.confirm, Confirm::None);
    let mut events = 0;
    let ev = ops::apply(&plan, "", &Cancel::default(), |_| events += 1);
    assert!(matches!(ev.state, RunState::Succeeded | RunState::Failed), "{ev:?}");
    assert!(ev.code.is_some(), "{ev:?}");
    let out = ev.lines.join("\n");
    assert!(out.contains("board-check"), "{out}");
    assert!(!out.contains("PLANTED"), "the repository's own script ran");
    assert!(events >= 2);
    let log = std::fs::read_to_string(ops::log::file(&root)).unwrap();
    let line: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert_eq!(line["id"], "board-check");
    let keys: Vec<&str> = line.as_object().unwrap().keys().map(|k| k.as_str()).collect();
    assert_eq!(keys, ["args", "duration_ms", "exit", "id", "state"], "no timestamp, nothing else");
}

#[test]
fn harness_check_never_runs_the_repositorys_spec_check() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    // harness-check's default loads the repository's own spec-check.py; the app passes
    // --bundled-only, so a planted one must not run (its marker file must not appear).
    std::fs::create_dir_all(root.join(".claude/scripts")).unwrap();
    std::fs::create_dir_all(root.join("docs/specs")).unwrap();
    std::fs::write(
        root.join(".claude/scripts/spec-check.py"),
        "import pathlib\npathlib.Path(__file__).with_name('ran').write_text('x')\ndef spec_files(root):\n    return []\n",
    )
    .unwrap();
    let plan = ops::plan(Catalog::embedded(), &root, "harness-check", &args(&[("stage", "scaffold")])).unwrap();
    assert!(plan.display().contains("--bundled-only"), "{}", plan.display());
    let ev = ops::apply(&plan, "", &Cancel::default(), |_| {});
    assert!(matches!(ev.state, RunState::Succeeded | RunState::Failed), "{ev:?}");
    let out = ev.lines.join("\n");
    assert!(out.contains("harness-check:") && out.contains("stage scaffold"), "{out}");
    assert!(!root.join(".claude/scripts/ran").exists(), "the repository's own spec-check.py ran");
}

#[test]
fn the_child_gets_a_rebuilt_environment() {
    let sb = Sandbox::new();
    let script = sb.dir.join("env.py");
    std::fs::write(&script, "import json, os\nprint(json.dumps(sorted(os.environ)))\nprint(os.environ.get('PYTHONUTF8'))\n").unwrap();
    // SAFETY: under the sandbox's lock, like every other variable a test sets.
    unsafe { std::env::set_var("HV_TEST_API_TOKEN", "secret") };
    let py = python();
    let mut a = py.prefix.clone();
    a.push(script.to_string_lossy().into_owned());
    let spec = run::Spec { program: py.program.clone(), args: a, cwd: sb.dir.clone(), timeout: Duration::from_secs(30) };
    let ev = blank();
    let ev = run::run(&spec, &Cancel::default(), ev, &mut |_| {});
    unsafe { std::env::remove_var("HV_TEST_API_TOKEN") };
    assert_eq!(ev.state, RunState::Succeeded, "{ev:?}");
    let names: Vec<String> = serde_json::from_str(&ev.lines[0]).unwrap();
    assert!(!names.iter().any(|n| n == "HV_TEST_API_TOKEN"), "{names:?}");
    assert!(!names.iter().any(|n| n == "HV_HOME" || n == "CLAUDE_CONFIG_DIR"), "{names:?}");
    assert!(names.iter().any(|n| n.eq_ignore_ascii_case("PATH")), "{names:?}");
    assert_eq!(ev.lines[1], "1");
}

fn blank() -> ops::Event {
    ops::Event {
        run: 0,
        id: "test".into(),
        title: String::new(),
        state: RunState::Running,
        lines: Vec::new(),
        dropped: 0,
        code: None,
        elapsed_ms: 0,
        message: String::new(),
    }
}

fn alive(pid: u32) -> bool {
    if cfg!(windows) {
        let out = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
    } else {
        std::process::Command::new("kill").args(["-0", &pid.to_string()]).status().is_ok_and(|s| s.success())
    }
}

#[test]
fn cancel_ends_a_child_that_started_a_child() {
    let sb = Sandbox::new();
    let pidfile = sb.dir.join("grandchild.pid");
    let script = sb.dir.join("tree.py");
    std::fs::write(
        &script,
        format!(
            "import subprocess, sys, time\n\
             g = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(120)'])\n\
             open(r'{}', 'w').write(str(g.pid))\n\
             print('started', flush=True)\n\
             time.sleep(120)\n",
            pidfile.display()
        ),
    )
    .unwrap();
    let py = python();
    let mut a = py.prefix.clone();
    a.push(script.to_string_lossy().into_owned());
    let spec = run::Spec { program: py.program.clone(), args: a, cwd: sb.dir.clone(), timeout: Duration::from_secs(60) };
    let cancel = Cancel::default();
    let c2 = cancel.clone();
    let pf = pidfile.clone();
    let watcher = std::thread::spawn(move || {
        let t = Instant::now();
        while !pf.is_file() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(300));
        c2.cancel();
    });
    let t = Instant::now();
    let ev = run::run(&spec, &cancel, blank(), &mut |_| {});
    watcher.join().unwrap();
    assert_eq!(ev.state, RunState::Cancelled, "{ev:?}");
    assert!(t.elapsed() < Duration::from_secs(30), "the run did not end on cancel");
    let gpid: u32 = std::fs::read_to_string(&pidfile).unwrap().trim().parse().unwrap();
    let t = Instant::now();
    while alive(gpid) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!alive(gpid), "the grandchild {gpid} outlived the cancel");
}

#[test]
fn a_change_after_the_plan_is_refused_and_nothing_runs() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    std::fs::create_dir_all(root.join("docs/context")).unwrap();
    std::fs::write(root.join("docs/context/code-graph.md"), "# map\n").unwrap();
    let plan = ops::plan(Catalog::embedded(), &root, "code-graph", &BTreeMap::new()).unwrap();
    assert_eq!(plan.confirm, Confirm::Soft);
    assert!(plan.hashes.iter().any(|(f, h)| f == "docs/context/code-graph.md" && h.is_some()));
    std::fs::write(root.join("docs/context/code-graph.md"), "# map, edited\n").unwrap();
    let ev = ops::apply(&plan, "", &Cancel::default(), |_| {});
    assert_eq!(ev.state, RunState::Refused, "{ev:?}");
    assert!(ev.message.contains("docs/context/code-graph.md"), "{}", ev.message);
    assert_eq!(std::fs::read_to_string(root.join("docs/context/code-graph.md")).unwrap(), "# map, edited\n");
}

#[test]
fn arguments_are_typed_and_a_plan_says_exactly_what_runs() {
    let sb = Sandbox::new();
    let root = sb.repo("fixture");
    std::fs::write(root.join("docs/tasks/master-plan.md"), "# plan\n").unwrap();
    let cat = Catalog::embedded();
    let p = ops::plan(cat, &root, "task-move", &args(&[("task", "TASK-7"), ("state", "Done"), ("note", "shipped in 1.2 - see the PR")])).unwrap();
    let tail: Vec<&str> = p.argv.iter().skip(2).map(|s| s.as_str()).collect();
    assert_eq!(tail, ["move", "TASK-7", "Done", "--note", "shipped in 1.2 - see the PR", "--who", "harness-view"]);
    let p = ops::plan(cat, &root, "task-move", &args(&[("task", "TASK-7"), ("state", "Active")])).unwrap();
    assert!(!p.argv.iter().any(|a| a == "--note"), "an optional argument left out drops its group");
    for bad in [
        args(&[("task", "TASK-7; rm -rf /"), ("state", "Done")]),
        args(&[("task", "TASK-7"), ("state", "Gone")]),
        args(&[("task", "TASK-7"), ("state", "Done"), ("extra", "x")]),
        args(&[("state", "Done")]),
    ] {
        assert!(ops::plan(cat, &root, "task-move", &bad).is_err(), "{bad:?}");
    }
    // A harness without what the operation needs: off, with the way on.
    let e = ops::plan(cat, &root, "spec-check", &BTreeMap::new()).unwrap_err();
    assert!(e.contains("/harness-update"), "{e}");
    // A hard confirmation needs its phrase before anything else is looked at.
    let mut hard = ops::plan(cat, &root, "board-check", &BTreeMap::new()).unwrap();
    hard.confirm = Confirm::Hard;
    hard.phrase = "run board-check".into();
    let ev = ops::apply(&hard, "run board", &Cancel::default(), |_| {});
    assert_eq!(ev.state, RunState::Refused);
}
