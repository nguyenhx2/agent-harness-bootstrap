//! Adding a tool on the Tools page, bringing its files up to date and taking the last change back
//! (ADR 0013). The page of a change says what the tool will not get before it lists the files, asks,
//! and then says what came of each file. `tools::port` does the work on a job thread; the state here
//! only holds what it answered.

use super::{count, guards, limit_of, list, no_guards, part_name, sentence_of, text, warned_about};
use crate::i18n::{n_, tr, trf};
use crate::table::{self, Query, Row};
use crate::tools::port::{self, Action, Last, Outcome, Plan, PlanFile, RECORD};
use crate::view::assess::{Chip, chips};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

/// What a change is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// The files of these tools. `update`: they had some already. `pointers`: whether the short files
    /// in `.agents/skills/` are among them; None keeps what the harness recorded.
    Files { tools: Vec<String>, update: bool, pointers: Option<bool> },
    /// Take the last change back.
    Undo,
}

/// `u64`: the number of the change, so that a late answer is never taken for the one on screen.
pub enum Msg {
    Begin(u64, Ask),
    Planned(u64, Result<Arc<Plan>, String>),
    /// The user said yes, and the job has it.
    Confirmed(u64),
    Did(u64, Result<Outcome, String>),
    Table(table::Msg),
    /// Leave the page of the change. Not while files are being written.
    Leave,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Planning,
    /// It waits for an answer; nothing is written.
    Asking,
    Writing,
    Done,
    /// It stopped at a file; the ones before it are written.
    Partly,
    /// Nothing was written.
    Failed,
}

#[derive(Debug, Clone)]
pub struct Change {
    pub id: u64,
    pub ask: Ask,
    pub phase: Phase,
    pub plan: Option<Arc<Plan>>,
    /// For an undo: what it does.
    pub last: Option<Last>,
    pub outcome: Outcome,
    pub problem: String,
    pub table: Query,
}

/// What the page knows of the folder besides the report.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub python_missing: bool,
    /// The tools an earlier change wrote files for.
    pub recorded: Vec<String>,
    pub last: Option<Last>,
}

impl Known {
    /// `ask_python`: only when a button depends on it, because the first look starts a program.
    pub fn of(root: &Path, ask_python: bool) -> Known {
        Known { python_missing: ask_python && crate::ops::python().is_none(), recorded: port::recorded(root), last: port::last(root) }
    }
}

/// The button of the open tool.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    /// "Add Codex"; empty: there is nothing to do for it here.
    pub action: String,
    pub update: bool,
    pub enabled: bool,
    /// What the button does, or why it cannot.
    pub why: String,
}

/// What earlier changes left in the folder, above the table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Earlier {
    /// Empty: no change was made here.
    pub text: String,
    /// The last one stopped half way: nothing else is offered until it is undone.
    pub unfinished: bool,
    pub undo: bool,
    /// The recorded tools whose files are behind.
    pub behind: Vec<String>,
}

/// One block of sentences: what they are about, and each with the part or the file it is of.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Section {
    pub title: String,
    pub lines: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct ChangeView {
    pub id: u64,
    pub ask: Option<Ask>,
    pub phase: Phase,
    pub title: String,
    pub subtitle: String,
    /// How it went, or what is going on: "success", "caution", "critical" or "info".
    pub tone: String,
    pub said: String,
    pub said_text: String,
    /// What stops no call: said before anything else.
    pub cautions: Vec<(String, String)>,
    pub sections: Vec<Section>,
    pub table: table::View,
    pub chips: Vec<Chip>,
    /// What has to be typed first; empty: nothing.
    pub phrase: String,
    /// The choice about `.agents/skills/`; None: it does not matter for these tools.
    pub pointers: Option<bool>,
    /// The main button, and whether it does something.
    pub action: String,
    /// It deletes files and writes none, or an undo deletes some.
    pub deletes: bool,
    pub ready: bool,
    pub can_retry: bool,
    pub can_undo: bool,
    pub plan: Option<Arc<Plan>>,
}

