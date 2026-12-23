//! Operations from the closed list: plan, apply, cancel, log (ADR 0006, slice B3).
//!
//! The list is `harness-bootstrap/assets/operations.json`, compiled in. An id the compiled-in copy
//! does not hold is refused; nothing in a repository can add, change or re-point an operation.
//!
//! `plan` checks every argument against its declared type, builds the exact argv from the entry's
//! template, lists the repository paths the operation may write and hashes the files there now.
//! The app shows that plan and asks for the confirmation the entry names. `apply` hashes the same
//! files again and refuses when anything changed in between, then runs it: a native operation in
//! process, a script operation as the copy bundled in this binary (`bundle`), never the
//! repository's own, with no shell and a rebuilt environment (`run`). Every run is appended to
//! `<data dir>/ops-log/<root id>.jsonl` (`log`). One operation runs at a time per repository.

pub mod bundle;
pub mod log;
pub mod run;

use crate::i18n::{tr, trf};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The catalogue as shipped with the skill. Reaching out of the crate is deliberate: this is the
/// same file the skill ships, and a second copy under tools/ would be a second thing to keep in step.
pub const CATALOG: &str = include_str!("../../../../../../harness-bootstrap/assets/operations.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Native,
    Script,
    Handoff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confirm {
    /// Reads only.
    None,
    /// Writes inside the repository: the file list is shown and a click confirms.
    Soft,
    /// Touches hooks, settings.json or a guard: the phrase `run <id>` is typed.
    Hard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgType {
    Enum(Vec<String>),
    /// An id that matches a pattern of the form `^PREFIX[0-9]{1,N}$` (the only shape the
    /// catalogue uses; a pattern it cannot read refuses every value).
    Id(String),
    /// A relative path that canonicalises inside the repository.
    Path,
    /// Free text, at most this many characters.
    Text(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arg {
    pub name: String,
    pub label: String,
    pub ty: ArgType,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub id: String,
    pub kind: Kind,
    pub group: String,
    pub title: String,
    pub summary: String,
    /// The bundled script, for a script operation.
    pub script: String,
    /// The hv-core function, for a native one.
    pub native: String,
    /// The command a person runs, for a handoff.
    pub command: String,
    pub argv: Vec<Vec<String>>,
    pub args: Vec<Arg>,
    pub writes: Vec<String>,
    pub requires: Vec<String>,
    pub confirm: Confirm,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub operations: Vec<Operation>,
}

fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

impl Catalog {
    /// The compiled-in catalogue. A catalogue that does not parse is a build defect, caught by the
    /// tests; at run time it reads as empty rather than taking the app down.
    pub fn embedded() -> &'static Catalog {
        static C: OnceLock<Catalog> = OnceLock::new();
        C.get_or_init(|| Catalog::parse(CATALOG).unwrap_or(Catalog { operations: Vec::new() }))
    }

    pub fn parse(text: &str) -> Result<Catalog, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("operations.json: {e}"))?;
        let list = v.get("operations").and_then(Value::as_array).ok_or("operations.json: no operations")?;
        let mut ops = Vec::new();
        let mut seen = HashSet::new();
        for o in list {
            let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            let id = s("id");
            if id.is_empty() || !seen.insert(id.clone()) {
                return Err(format!("operations.json: a missing or repeated id `{id}`"));
            }
            let kind = match s("kind").as_str() {
                "native" => Kind::Native,
                "script" => Kind::Script,
                "handoff" => Kind::Handoff,
                k => return Err(format!("{id}: unknown kind `{k}`")),
            };
            let confirm = match s("confirm").as_str() {
                "none" => Confirm::None,
                "soft" => Confirm::Soft,
                "hard" => Confirm::Hard,
                c => return Err(format!("{id}: unknown confirm `{c}`")),
            };
            let mut args = Vec::new();
            for a in o.get("args").and_then(Value::as_array).into_iter().flatten() {
                let g = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                let ty = match g("type").as_str() {
                    "enum" => ArgType::Enum(strs(a.get("values"))),
                    "id" => ArgType::Id(g("pattern")),
                    "path" => ArgType::Path,
                    "text" => ArgType::Text(a.get("max").and_then(Value::as_u64).unwrap_or(500) as usize),
                    t => return Err(format!("{id}: unknown argument type `{t}`")),
                };
                args.push(Arg { name: g("name"), label: g("label"), ty, required: a.get("required").and_then(Value::as_bool).unwrap_or(false) });
            }
            let argv: Vec<Vec<String>> = o
                .get("argv")
                .and_then(Value::as_array)
                .map(|g| g.iter().map(|x| strs(Some(x))).collect())
                .unwrap_or_default();
            for part in argv.iter().flatten() {
                if let Some(name) = placeholder(part) {
                    if name != "root" && !args.iter().any(|a| a.name == name) {
                        return Err(format!("{id}: argv names `{{{name}}}`, which is not an argument"));
                    }
                } else if part.contains('{') || part.contains('}') {
                    return Err(format!("{id}: `{part}` is neither a literal nor a whole placeholder"));
                }
            }
            let op = Operation {
                kind,
                group: s("group"),
                title: s("title"),
                summary: s("summary"),
                script: s("script"),
                native: s("native"),
                command: s("command"),
                argv,
                args,
                writes: strs(o.get("writes")),
                requires: strs(o.get("requires")),
                confirm,
                timeout: Duration::from_secs(o.get("timeout").and_then(Value::as_u64).unwrap_or(120)),
                id,
            };
            if op.kind == Kind::Script && !bundle::FILES.iter().any(|(n, _)| *n == op.script) {
                return Err(format!("{}: script `{}` is not bundled in the app", op.id, op.script));
            }
            if op.kind == Kind::Native && !NATIVE.contains(&op.native.as_str()) {
                return Err(format!("{}: no native operation `{}`", op.id, op.native));
            }
            if op.writes.iter().chain(&op.requires).any(|w| !plain_rel(w.trim_end_matches("/**"))) {
                return Err(format!("{}: a writes or requires path is not a plain relative path", op.id));
            }
            if !op.writes.is_empty() && op.confirm == Confirm::None {
                return Err(format!("{}: it writes, so it cannot run without a confirmation", op.id));
            }
            ops.push(op);
        }
        Ok(Catalog { operations: ops })
    }

    pub fn get(&self, id: &str) -> Option<&Operation> {
        self.operations.iter().find(|o| o.id == id)
    }
}

/// The native operations hv-core implements.
pub const NATIVE: &[&str] = &["graph-write"];

/// `{name}` when the whole part is one placeholder.
fn placeholder(part: &str) -> Option<&str> {
    part.strip_prefix('{')?.strip_suffix('}').filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// A relative path of plain components: no root, no drive, no `..`, no backslash.
fn plain_rel(p: &str) -> bool {
    !p.is_empty()
        && !p.contains('\\')
        && !p.starts_with('/')
        && p.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && !c.contains(':'))
}

/// Why an operation cannot run on this repository now, or None.
pub fn unavailable(op: &Operation, root: &Path) -> Option<String> {
    if let Some(miss) = op.requires.iter().find(|r| !root.join(r).exists()) {
        return Some(trf(
            "This folder's harness has no {}. Run /harness-update to bring it to the version this operation works with.",
            &[miss],
        ));
    }
    if op.kind == Kind::Script && python().is_none() {
        return Some(tr("Python 3 was not found (python3, python or py -3). Script operations need it; everything else works without."));
    }
    None
}

/// A plan, made before anything runs and shown to the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub root: PathBuf,
    /// The arguments as given, by name.
    pub args: BTreeMap<String, String>,
    /// The arguments after the script: exactly what the process gets, `{root}` filled in.
    pub argv: Vec<String>,
    pub script: String,
    pub native: String,
    pub command: String,
    /// What it may write, repository-relative (a trailing `/**` is everything below).
    pub writes: Vec<String>,
    /// The files there now and their SHA-256 (None: absent), checked again by `apply`.
    pub hashes: Vec<(String, Option<String>)>,
    pub confirm: Confirm,
    /// For `Confirm::Hard`: the phrase to type.
    pub phrase: String,
    pub timeout: Duration,
}

