//! The Tools page (ADR 0013): what of this harness each AI tool gets, from `Snapshot.tools`, the
//! same report as `harness-view tools`, and the change that adds a tool or takes it back (`add`).
//!
//! "Set up" says that what the harness has reaches the tool, not that the harness has all it
//! should. So the page says first what the harness has, and a folder or a tool without guards is
//! said wherever its state is.

pub mod add;

use super::assess::{Chip, chips};
use super::{Env, PageView, Placeholder};
use crate::i18n::{current, tr, trf};
use crate::snapshot::Snapshot;
use crate::table::{self, Query, Row};
use crate::tools::table::table as tools_table;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;

pub enum Msg {
    Table(table::Msg),
    /// Show this tool in the detail; "" closes it.
    Open(String),
    /// Every file of this part, or one line per folder again.
    Files(String),
    /// A vendor's page: a web address opens in the browser.
    OpenLink(String),
    /// Adding a tool, refreshing it, or undoing that.
    Add(add::Msg),
}

#[derive(Debug, Default)]
pub struct State {
    pub query: Query,
    /// The id of the tool in the detail, or "".
    pub open: String,
    /// The parts of the open tool that list every file.
    pub unfolded: BTreeSet<String>,
    /// The change on screen in place of the table, if any.
    pub change: Option<add::Change>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    Empty,
    Normal,
    Error,
}

/// A file, or the files of one folder that are in one state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct File {
    /// In the folder, `/` between the names; a folder ends with one.
    pub path: String,
    /// "23 files", "differs from its source", or empty.
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub state: String,
    /// "success", "caution" or "neutral".
    pub tone: String,
    pub files: Vec<File>,
    /// The files behind a list by folder; 0: every file is in `files`.
    pub more: usize,
    pub unfolded: bool,
    pub warnings: Vec<String>,
    /// What the tool does not take over; empty for nothing.
    pub limit: String,
    pub condition: String,
    /// The vendor's page, and when it was read.
    pub url: String,
    pub read: String,
}

/// What to know first about the guards of a tool: empty `title` when they are in place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notice {
    pub title: String,
    pub text: String,
    /// No guard runs at all, whatever the rest of the tool looks like.
    pub none_runs: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub id: String,
    pub name: String,
    pub state: String,
    pub tone: String,
    /// Why, the most important first.
    pub reasons: Vec<String>,
    pub guards: Notice,
    pub facts: Vec<(String, String)>,
    pub parts: Vec<Part>,
    /// What each computer has to have or do. The folder does not show whether it is done.
    pub machine: Vec<String>,
    pub docs: String,
    pub docs_read: String,
    /// What this app can do for it.
    pub offer: add::Offer,
}

#[derive(Debug, Clone, Default)]
pub struct View {
    pub status: Status,
    pub message: String,
    /// "Instructions 2 · Rules 23", and the parts it does not have.
    pub has: String,
    pub lacks: String,
    pub no_guards: Notice,
    pub table: table::View,
    pub chips: Vec<Chip>,
    pub detail: Option<Detail>,
    pub diagnostics: Vec<String>,
    /// What earlier changes left here.
    pub earlier: add::Earlier,
    pub change: Option<add::ChangeView>,
    /// The folder this is of, for the job that a button starts.
    pub root: PathBuf,
}

pub struct Page;

/// More files than this are one line per folder.
const FILES_SHOWN: usize = 4;

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn number(v: &Value, key: &str) -> usize {
    v.get(key).and_then(Value::as_u64).unwrap_or(0) as usize
}

/// A sentence of the tools table in the UI language. The table is also what the command line
/// prints, and speaks of a repository and of the porter; the window says folder and copied.
fn sentence(v: &Value) -> String {
    let ja = current() == "ja";
    let said = own_words(text(v, "id")).unwrap_or_else(|| {
        let theirs = text(v, "text_ja");
        if ja && !theirs.is_empty() { theirs.into() } else { text(v, "text").into() }
    });
    // Plain text: a code span is quoted.
    super::text::code_quoted(&said, ja)
}