impl Change {
    fn new(id: u64, ask: Ask) -> Change {
        Change {
            id,
            ask,
            phase: Phase::Planning,
            plan: None,
            last: None,
            outcome: Outcome::default(),
            problem: String::new(),
            table: Query::grouped(),
        }
    }

    fn fails(&mut self, why: String) {
        self.phase = Phase::Failed;
        self.problem = why;
    }
}

pub fn update(state: &mut Option<Change>, msg: Msg, root: &Path) {
    let writing = state.as_ref().is_some_and(|c| c.phase == Phase::Writing);
    let of = |state: &mut Option<Change>, id: u64, phase: Phase| state.take_if(|c| c.id == id && c.phase == phase);
    match msg {
        Msg::Begin(..) | Msg::Leave if writing => {}
        Msg::Begin(id, ask) => {
            let mut c = Change::new(id, ask);
            if c.ask == Ask::Undo {
                c.last = port::last(root);
                c.table = Query::default();
                match c.last {
                    Some(_) => c.phase = Phase::Asking,
                    None => c.fails(tr("There is no run to undo on this folder.")),
                }
            }
            *state = Some(c);
        }
        Msg::Leave => *state = None,
        Msg::Planned(id, answer) => {
            if let Some(mut c) = of(state, id, Phase::Planning) {
                match answer {
                    Ok(p) => {
                        c.plan = Some(p);
                        c.phase = Phase::Asking;
                    }
                    Err(why) => c.fails(why),
                }
                *state = Some(c);
            }
        }
        Msg::Confirmed(id) => {
            if let Some(c) = of(state, id, Phase::Asking) {
                *state = Some(Change { phase: Phase::Writing, ..c });
            }
        }
        Msg::Did(id, answer) => {
            if let Some(mut c) = of(state, id, Phase::Writing) {
                match answer {
                    Ok(o) => {
                        c.phase = if o.failed.is_some() { Phase::Partly } else { Phase::Done };
                        c.outcome = o;
                    }
                    Err(why) => c.fails(why),
                }
                *state = Some(c);
            }
        }
        Msg::Table(m) => {
            if let Some(c) = state {
                c.table.update(m);
            }
        }
    }
}

// ---------------------------------------------------------------------- the page itself

fn behind(tool: &Value) -> bool {
    let n = |key: &str| tool.get("counts").map_or(0, |c| super::number(c, key));
    let unverified = list(tool, "parts").iter().any(|p| text(p, "state") == "unverified");
    n("can_add") + n("stale") > 0 || unverified
}

pub fn offer(tool: &Value, known: &Known) -> Offer {
    let id = text(tool, "id");
    if !port::can_add().contains(&id) || !behind(tool) {
        return Offer::default();
    }
    let has = |state: &str| list(tool, "parts").iter().any(|p| text(p, "state") == state);
    let update = known.recorded.iter().any(|r| r == id) || ["generated", "stale", "edited", "unverified"].into_iter().any(has);
    let why = if known.last.as_ref().is_some_and(|l| l.unfinished) {
        tr("An earlier run stopped half way. Undo it first.")
    } else if known.python_missing {
        tr("Python 3 was not found. Adding a tool needs it; everything else works without.")
    } else {
        String::new()
    };
    let name = text(tool, "name");
    Offer {
        action: if update { trf("Update {}", &[&name]) } else { trf("Add {}", &[&name]) },
        update,
        enabled: why.is_empty(),
        why: if why.is_empty() { tr("First you see every file, and what does not carry over. Nothing is written until you confirm.") } else { why },
    }
}

/// "Codex, OpenCode", in the order of the report.
fn names(tools: &[Value], ids: &[String]) -> String {
    let of = tools.iter().filter(|t| ids.iter().any(|i| i == text(t, "id")));
    of.map(|t| text(t, "name").replace(' ', "\u{a0}")).collect::<Vec<_>>().join(", ")
}