impl Plan {
    /// The command line as the user reads it.
    pub fn display(&self) -> String {
        match self.kind {
            Kind::Script => {
                let mut parts = vec!["python".to_string(), self.script.clone()];
                parts.extend(self.argv.iter().map(|a| if a.contains(' ') || a.is_empty() { format!("\"{a}\"") } else { a.clone() }));
                parts.join(" ")
            }
            Kind::Native => trf("harness-view {} (in process)", &[&self.native]),
            Kind::Handoff => self.command.clone(),
        }
    }
}

/// Check one value against its argument's type.
pub fn check_arg(root: &Path, a: &Arg, value: &str) -> Result<(), String> {
    if value.chars().any(|c| c.is_control()) {
        return Err(trf("{}: a control character is not allowed.", &[&a.label]));
    }
    let typed = !matches!(a.ty, ArgType::Text(_));
    if typed && value.starts_with('-') {
        return Err(trf("{}: a value that starts with - is refused.", &[&a.label]));
    }
    match &a.ty {
        ArgType::Enum(values) if !values.iter().any(|v| v == value) => Err(trf("{}: {} is not one of {}.", &[&a.label, &value, &values.join(", ")])),
        ArgType::Id(pattern) if !id_matches(pattern, value) => Err(trf("{}: {} does not match {}.", &[&a.label, &value, pattern])),
        ArgType::Path => {
            if !plain_rel(value) {
                return Err(trf("{}: {} is not a relative path inside the folder.", &[&a.label, &value]));
            }
            crate::contain::within_root(root, &root.join(value)).map(|_| ()).map_err(|e| trf("{}: {}", &[&a.label, &e]))
        }
        ArgType::Text(max) if value.chars().count() > *max => Err(trf("{}: longer than {} characters.", &[&a.label, max])),
        _ => Ok(()),
    }
}

