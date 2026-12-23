//! Adding a tool, refreshing it and taking it back (`hv_core::tools::port`), through the real
//! bundled porter. Python 3 is a requirement of these tests, as it is of the script operations.

use hv_core::journal;
use hv_core::ops::Cancel;
use hv_core::scan::Files;
use hv_core::testkit::Sandbox;
use hv_core::tools::port::{self, Action, Outcome, Plan};
use hv_core::tools::{self, CellState as C, ToolReport};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

struct Repo {
    root: PathBuf,
    sb: Sandbox,
}

/// Every file with its bytes, apart from what the lock leaves in `.claude/state/`.
type Tree = BTreeMap<String, Vec<u8>>;

impl Repo {
    fn new() -> Repo {
        let sb = Sandbox::new();
        let root = sb.dir.join("a répo");
        fs::create_dir_all(&root).unwrap();
        let r = Repo { root: root.canonicalize().unwrap(), sb };
        r.put("AGENTS.md", "# Contract\n").put("CLAUDE.md", "@AGENTS.md\n").put(".claude/settings.json", SETTINGS);
        r.put(".claude/rules/api.md", "---\npaths:\n  - \"src/api/**\"\n---\n\n# API\n")
            .put(".claude/agents/dev.md", "---\nname: dev\ndescription: Writes.\ntools: Read, Edit\n---\nWrite.\n")
            .put(".claude/skills/notes/SKILL.md", "---\nname: notes\ndescription: Notes.\n---\nDraft.\n")
            .put(".claude/commands/deploy.md", "Deploy.\n")
            .put(".claude/hooks/protect-secrets.sh", "exit 0\n");
        r
    }

    fn put(&self, rel: &str, text: &str) -> &Repo {
        let p = self.root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
        self
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.root.join(rel)).unwrap()
    }

    fn tree(&self) -> Tree {
        fn walk(root: &Path, dir: &Path, out: &mut Tree) {
            for e in fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                if rel == ".claude/state" {
                    continue;
                }
                if p.is_dir() {
                    // An empty folder that stays behind is a difference too.
                    out.insert(format!("{rel}/"), Vec::new());
                    walk(root, &p, out);
                } else {
                    out.insert(rel, fs::read(&p).unwrap());
                }
            }
        }
        let mut out = Tree::new();
        walk(&self.root, &self.root, &mut out);
        out
    }

    fn plan(&self, tools: &[&str]) -> Plan {
        port::plan(&self.root, tools, None, &Cancel::default()).unwrap()
    }

    fn add(&self, tools: &[&str]) -> Outcome {
        let p = self.plan(tools);
        port::apply(&p, &p.phrase).unwrap()
    }
}

const SETTINGS: &str = r#"{"hooks": {"PreToolUse": [{"matcher": "Read", "hooks": [{"type": "command", "command": "bash .claude/hooks/protect-secrets.sh"}]}]}}"#;
const ALL: [&str; 4] = ["cursor", "codex", "antigravity", "opencode"];

fn actions(p: &Plan, a: Action) -> Vec<&str> {
    p.files.iter().filter(|f| f.action == a && f.part != "record").map(|f| f.path.as_str()).collect()
}

fn detected<T>(repo: &Repo, id: &str, f: impl Fn(&ToolReport) -> T) -> T {
    f(tools::detect(&Files::new(&repo.root)).tools.iter().find(|t| t.tool.id == id).unwrap())
}