pub fn earlier(tools: &[Value], known: &Known) -> Earlier {
    let behind = tools.iter().filter(|t| known.recorded.iter().any(|r| r == text(t, "id")) && behind(t)).map(|t| text(t, "id").to_string()).collect();
    match &known.last {
        Some(l) if l.unfinished => Earlier {
            text: trf("It was for {}. Undo puts every file back as it was; until then no other change can be made.", &[&names(tools, &l.tools)]),
            unfinished: true,
            undo: true,
            behind: Vec::new(),
        },
        last if !known.recorded.is_empty() || last.is_some() => Earlier {
            text: match known.recorded.is_empty() {
                true => tr("The last change can be undone."),
                false => trf("Added to this harness: {}", &[&names(tools, &known.recorded)]),
            },
            unfinished: false,
            undo: last.is_some(),
            behind: if known.python_missing { Vec::new() } else { behind },
        },
        _ => Earlier::default(),
    }
}

// ---------------------------------------------------------------------- one change

/// What a file will be, or what came of it, with its filter, its rank and its tone.
fn fate(f: &PlanFile, c: &Change) -> (String, &'static str, i64, &'static str) {
    let is = |p: &String| *p == f.path;
    let failed = c.outcome.failed.as_ref().is_some_and(|(p, _)| is(p));
    let done = c.outcome.done.iter().any(is);
    match (f.action, c.phase) {
        (Action::Conflict, _) => (tr("Yours, stays as it is"), "conflict", 1, "caution"),
        (Action::Keep, _) => (tr("Already up to date"), "keep", 5, "neutral"),
        (_, Phase::Partly) if failed && !done => (tr("Stopped here, not written"), "left", 0, "critical"),
        (_, Phase::Partly) if !done => (tr("Not reached, not written"), "left", 0, "caution"),
        (_, Phase::Failed) => (tr("Not written"), "left", 0, "critical"),
        (Action::Add, Phase::Done | Phase::Partly) => (tr("Added"), "add", 2, "success"),
        (Action::Update, Phase::Done | Phase::Partly) => (tr("Updated"), "update", 3, "success"),
        (Action::Remove, Phase::Done | Phase::Partly) => (tr("Deleted"), "remove", 4, "success"),
        (Action::Add, _) => (tr("Will be added"), "add", 2, "attention"),
        (Action::Update, _) => (tr("Will be updated"), "update", 3, "attention"),
        (Action::Remove, _) => (tr("Will be deleted: its source is gone"), "remove", 4, "caution"),
    }
}

fn plan_rows(p: &Plan, c: &Change) -> Vec<Row> {
    let row = |f: &PlanFile| {
        let (what, filter, rank, tone) = fate(f, c);
        Row {
            key: f.path.clone(),
            cells: vec![f.path.clone(), what, f.from.clone().unwrap_or_default()],
            ranked: Some(1),
            rank,
            filter: filter.into(),
            group: if f.part == "record" { tr("The list of these files") } else { part_name(&f.part) },
            tone: tone.into(),
            ..Row::default()
        }
    };
    p.files.iter().map(row).collect()
}

fn undo_rows(l: &Last, c: &Change) -> Vec<Row> {
    let over = matches!(c.phase, Phase::Done | Phase::Partly);
    let row = |path: &String, (will, was, filter, rank): (String, String, &str, i64)| {
        let done = c.outcome.done.contains(path);
        let (what, tone) = match () {
            // Changed while the page was open: it stays too.
            _ if filter == "kept" || c.outcome.kept.contains(path) => (tr("Changed since, stays as it is"), "caution"),
            _ if c.phase == Phase::Failed || over && !done => (tr("Not put back"), "critical"),
            _ if over => (was, "success"),
            _ => (will, "attention"),
        };
        Row { key: path.clone(), cells: vec![path.clone(), what, String::new()], ranked: Some(1), rank, filter: filter.into(), tone: tone.into(), ..Row::default() }
    };
    let back = |p| row(p, (tr("Gets its earlier content back"), tr("Has its earlier content back"), "restore", 1));
    let gone = |p| row(p, (tr("Will be deleted: the change added it"), tr("Deleted"), "remove", 2));
    let kept = |p| row(p, (String::new(), String::new(), "kept", 0));
    l.keep.iter().map(kept).chain(l.restore.iter().map(back)).chain(l.remove.iter().map(gone)).collect()
}