/// The sentences of the table that the window says in words of its own. Each stands for a text of
/// the table, whose hash the tests keep: a new text there is a reason to read these again.
fn own_words(id: &str) -> Option<String> {
    Some(match id {
        "commands-antigravity" => tr("Antigravity replaced its workflows with skills, so a command is copied for it as a skill that points at the command in .claude/commands/."),
        "commands-codex" => tr("Codex calls its custom prompts deprecated and points to skills, so a command is copied for it as a skill. It is called by its skill name, not with a slash."),
        "commands-opencode" => tr("A command is copied for it as a file that points at the command in .claude/commands/. A shell command that Claude Code runs before the prompt is left to the model."),
        "guards-antigravity" => tr("The guards copied for this tool check shell commands, file reads and file edits. Antigravity goes on with a call when a hook fails, so the copied hook refuses the call itself when a guard cannot run. Only a hook that Antigravity ends for running too long lets the call through. The other hooks are not carried over."),
        "guards-codex" => tr("The guards copied for this tool are those that read a shell command, and three that read a file edit: a patch that changes an accepted decision record or a guard is refused, and so is one that names a .env file, even if it only mentions it. The other hooks are not carried over."),
        "guards-cursor" => tr("The guards copied for this tool run before a shell command and a file read. An edit is checked only after it happened. The guard for starting agents is not carried over. While Cursor also imports the hooks of .claude/settings.json, which is its default, both sets run and a call is checked twice."),
        "seats-antigravity" => tr("An agent is copied for this tool as a file that points at the agent in .claude/agents/. The model, the tool list and the turn limit are not carried over: tools have other names in Antigravity, and its page names no turn limit."),
        "seats-codex" => tr("An agent is copied for this tool as a file that points at the agent in .claude/agents/. The model, the tool list and the turn limit are not carried over: Codex does not take the harness's model names, and its page names no tool list and no turn limit."),
        "seats-cursor" => tr("Cursor reads .claude/agents/ itself. The fields its page lists include a model and `readonly`, but no tool list and no turn limit, so whether an agent's tool list and turn limit hold here is not known."),
        "seats-opencode" => tr("An agent is copied for this tool as a file that points at the agent in .claude/agents/. An agent without a tool for editing, for the shell, for other agents or for the web is denied it in OpenCode, and its turn limit becomes a step limit. The model and tool patterns such as Bash(git *) are not carried over."),
        "skills-pointer" => tr("A skill is copied for this tool as a short file that points at the skill in .claude/skills/. Fields of the skill other than its name and description are not carried over. Cursor, OpenCode, Copilot and Gemini CLI read .agents/skills/ too, so they may list a skill twice or list the copy."),
        "antigravity-python" => tr("The guards copied for Antigravity need Python 3 on PATH. Without it they refuse every shell command, file read and file edit."),
        "codex-git" => tr("The guards copied for Codex start through git, which has to be on PATH."),
        "rule-not-copied" => tr("Only the rules directly in .claude/rules/ are copied, so this one has no copy."),
        "cursor-python" => tr("The guards copied for Cursor start through python3, which has to be on PATH."),
        "deny-antigravity" => tr("The page read puts permission lists in each user's settings and names no file in the folder, so the deny list is not carried over."),
        "deny-not-stated" => tr("The pages read name no deny list in the folder for this tool. The deny list in .claude/settings.json is not carried over."),
        "cursor-import" => tr("True only while Cursor's setting \"Include Third-Party Plugins, Skills, and Other Configs\" is on. It is on by default and is not in the folder."),
        _ => return None,
    })
}

pub fn part_name(id: &str) -> String {
    match id {
        "contract" => tr("Instructions"),
        "rules" => tr("Rules"),
        "seats" => tr("Agents"),
        "skills" => tr("Skills"),
        "commands" => tr("Commands"),
        "guards" => tr("Guards"),
        "permissions" => tr("Deny list"),
        other => other.into(),
    }
}

fn state_name(id: &str) -> String {
    match id {
        "full" => tr("Set up"),
        "partial" => tr("Partly set up"),
        _ => tr("Not set up"),
    }
}

fn state_tone(id: &str) -> &'static str {
    match id {
        "full" => "success",
        "partial" => "caution",
        _ => "neutral",
    }
}

/// How a part reaches the tool, in words, and the colour that goes with them.
fn part_state(p: &Value) -> (String, &'static str) {
    let warned = !list(p, "warnings").is_empty();
    match text(p, "state") {
        "native" => (tr("Read as it is"), if warned { "caution" } else { "success" }),
        "generated" => (tr("Copied for this tool, up to date"), if warned { "caution" } else { "success" }),
        "absent" => (tr("Not in this harness"), "neutral"),
        "native_if" => (tr("Read under a condition"), "caution"),
        "stale" => (tr("Differs from its source"), "caution"),
        "edited" => (tr("Changed after it was copied"), "caution"),
        "unverified" => (tr("Copied, not known to be current"), "caution"),
        "own" => (tr("Files of its own, not checked"), "neutral"),
        "missing" => (tr("Files are missing"), "caution"),
        "not_set" => (tr("Nothing there"), "caution"),
        _ => (tr("No place for it is documented"), "caution"),
    }
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { tr(one) } else { trf(many, &[&n]) }
}

fn reason(r: &Value) -> String {
    use crate::i18n::n_;
    let n = number(r, "count");
    match text(r, "id") {
        "no-contract" => tr("It reads no instruction file of this folder"),
        "no-guard" => tr("Nothing in this folder stops a call"),
        "edited" => count(n, n_("1 file was changed after it was copied for it"), n_("{} files were changed after they were copied for it")),
        "stale" => count(n, n_("1 copy differs from its source"), n_("{} copies differ from their source")),
        "can-add" => count(n, n_("1 file it needs is not there"), n_("{} files it needs are not there")),
        "unverified" => count(n, n_("1 file copied for it is not known to be current"), n_("{} files copied for it are not known to be current")),
        "own-guards" => tr("It has hook files of its own, which are not checked here"),
        "guards-if" => tr("The guards run only under a condition"),
        "warnings" => count(n, n_("1 warning"), n_("{} warnings")),
        "own-files" => count(n, n_("1 part has files of its own, which are not checked here"), n_("{} parts have files of their own, which are not checked here")),
        "not-set" => count(n, n_("1 part has nothing in the place this tool reads"), n_("{} parts have nothing in the place this tool reads")),
        "native-if" => count(n, n_("1 part is read only under a condition"), n_("{} parts are read only under a condition")),
        _ => sentence(r),
    }
}

