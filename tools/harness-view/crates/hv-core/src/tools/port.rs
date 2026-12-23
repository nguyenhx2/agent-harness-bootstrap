//! Adding a tool, bringing its files up to date, and taking the last run back (ADR 0013).
//!
//! `plan` runs the bundled `port.py` in its plan mode: it reads the repository, writes nothing into
//! it, and leaves what it would write in a folder of the app's own. Every path and every hash of
//! that answer is checked here against the table and the folder, so the script's word alone never
//! decides where the app writes. `apply` writes exactly the planned bytes, after it has seen that no
//! file changed since the plan. The originals are kept in the app's data folder first, so a run
//! that stops half way, for whatever reason, can be undone.

use super::table::{self, table};
use crate::i18n::{tr, trf};
use crate::ops::{self, bundle, run, Cancel, Event, RunState};
use crate::{contain, journal, paths};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// `.claude/harness.json`: what the porter wrote, committed with the harness.
pub const RECORD: &str = ".claude/harness.json";
const TIMEOUT: Duration = Duration::from_secs(120);
/// The tools `port.py` writes files for.
const TOOLS: [&str; 4] = ["cursor", "codex", "antigravity", "opencode"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The file is not there and will be written.
    Add,
    /// The file is the porter's and nobody changed it: it will be replaced.
    Update,
    /// The file is the porter's, nobody changed it, and its source is gone: it will be deleted.
    Remove,
    /// The file is as it should be.
    Keep,
    /// The file is somebody's work. It stays as it is.
    Conflict,
}

impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Action::Add => "add",
            Action::Update => "update",
            Action::Remove => "remove",
            Action::Keep => "keep",
            Action::Conflict => "conflict",
        }
    }

    pub fn writes(self) -> bool {
        matches!(self, Action::Add | Action::Update | Action::Remove)
    }
}

/// One path of a plan, relative to the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFile {
    pub path: String,
    /// The part of the harness: an id of `Table::parts`, or `record`.
    pub part: String,
    pub action: Action,
    /// The file of the harness it stands for.
    pub from: Option<String>,
    /// Other tools read this place too.
    pub shared: bool,
    /// What will be written; None for a file that is deleted or left alone.
    pub bytes: Option<Vec<u8>>,
    /// The SHA-256 of the file as it was when the plan was made; None: it was not there.
    pub(crate) have: Option<String>,
}

/// A file of the harness that gets no counterpart, and the sentence that says why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub tool: String,
    pub from: String,
    /// An id into `Table::warnings`.
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub root: PathBuf,
    pub tools: Vec<String>,
    /// Are the short files in `.agents/skills/` part of the plan?
    pub pointers: bool,
    /// Every path, the record last.
    pub files: Vec<PlanFile>,
    pub left_out: Vec<LeftOut>,
    /// (id into `Table::warnings`, path, detail)
    pub warnings: Vec<(String, String, String)>,
    /// What the porter says about a record it could not read; empty when there is nothing to say.
    pub note: String,
    /// What the user has to type before hooks are written or changed; empty: no typing.
    pub phrase: String,
    /// The sources, as they were when the plan was made.
    pub(crate) sources: Vec<(String, Option<String>)>,
}

impl Plan {
    pub fn count(&self, action: Action) -> usize {
        self.files.iter().filter(|f| f.action == action && f.part != "record").count()
    }

    /// Does the plan change anything but the record?
    pub fn is_empty(&self) -> bool {
        !self.files.iter().any(|f| f.action.writes() && f.part != "record")
    }
}

/// What a run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The paths that were written, deleted or put back.
    pub done: Vec<String>,
    /// Undo only: the files somebody changed since, which stay as they are.
    pub kept: Vec<String>,
    /// The path the run stopped at, and why. What is in `done` has happened, and can be undone.
    pub failed: Option<(String, String)>,
}

fn sha(bytes: &[u8]) -> String {
    ops::hex(&Sha256::digest(bytes))
}