/// `^PREFIX[0-9]{1,N}$` or `^PREFIX[0-9]{1,N}[a-z]?$`, the pattern shapes the catalogue uses,
/// matched without a regex engine.
fn id_matches(pattern: &str, value: &str) -> bool {
    let Some(body) = pattern.strip_prefix('^').and_then(|p| p.strip_suffix('$')) else { return false };
    let Some((prefix, rest)) = body.split_once("[0-9]") else { return false };
    let (rest, letter) = match rest.strip_suffix("[a-z]?") {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let value = if letter { value.strip_suffix(|c: char| c.is_ascii_lowercase()).unwrap_or(value) } else { value };
    let max: usize = rest
        .strip_prefix("{1,")
        .and_then(|r| r.strip_suffix('}'))
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    if prefix.chars().any(|c| !c.is_ascii_alphanumeric() && c != '-' && c != '_') || max == 0 {
        return false;
    }
    value.strip_prefix(prefix).is_some_and(|d| !d.is_empty() && d.len() <= max && d.bytes().all(|b| b.is_ascii_digit()))
}

/// The files under `writes` there now, with their hashes. A `dir/**` entry is walked (at most
/// 5000 files); a missing file is recorded as absent so its creation is noticed too.
fn hash_writes(root: &Path, writes: &[String]) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for w in writes {
        if let Some(dir) = w.strip_suffix("/**") {
            let mut stack = vec![root.join(dir)];
            while let Some(d) = stack.pop() {
                let Ok(rd) = std::fs::read_dir(&d) else { continue };
                for e in rd.flatten() {
                    let Ok(ft) = e.file_type() else { continue };
                    if ft.is_dir() {
                        stack.push(e.path());
                    } else if ft.is_file() && out.len() < 5000 {
                        let rel = e.path().strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                        out.push((rel, hash_file(&e.path())));
                    }
                }
            }
        } else {
            out.push((w.clone(), hash_file(&root.join(w))));
        }
    }
    out.sort();
    out
}