/// The guards of one tool: the word for the table, and what is wrong with them.
fn guards(tool: &Value) -> (String, Notice) {
    let none = Value::Null;
    let g = list(tool, "parts").iter().find(|p| text(p, "part") == "guards").unwrap_or(&none);
    let warning = |id: &str| list(g, "warnings").iter().find(|w| text(w, "id") == id);
    let limit = limit_of(g);
    let notice = |title: String, text: String| Notice { title, text, none_runs: false };
    let none_runs = |title: String, text: String| Notice { title, text, none_runs: true };
    match text(g, "state") {
        "absent" => return (tr("None"), no_guards()),
        // What the copies would do is no comfort where there are none; it stays with the part.
        "missing" => return (tr("None"), none_runs(tr("Nothing in this folder stops a call of this tool"), tr("The files that run the guards of the harness for it are not there."))),
        "not_set" | "unsupported" => return (tr("None"), none_runs(tr("Nothing in this folder stops a call of this tool"), limit)),
        "own" => return (tr("Its own, not checked"), notice(tr("The guards of this tool are files of its own"), tr("They are not checked here, so nothing says that they stop what the harness stops."))),
        _ => {}
    }
    for (id, word, title) in [
        ("hooks-off", tr("Switched off"), tr("The guards are switched off")),
        ("unreadable", tr("Cannot be read"), tr("The file that registers the guards cannot be read")),
        ("guard-file-missing", tr("A script is missing"), tr("A guard is registered, but its script is not there")),
    ] {
        if let Some(w) = warning(id) {
            return (word, none_runs(title, warned(w)));
        }
    }
    match text(g, "state") {
        "native_if" => (tr("On a condition"), notice(tr("The guards run only under a condition"), g.get("condition").map(sentence).unwrap_or_default())),
        "stale" => (tr("Differ from their source"), notice(tr("The guards of this tool differ from those of the harness"), limit)),
        "edited" => (tr("Changed"), notice(tr("The guards of this tool were changed after they were copied"), limit)),
        "unverified" => (tr("Not verified"), notice(tr("The guards of this tool are not known to be current"), limit)),
        _ => (tr("Registered"), Notice::default()),
    }
}

/// A sentence of the table's `warnings`, by its id.
fn sentence_of(id: &str) -> String {
    let t = tools_table().warnings.get(id);
    t.map_or_else(|| id.into(), |t| sentence(&serde_json::json!({ "id": id, "text": t.en, "text_ja": t.ja })))
}

/// What the tool does not take over of this part, or "".
fn limit_of(part: &Value) -> String {
    part.get("loss").map(sentence).unwrap_or_default()
}

fn no_guards() -> Notice {
    Notice {
        title: tr("This harness has no guards"),
        text: tr("No guard of the harness stops a call, whichever tool you use. Hook files of a tool's own are not checked here."),
        none_runs: true,
    }
}

/// A warning with the file it is about, and the size or the guard.
fn warned(w: &Value) -> String {
    trf("{0}: {1}", &[&warned_about(text(w, "path"), text(w, "detail")), &sentence(w)])
}

