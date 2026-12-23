//! What a task of the plan is: the Plan page, `task.py` and `board-check.py` read the same board, so
//! they have to find the same rows in it (ADR 0018).

use hv_core::markdown;
use hv_core::model::Graph;
use hv_core::ops;
use hv_core::testkit::Sandbox;
use hv_core::view::plan::{self, read};
use std::collections::BTreeSet;
use std::path::Path;

/// Rows a table of Markdown loses, a placeholder, a letter, and other tables that name tasks.
const ODD: &str = "# Plan

| Task | Title | Owner | Deps | Status |
|---|---|---|---|---|
| TASK-001 | <first task> | <owner agent> | - | Planned |
| TASK-048 | Whole | a | - | Done |
| TASK-048b | Split off | a | 048 | Active |

| TASK-050 | After an empty line | a | - | Active |
<!-- one
| TASK-051 | in a comment, for the page | a | - | Active |
-->
| TASK-052 | After a comment of some lines, with a bar \\| in it | a | - | Active |
| TASK-053 | Short row | a |

| Stream | Task | Status |
|---|---|---|
| Money | TASK-090 | Live |
| TASK-091 (+092) | TASK-091 | Live |

| TASK-054 | After another table | a | - | Active |

| Task | Why it waits |
|---|---|
| TASK-048 | nobody has asked |
";

fn page(text: &str) -> BTreeSet<String> {
    let whole = read::mended(text);
    let blocks = markdown::parse_at(plan::FILE, markdown::split_frontmatter(whole.as_deref().unwrap_or(text)).1);
    let tasks = read::plan(&blocks, &Graph::default()).tasks;
    let ids: BTreeSet<String> = tasks.iter().map(|t| t.id.clone()).collect();
    assert_eq!(ids.len(), tasks.len(), "a task is there twice");
    ids
}

/// What `script` finds in `docs/tasks/master-plan.md` of `root`.
fn script(name: &str, ask: &str, root: &Path) -> BTreeSet<String> {
    // Its own literal, so scripts/ci_scope.py sees what this test reads.
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../harness-bootstrap/assets/scripts");
    let py = ops::python().expect("Python 3 is needed by this test");
    let code = format!("import pathlib, runpy, sys\nm = runpy.run_path(sys.argv[1])\nroot = pathlib.Path(sys.argv[2])\nprint('\\n'.join({ask}))");
    let out = std::process::Command::new(&py.program).args(&py.prefix).args(["-c", &code]).arg(scripts.join(name)).arg(root).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).split_whitespace().map(String::from).collect()
}

#[test]
fn the_page_and_the_scripts_find_the_same_tasks() {
    let of = |ids: &[&str]| ids.iter().map(|i| i.to_string()).collect::<BTreeSet<_>>();
    // The text in a comment is no row on the page; the scripts read lines and see it.
    let odd = ODD.replace("| TASK-051 |", "TASK-051 |");
    let fixture = include_str!("plan-fixture/docs/tasks/master-plan.md");
    let tangled = include_str!("plan-fixture/tangled.md");
    let template = include_str!("../../../../../harness-bootstrap/assets/docs/master-plan.md");
    for (name, text, want) in [
        ("odd", odd.as_str(), of(&["TASK-048", "TASK-048b", "TASK-050", "TASK-052", "TASK-053", "TASK-054"])),
        ("fixture", fixture, of(&["TASK-01", "TASK-02", "TASK-03"])),
        ("tangled", tangled, of(&["TASK-01", "TASK-02", "TASK-03", "TASK-04", "TASK-05", "TASK-06", "TASK-07"])),
        ("template", template, of(&[])),
    ] {
        let sb = Sandbox::new();
        let root = sb.repo("fixture");
        std::fs::create_dir_all(root.join("docs/tasks")).unwrap();
        std::fs::write(root.join(plan::FILE), text).unwrap();
        assert_eq!(page(text), want, "the page, {name}");
        assert_eq!(script("board-check.py", "m['board_rows'](root)", &root), want, "board-check.py, {name}");
        assert_eq!(script("task.py", "m['Board'](root).rows()", &root), want, "task.py, {name}");
    }
    assert!(!page(ODD).contains("TASK-051"), "a comment is no row");
}