#[test]
fn a_plan_names_every_file_writes_nothing_and_the_run_writes_exactly_the_plan() {
    let repo = Repo::new();
    for id in ALL {
        let before = repo.tree();
        let can = detected(&repo, id, |t| t.can_add);
        let p = repo.plan(&[id]);
        assert_eq!(repo.tree(), before, "{id}: a plan changed the repository");
        assert_eq!(fs::read_dir(repo.sb.home.join("port-stage")).unwrap().count(), 0, "{id}: the stage is left behind");
        // The page's "can add" and the plan are the same number.
        assert_eq!(p.count(Action::Add), can, "{id}");
        assert_eq!(p.phrase, if id == "opencode" { "" } else { "write hooks" }, "{id}");
        assert_eq!(p.files.last().unwrap().path, port::RECORD);

        let mut want = before.clone();
        for f in p.files.iter().filter(|f| f.action.writes()) {
            want.insert(f.path.clone(), f.bytes.clone().unwrap());
        }
        let done = port::apply(&p, &p.phrase).unwrap();
        assert_eq!(done.failed, None);
        let mut after = repo.tree();
        assert_eq!(done.done.len(), p.files.iter().filter(|f| f.action.writes()).count());
        for t in [&mut want, &mut after] {
            t.retain(|k, _| !k.ends_with('/'));
        }
        assert_eq!(after, want, "{id}: the run and the plan differ");

        let left = detected(&repo, id, |t| (t.can_add, t.stale, t.edited, t.cells.iter().all(|c| c.state != C::Unverified)));
        assert_eq!(left, (0, 0, 0, true), "{id}");
        assert!(repo.plan(&[id]).is_empty(), "{id}: a second plan has something to do");
    }
    assert_eq!(port::recorded(&repo.root), ALL);
    assert_eq!(port::can_add(), ["codex", "antigravity", "opencode", "cursor"]);
}

#[test]
fn hooks_are_written_only_after_the_words_and_unknown_tools_not_at_all() {
    let repo = Repo::new();
    let before = repo.tree();
    let p = repo.plan(&["codex"]);
    assert!(port::apply(&p, "").unwrap_err().contains("write hooks"));
    for bad in [&["copilot"][..], &["codex,cursor"], &["--force"], &[]] {
        assert!(port::plan(&repo.root, bad, None, &Cancel::default()).unwrap_err().contains("refused"), "{bad:?}");
    }
    let stop = Cancel::default();
    stop.cancel();
    assert!(port::plan(&repo.root, &["codex"], None, &stop).unwrap_err().contains("Cancelled"));
    assert_eq!(repo.tree(), before);
}

#[test]
fn a_file_that_changed_since_the_plan_stops_the_run() {
    let repo = Repo::new();
    repo.add(&["cursor"]);
    repo.put(".claude/rules/api.md", "# API, second edition\n");
    let p = repo.plan(&["cursor", "codex"]);
    assert_eq!(actions(&p, Action::Update), [".cursor/rules/api.mdc"]);
    // A target that appeared, a target that changed, a source, a file that was to be kept, the record.
    for (path, text) in [
        (".codex/hooks.json", "{}"),
        (".cursor/rules/api.mdc", "mine\n"),
        (".claude/rules/api.md", "# API, third edition\n"),
        (".claude/agents/dev.md", "x\n"),
        (".cursor/hooks.json", "{}"),
        (".claude/harness.json", "{}"),
    ] {
        let file = repo.root.join(path);
        let old = fs::read(&file).ok();
        repo.put(path, text);
        let now = repo.tree();
        let e = port::apply(&p, &p.phrase).unwrap_err();
        assert!(e.contains(path) && e.contains("changed since the plan"), "{path}: {e}");
        assert_eq!(repo.tree(), now, "{path}: something was written");
        match old {
            Some(b) => fs::write(&file, b).unwrap(),
            None => {
                fs::remove_file(&file).unwrap();
                fs::remove_dir(file.parent().unwrap()).unwrap();
            }
        }
    }
    assert_eq!(port::apply(&p, &p.phrase).unwrap().failed, None);
}