fn warned_about(path: &str, detail: &str) -> String {
    [path, detail].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

/// Why the tool is in its state, the most important first; never empty.
fn reasons(tool: &Value) -> Vec<String> {
    let g = guards(tool).1;
    let all = list(tool, "reasons");
    let of_guards = |r: &&Value| matches!(text(r, "id"), "no-guard" | "own-guards" | "guards-if");
    // The first line is all a table shows: it does not leave out that nothing stops a call.
    let add = g.none_runs && !all.first().is_some_and(|r| of_guards(&r));
    let mut out: Vec<String> = all.iter().filter(|r| !add || !of_guards(r)).map(reason).collect();
    if text(tool, "state") == "full" {
        let parts: Vec<&Value> = list(tool, "parts").iter().filter(|p| text(p, "state") != "absent").collect();
        let reach: Vec<&&Value> = parts.iter().filter(|p| matches!(text(p, "state"), "native" | "generated")).collect();
        out.push(match (reach.len(), parts.len()) {
            (1, 1) => trf("The one part this harness has reaches it: {}", &[&part_name(text(reach[0], "part")).to_lowercase()]),
            (n, all) if n == all => trf("All {} parts of this harness reach it", &[&all]),
            (n, all) => trf("{0} of {1} parts of this harness reach it, and it has no documented place for the rest", &[&n, &all]),
        });
    }
    if add {
        match out.first_mut() {
            // "1 warning" says less than what the warning is about.
            Some(first) if all.first().is_none_or(|r| text(r, "id") != "warnings") => *first = trf("{0}. {1}", &[first, &g.title]),
            _ => out.insert(0, g.title),
        }
    }
    out
}

fn files(p: &Value, every: bool) -> (Vec<File>, usize) {
    let all = list(p, "evidence");
    let note = |e: &Value| match text(e, "state") {
        "stale" => tr("differs from its source"),
        "orphan" => tr("its source is gone"),
        "edited" => tr("changed after it was copied"),
        "unverified" => tr("not known to be current"),
        "missing" => tr("not there"),
        _ => String::new(),
    };
    if every || all.len() <= FILES_SHOWN {
        let line = |e: &Value| {
            let from = text(e, "from");
            let said = note(e);
            let note = match (said.is_empty(), from.is_empty()) {
                (_, true) => said,
                (true, _) => trf("copy of {}", &[&from]),
                _ => trf("{0}, source: {1}", &[&said, &from]),
            };
            File { path: text(e, "path").into(), note }
        };
        return (all.iter().map(line).collect(), if all.len() > FILES_SHOWN { all.len() } else { 0 });
    }
    let mut groups: Vec<(String, String, Vec<&str>)> = Vec::new();
    for e in all {
        let path = text(e, "path");
        // A skill is a folder of its own: it is listed under the folder of the skills.
        let folder = path.strip_suffix("/SKILL.md").unwrap_or(path).rsplit_once('/').map_or("", |(d, _)| d);
        let note = note(e);
        match groups.iter_mut().find(|g| g.0 == folder && g.1 == note) {
            Some(g) => g.2.push(path),
            None => groups.push((folder.into(), note, vec![path])),
        }
    }
    let line = |(folder, note, paths): (String, String, Vec<&str>)| match paths[..] {
        [one] => File { path: one.into(), note },
        _ => {
            let n = trf("{} files", &[&paths.len()]);
            File { path: format!("{folder}/"), note: if note.is_empty() { n } else { trf("{0}, {1}", &[&n, &note]) } }
        }
    };
    (groups.into_iter().map(line).collect(), all.len())
}

fn read_on(read: &str, stated: bool) -> String {
    if stated { trf("Read on {}", &[&read]) } else { trf("The page does not say it. Read on {}", &[&read]) }
}

fn detail(tool: &Value, unfolded: &BTreeSet<String>) -> Detail {
    let docs = tool.get("docs").unwrap_or(&Value::Null);
    let read = text(docs, "read");
    let part = |p: &Value| {
        let id = text(p, "part").to_string();
        let (state, tone) = part_state(p);
        let open = unfolded.contains(&id);
        let (files, more) = files(p, open);
        let source = p.get("source").unwrap_or(&Value::Null);
        Part {
            name: part_name(&id),
            state,
            tone: tone.into(),
            files,
            more,
            unfolded: open,
            warnings: list(p, "warnings").iter().map(warned).collect(),
            limit: limit_of(p),
            condition: p.get("condition").map(sentence).unwrap_or_default(),
            url: text(source, "url").into(),
            read: read_on(read, source.get("stated").and_then(Value::as_bool) != Some(false)),
            id,
        }
    };
    let target = match tool.get("recorded_target").and_then(Value::as_bool) {
        Some(true) => tr("Yes"),
        Some(false) => tr("No"),
        None => tr("The harness keeps no list"),
    };
    let version = text(docs, "version");
    Detail {
        id: text(tool, "id").into(),
        name: text(tool, "name").into(),
        state: state_name(text(tool, "state")),
        tone: state_tone(text(tool, "state")).into(),
        reasons: reasons(tool),
        guards: guards(tool).1,
        facts: vec![
            (tr("Limits"), limits(tool).to_string()),
            (tr("Listed as a target of this harness"), target),
        ],
        parts: list(tool, "parts").iter().map(part).collect(),
        machine: list(tool, "machine").iter().map(sentence).collect(),
        docs: text(docs, "url").into(),
        docs_read: if version.is_empty() { read_on(read, true) } else { trf("Read on {0}, for version {1}", &[&read, &version]) },
        offer: add::Offer::default(),
    }
}

fn limits(tool: &Value) -> usize {
    tool.get("counts").map_or(0, |c| number(c, "limits"))
}

/// The rows: tool, state, main reason, guards, limits. The tools this harness suits come first,
/// then the order of the tools table.
fn rows(tools: &[Value]) -> Vec<Row> {
    let row = |(i, t): (usize, &Value)| {
        let state = text(t, "state");
        let rank = ["full", "partial", "none"].iter().position(|s| *s == state).unwrap_or(2) as i64;
        Row {
            key: text(t, "id").into(),
            cells: vec![
                text(t, "name").into(),
                state_name(state),
                reasons(t).into_iter().next().unwrap_or_default(),
                guards(t).0,
                limits(t).to_string(),
            ],
            rank: rank * 1000 + i as i64,
            order: vec![(1, rank), (4, limits(t) as i64)],
            filter: state.into(),
            tone: state_tone(state).into(),
            ..Row::default()
        }
    };
    tools.iter().enumerate().map(row).collect()
}

/// The page of `report`, which is `Snapshot.tools`.
pub fn from_report(report: &Value, state: &State) -> View {
    let tools = list(report, "tools");
    if tools.is_empty() {
        return View { status: Status::Error, message: tr("What the tools read in this folder is not known. Reload the folder to try again."), ..View::default() };
    }
    let harness = report.get("harness").unwrap_or(&Value::Null);
    let parts: Vec<(&str, usize)> = list(report, "parts").iter().filter_map(Value::as_str).map(|p| (p, harness.get(p).map_or(0, |x| number(x, "count")))).collect();
    let has: Vec<String> = parts.iter().filter(|p| p.1 > 0).map(|(p, n)| format!("{}\u{a0}{n}", part_name(p).replace(' ', "\u{a0}"))).collect();
    let lacks: Vec<String> = parts.iter().filter(|p| p.1 == 0).map(|(p, _)| part_name(p).replace(' ', "\u{a0}")).collect();
    let rows = rows(tools);
    let names = ["full", "partial", "none"].map(|s| (s, state_name(s)));
    View {
        status: Status::Normal,
        has: has.join("\u{a0}\u{b7} "),
        lacks: lacks.join("\u{a0}\u{b7} "),
        no_guards: if parts.contains(&("guards", 0)) { no_guards() } else { Notice::default() },
        table: table::view(&rows, &state.query, table::PAGE_SIZE),
        chips: chips(&rows, &state.query.filter, tr("All"), &names),
        detail: tools.iter().find(|t| !state.open.is_empty() && text(t, "id") == state.open).map(|t| detail(t, &state.unfolded)),
        ..View::default()
    }
}

/// The same page with what can be done here, or the change that was begun.
pub fn with_changes(report: &Value, state: &State, known: &add::Known) -> View {
    let mut v = from_report(report, state);
    if v.status != Status::Normal {
        return v;
    }
    let tools = list(report, "tools");
    if let Some(d) = &mut v.detail {
        d.offer = tools.iter().find(|t| text(t, "id") == d.id).map(|t| add::offer(t, known)).unwrap_or_default();
    }
    v.earlier = add::earlier(tools, known);
    v.change = state.change.as_ref().map(|c| {
        let mut c = add::view(report, c);
        // Nothing else can be done until the run that stopped is undone.
        c.can_undo |= c.phase == add::Phase::Failed && known.last.as_ref().is_some_and(|l| l.unfinished) && c.ask != Some(add::Ask::Undo);
        c
    });
    v
}

/// A tool on the overview of the Assess page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mark {
    pub id: String,
    pub name: String,
    pub state: String,
    pub tone: String,
    /// The main reason and the number of limits.
    pub hint: String,
}

/// "Works with": the tools this harness reaches at least in part, and the names of the others.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorksWith {
    pub tools: Vec<Mark>,
    pub not_set_up: String,
    /// The harness has no guards: said beside states that look good. Empty: it has.
    pub note: String,
}