/// "refused: x changed" is how the program says it; the page starts a sentence.
fn plainly(why: &str) -> String {
    let said = ["refused: ", "拒否: "].iter().find_map(|p| why.strip_prefix(p)).unwrap_or(why);
    let mut c = said.chars();
    c.next().map(|first| first.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// What the planned tools do not get, what is left out, and what is left to do on each computer.
fn sections(tools: &[&Value], p: &Plan) -> Vec<Section> {
    let several = tools.len() > 1;
    let mut out = Vec::new();
    for t in tools {
        let parts = list(t, "parts").iter().filter(|p| text(p, "state") != "absent");
        let lines = parts.map(|p| (part_name(text(p, "part")), limit_of(p))).filter(|(_, l)| !l.is_empty()).collect();
        out.push(Section { title: trf("What {} does not get, or gets differently", &[&text(t, "name")]), lines });
    }
    let name = |id: &str| tools.iter().find(|t| text(t, "id") == id).map_or(id, |t| text(t, "name")).to_string();
    let left = |l: &port::LeftOut| {
        let of = if several { format!("{} \u{b7} {}", name(&l.tool), l.from) } else { l.from.clone() };
        (of, sentence_of(&l.reason))
    };
    out.push(Section { title: tr("Left out"), lines: p.left_out.iter().map(left).collect() });
    let mut know: Vec<(String, String)> = p.warnings.iter().map(|(id, path, detail)| (warned_about(path, detail), sentence_of(id))).collect();
    if !p.note.is_empty() {
        know.push((RECORD.into(), p.note.clone()));
    }
    out.push(Section { title: tr("Good to know"), lines: know });
    let machine = tools.iter().flat_map(|t| list(t, "machine")).map(|m| (String::new(), super::sentence(m))).collect();
    out.push(Section { title: tr("Left to do on each computer"), lines: machine });
    out.retain(|s| !s.lines.is_empty());
    out
}

/// Which of these tools will have nothing that stops a call when the plan is carried out.
fn cautions(report: &Value, tools: &[&Value], p: &Plan) -> Vec<(String, String)> {
    let none = report.pointer("/harness/guards/count").and_then(Value::as_u64) == Some(0);
    if none {
        let n = no_guards();
        return vec![(n.title, n.text)];
    }
    let mut out = Vec::new();
    for t in tools {
        let paths: Vec<&str> = list(t, "parts").iter().filter(|x| text(x, "part") == "guards").flat_map(|g| list(g, "evidence")).map(|e| text(e, "path")).collect();
        let writes = p.files.iter().any(|f| f.part == "guards" && f.action != Action::Conflict && (tools.len() == 1 || paths.contains(&f.path.as_str())));
        let yours = p.files.iter().any(|f| f.part == "guards" && f.action == Action::Conflict);
        if !writes && !yours {
            out.push((trf("Nothing blocks a call of {}", &[&text(t, "name")]), guards(t).1.text));
        }
    }
    let yours: Vec<&str> = p.files.iter().filter(|f| f.action == Action::Conflict).map(|f| f.path.as_str()).collect();
    if !yours.is_empty() {
        let guard = p.files.iter().any(|f| f.part == "guards" && f.action == Action::Conflict);
        let said = tr("A file that this app did not write, or that was changed since, is never replaced. The tool reads what it says, not what the harness says.");
        let guard = if guard { format!(" {}", tr("A file of the guards is among them: whether it stops anything is not known.")) } else { String::new() };
        out.push((count(yours.len(), n_("1 file is yours and stays as it is"), n_("{} files are yours and stay as they are")), format!("{said}{guard}")));
    }
    out
}

fn result(c: &Change) -> (&'static str, String, String) {
    let undo = c.ask == Ask::Undo;
    // The list of the files is not one of them.
    let done = c.outcome.done.iter().filter(|p| *p != RECORD).count();
    let stopped = |rest: String| c.outcome.failed.as_ref().map_or(String::new(), |(path, why)| format!("{} {rest}", trf("At {0}: {1}", &[path, &plainly(why)])));
    match c.phase {
        Phase::Planning => ("info", tr("Looking at what would be written..."), String::new()),
        Phase::Asking => ("info", String::new(), String::new()),
        Phase::Writing if undo => ("info", tr("Putting the files back..."), tr("Leave the app open until it is done.")),
        Phase::Writing => ("info", tr("Writing the files..."), tr("Leave the app open until it is done.")),
        Phase::Done if undo && !c.outcome.kept.is_empty() => (
            "caution",
            count(c.outcome.kept.len(), n_("Undone, except for 1 file"), n_("Undone, except for {} files")),
            trf("Changed since, so left as it is: {}", &[&c.outcome.kept.join(", ")]),
        ),
        Phase::Done if undo => ("success", tr("Undone"), count(done, n_("1 file is as it was before the change."), n_("{} files are as they were before the change."))),
        Phase::Done => ("success", tr("Done"), count(done, n_("1 file was written. Undo puts it back as it was."), n_("{} files were written. Undo puts them back as they were."))),
        Phase::Partly if undo => ("critical", tr("Stopped half way"), stopped(tr("The files before it are back. Try again for the rest."))),
        Phase::Partly => ("critical", tr("Stopped half way"), stopped(tr("The files before it are written. Undo puts them back; until then no other change can be made."))),
        Phase::Failed => ("critical", tr("Nothing was written"), plainly(&c.problem)),
    }
}

pub fn view(report: &Value, c: &Change) -> ChangeView {
    let all = list(report, "tools");
    let ids: &[String] = match &c.ask {
        Ask::Files { tools, .. } => tools,
        Ask::Undo => c.last.as_ref().map_or(&[], |l| &l.tools),
    };
    let tools: Vec<&Value> = all.iter().filter(|t| ids.iter().any(|i| i == text(t, "id"))).collect();
    let who = names(all, ids);
    let (tone, said, said_text) = result(c);
    let mut v = ChangeView {
        id: c.id,
        ask: Some(c.ask.clone()),
        phase: c.phase,
        title: match &c.ask {
            Ask::Files { update: true, .. } => trf("Update {}", &[&who]),
            Ask::Files { .. } => trf("Add {}", &[&who]),
            Ask::Undo => tr("Undo the last change"),
        },
        tone: tone.into(),
        said,
        said_text,
        can_retry: c.phase == Phase::Failed || c.phase == Phase::Partly && c.ask == Ask::Undo,
        can_undo: c.ask != Ask::Undo && matches!(c.phase, Phase::Done | Phase::Partly),
        plan: c.plan.clone(),
        ..ChangeView::default()
    };
    let asking = c.phase == Phase::Asking;
    let rows = if let Some(p) = &c.plan {
        let (add, update, remove) = (p.count(Action::Add), p.count(Action::Update), p.count(Action::Remove));
        let n = add + update + remove;
        if c.phase != Phase::Failed {
            v.sections = sections(&tools, p);
            v.cautions = cautions(report, &tools, p);
        }
        // Codex and Antigravity read skills and commands there; the others have a place of their own.
        let reads = p.tools.iter().any(|t| t == "codex" || t == "antigravity");
        let pointers = p.files.iter().any(|f| f.path.starts_with(".agents/skills/"));
        v.pointers = (asking && reads && (pointers || !p.pointers)).then_some(p.pointers);
        v.ready = asking && !p.is_empty();
        v.deletes = n > 0 && remove == n;
        v.action = match n {
            0 => tr("Nothing to write"),
            _ if remove == n => count(n, n_("Delete 1 file"), n_("Delete {} files")),
            _ if remove > 0 => count(n, n_("Change 1 file"), n_("Change {} files")),
            _ => count(n, n_("Write 1 file"), n_("Write {} files")),
        };
        if asking {
            v.phrase = if p.is_empty() { String::new() } else { p.phrase.clone() };
            v.subtitle = match n {
                0 => tr("Every file this app can write is as it should be."),
                _ => trf("To add: {0}. To update: {1}. To delete: {2}. The list of these files, {3}, is written too.", &[&add, &update, &remove, &RECORD]),
            };
            if !v.phrase.is_empty() {
                v.subtitle = format!("{} {}", v.subtitle, trf("To go on, type \"{}\" in the field above the files.", &[&v.phrase.replace(' ', "\u{a0}")]));
            }
        }
        plan_rows(p, c)
    } else if let Some(l) = &c.last {
        let n = l.restore.iter().chain(&l.remove).filter(|p| *p != RECORD).count();
        v.ready = asking;
        v.deletes = l.remove.iter().any(|p| p != RECORD);
        v.action = if n == 0 { tr("Undo") } else { count(n, n_("Put 1 file back"), n_("Put {} files back")) };
        if asking {
            v.subtitle = if who.is_empty() { String::new() } else { trf("The change was for {}.", &[&who]) };
            if !l.keep.is_empty() {
                let title = count(l.keep.len(), n_("1 file stays as it is"), n_("{} files stay as they are"));
                v.cautions.push((title, trf("Changed after this app wrote it: {}", &[&l.keep.join(", ")])));
            }
        }
        undo_rows(l, c)
    } else {
        Vec::new()
    };
    let words = [
        ("left", tr("Not written")),
        ("conflict", tr("Yours")),
        ("kept", tr("Changed since")),
        ("add", tr("To add")),
        ("update", tr("To update")),
        ("restore", tr("To put back")),
        ("remove", tr("To delete")),
        ("keep", tr("Up to date")),
    ];
    let over = matches!(c.phase, Phase::Done | Phase::Partly);
    let words = words.map(|(k, w)| match k {
        "add" if over => (k, tr("Added")),
        "update" if over => (k, tr("Updated")),
        "restore" if over => (k, tr("Put back")),
        "remove" if over => (k, tr("Deleted")),
        _ => (k, w),
    });
    v.chips = chips(&rows, &c.table.filter, tr("All files"), &words);
    v.table = table::view(&rows, &c.table, table::PAGE_SIZE);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::PageView;
    use crate::view::tools::{Page, State, fixture, with_changes};

    fn preset(name: &str) -> crate::view::tools::View {
        Page::presets().iter().find(|p| p.0 == name).unwrap_or_else(|| panic!("no {name}")).1()
    }

    fn change(name: &str) -> ChangeView {
        preset(name).change.unwrap()
    }

    fn cell(v: &ChangeView, path: &str) -> String {
        let l = v.table.lines.iter().find(|l| l.key == path);
        l.unwrap_or_else(|| panic!("no {path}")).cells[1].clone()
    }

    #[test]
    fn what_the_tool_does_not_get_is_said_before_the_question() {
        let v = change("add-codex");
        assert_eq!((v.phase, v.ready, v.phrase.as_str()), (Phase::Asking, true, "write hooks"));
        assert_eq!(v.sections.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["What Codex does not get, or gets differently", "Left out", "Left to do on each computer"]);
        // Every limit of the report is there.
        let report = fixture();
        let codex = &list(&report, "tools")[1];
        assert_eq!(v.sections[0].lines.len(), super::super::limits(codex));
        assert!(v.sections[1].lines[0].1.contains("a skill has the same name"));
        assert_eq!(v.cautions.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["1 file is yours and stays as it is"]);
        assert_eq!(cell(&v, ".codex/agents/review.toml"), "Yours, stays as it is");
        assert_eq!(v.action, "Change 4 files");

        let v = change("add-opencode");
        assert_eq!(v.cautions[0].0, "Nothing blocks a call of OpenCode");
        assert!(!v.cautions[0].1.is_empty() && v.phrase.is_empty() && v.pointers.is_none());
    }

    #[test]
    fn afterwards_each_file_says_what_came_of_it() {
        let v = change("add-done");
        assert_eq!((v.tone.as_str(), v.can_undo, v.can_retry), ("success", true, false));
        assert!(v.said_text.starts_with("4 files were written"), "{}", v.said_text);
        assert_eq!(cell(&v, ".codex/agents/dev.toml"), "Added");
        assert_eq!(cell(&v, ".codex/agents/review.toml"), "Yours, stays as it is");
        let v = change("add-partly");
        assert_eq!((v.tone.as_str(), v.can_undo), ("critical", true));
        assert_eq!(cell(&v, ".agents/skills/notes/SKILL.md"), "Stopped here, not written");
        assert_eq!(cell(&v, ".codex/hooks.json"), "Not reached, not written");
        assert_eq!(cell(&v, ".codex/agents/dev.toml"), "Added");
        let v = change("add-failed");
        assert_eq!((v.said.as_str(), v.can_retry, v.can_undo), ("Nothing was written", true, false));
        assert_eq!(v.said_text, ".codex/agents/dev.toml changed since the plan was made. Make the plan again.");
        assert!(v.table.lines.iter().filter(|l| !l.group).all(|l| !l.cells[1].starts_with("Will") && !l.cells[1].starts_with("Added")));
    }

    #[test]
    fn undo_names_what_it_keeps_before_and_after() {
        for (name, tone) in [("undo-asked", "info"), ("undo-done", "caution")] {
            let v = change(name);
            assert_eq!(v.tone, tone);
            assert_eq!(cell(&v, ".agents/skills/notes/SKILL.md"), "Changed since, stays as it is");
            let said = format!("{:?}{}", v.cautions, v.said_text);
            assert!(said.contains(".agents/skills/notes/SKILL.md"), "{name}: {said}");
        }
    }

    #[test]
    fn a_button_says_what_is_missing_and_a_stopped_change_comes_first() {
        let offer = |id: &str, known: &Known| with_changes(&fixture(), &State { open: id.into(), ..State::default() }, known).detail.unwrap().offer;
        let fine = Known::default();
        let o = offer("codex", &fine);
        assert_eq!((o.action.as_str(), o.enabled, o.update), ("Update Codex", true, true));
        assert_eq!(offer("opencode", &fine).action, "Add OpenCode");
        // Tools this app writes nothing for have no button at all.
        for id in ["claude-code", "copilot", "devin", "gemini-cli"] {
            assert_eq!(offer(id, &fine), Offer::default(), "{id}");
        }
        let o = offer("codex", &Known { python_missing: true, ..Known::default() });
        assert!(!o.enabled && o.why.contains("Python 3 was not found"));
        let v = preset("add-unfinished");
        assert!(v.earlier.unfinished && v.earlier.undo && v.earlier.behind.is_empty());
        let last = Last { tools: vec![], unfinished: true, restore: vec![], remove: vec![], keep: vec![] };
        let o = offer("codex", &Known { last: Some(last), ..Known::default() });
        assert!(!o.enabled && o.why.contains("Undo it first"));
    }

    /// Only the answer that is waited for changes the page, and nothing is left while files are
    /// written.
    #[test]
    fn a_late_answer_and_a_way_out_while_writing_do_nothing() {
        let sb = crate::testkit::Sandbox::new();
        let files = || Ask::Files { tools: vec!["codex".into()], update: false, pointers: None };
        let mut c = None;
        let mut go = |m| {
            update(&mut c, m, &sb.dir);
            c.as_ref().map(|c| (c.id, c.phase))
        };
        let plan = change("add-codex").plan.unwrap();
        go(Msg::Begin(1, files()));
        go(Msg::Leave);
        assert_eq!(go(Msg::Planned(1, Ok(plan.clone()))), None, "a plan nobody waits for opened its page");
        go(Msg::Begin(2, files()));
        assert_eq!(go(Msg::Planned(1, Err("late".into()))), Some((2, Phase::Planning)));
        assert_eq!(go(Msg::Confirmed(2)), Some((2, Phase::Planning)), "confirmed before there was a plan");
        go(Msg::Planned(2, Ok(plan)));
        assert_eq!(go(Msg::Confirmed(2)), Some((2, Phase::Writing)));
        assert_eq!(go(Msg::Leave), Some((2, Phase::Writing)));
        assert_eq!(go(Msg::Begin(3, Ask::Undo)), Some((2, Phase::Writing)));
        assert_eq!(go(Msg::Did(2, Ok(Outcome::default()))), Some((2, Phase::Done)));
        assert_eq!(go(Msg::Begin(3, Ask::Undo)), Some((3, Phase::Failed)), "there is nothing to undo here");
    }
}