#[test]
fn a_file_somebody_edited_is_a_conflict_and_stays() {
    let repo = Repo::new();
    repo.put(".codex/hooks.json", "{\"mine\": 1}").put(".agents/rules/api.md", "mine\n");
    repo.add(&ALL);
    repo.put(".opencode/agents/dev.md", "mine too\n");
    let p = port::plan_refresh(&repo.root, &Cancel::default()).unwrap();
    assert_eq!(actions(&p, Action::Conflict), [".agents/rules/api.md", ".codex/hooks.json", ".opencode/agents/dev.md"]);
    assert!(p.files.iter().filter(|f| f.action == Action::Conflict).all(|f| f.bytes.is_none()));
    port::apply(&p, &p.phrase).unwrap();
    assert_eq!((repo.read(".codex/hooks.json"), repo.read(".agents/rules/api.md"), repo.read(".opencode/agents/dev.md")), ("{\"mine\": 1}".into(), "mine\n".into(), "mine too\n".into()));
}

#[test]
fn a_refresh_updates_adds_and_removes_and_undo_puts_every_byte_back() {
    let repo = Repo::new();
    assert!(port::plan_refresh(&repo.root, &Cancel::default()).unwrap_err().contains("No tool"));
    assert_eq!(port::last(&repo.root), None);
    assert!(port::undo(&repo.root).unwrap_err().contains("no run to undo"));
    let bare = repo.tree();
    repo.add(&ALL);
    let first = repo.tree();

    repo.put(".claude/rules/api.md", "# API, second edition\n").put(".claude/agents/new.md", "---\ndescription: New.\n---\nx\n");
    fs::remove_file(repo.root.join(".claude/commands/deploy.md")).unwrap();
    assert_eq!(detected(&repo, "antigravity", |t| (t.can_add, t.stale)), (1, 2));
    let changed = repo.tree();
    let p = port::plan_refresh(&repo.root, &Cancel::default()).unwrap();
    assert_eq!(actions(&p, Action::Update), [".agents/rules/api.md", ".cursor/rules/api.mdc"]);
    assert_eq!(actions(&p, Action::Add), [".agents/agents/new.md", ".codex/agents/new.toml", ".opencode/agents/new.md"]);
    assert_eq!(actions(&p, Action::Remove), [".agents/skills/deploy/SKILL.md", ".opencode/commands/deploy.md"]);
    port::apply(&p, &p.phrase).unwrap();
    for id in ALL {
        assert_eq!(detected(&repo, id, |t| (t.can_add, t.stale, t.edited)), (0, 0, 0), "{id}");
    }
    assert!(!repo.root.join(".agents/skills/deploy").exists());

    let last = port::last(&repo.root).unwrap();
    assert_eq!((last.unfinished, last.restore.len(), last.remove.len(), last.keep.len()), (false, 5, 3, 0));
    let o = port::undo(&repo.root).unwrap();
    assert_eq!((o.failed, o.kept, o.done.len()), (None, vec![], 8));
    assert_eq!(repo.tree(), changed);
    assert_eq!(port::last(&repo.root), None);
    assert_ne!(first, changed);

    // The first run of all, taken back: no file and no folder is left.
    let repo = { drop(repo); Repo::new() };
    assert_eq!(repo.tree(), bare);
    repo.add(&ALL);
    port::undo(&repo.root).unwrap();
    assert_eq!(repo.tree(), bare);
}

#[test]
fn undo_leaves_what_was_edited_since_and_names_it() {
    let repo = Repo::new();
    let before = repo.tree();
    repo.add(&["opencode"]);
    repo.put(".opencode/agents/dev.md", "mine\n").put(".opencode/commands/own.md", "mine\n");
    assert_eq!(port::last(&repo.root).unwrap().keep, [".opencode/agents/dev.md"]);
    let o = port::undo(&repo.root).unwrap();
    assert_eq!(o.kept, [".opencode/agents/dev.md"]);
    let mut want = before;
    for (p, text) in [(".opencode/", ""), (".opencode/agents/", ""), (".opencode/agents/dev.md", "mine\n"), (".opencode/commands/", ""), (".opencode/commands/own.md", "mine\n")] {
        want.insert(p.into(), text.into());
    }
    assert_eq!(repo.tree(), want);
}