/// The hash of a file, None when there is none. A file that cannot be read is an error: it must not
/// look like one that is not there.
fn hash(path: &Path) -> Result<Option<String>, String> {
    match fs::read(path) {
        Ok(b) => Ok(Some(sha(&b))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(trf("{} cannot be read ({}).", &[&paths::shown(path), &e])),
    }
}

/// `a/b.md`, and nothing that names another place on any system.
fn plain(rel: &str) -> bool {
    !rel.is_empty() && !rel.contains(['\\', ':', '\0']) && rel.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

fn at(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, s| p.join(s))
}

/// A folder of the app's own that is gone when the plan is made.
struct Stage(PathBuf);

impl Stage {
    fn new() -> Result<Stage, String> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = paths::data_dir().join("port-stage").join(format!("{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| trf("{} could not be created ({}).", &[&paths::shown(&dir), &e]))?;
        Ok(Stage(dir))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The tools the porter can write files for, in the order of the table.
pub fn can_add() -> Vec<&'static str> {
    table().tools.iter().map(|t| t.id.as_str()).filter(|id| TOOLS.contains(id)).collect()
}

/// The tools an earlier run wrote files for.
pub fn recorded(root: &Path) -> Vec<String> {
    let doc: Value = fs::read(at(root, RECORD)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let have = doc.pointer("/skills/port/tools").and_then(Value::as_array).cloned().unwrap_or_default();
    TOOLS.iter().filter(|t| have.iter().any(|h| h == **t)).map(|t| t.to_string()).collect()
}

/// What adding `tools` would do. `pointers`: None keeps what the harness recorded.
/// Starts Python; call it from a job thread.
pub fn plan(root: &Path, tools: &[&str], pointers: Option<bool>, cancel: &Cancel) -> Result<Plan, String> {
    if tools.is_empty() || tools.iter().any(|t| !TOOLS.contains(t)) {
        return Err(trf("refused: the script writes no files for {}.", &[&tools.join(", ")]));
    }
    let root = root.canonicalize().map_err(|e| trf("refused: the folder cannot be read ({}).", &[&e]))?;
    if last(&root).is_some_and(|l| l.unfinished) {
        return Err(tr("An earlier run stopped half way. Undo it first."));
    }
    let py = ops::python().ok_or_else(|| tr("Python 3 was not found. Adding a tool needs it; everything else works without."))?;
    let dir = bundle::ensure()?;
    bundle::verify(&dir)?;
    let stage = Stage::new()?;
    let mut args = py.prefix.clone();
    args.push(dir.join("port.py").to_string_lossy().into_owned());
    let fixed = ["--target", &paths::shown(&root), "--tool", &tools.join(","), "--plan", "--json", "--stage", &paths::shown(&stage.0)];
    args.extend(fixed.map(String::from));
    args.extend(pointers.map(|on| if on { "--pointers" } else { "--no-pointers" }.to_string()));
    // Not started in the repository: nothing there is meant to be found by name.
    let spec = run::Spec { program: py.program.clone(), args, cwd: dir, timeout: TIMEOUT };
    let ev = Event {
        run: 0,
        id: "port".into(),
        title: String::new(),
        state: RunState::Running,
        lines: Vec::new(),
        dropped: 0,
        code: None,
        elapsed_ms: 0,
        message: String::new(),
    };
    let ev = run::run(&spec, cancel, ev, &mut |_| {});
    match ev.state {
        RunState::Succeeded => {}
        RunState::Cancelled => return Err(tr("Cancelled. Nothing was written.")),
        RunState::TimedOut => return Err(tr("The script did not finish in time. Nothing was written.")),
        _ => {
            // The last line says what happened; the rest is for the log.
            crate::log::warn(format!("tools: port.py stopped: {}\n{}", ev.message, ev.lines.join("\n")));
            let why = ev.lines.iter().rev().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or(&ev.message);
            return Err(trf("The script stopped, and nothing was written: {}", &[&why]));
        }
    }
    let answer = ev.lines.iter().rev().find(|l| l.starts_with('{')).and_then(|l| serde_json::from_str::<Answer>(l).ok());
    read_answer(root, tools, answer.ok_or_else(|| tr("The script's plan could not be read. Nothing was written."))?, &stage.0)
}

/// Bring every tool an earlier run wrote files for up to date: changed sources, new ones, and ones
/// that are gone.
pub fn plan_refresh(root: &Path, cancel: &Cancel) -> Result<Plan, String> {
    let tools = recorded(root);
    if tools.is_empty() {
        return Err(tr("No tool was added to this harness yet."));
    }
    plan(root, &tools.iter().map(String::as_str).collect::<Vec<_>>(), None, cancel)
}

#[derive(Deserialize)]
struct Answer {
    version: u32,
    pointers: bool,
    files: Vec<AnswerFile>,
    skipped: Vec<AnswerSkip>,
    warnings: Vec<AnswerWarning>,
    record: AnswerRecord,
}

#[derive(Deserialize)]
struct AnswerFile {
    path: String,
    part: String,
    status: String,
    from: Option<String>,
    have: Option<String>,
    want: Option<String>,
    shared: bool,
}

#[derive(Deserialize)]
struct AnswerSkip {
    tool: String,
    from: String,
    reason: String,
}

#[derive(Deserialize)]
struct AnswerWarning {
    id: String,
    path: String,
    detail: String,
}

#[derive(Deserialize)]
struct AnswerRecord {
    have: Option<String>,
    want: Option<String>,
    note: String,
}

/// Turn the porter's answer into a plan, believing nothing in it that can be checked.
fn read_answer(root: PathBuf, tools: &[&str], a: Answer, stage: &Path) -> Result<Plan, String> {
    let odd = |path: &str| trf("refused: the script's plan names {}, which is not a file it may write. Nothing was written.", &[&path]);
    if a.version != 1 {
        return Err(tr("The script's plan could not be read. Nothing was written."));
    }
    let may: Vec<&table::Tool> = table().tools.iter().filter(|t| tools.contains(&t.id.as_str())).collect();
    let staged = |path: &str, want: &Option<String>| -> Result<Vec<u8>, String> {
        let bytes = fs::read(at(stage, path)).map_err(|_| odd(path))?;
        if want.as_deref() == Some(&sha(&bytes)) { Ok(bytes) } else { Err(odd(path)) }
    };
    let mut files = Vec::new();
    for f in a.files {
        if !plain(&f.path) || !may.iter().any(|t| table::writes(t, &f.path)) || files.iter().any(|x: &PlanFile| x.path == f.path) {
            return Err(odd(&f.path));
        }
        let mut action = match (f.status.as_str(), &f.have) {
            ("ADDED", None) => Action::Add,
            ("UPDATED", Some(_)) => Action::Update,
            ("REMOVED", Some(_)) => Action::Remove,
            ("KEPT", Some(_)) => Action::Keep,
            ("CONFLICT", _) => Action::Conflict,
            _ => return Err(odd(&f.path)),
        };
        if action.writes() {
            // A link, inside or out of the repository, is a setup the user made: not written through.
            if contain::writable_file(&root, &at(&root, &f.path)).is_err() {
                action = Action::Conflict;
            }
        }
        let bytes = if matches!(action, Action::Add | Action::Update) { Some(staged(&f.path, &f.want)?) } else { None };
        files.push(PlanFile { path: f.path, part: f.part, action, from: f.from, shared: f.shared, bytes, have: f.have });
    }
    if a.record.want.is_some() {
        let bytes = Some(staged(RECORD, &a.record.want)?);
        let action = if a.record.have.is_none() { Action::Add } else { Action::Update };
        contain::writable_file(&root, &at(&root, RECORD))?;
        files.push(PlanFile { path: RECORD.into(), part: "record".into(), action, from: None, shared: false, bytes, have: a.record.have });
    }
    let mut sources = Vec::new();
    for from in files.iter().filter_map(|f| f.from.as_ref()) {
        if !plain(from) {
            return Err(odd(from));
        }
        if !sources.iter().any(|(s, _)| s == from) {
            sources.push((from.clone(), hash(&at(&root, from))?));
        }
    }
    let hooks = files.iter().any(|f| f.part == "guards" && f.action.writes());
    Ok(Plan {
        root,
        tools: tools.iter().map(|t| t.to_string()).collect(),
        pointers: a.pointers,
        files,
        left_out: a.skipped.into_iter().map(|s| LeftOut { tool: s.tool, from: s.from, reason: s.reason }).collect(),
        warnings: a.warnings.into_iter().map(|w| (w.id, w.path, w.detail)).collect(),
        note: a.record.note,
        phrase: if hooks { "write hooks".into() } else { String::new() },
        sources,
    })
}

// ---------------------------------------------------------------------- the last run, for undo

#[derive(Debug, Serialize, Deserialize)]
struct Run {
    version: u32,
    tools: Vec<String>,
    /// False from before the first write until after the last one.
    finished: bool,
    files: Vec<RunFile>,
    /// The folders the run made, the outer one first.
    folders: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RunFile {
    path: String,
    before: Option<String>,
    after: Option<String>,
}

fn run_dir(root: &Path) -> PathBuf {
    paths::data_dir().join("tools").join(paths::root_id(root))
}

fn run_file(root: &Path) -> PathBuf {
    run_dir(root).join("last.json")
}

/// The original of the file at place `i` of a run, and its name.
fn original(root: &Path, i: usize) -> PathBuf {
    run_dir(root).join(format!("before-{i:04}"))
}

fn save(root: &Path, r: &Run) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(r).map_err(|e| e.to_string())?;
    crate::store::write_atomic(&run_file(root), &bytes).map_err(|e| format!("{e:#}"))
}

/// The run that can be undone, with what undoing it does to each file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Last {
    pub tools: Vec<String>,
    /// The run stopped half way, or the app was ended during it.
    pub unfinished: bool,
    /// Files that get their earlier content back.
    pub restore: Vec<String>,
    /// Files the run added, which are deleted.
    pub remove: Vec<String>,
    /// Files somebody changed since, which stay as they are.
    pub keep: Vec<String>,
}

pub fn last(root: &Path) -> Option<Last> {
    let r: Run = crate::store::read_json(&run_file(root))?;
    let mut out = Last { tools: r.tools, unfinished: !r.finished, restore: Vec::new(), remove: Vec::new(), keep: Vec::new() };
    for f in r.files {
        match state(root, &f) {
            Now::After if f.before.is_none() => out.remove.push(f.path),
            Now::After => out.restore.push(f.path),
            Now::Before => {}
            Now::Other => out.keep.push(f.path),
        }
    }
    Some(out)
}

enum Now {
    Before,
    After,
    Other,
}

fn state(root: &Path, f: &RunFile) -> Now {
    match hash(&at(root, &f.path)) {
        Ok(h) if h == f.before => Now::Before,
        Ok(h) if h == f.after => Now::After,
        _ => Now::Other,
    }
}

// ---------------------------------------------------------------------- writing

/// Carry out a plan. `typed` is what the user typed when the plan has a `phrase`. An error means
/// nothing was written; a run that stopped half way is an `Outcome` with `failed`.
pub fn apply(plan: &Plan, typed: &str) -> Result<Outcome, String> {
    if typed != plan.phrase {
        return Err(trf("refused: type {} to write the hooks.", &[&plan.phrase]));
    }
    let root = &plan.root;
    // Gone since the plan: the lock would make a new one.
    root.canonicalize().map_err(|e| trf("refused: the folder cannot be read ({}).", &[&e]))?;
    let mut held = journal::lock(root)?;
    if last(root).is_some_and(|l| l.unfinished) {
        return Err(tr("An earlier run stopped half way. Undo it first."));
    }
    let mut changed: Vec<&str> = Vec::new();
    let files = plan.files.iter().filter(|f| f.action != Action::Conflict).map(|f| (&f.path, &f.have));
    for (path, have) in files.chain(plan.sources.iter().map(|(p, h)| (p, h))) {
        if hash(&at(root, path)).ok().as_ref() != Some(have) {
            changed.push(path);
        }
    }
    if !changed.is_empty() {
        return Err(trf("refused: {} changed since the plan was made. Make the plan again.", &[&changed.join(", ")]));
    }
    let todo: Vec<&PlanFile> = plan.files.iter().filter(|f| f.action.writes()).collect();
    if plan.is_empty() && todo.iter().all(|f| f.have.is_some() && f.have == f.bytes.as_deref().map(sha)) {
        return Ok(Outcome::default());
    }

    // The originals, then the list, then the first change: whatever happens after can be undone.
    let _ = fs::remove_dir_all(run_dir(root));
    let mut r = Run { version: 1, tools: plan.tools.clone(), finished: false, files: Vec::new(), folders: Vec::new() };
    for (i, f) in todo.iter().enumerate() {
        if f.have.is_some() {
            let bytes = fs::read(at(root, &f.path)).map_err(|e| e.to_string())?;
            crate::store::write_atomic(&original(root, i), &bytes).map_err(|e| format!("{e:#}"))?;
        }
        r.files.push(RunFile { path: f.path.clone(), before: f.have.clone(), after: f.bytes.as_deref().map(sha) });
        let mut folder = f.path.as_str();
        let mut missing = Vec::new();
        while let Some((d, _)) = folder.rsplit_once('/') {
            if !at(root, d).exists() && !r.folders.iter().any(|x| x == d) {
                missing.push(d.to_string());
            }
            folder = d;
        }
        r.folders.extend(missing.into_iter().rev());
    }
    save(root, &r)?;

    let mut out = Outcome::default();
    for f in &todo {
        let one = write(root, &f.path, f.bytes.as_deref(), f.have.as_ref()).and_then(|()| held.step());
        // An interruption after the write is still a write that happened.
        if hash(&at(root, &f.path)).ok() == Some(f.bytes.as_deref().map(sha)) {
            out.done.push(f.path.clone());
        }
        if let Err(e) = one {
            out.failed = Some((f.path.clone(), e));
            return Ok(out);
        }
        if f.action == Action::Remove && f.path.ends_with("/SKILL.md") {
            // The folder of a skill, when nothing else is in it.
            let _ = at(root, &f.path).parent().map(fs::remove_dir);
        }
    }
    r.finished = true;
    if let Err(e) = save(root, &r) {
        out.failed = Some((paths::shown(&run_file(root)), e));
    }
    Ok(out)
}

/// Put `bytes` at `rel`, or delete it, when the file there is still the one with the hash `have`.
fn write(root: &Path, rel: &str, bytes: Option<&[u8]>, have: Option<&String>) -> Result<(), String> {
    let path = contain::writable_file(root, &at(root, rel))?;
    if hash(&path)?.as_ref() != have {
        return Err(trf("{} changed while the run was going on.", &[&rel]));
    }
    match bytes {
        Some(b) => {
            crate::store::write_atomic(&path, b).map_err(|e| format!("{e:#}"))?;
            Ok(())
        }
        None if have.is_none() => Ok(()),
        None => fs::remove_file(&path).map_err(|e| trf("{} could not be deleted ({}).", &[&rel, &e])),
    }
}

/// Take the last run back, whole or half done. A file somebody changed since stays as it is and is
/// named. A failure leaves the rest for another try.
pub fn undo(root: &Path) -> Result<Outcome, String> {
    let root = &root.canonicalize().map_err(|e| trf("refused: the folder cannot be read ({}).", &[&e]))?;
    let mut held = journal::lock(root)?;
    let mut r: Run = crate::store::read_json(&run_file(root)).ok_or_else(|| tr("There is no run to undo on this folder."))?;
    let mut out = Outcome::default();
    // Half undone is unfinished too.
    r.finished = false;
    save(root, &r)?;
    for (i, f) in r.files.iter().enumerate().rev() {
        if !plain(&f.path) {
            out.failed = Some((f.path.clone(), tr("This is not a path inside the folder.")));
            return Ok(out);
        }
        match state(root, f) {
            Now::Before => continue,
            Now::Other => out.kept.push(f.path.clone()),
            Now::After => {
                let bytes = match &f.before {
                    None => Ok(None),
                    Some(h) => match fs::read(original(root, i)) {
                        Ok(b) if sha(&b) == *h => Ok(Some(b)),
                        _ => Err(trf("The kept original of {} is missing or damaged.", &[&f.path])),
                    },
                };
                let one = bytes.and_then(|b| write(root, &f.path, b.as_deref(), f.after.as_ref()));
                if let Err(e) = one.and_then(|()| held.step()) {
                    out.failed = Some((f.path.clone(), e));
                    return Ok(out);
                }
                out.done.push(f.path.clone());
            }
        }
    }
    for d in r.folders.iter().rev().filter(|d| plain(d)) {
        // Only an empty folder goes; one that holds something else is somebody's.
        if let Ok(p) = contain::entry_within_root(root, &at(root, d)) {
            let _ = fs::remove_dir(p);
        }
    }
    let _ = fs::remove_file(run_file(root));
    let _ = fs::remove_dir_all(run_dir(root));
    out.done.reverse();
    out.kept.reverse();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_that_names_another_place_is_not_plain() {
        for bad in ["", "/etc/x", "../x", "a/../b", "a//b", "C:/x", "a\\b", "a/./b", ".codex/x:y", "a/"] {
            assert!(!plain(bad), "{bad}");
        }
        assert!(plain(".agents/skills/x/SKILL.md"));
    }

    fn answer(path: &str, status: &str, want: &str) -> Answer {
        let have = if status == "ADDED" { Value::Null } else { "0".into() };
        let doc = serde_json::json!({
            "version": 1, "pointers": true, "skipped": [], "warnings": [],
            "files": [{"path": path, "part": "seats", "status": status, "from": null, "have": have, "want": want, "shared": false}],
            "record": {"have": null, "want": null, "note": ""},
        });
        serde_json::from_value(doc).unwrap()
    }

    #[test]
    fn an_answer_is_not_believed_about_a_path_a_status_or_the_bytes() {
        let sb = crate::testkit::Sandbox::new();
        let (root, stage) = (sb.dir.join("repo"), sb.dir.join("stage"));
        for d in [&root, &stage] {
            fs::create_dir_all(d).unwrap();
        }
        for p in [".codex/agents/a.toml", ".claude/settings.json", ".codex/config.toml", "x.toml"] {
            fs::create_dir_all(at(&stage, p).parent().unwrap()).unwrap();
            fs::write(at(&stage, p), "x").unwrap();
        }
        let try_it = |tool: &str, a: Answer| read_answer(root.clone(), &[tool], a, &stage).map(|p| p.files[0].action);
        let x = sha(b"x");
        assert_eq!(try_it("codex", answer(".codex/agents/a.toml", "ADDED", &x)), Ok(Action::Add));
        for (tool, a) in [
            ("codex", answer(".claude/settings.json", "ADDED", &x)),
            ("codex", answer(".codex/config.toml", "ADDED", &x)),
            ("codex", answer(".codex/agents/../../x.toml", "ADDED", &x)),
            ("codex", answer(".codex/agents/b.toml", "ADDED", &x)),
            ("cursor", answer(".codex/agents/a.toml", "ADDED", &x)),
            ("codex", answer(".codex/agents/a.toml", "ADDED", &sha(b"y"))),
            ("codex", answer(".codex/agents/a.toml", "FORCED", &x)),
        ] {
            let path = a.files[0].path.clone();
            assert!(try_it(tool, a).is_err_and(|e| e.contains("may write")), "{tool} {path}");
        }
        // A folder that leads elsewhere: whatever the script says about it, nothing is written there.
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(&stage, root.join(".codex")).is_ok();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&stage, root.join(".codex")).is_ok();
        if made {
            assert_eq!(try_it("codex", answer(".codex/agents/a.toml", "ADDED", &x)), Ok(Action::Conflict));
        } else {
            eprintln!("SKIP: this machine refused to create a directory symlink");
        }
    }
}