pub fn works_with(report: &Value) -> WorksWith {
    let v = from_report(report, &State::default());
    let (set_up, rest): (Vec<_>, Vec<_>) = v.table.lines.iter().partition(|l| l.tone != state_tone("none"));
    let mark = |l: &&table::Line| Mark {
        id: l.key.clone(),
        name: l.cells[0].clone(),
        state: l.cells[1].clone(),
        tone: l.tone.clone(),
        hint: trf("{0}. Limits: {1}", &[&l.cells[2], &l.cells[4]]),
    };
    let names: Vec<String> = rest.iter().map(|l| l.cells[0].replace(' ', "\u{a0}")).collect();
    WorksWith { tools: set_up.iter().map(mark).collect(), not_set_up: names.join("\u{a0}\u{b7} "), note: v.no_guards.title }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, snap: &Snapshot, _env: &Env) {
        match msg {
            Msg::Table(m) => state.query.update(m),
            Msg::Open(id) => {
                if id != state.open {
                    state.unfolded.clear();
                }
                state.open = id;
            }
            Msg::Files(part) => {
                if !state.unfolded.remove(&part) {
                    state.unfolded.insert(part);
                }
            }
            Msg::OpenLink(url) => crate::markdown::open_web(&url),
            Msg::Add(m) => add::update(&mut state.change, m, &snap.root),
        }
    }

    fn build(snap: &Snapshot, state: &State, _env: &Env) -> View {
        // Only the button of an open tool needs Python.
        let known = add::Known::of(&snap.root, !state.open.is_empty());
        View { diagnostics: snap.diagnostics.clone(), root: snap.root.clone(), ..with_changes(&snap.tools, state, &known) }
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View::default(),
            Placeholder::NoRepository => View { status: Status::Empty, message: tr("Open a folder to see which AI tools its harness reaches."), ..View::default() },
            Placeholder::Failed(why) => View { status: Status::Error, message: why, ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", || from_report(&fixture(), &State::default())),
            ("error", || Page::placeholder(Placeholder::Failed(tr("The scan failed: the folder could not be read.")))),
            ("tool", || from_report(&fixture(), &opened("cursor"))),
            ("tool-no-guard", || from_report(&fixture(), &opened("antigravity"))),
            ("tool-files", || from_report(&fixture(), &State { unfolded: BTreeSet::from(["rules".into()]), ..opened("cursor") })),
            ("filtered", || from_report(&fixture(), &State { query: Query { filter: "none".into(), ..Query::default() }, ..State::default() })),
            ("no-match", || from_report(&fixture(), &State { query: Query { search: "nothing like this".into(), ..Query::default() }, ..State::default() })),
            ("only-instructions", || from_report(&only_instructions(), &State::default())),
            ("only-instructions-tool", || from_report(&only_instructions(), &opened("codex"))),
            ("add-offered", || with_changes(&fixture(), &opened("codex"), &add::Known::default())),
            ("add-no-python", || with_changes(&fixture(), &opened("opencode"), &add::Known { python_missing: true, ..add::Known::default() })),
            ("add-earlier", || with_changes(&fixture(), &opened("codex"), &sample::known(false))),
            ("add-unfinished", || with_changes(&fixture(), &State::default(), &sample::known(true))),
            ("add-planning", || sample::change(&["codex"], add::Phase::Planning)),
            ("add-codex", || sample::change(&["codex"], add::Phase::Asking)),
            ("add-opencode", || sample::change(&["opencode"], add::Phase::Asking)),
            ("add-writing", || sample::change(&["codex"], add::Phase::Writing)),
            ("add-done", || sample::change(&["codex"], add::Phase::Done)),
            ("add-partly", || sample::change(&["codex"], add::Phase::Partly)),
            ("add-failed", || sample::change(&["codex"], add::Phase::Failed)),
            ("undo-asked", || sample::undo(add::Phase::Asking)),
            ("undo-done", || sample::undo(add::Phase::Done)),
            ("stale-rebuild", || View { diagnostics: vec![tr("The scan failed: the folder could not be read.")], ..from_report(&fixture(), &State::default()) }),
        ]
    }
}

fn opened(id: &str) -> State {
    State { open: id.into(), ..State::default() }
}

/// The recorded report of `tests/tools-fixture`: preset data compiled in.
pub(super) fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/golden/tools/report.json")).unwrap_or(Value::Null)
}

/// The report of a folder that has AGENTS.md and nothing else.
fn only_instructions() -> Value {
    serde_json::from_str(include_str!("../../../../tests/golden/tools/only-instructions.json")).unwrap_or(Value::Null)
}

/// Changes for the presets, without a folder and without Python.
mod sample {
    use super::add::{Ask, Change, Known, Phase};
    use super::{State, View, fixture, with_changes};
    use crate::i18n::trf;
    use crate::table::Query;
    use crate::tools::port::{Action, Last, LeftOut, Outcome, Plan, PlanFile, RECORD};
    use std::sync::Arc;

    pub fn known(unfinished: bool) -> Known {
        let last = Last { tools: vec!["codex".into()], unfinished, restore: vec![], remove: vec![".codex/agents/dev.toml".into()], keep: vec![] };
        Known { python_missing: false, recorded: vec!["codex".into(), "opencode".into()], last: Some(last) }
    }