#[test]
fn a_run_that_stops_anywhere_says_where_and_is_undone() {
    let repo = Repo::new();
    repo.add(&["cursor"]);
    repo.put(".claude/rules/api.md", "# API, second edition\n");
    let before = repo.tree();
    let writes = repo.plan(&ALL).files.iter().filter(|f| f.action.writes()).count();
    assert!(writes > 10);
    for n in 1..=writes {
        let p = repo.plan(&ALL);
        journal::inject_interruption_after(Some(n));
        let o = port::apply(&p, &p.phrase);
        journal::inject_interruption_after(None);
        let o = o.unwrap();
        assert_eq!(o.done.len(), n);
        assert_eq!(o.failed.as_ref().map(|f| &f.0), o.done.last(), "after {n}");
        assert!(port::last(&repo.root).unwrap().unfinished);
        // Nothing else starts on a half written harness.
        assert!(port::plan(&repo.root, &ALL, None, &Cancel::default()).unwrap_err().contains("Undo it first"));
        assert!(port::apply(&p, &p.phrase).unwrap_err().contains("Undo it first"));
        // The undo may stop half way as well, and goes on where it was.
        journal::inject_interruption_after(Some(1));
        let half = port::undo(&repo.root).unwrap();
        journal::inject_interruption_after(None);
        assert!(half.failed.is_some());
        assert_eq!(port::undo(&repo.root).unwrap().failed, None);
        assert_eq!(repo.tree(), before, "after {n}");
    }
}

#[test]
fn a_damaged_original_is_not_put_back() {
    let repo = Repo::new();
    repo.add(&["cursor"]);
    repo.put(".claude/rules/api.md", "# API, second edition\n");
    repo.add(&["cursor"]);
    let kept = repo.sb.home.join("tools").join(hv_core::paths::root_id(&repo.root));
    let originals: Vec<PathBuf> = fs::read_dir(&kept).unwrap().map(|e| e.unwrap().path()).filter(|p| !p.ends_with("last.json")).collect();
    assert_eq!(originals.len(), 2);
    originals.iter().for_each(|p| fs::write(p, "damaged").unwrap());
    let now = repo.tree();
    assert!(port::undo(&repo.root).unwrap().failed.unwrap().1.contains("damaged"));
    assert_eq!(repo.tree(), now);
}

#[test]
fn nothing_is_written_through_a_link() {
    let repo = Repo::new();
    let out = repo.sb.dir.join("outside");
    fs::create_dir_all(&out).unwrap();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(&out, repo.root.join(".codex")).is_ok();
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&out, repo.root.join(".codex")).is_ok();
    if !made {
        eprintln!("SKIP: this machine refused to create a directory symlink");
        return;
    }
    let p = repo.plan(&["codex"]);
    assert_eq!(actions(&p, Action::Conflict), [".codex/agents/dev.toml", ".codex/hooks.json"]);
    port::apply(&p, &p.phrase).unwrap();
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
}

#[test]
fn a_harness_ported_by_a_newer_version_is_left_alone() {
    let repo = Repo::new();
    repo.put(".claude/harness.json", r#"{"version": 1, "skills": {"port": {"version": "99.0.0", "files": {}}}}"#);
    let before = repo.tree();
    let e = port::plan(&repo.root, &["codex"], None, &Cancel::default()).unwrap_err();
    assert!(e.contains("99.0.0") && e.contains("nothing was written"), "{e}");
    assert_eq!(repo.tree(), before);
}

#[test]
fn the_pointers_can_be_left_out_and_the_choice_is_kept() {
    let repo = Repo::new();
    let p = port::plan(&repo.root, &["codex"], Some(false), &Cancel::default()).unwrap();
    assert!(!p.pointers && p.files.iter().all(|f| !f.shared));
    port::apply(&p, &p.phrase).unwrap();
    let p = repo.plan(&["codex", "antigravity"]);
    assert!(!p.pointers && p.files.iter().all(|f| !f.shared));
    let p = port::plan(&repo.root, &["codex"], Some(true), &Cancel::default()).unwrap();
    assert_eq!(p.files.iter().filter(|f| f.shared).count(), 2);
}