fn hash_file(p: &Path) -> Option<String> {
    let bytes = std::fs::read(p).ok()?;
    Some(hex(&Sha256::digest(&bytes)))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Make the plan for operation `id` on `root` with `args`, or say why it cannot run.
pub fn plan(catalog: &Catalog, root: &Path, id: &str, args: &BTreeMap<String, String>) -> Result<Plan, String> {
    let op = catalog.get(id).ok_or_else(|| trf("refused: {} is not an operation this app knows.", &[&id]))?;
    let root = root.canonicalize().map_err(|e| trf("refused: the folder cannot be read ({}).", &[&e]))?;
    if let Some(why) = unavailable(op, &root) {
        return Err(why);
    }
    if let Some(extra) = args.keys().find(|k| !op.args.iter().any(|a| &a.name == *k)) {
        return Err(trf("refused: {} takes no argument {}.", &[&id, extra]));
    }
    let mut given = BTreeMap::new();
    for a in &op.args {
        let v = args.get(&a.name).map(|v| v.trim()).unwrap_or("");
        if v.is_empty() {
            if a.required {
                return Err(trf("{} is required.", &[&a.label]));
            }
            continue;
        }
        check_arg(&root, a, v)?;
        given.insert(a.name.clone(), v.to_string());
    }
    let root_s = crate::paths::shown(&root);
    let mut argv = Vec::new();
    for group in &op.argv {
        let mut parts = Vec::new();
        let mut keep = true;
        for part in group {
            match placeholder(part) {
                Some("root") => parts.push(root_s.clone()),
                Some(name) => match given.get(name) {
                    Some(v) => parts.push(v.clone()),
                    None => keep = false,
                },
                None => parts.push(part.clone()),
            }
        }
        if keep {
            argv.extend(parts);
        }
    }
    Ok(Plan {
        id: op.id.clone(),
        title: op.title.clone(),
        kind: op.kind,
        args: given,
        argv,
        script: op.script.clone(),
        native: op.native.clone(),
        command: op.command.clone(),
        writes: op.writes.clone(),
        hashes: hash_writes(&root, &op.writes),
        confirm: op.confirm,
        phrase: if op.confirm == Confirm::Hard { format!("run {}", op.id) } else { String::new() },
        timeout: op.timeout,
        root,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    /// It never started: a changed repository, a busy one, a tampered bundle.
    Refused,
}

/// The progress of a run, posted by its job thread. Each event carries the whole tail of the
/// output so far, so the latest one is all a view needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub run: u64,
    pub id: String,
    pub title: String,
    pub state: RunState,
    pub lines: Vec<String>,
    /// Lines dropped from the front of `lines` by the output cap.
    pub dropped: usize,
    pub code: Option<i32>,
    pub elapsed_ms: u64,
    /// Why it was refused or failed to start, in a sentence.
    pub message: String,
}

/// Ends a run: set it, and the runner kills the whole process tree.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

static RUN: AtomicU64 = AtomicU64::new(1);
static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Held while an operation runs on a repository.
struct Busy(PathBuf);

impl Busy {
    fn take(root: &Path) -> Option<Busy> {
        let mut b = BUSY.lock().unwrap_or_else(|p| p.into_inner());
        if b.iter().any(|r| r == root) {
            return None;
        }
        b.push(root.to_path_buf());
        Some(Busy(root.to_path_buf()))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.lock().unwrap_or_else(|p| p.into_inner()).retain(|r| r != &self.0);
    }
}

/// Run a confirmed plan. `typed` is what the user typed for a hard confirmation. `sink` gets the
/// progress (at most ten events a second) and the final event, which is also returned and logged.
pub fn apply(plan: &Plan, typed: &str, cancel: &Cancel, mut sink: impl FnMut(&Event)) -> Event {
    let run = RUN.fetch_add(1, Ordering::Relaxed);
    let mut ev = Event {
        run,
        id: plan.id.clone(),
        title: plan.title.clone(),
        state: RunState::Running,
        lines: Vec::new(),
        dropped: 0,
        code: None,
        elapsed_ms: 0,
        message: String::new(),
    };
    let refuse = |mut ev: Event, msg: String| {
        ev.state = RunState::Refused;
        ev.message = msg;
        ev
    };
    let ev = 'run: {
        if plan.confirm == Confirm::Hard && typed != plan.phrase {
            break 'run refuse(ev, trf("refused: type {} to run this operation.", &[&plan.phrase]));
        }
        // The catalogue, not the plan, is the authority: a plan for an id it does not hold, or
        // that differs from what it would make now, does not run.
        match plan_again(plan) {
            Ok(()) => {}
            Err(e) => break 'run refuse(ev, e),
        }
        let Some(_busy) = Busy::take(&plan.root) else {
            break 'run refuse(ev, tr("Another operation is still running on this folder."));
        };
        match plan.kind {
            Kind::Handoff => refuse(ev, tr("A handoff runs nothing: run the command yourself.")),
            Kind::Native => {
                sink(&ev);
                let t = std::time::Instant::now();
                let r = native(plan);
                ev.elapsed_ms = t.elapsed().as_millis() as u64;
                match r {
                    Ok(line) => {
                        ev.lines.push(line);
                        ev.state = RunState::Succeeded;
                        ev.code = Some(0);
                    }
                    Err(e) => {
                        ev.lines.push(e);
                        ev.state = RunState::Failed;
                    }
                }
                ev
            }
            Kind::Script => {
                let dir = match bundle::ensure() {
                    Ok(d) => d,
                    Err(e) => break 'run refuse(ev, e),
                };
                if let Err(e) = bundle::verify(&dir) {
                    break 'run refuse(ev, e);
                }
                let Some(py) = python() else {
                    break 'run refuse(ev, tr("Python 3 was not found."));
                };
                let mut args: Vec<String> = py.prefix.clone();
                args.push(dir.join(&plan.script).to_string_lossy().into_owned());
                args.extend(plan.argv.iter().cloned());
                let spec = run::Spec { program: py.program.clone(), args, cwd: plan.root.clone(), timeout: plan.timeout };
                run::run(&spec, cancel, ev, &mut sink)
            }
        }
    };
    log::append(&plan.root, plan, &ev);
    sink(&ev);
    ev
}

/// The plan as the catalogue would make it now, compared with the one confirmed.
fn plan_again(p: &Plan) -> Result<(), String> {
    let now = plan(Catalog::embedded(), &p.root, &p.id, &p.args)?;
    if now.argv != p.argv || now.kind != p.kind || now.confirm != p.confirm || now.script != p.script {
        return Err(tr("refused: the plan no longer matches the operation. Make the plan again."));
    }
    if now.hashes != p.hashes {
        let changed: Vec<&str> = now
            .hashes
            .iter()
            .filter(|h| !p.hashes.contains(h))
            .map(|(f, _)| f.as_str())
            .chain(p.hashes.iter().filter(|h| !now.hashes.iter().any(|n| n.0 == h.0)).map(|(f, _)| f.as_str()))
            .collect();
        return Err(trf("refused: {} changed since the plan was made. Make the plan again.", &[&changed.join(", ")]));
    }
    Ok(())
}

fn native(plan: &Plan) -> Result<String, String> {
    match plan.native.as_str() {
        "graph-write" => crate::scan::scan_to_file(&plan.root, None)
            .map(|(n, m, path)| trf("{} nodes, {} edges written to {}", &[&n, &m, &path]))
            .map_err(|e| e.to_string()),
        other => Err(trf("no native operation {}", &[&other])),
    }
}

/// How to start Python 3: the program and the arguments before the script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Python {
    pub program: String,
    pub prefix: Vec<String>,
}