    fn plan(tools: &[&str]) -> Plan {
        let codex = [
            (".codex/agents/dev.toml", "seats", Action::Add, ".claude/agents/dev.md"),
            (".codex/agents/review.toml", "seats", Action::Conflict, ".claude/agents/review.md"),
            (".codex/agents/old.toml", "seats", Action::Remove, ""),
            (".agents/skills/notes/SKILL.md", "skills", Action::Add, ".claude/skills/notes/SKILL.md"),
            (".agents/skills/deploy/SKILL.md", "commands", Action::Keep, ".claude/commands/deploy.md"),
            (".codex/hooks.json", "guards", Action::Update, ".claude/settings.json"),
        ];
        let opencode = [
            (".opencode/agents/dev.md", "seats", Action::Add, ".claude/agents/dev.md"),
            (".opencode/commands/deploy.md", "commands", Action::Add, ".claude/commands/deploy.md"),
        ];
        let open = tools == ["opencode"];
        let files = if open { &opencode[..] } else { &codex[..] };
        let file = |(path, part, action, from): &(&str, &str, Action, &str)| PlanFile {
            path: path.to_string(),
            part: part.to_string(),
            action: *action,
            from: (!from.is_empty()).then(|| from.to_string()),
            shared: path.starts_with(".agents/"),
            bytes: None,
            have: None,
        };
        let record = (RECORD, "record", Action::Update, "");
        let left = LeftOut { tool: "codex".into(), from: ".claude/commands/notes.md".into(), reason: "skip-name-taken".into() };
        Plan {
            root: Default::default(),
            tools: tools.iter().map(|t| t.to_string()).collect(),
            pointers: true,
            files: files.iter().chain([&record]).map(file).collect(),
            left_out: if open { vec![] } else { vec![left] },
            warnings: vec![],
            note: String::new(),
            phrase: if open { String::new() } else { "write hooks".into() },
            sources: vec![],
        }
    }

    pub fn change(tools: &[&str], phase: Phase) -> View {
        let p = plan(tools);
        let wrote: Vec<String> = p.files.iter().filter(|f| f.action.writes()).map(|f| f.path.clone()).collect();
        let outcome = match phase {
            Phase::Done => Outcome { done: wrote.clone(), ..Outcome::default() },
            Phase::Partly => Outcome { done: wrote[..2].to_vec(), kept: vec![], failed: Some((wrote[2].clone(), "Access is denied.".into())) },
            _ => Outcome::default(),
        };
        let ask = Ask::Files { tools: p.tools.clone(), update: false, pointers: None };
        let problem = if phase == Phase::Failed { trf("refused: {} changed since the plan was made. Make the plan again.", &[&wrote[0]]) } else { String::new() };
        let plan = (phase != Phase::Planning).then(|| Arc::new(p));
        let change = Change { id: 1, ask, phase, plan, last: None, outcome, problem, table: Query::grouped() };
        with_changes(&fixture(), &State { change: Some(change), ..State::default() }, &Known::default())
    }