/// Python 3, found as `python3`, `python`, then `py -3` (ADR 0006), and asked to say it is 3.
/// Looked up once.
pub fn python() -> Option<&'static Python> {
    static P: OnceLock<Option<Python>> = OnceLock::new();
    P.get_or_init(|| {
        let candidates: [(&str, &[&str]); 3] = [("python3", &[]), ("python", &[]), ("py", &["-3"])];
        candidates.iter().find_map(|(prog, pre)| {
            let mut args: Vec<String> = pre.iter().map(|s| s.to_string()).collect();
            args.extend(["-c".to_string(), "import sys; print(sys.version_info[0])".to_string()]);
            let out = run::command(prog, &args, &std::env::temp_dir()).output().ok()?;
            (out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "3")
                .then(|| Python { program: prog.to_string(), prefix: pre.iter().map(|s| s.to_string()).collect() })
        })
    })
    .as_ref()
}

/// The gate's own proof that it refuses what it must (ADR 0006, point 10): an unknown id, an
/// argument that escapes the root, a value starting with `-` in a typed slot, and a tampered
/// bundled script. Returns what did NOT fire; empty is healthy. `root` is a repository with
/// `docs/tasks/master-plan.md`, and the data folder must be writable.
pub fn self_test(root: &Path) -> Vec<String> {
    let mut dead = Vec::new();
    let cat = Catalog::embedded();
    let args = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>();
    if plan(cat, root, "no-such-operation", &BTreeMap::new()).is_ok() {
        dead.append(&mut vec!["an unknown id was planned".into()]);
    }
    let path_arg = Arg { name: "p".into(), label: "Path".into(), ty: ArgType::Path, required: true };
    for bad in ["../outside", "..", "/etc/passwd", "C:/Windows", "a/../../b", "a\\..\\b"] {
        if check_arg(root, &path_arg, bad).is_ok() {
            dead.push(format!("the path {bad} that leaves the root was accepted"));
        }
    }
    // Every typed slot of the catalogue, each given a value that starts with `-`: the refusal must
    // be that one, not some other reason that happens to refuse it too.
    for op in &cat.operations {
        for a in op.args.iter().filter(|a| !matches!(a.ty, ArgType::Text(_))) {
            match check_arg(root, a, "--force") {
                Err(e) if e == trf("{}: a value that starts with - is refused.", &[&a.label]) => {}
                Err(e) => dead.push(format!("{}.{}: --force was refused for another reason: {e}", op.id, a.name)),
                Ok(()) => dead.push(format!("{}.{}: --force was accepted in a typed slot", op.id, a.name)),
            }
        }
    }
    if cat.operations.iter().all(|o| o.args.iter().all(|a| matches!(a.ty, ArgType::Text(_)))) {
        dead.push("the catalogue has no typed slot to try".into());
    }
    let _ = args;
    match bundle::ensure() {
        Ok(dir) => {
            let victim = dir.join(bundle::FILES[0].0);
            let kept = std::fs::read(&victim).unwrap_or_default();
            let _ = std::fs::write(&victim, b"print('tampered')\n");
            if bundle::verify(&dir).is_ok() {
                dead.push("a tampered bundled script was not refused".into());
            }
            let _ = std::fs::write(&victim, kept);
            if bundle::verify(&dir).is_err() {
                dead.push("the restored bundle does not verify".into());
            }
        }
        Err(e) => dead.push(format!("the bundle could not be written: {e}")),
    }
    dead
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_catalogue_parses() {
        let c = Catalog::parse(CATALOG).unwrap();
        assert!(c.operations.len() >= 10);
        assert!(c.get("board-check").is_some());
    }

    #[test]
    fn a_malformed_entry_is_refused() {
        let ok = r#"{"operations":[{"id":"x","kind":"script","script":"board-check.py","confirm":"none","argv":[["--target","{root}"]]}]}"#;
        assert!(Catalog::parse(ok).is_ok());
        for (from, to) in [
            ("board-check.py", "../evil.py"),
            ("{root}", "{nope}"),
            ("{root}", "x{root}"),
            (r#""confirm":"none""#, r#""confirm":"none","writes":["docs/a.md"]"#),
            (r#""confirm":"none""#, r#""confirm":"none","requires":["../x"]"#),
            ("script", "shell"),
        ] {
            assert!(Catalog::parse(&ok.replacen(from, to, 1)).is_err(), "{from} -> {to} was accepted");
        }
    }

    #[test]
    fn id_patterns() {
        assert!(id_matches("^TASK-[0-9]{1,6}$", "TASK-12"));
        for bad in ["TASK-", "TASK-1234567", "task-1", "TASK-1x", " TASK-1", "-TASK-1"] {
            assert!(!id_matches("^TASK-[0-9]{1,6}$", bad), "{bad}");
        }
        for good in ["TASK-048", "TASK-048b"] {
            assert!(id_matches("^TASK-[0-9]{1,6}[a-z]?$", good), "{good}");
        }
        for bad in ["TASK-b", "TASK-048bc", "TASK-048B", "TASK-1234567b"] {
            assert!(!id_matches("^TASK-[0-9]{1,6}[a-z]?$", bad), "{bad}");
        }
        assert!(!id_matches("TASK-.*", "TASK-1"));
    }
}