    pub fn undo(phase: Phase) -> View {
        let (hooks, notes) = (".codex/hooks.json".to_string(), ".agents/skills/notes/SKILL.md".to_string());
        let last = Last { tools: vec!["codex".into()], unfinished: false, restore: vec![RECORD.into(), hooks.clone()], remove: vec![".codex/agents/dev.toml".into()], keep: vec![notes.clone()] };
        let done = vec![RECORD.to_string(), hooks, ".codex/agents/dev.toml".into()];
        let outcome = if phase == Phase::Done { Outcome { done, kept: vec![notes], failed: None } } else { Outcome::default() };
        let change = Change { id: 1, ask: Ask::Undo, phase, plan: None, last: Some(last), outcome, problem: String::new(), table: Query::default() };
        with_changes(&fixture(), &State { change: Some(change), ..State::default() }, &Known::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Files, to_canonical_json};
    use crate::testkit::{Sandbox, golden};
    use crate::tools;
    use std::path::Path;

    /// The window's own words follow the table: when a text there changes, this fails until somebody
    /// has read `own_words` for that id, in both languages, and recorded the new hash.
    #[test]
    fn the_words_of_the_window_follow_the_table() {
        use sha2::{Digest, Sha256};
        const READ: &[(&str, &str)] = &[
            ("antigravity-python", "b282a4ba1c98"),
            ("codex-git", "dfced671b4f1"),
            ("commands-antigravity", "c7d5288e36a0"),
            ("commands-codex", "6bcd81dcb77c"),
            ("commands-opencode", "12219a4cb7dc"),
            ("cursor-import", "2ac0727e471d"),
            ("cursor-python", "f7cfef5ba1d3"),
            ("deny-antigravity", "8c7352002bbf"),
            ("deny-not-stated", "0cbc485777ea"),
            ("guards-antigravity", "e9e707fef029"),
            ("guards-codex", "b510317be0e4"),
            ("guards-cursor", "5e8beab64bdf"),
            ("rule-not-copied", "f864e12ddb44"),
            ("seats-antigravity", "a4d32a3082c1"),
            ("seats-codex", "c5c4b41805fb"),
            ("seats-cursor", "802537a326f3"),
            ("seats-opencode", "39ed5156a0f2"),
            ("skills-pointer", "fa3cad1ad042"),
        ];
        let t = crate::tools::table::table();
        let mut read: std::collections::BTreeMap<&str, &str> = READ.iter().copied().collect();
        let mut wrong = Vec::new();
        for (id, said) in t.losses.iter().chain(&t.machine).chain(&t.warnings) {
            if own_words(id).is_none() {
                // Shown as it is, so it has to be fit for the window.
                for bad in ["porter", "repositor", " seat", "\u{79fb}\u{690d}", "\u{30ea}\u{30dd}\u{30b8}\u{30c8}\u{30ea}", "\u{5e2d}"] {
                    if said.en.contains(bad) || said.ja.contains(bad) {
                        wrong.push(format!("{id} says {bad:?}: give it words in own_words()"));
                    }
                }
                continue;
            }
            let hash: String = Sha256::digest(format!("{}\n{}", said.en, said.ja)).iter().take(6).map(|b| format!("{b:02x}")).collect();
            if read.remove(id.as_str()) != Some(hash.as_str()) {
                wrong.push(format!("the table says {id} differently: read own_words() again, then record {hash}"));
            }
        }
        wrong.extend(read.keys().map(|id| format!("{id} has no words of its own, or is not in the table")));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    fn report(root: &Path) -> Value {
        tools::to_json(&tools::detect(&Files::new(root)))
    }

    /// The tools of a harness made of `files`.
    fn of(files: &[(&str, &str)]) -> Value {
        let sb = Sandbox::new();
        let root = sb.dir.join("made");
        for (rel, text) in files {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        report(&root)
    }

    fn row(v: &View, id: &str) -> Vec<String> {
        v.table.lines.iter().find(|l| l.key == id).unwrap_or_else(|| panic!("no {id}")).cells.clone()
    }

    fn open(r: &Value, id: &str) -> Detail {
        from_report(r, &opened(id)).detail.unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn every_tool_has_a_state_a_reason_its_guards_and_its_limits() {
        let v = from_report(&fixture(), &State::default());
        assert_eq!((v.status, v.table.total, v.table.lines.len()), (Status::Normal, 8, 8));
        assert!(v.table.lines.iter().all(|l| l.cells.len() == 5 && l.cells.iter().all(|c| !c.is_empty())), "{:?}", v.table.lines);
        assert_eq!(row(&v, "claude-code"), ["Claude Code", "Set up", "All 7 parts of this harness reach it", "Registered", "0"]);
        assert_eq!(row(&v, "antigravity")[1..], ["Partly set up", "Nothing in this folder stops a call", "None", "5"]);
        assert_eq!(row(&v, "copilot")[2..4], ["The guards run only under a condition", "On a condition"]);
        assert_eq!(v.has.replace('\u{a0}', " "), "Instructions 2 \u{b7} Rules 2 \u{b7} Agents 1 \u{b7} Skills 1 \u{b7} Commands 1 \u{b7} Guards 2 \u{b7} Deny list 2");
        assert!(v.lacks.is_empty() && v.no_guards == Notice::default());
        // What suits the harness first, what does not last.
        assert_eq!((v.table.lines[0].key.as_str(), v.table.lines[7].key.as_str()), ("claude-code", "gemini-cli"));
        assert_eq!(v.chips.iter().map(|c| (c.key.as_str(), c.count)).collect::<Vec<_>>(), [("", 8), ("full", 1), ("partial", 6), ("none", 1)]);

        let q = |search: &str, filter: &str| Query { search: search.into(), filter: filter.into(), ..Query::default() };
        let keys = |q: Query| from_report(&fixture(), &State { query: q, ..State::default() }).table.lines.into_iter().map(|l| l.key).collect::<Vec<_>>();
        assert_eq!(keys(q("", "none")), ["gemini-cli"]);
        assert_eq!(keys(q("curs", "")), ["cursor"]);
        assert!(keys(q("curs", "none")).is_empty());
        // Limits sort as numbers.
        let sorted = keys(Query { sort: Some((4, false)), ..Query::default() });
        assert_eq!(sorted[0], "claude-code");
    }

    /// A folder with AGENTS.md alone sets up every tool that reads it: the page says how little
    /// that is, and that nothing is guarded, in the row that says "Set up".
    #[test]
    fn set_up_says_what_there_is_to_reach() {
        let sb = Sandbox::new();
        let root = sb.dir.join("small");
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        std::fs::write(root.join("AGENTS.md"), "# Agents\n").unwrap();
        let mut r = report(&root);
        r["root"] = "<ROOT>".into();
        assert_eq!(golden("tools/only-instructions.json", to_canonical_json(&r).as_bytes()), None);

        let v = from_report(&r, &State::default());
        assert_eq!(v.has, "Instructions\u{a0}1");
        assert_eq!(v.lacks.replace('\u{a0}', " "), "Rules \u{b7} Agents \u{b7} Skills \u{b7} Commands \u{b7} Guards \u{b7} Deny list");
        assert_eq!(v.no_guards.title, "This harness has no guards");
        let c = row(&v, "codex");
        assert_eq!(c[1..4], ["Set up", "The one part this harness has reaches it: instructions. This harness has no guards", "None"]);
        assert!(v.table.lines.iter().filter(|l| l.tone == "success").all(|l| l.cells[2].contains("no guards")), "{:?}", v.table.lines);
        assert_eq!(open(&r, "codex").guards, no_guards());
    }

    /// Whatever the state of a tool is, its first line and its detail say when nothing stops it.
    #[test]
    fn guards_that_do_not_run_are_said_first() {
        let hook = r#"{"hooks":{"PreToolUse":[{"hooks":[{"command":"bash .claude/hooks/protect.sh"}]}]}"#;
        let made = |settings: &str, script: &str| of(&[("AGENTS.md", "# A\n"), ("CLAUDE.md", "@AGENTS.md\n"), (".claude/settings.json", settings), (script, "exit 0\n")]);
        let script = ".claude/hooks/protect.sh";
        let first = |r: &Value, id: &str| row(&from_report(r, &State::default()), id);

        let good = made(&format!("{hook}}}"), script);
        assert_eq!(first(&good, "claude-code")[1..4], ["Set up", "All 2 parts of this harness reach it", "Registered"]);
        assert_eq!(open(&good, "claude-code").guards, Notice::default());

        let off = made(&format!("{hook},\"disableAllHooks\":true}}"), script);
        let c = first(&off, "claude-code");
        assert!(c[2].contains("The guards are switched off") && c[3] == "Switched off", "{c:?}");
        assert!(open(&off, "claude-code").guards.text.contains(".claude/settings.json"));

        let gone = made(&format!("{hook}}}"), ".claude/hooks/other.sh");
        let c = first(&gone, "claude-code");
        assert!(c[2].contains("its script is not there") && c[3] == "A script is missing", "{c:?}");
        assert!(open(&gone, "claude-code").guards.text.contains("protect"));

        // "1 warning" is no reason to show first when it is that nothing runs.
        assert_eq!(open(&off, "claude-code").reasons, ["The guards are switched off", "1 warning"]);
        // Two reasons, one line: the tool reads nothing here, and nothing stops it.
        let c = first(&fixture(), "gemini-cli");
        assert_eq!(c[2..4], ["It reads no instruction file of this folder. Nothing in this folder stops a call of this tool", "None"]);
        for r in [fixture(), good, off, gone, only_instructions()] {
            for l in from_report(&r, &State::default()).table.lines {
                let d = open(&r, &l.key);
                assert_eq!(d.guards.title.is_empty(), l.cells[3] == "Registered", "{}: {:?}", l.key, l.cells);
                assert!(d.reasons.iter().filter(|x| x.contains("Nothing in this folder")).count() <= 1, "{:?}", d.reasons);
            }
        }
    }

    /// "Set up" with a part the tool has no place for does not read as if everything arrived.
    #[test]
    fn a_set_up_tool_that_misses_a_part_says_so() {
        let r = of(&[("AGENTS.md", "# A\n"), (".claude/commands/a.md", "# a\n")]);
        let v = from_report(&r, &State::default());
        let c = row(&v, "cursor");
        assert_eq!(c[1], "Set up");
        assert!(c[2].starts_with("1 of 2 parts of this harness reach it, and it has no documented place for the rest"), "{c:?}");
    }

    #[test]
    fn the_detail_has_every_part_with_its_files_limits_and_source() {
        let r = fixture();
        for t in list(&r, "tools") {
            let d = open(&r, text(t, "id"));
            assert_eq!(d.parts.len(), 7, "{}", d.id);
            for (p, x) in d.parts.iter().zip(list(t, "parts")) {
                assert!(p.url.starts_with("https://") && p.read.contains("2026"), "{} {}", d.id, p.id);
                assert_eq!(p.limit.is_empty(), x["loss"].is_null(), "{} {}", d.id, p.id);
                assert_eq!(p.condition.is_empty(), x["condition"].is_null());
                assert_eq!(p.warnings.len(), list(x, "warnings").len());
                assert_eq!(p.files.len(), list(x, "evidence").len());
                assert_eq!(p.read.starts_with("The page does not say it."), x["source"]["stated"] == false);
            }
            assert_eq!(d.facts[0].1, d.parts.iter().filter(|p| !p.limit.is_empty()).count().to_string());
            assert_eq!(d.machine.len(), list(t, "machine").len());
        }
        let d = open(&r, "cursor");
        let rules = d.parts.iter().find(|p| p.id == "rules").unwrap();
        assert_eq!(rules.files[0], File { path: ".cursor/rules/api.mdc".into(), note: "differs from its source, source: .claude/rules/api.md".into() });
        assert_eq!(rules.tone, "caution");
        assert!(from_report(&r, &opened("gone")).detail.is_none());
    }

    #[test]
    fn many_files_are_one_line_a_folder_until_they_are_asked_for() {
        let mut files: Vec<(String, &str)> = (0..23).map(|i| (format!(".claude/rules/r{i}.md"), "# r\n")).collect();
        files.extend((0..6).map(|i| (format!(".claude/skills/s{i}/SKILL.md"), "---\nname: s\n---\n")));
        files.push(("CLAUDE.md".into(), "# C\n"));
        let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), *t)).collect();
        let r = of(&files);
        let part = |s: &State, id: &str| from_report(&r, s).detail.unwrap().parts.into_iter().find(|p| p.id == id).unwrap();
        let mut s = opened("claude-code");
        let p = part(&s, "rules");
        assert_eq!((p.files, p.more), (vec![File { path: ".claude/rules/".into(), note: "23 files".into() }], 23));
        assert_eq!(part(&s, "skills").files, [File { path: ".claude/skills/".into(), note: "6 files".into() }]);
        let (snap, env) = (Snapshot::empty(), Env::new(Default::default()));
        Page::update(&mut s, Msg::Files("rules".into()), &snap, &env);
        assert_eq!((part(&s, "rules").files.len(), part(&s, "rules").more), (23, 23));
        // Another tool starts folded.
        Page::update(&mut s, Msg::Open("cursor".into()), &snap, &env);
        assert!(s.unfolded.is_empty());
        let missing = part(&s, "rules");
        assert_eq!(missing.files, [File { path: ".cursor/rules/".into(), note: "23 files, not there".into() }]);
    }

    #[test]
    fn the_overview_names_the_tools_and_does_not_hide_that_there_are_no_guards() {
        let w = works_with(&fixture());
        assert_eq!(w.tools.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["claude-code", "codex", "antigravity", "opencode", "cursor", "copilot", "devin"]);
        assert_eq!(w.tools[2].hint, "Nothing in this folder stops a call. Limits: 5");
        assert_eq!((w.not_set_up.as_str(), w.note.as_str()), ("Gemini\u{a0}CLI", ""));
        assert_eq!(works_with(&only_instructions()).note, "This harness has no guards");
        assert_eq!(works_with(&Value::Null), WorksWith::default());
    }

    #[test]
    fn no_report_is_a_failure_and_not_an_empty_table() {
        assert_eq!(from_report(&Value::Null, &State::default()).status, Status::Error);
        for (name, f) in Page::presets() {
            let v = f();
            assert!(v.status != Status::Error || *name == "error", "{name}: {}", v.message);
            let opened = name.contains("tool") || ["add-offered", "add-no-python", "add-earlier"].contains(name);
            assert_eq!(v.detail.is_some(), opened, "{name}");
        }
    }
}
