//! The editors of the Harness page (IMPLEMENTATION.md section 6, slice B2): command steps,
//! an agent's roster entry, the model and tool reference, the instruction files, and the
//! Disable / Enable toggle of the detail pane.
//!
//! Every editor works the same way: open reads the file once and keeps it; every edit changes
//! the state here and recomputes the file the save would write, and the diff against what was
//! read; Save writes through the hv-core function that already owns that write
//! (`steps::serialize`, `agentedit::write_agent`, `agentedit::write_override`,
//! `instruction::write`, `toggle::toggle`), under the repository's mutation lock
//! (`journal::lock`), which also rolls back whatever an interrupted mutation left. Nothing here
//! writes a journal of its own: the toggles and the agent and reference editors journal in
//! hv-core, and a steps or instruction save is one atomic file replacement.
//!
//! A save refuses when the file changed on disk since it was opened, so an edit made elsewhere
//! (an agent, another editor) is never overwritten by a stale buffer.
//!
//! The toggle shows its plan first - the files it moves and rewrites - and needs a click for every
//! item; a HARD-protected item needs the phrase `disable <name>` typed exactly, as
//! `/harness-toggle` requires. `toggle::toggle` is the gate: the tier shown here is only the first
//! guess, and a refusal from the gate raises the confirmation to what it asks for.

use super::assess::{Chip, chips};
use super::{Env, PageView, Placeholder};
use crate::code::{Code, Lang};
use crate::i18n::{tr, trf};
use crate::model::{Node, NodeKind};
use crate::providers::provider;
use crate::snapshot::Snapshot;
use crate::stepedit::{self, Do};
use crate::steps;
use crate::table::{self, Row};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug)]
pub enum Msg {
    /// Open the step editor for a command node.
    OpenSteps(String),
    /// Something done in the step editor. `seq` counts what the window sent, so it can tell an answer
    /// to the last of it from an older one.
    Step { seq: u32, what: StepMsg },
    /// Open the roster editor for an agent node.
    OpenRoster(String),
    RosterModel(String),
    RosterEffort(String),
    RosterTool { name: String, on: bool },
    /// The text typed into the tool list's search box.
    RosterToolSearch(String),
    /// Show only the tools the seat has.
    RosterToolsChosen(bool),
    RosterDescription(String),
    /// Open the reference editor (the model and tool lists the roster picks from).
    OpenReference,
    /// Take an entry of the list to change or remove; "" starts a new one. With something unsaved
    /// in the form it asks first, as closing does.
    ReferencePick(String),
    /// A field of the reference change: op, kind, vendor, id, label, note, category. Another vendor
    /// or kind starts a new entry: an id belongs to the vendor it was typed for.
    ReferenceField { field: String, value: String },
    /// The list of entries: search, filter, sort, fold, page.
    ReferenceTable(table::Msg),
    /// Open the instruction editor for an instruction or settings node.
    OpenInstruction(String),
    InstructionText(String),
    /// Prepare the toggle of a node: its plan and confirmation.
    Toggle(String),
    ToggleReason(String),
    /// Run the prepared toggle with what the user typed (the phrase, for a HARD item).
    ToggleConfirm(String),
    ToggleCancel,
    /// Write the open editor's change.
    Save,
    /// Close the open editor without writing.
    /// Close the editor; with something unsaved in it, ask first (`View::asking`).
    Close,
    /// The answers to that question.
    Discard,
    KeepEditing,
    /// The file changed on disk under the step editor: take the new one and give up the changes, or
    /// keep the steps, whose diff is against the new one from here.
    StepsAgain,
    StepsKeep,
    /// Forget the last result message.
    Dismiss,
}

/// Carets are CHAR indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepMsg {
    /// Edit a step, or start one from the line that adds one (`stepedit::Row::key`).
    Open(i32),
    Choose(i32),
    /// Choose the row so many further on.
    Go(i32),
    /// The field says this now.
    Text { text: String, caret: usize },
    Enter { text: String, from: usize, to: usize },
    /// In a field without text.
    Backspace,
    Leave,
    /// Take suggestion `n`; close the list of them.
    Pick(usize),
    Quiet,
    Do { id: i32, what: Do },
    Drop { id: i32, over: i32, after: bool },
    Undo,
    Redo,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Open {
    #[default]
    None,
    Steps,
    Roster,
    Reference,
    Instruction,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tier {
    /// A click on the plan.
    #[default]
    Soft,
    /// The phrase `disable <name>`, typed.
    Hard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Same,
    Added,
    Removed,
    /// Unchanged lines left out between two changes.
    Skipped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
    /// Which line it is, from 0: of the old text when it was removed, else of the new one.
    pub at: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepRow {
    pub row: stepedit::Row,
    /// Of the first row of a list and the line that adds one: its heading, and the prose before the list as it reads.
    pub heading: String,
    pub intro: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepsView {
    pub rows: Vec<StepRow>,
    /// The command has no numbered list: its prose, shown as it is.
    pub body: String,
    /// The key of the chosen row, 0 for none.
    pub chosen: i32,
    /// The step in the field, 0 for none, with its text and caret.
    pub typing: i32,
    pub text: String,
    pub caret: usize,
    /// The last `Msg::Step` this answers.
    pub seq: u32,
    pub suggestions: Vec<String>,
    /// The first suggestion is taken by Enter without choosing it.
    pub eager: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Why the last thing asked for was not done.
    pub said: String,
    /// The file on disk is not the one that was opened. The diff is against the new one then, and
    /// nothing is saved before a choice.
    pub stale: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub on: bool,
    /// What it does, in one sentence, for a tool.
    pub tip: String,
}

/// A vendor as the pickers show it (`crate::providers`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VendorChoice {
    pub id: String,
    pub name: String,
    pub icon: String,
}

/// The tools of one category that match the search.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolGroup {
    pub name: String,
    pub tools: Vec<Choice>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RosterView {
    pub name: String,
    pub vendor: String,
    pub models: Vec<Choice>,
    pub efforts: Vec<Choice>,
    /// Every tool, in the order the file lists the seat's own.
    pub tools: Vec<Choice>,
    pub description: String,
    pub vendor_name: String,
    pub vendor_icon: String,
    /// The tools by category, by name in each, narrowed by the search and the choice below.
    pub tool_groups: Vec<ToolGroup>,
    pub tool_search: String,
    pub tools_chosen_only: bool,
    /// How many tools the seat has.
    pub tools_on: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReferenceView {
    pub op: String,
    pub kind: String,
    pub vendor: String,
    pub id: String,
    pub label: String,
    pub note: String,
    /// A tool's category, one of `CATEGORIES`.
    pub category: String,
    pub vendors: Vec<String>,
    pub vendor_choices: Vec<VendorChoice>,
    /// The id is an entry of the list, so a save changes it instead of adding one.
    pub exists: bool,
    /// Why the entry cannot be saved as typed; "".
    pub id_problem: String,
    /// What the save does, in words, one sentence or field a line.
    pub summary: Vec<String>,
    /// Goes up when the editor itself changed the fields (opened, picked, cleared), so the window
    /// writes them back then and never over a newer keystroke.
    pub rev: u32,
    /// The entry was taken from the list, so its id is not up for a change: another id is another
    /// entry.
    pub picked: bool,
    /// The entry's name, or what a new one is called.
    pub heading: String,
    /// Where the entry comes from, in words; empty for a new one.
    pub source: String,
    /// The entries of the chosen vendor and kind.
    pub table: table::View,
    pub chips: Vec<Chip>,
    /// Said once after a save, until the next change.
    pub saved: String,
    /// What the save sends, as JSON, so the change is shown before it is made.
    pub change: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToggleView {
    pub node: String,
    pub kind: String,
    pub name: String,
    /// True: enable a disabled item; false: disable it.
    pub enable: bool,
    pub tier: Tier,
    /// For HARD: the exact phrase to type.
    pub phrase: String,
    /// One sentence: what is lost while the item is off, for a protected item; "".
    pub protects: String,
    /// The files the toggle moves or rewrites, repository-relative.
    pub files: Vec<String>,
    pub reason: String,
    pub problem: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub open: Open,
    pub title: String,
    /// The file being edited, repository-relative.
    pub file: String,
    pub steps: StepsView,
    pub roster: RosterView,
    pub reference: ReferenceView,
    /// The instruction editor's text.
    pub text: String,
    /// What a save would change; empty when nothing would.
    pub diff: Arc<Code>,
    pub changed: bool,
    /// Something was typed or chosen that closing would lose, whether or not it can be saved.
    pub dirty: bool,
    /// "Discard changes?" is asked: a close was requested while `dirty`.
    pub asking: bool,
    /// Opened from a seat; closing goes back to it.
    pub nested: bool,
    /// Why the last action was refused, in the words of the function that refused it.
    pub problem: String,
    pub toggle: Option<ToggleView>,
    /// The last write's result, until dismissed.
    pub notice: String,
}

#[derive(Debug, Default)]
pub struct State {
    root: PathBuf,
    /// The file as read when the editor opened.
    original: String,
    path: PathBuf,
    steps: Option<stepedit::Editor>,
    /// Where the word starts whose suggestions were closed.
    quiet: Option<usize>,
    /// When a letter came last: after a pause, undo starts anew.
    typed: Option<std::time::Instant>,
    agent_front: Map<String, Value>,
    /// The category of each tool of the seat's vendor.
    categories: std::collections::HashMap<String, String>,
    reference: Value,
    /// What this folder changed of the shipped list.
    overlay: Value,
    entries: table::Query,
    /// What "Discard changes?" was asked for, when it was not closing.
    next: Option<Msg>,
    instruction: (String, String),
    /// The seat "Models and tools" was opened from, with its unsaved draft.
    parent: Option<Box<State>>,
    view: View,
}

pub struct Page;

/// How long typing rests before undo takes what follows by itself.
const TYPING_PAUSE: std::time::Duration = std::time::Duration::from_secs(1);

/// Largest file an editor opens: the caps of the writers it saves through.
pub const EDIT_CAP: u64 = 512 * 1024;

/// The items `toggle::toggle` refuses to disable without the typed phrase.
pub use crate::toggle::HARD;

/// The node's toggle kind and bare name, for a rule, command, hook or agent node.
pub fn toggle_target(n: &Node) -> Option<(&'static str, String)> {
    let kind = match n.kind {
        NodeKind::Rule => "rule",
        NodeKind::Command => "command",
        NodeKind::Hook => "hook",
        NodeKind::Agent => "agent",
        _ => return None,
    };
    let file = n.file.as_deref()?;
    let stem = file.rsplit('/').next()?.rsplit_once('.')?.0;
    let ok = !stem.is_empty() && stem.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    ok.then(|| (kind, stem.to_string()))
}

fn dir_of(kind: &str) -> &'static str {
    match kind {
        "rule" => "rules",
        "command" => "commands",
        "agent" => "agents",
        _ => "hooks",
    }
}

/// The files a toggle of `kind/name` moves or rewrites, as it will find them on disk.
pub fn toggle_files(root: &Path, kind: &str, name: &str, enable: bool) -> Vec<String> {
    let dir = dir_of(kind);
    let exts: &[&str] = if kind == "hook" { &["sh", "ps1"] } else { &["md"] };
    let mut out = Vec::new();
    for ext in exts {
        let active = format!(".claude/{dir}/{name}.{ext}");
        let parked = format!(".claude/disabled/{dir}/{name}.{ext}");
        let (from, to) = if enable { (parked, active) } else { (active, parked) };
        if root.join(&from).is_file() {
            out.push(trf("move {} to {}", &[&from, &to]));
        }
    }
    if kind == "hook" {
        out.push(".claude/settings.json".into());
    }
    out.push(".claude/disabled.json".into());
    out
}

/// A line diff of `old` against `new`, with `context` unchanged lines around each change.
pub fn diff(old: &str, new: &str, context: usize) -> Vec<DiffLine> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (am, bm) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut mid: Vec<DiffLine> = Vec::new();
    // Longest common subsequence over the changed middle; past a size where the table would be
    // large, the middle is shown as removed then added, which is still exactly what changes.
    if am.len().saturating_mul(bm.len()) <= 4_000_000 {
        let (n, m) = (am.len(), bm.len());
        let mut t = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * (m + 1) + j] = if am[i] == bm[j] {
                    t[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    t[(i + 1) * (m + 1) + j].max(t[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && am[i] == bm[j] {
                mid.push(DiffLine { kind: DiffKind::Same, text: am[i].to_string(), at: pre + j });
                i += 1;
                j += 1;
            } else if i < n && (j == m || t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1]) {
                // A removal before the addition that replaces it, as a unified diff reads.
                mid.push(DiffLine { kind: DiffKind::Removed, text: am[i].to_string(), at: pre + i });
                i += 1;
            } else {
                mid.push(DiffLine { kind: DiffKind::Added, text: bm[j].to_string(), at: pre + j });
                j += 1;
            }
        }
    } else {
        mid.extend(am.iter().enumerate().map(|(i, l)| DiffLine { kind: DiffKind::Removed, text: l.to_string(), at: pre + i }));
        mid.extend(bm.iter().enumerate().map(|(i, l)| DiffLine { kind: DiffKind::Added, text: l.to_string(), at: pre + i }));
    }
    let mut all: Vec<DiffLine> = a[..pre].iter().enumerate().map(|(i, l)| DiffLine { kind: DiffKind::Same, text: l.to_string(), at: i }).collect();
    all.extend(mid);
    all.extend(a[a.len() - suf..].iter().enumerate().map(|(i, l)| DiffLine { kind: DiffKind::Same, text: l.to_string(), at: b.len() - suf + i }));
    if !all.iter().any(|l| l.kind != DiffKind::Same) {
        // Only line endings or a final newline differ.
        return if old == new { Vec::new() } else { vec![DiffLine { kind: DiffKind::Skipped, text: tr("only line endings change"), at: 0 }] };
    }
    let near: Vec<bool> = (0..all.len())
        .map(|i| {
            let lo = i.saturating_sub(context);
            let hi = (i + context + 1).min(all.len());
            all[lo..hi].iter().any(|l| l.kind != DiffKind::Same)
        })
        .collect();
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for (l, keep) in all.into_iter().zip(near) {
        if keep {
            if skipped > 0 {
                out.push(DiffLine { kind: DiffKind::Skipped, text: trf("{} unchanged lines", &[&skipped]), at: 0 });
                skipped = 0;
            }
            out.push(l);
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        out.push(DiffLine { kind: DiffKind::Skipped, text: trf("{} unchanged lines", &[&skipped]), at: 0 });
    }
    out
}

/// Read a file an editor opens, under the cap.
fn read_capped(path: &Path) -> Result<String, String> {
    let len = std::fs::metadata(path).map_err(|e| trf("could not read {}: {}", &[&crate::paths::shown(path), &e]))?.len();
    if len > EDIT_CAP {
        return Err(trf("This file is larger than the {} KB an editor opens.", &[&(EDIT_CAP / 1024)]));
    }
    std::fs::read_to_string(path).map_err(|e| trf("could not read {}: {}", &[&crate::paths::shown(path), &e]))
}

/// The tool categories of the reference, in the order the editors show them.
pub const CATEGORIES: [&str; 13] =
    ["read", "search", "write", "execute", "web", "agent", "task", "plan", "schedule", "worktree", "mcp", "share", "other"];

pub fn category_name(category: &str) -> String {
    match category {
        "read" => tr("Reading"),
        "search" => tr("Searching"),
        "write" => tr("Writing"),
        "execute" => tr("Running commands"),
        "web" => tr("Web"),
        "agent" => tr("Agents"),
        "task" => tr("Tasks"),
        "plan" => tr("Plan mode"),
        "schedule" => tr("Scheduling"),
        "worktree" => tr("Worktrees"),
        "mcp" => tr("MCP servers"),
        "share" => tr("Asking and sharing"),
        _ => tr("Other tools"),
    }
}

/// `mcp__server__tool`: the server and the tool; the tool is empty when the entry means all of them.
fn mcp_parts(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("mcp__")?;
    let (server, tool) = rest.split_once("__").unwrap_or((rest, ""));
    (!server.is_empty()).then_some((server, if tool == "*" { "" } else { tool }))
}

/// The tool an entry of a `tools` line names: `Agent(reviewer)` is the Agent tool.
fn tool_name(entry: &str) -> &str {
    entry.split_once('(').map_or(entry, |(name, _)| name).trim()
}

/// A sentence of the reference in the language of the window, as a field holds it: without the marks
/// that keep Japanese phrases together. Empty for none (the catalogue keeps its header under the
/// empty text).
fn said_of(desc: &str) -> String {
    match desc.trim() {
        "" => String::new(),
        d => tr(d).replace(super::cjk::JOINER, ""),
    }
}

/// What a tool does, in one sentence. `desc` is what the reference says of it: the shipped sentences
/// (models-and-tools.json, the one place they stand) are translated, one written for this folder is
/// shown as it is.
pub fn tool_tip(entry: &str, desc: Option<&str>) -> String {
    if let Some(d) = desc.map(str::trim).filter(|d| !d.is_empty()) {
        return tr(d);
    }
    match mcp_parts(tool_name(entry)) {
        Some((server, "")) => trf("All tools of the MCP server {}.", &[&server]),
        Some((server, _)) => trf("A tool of the MCP server {}.", &[&server]),
        None => tr("Harness View does not know this tool."),
    }
}

/// Where an entry comes from, by the filter it has in the table.
fn source_name(filter: &str) -> String {
    if filter == "here" { tr("This folder") } else { tr("Shipped") }
}

fn vendor_ids(reference: &Value) -> Vec<String> {
    reference.get("vendors").and_then(Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

fn node<'a>(snap: &'a Snapshot, id: &str) -> Result<&'a Node, String> {
    snap.model.node(id).ok_or_else(|| trf("{} is no longer in the harness.", &[&id]))
}

fn bare_name(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, n)| n)
}

impl State {
    fn reset(&mut self) {
        let notice = std::mem::take(&mut self.view.notice);
        let toggle = self.view.toggle.take();
        *self = State { view: View { notice, toggle, ..View::default() }, ..State::default() };
    }

    /// Leave the open editor: back to the seat it was opened from, or to none.
    fn leave(&mut self) {
        match self.parent.take() {
            Some(seat) => {
                *self = *seat;
                // The list may have changed: offer what it holds now, and keep the draft.
                match crate::agentedit::merged(&self.root) {
                    Ok(reference) => self.offer(&reference),
                    Err(e) => self.view.problem = e,
                }
            }
            None => self.reset(),
        }
    }

    /// The seat's choices from `reference`, with everything the draft had chosen still chosen.
    fn offer(&mut self, reference: &Value) {
        let draft = std::mem::take(&mut self.view.roster);
        let front = self.agent_front.clone();
        self.set_roster(&draft.name, &front, reference);
        let r = &mut self.view.roster;
        for (now, was) in [(&mut r.models, &draft.models), (&mut r.efforts, &draft.efforts)] {
            let chosen = was.iter().find(|c| c.on);
            for c in now.iter_mut() {
                c.on = chosen.is_some_and(|x| x.value == c.value);
            }
            if let Some(c) = chosen.filter(|x| !now.iter().any(|c| c.value == x.value)) {
                now.push(c.clone());
            }
        }
        for c in &mut r.tools {
            if let Some(was) = draft.tools.iter().find(|x| x.value == c.value) {
                c.on = was.on;
            }
        }
        for was in draft.tools.iter().filter(|x| x.on) {
            if !r.tools.iter().any(|c| c.value == was.value) {
                r.tools.push(was.clone());
            }
        }
        r.description = draft.description;
        r.tool_search = draft.tool_search;
        r.tools_chosen_only = draft.tools_chosen_only;
    }

    /// Whether closing would lose something, saveable or not.
    fn is_dirty(&self) -> bool {
        let v = &self.view;
        v.changed
            || match v.open {
                // Changed, but not in a way that can be saved.
                Open::Steps => self.proposed().is_err(),
                Open::Roster => {
                    let had = self.agent_front.get("description").and_then(Value::as_str).unwrap_or_default();
                    self.proposed().is_err() || v.roster.description.trim() != had.trim()
                }
                Open::Reference if v.reference.op == "upsert" => {
                    let r = &v.reference;
                    let (label, note, category) = self.reference_record(self.reference_entry());
                    (self.reference_entry().is_none() && !r.id.trim().is_empty())
                        || (r.label.trim(), r.note.trim(), r.category.as_str()) != (label.trim(), note.trim(), category.as_str())
                }
                _ => false,
            }
    }

    /// The text a save would write, for the open editor.
    fn proposed(&self) -> Result<String, String> {
        match self.view.open {
            Open::Steps => self.steps.as_ref().map_or_else(|| Ok(self.original.clone()), stepedit::Editor::text),
            Open::Roster => {
                let changes = self.roster_changes();
                if changes.is_empty() {
                    return Ok(self.original.clone());
                }
                crate::agentedit::apply_frontmatter(&self.original, &changes)
            }
            Open::Instruction => Ok(crate::instruction::match_eol(&self.original, &self.view.text)),
            Open::Reference | Open::None => Ok(self.original.clone()),
        }
    }

    /// The change from `old` to `new`, in the colours of the file.
    fn change(&self, old: &str, new: &str) -> Arc<Code> {
        Arc::new(Code::of_diff(&diff(old, new, 3), old, new, Lang::of_file(&self.view.file, new)))
    }

    fn refresh(&mut self) {
        match self.proposed() {
            Ok(new) => {
                self.view.diff = self.change(&self.original, &new);
                self.view.changed = new != self.original;
            }
            Err(e) => {
                self.view.diff = Arc::default();
                self.view.changed = false;
                self.view.problem = e;
            }
        }
        if self.view.open == Open::Steps {
            self.view.steps = self.steps_view();
        }
        if self.view.open == Open::Roster {
            self.group_tools();
        }
        if self.view.open == Open::Reference {
            self.view.reference.change = self.reference_body().map(|b| pretty(&b)).unwrap_or_default();
            let rows = self.reference_rows();
            let names = [("here", tr("Added or changed here"))];
            self.view.reference.chips = chips(&rows, &self.entries.filter, tr("All"), &names);
            self.view.reference.table = table::view(&rows, &table::Query { grouped: self.entries.grouped && self.view.reference.kind == "tool", ..self.entries.clone() }, table::PAGE_SIZE);
            let have = self.reference_entry().map(|e| e.get("label").and_then(Value::as_str).unwrap_or(self.view.reference.id.trim()).to_string());
            let r = &mut self.view.reference;
            r.exists = have.is_some();
            r.source = if r.exists { source_name(rows.iter().find(|x| x.key == r.id.trim()).map_or("", |x| x.filter.as_str())) } else { String::new() };
            r.heading = have.unwrap_or_else(|| if r.kind == "tool" { tr("New tool") } else { tr("New model") });
            self.view.reference.id_problem = self.reference_problem();
            (self.view.reference.summary, self.view.changed) = self.reference_summary();
        }
        self.view.dirty = self.is_dirty();
    }

    /// The open step editor.
    pub fn steps(&self) -> Option<&stepedit::Editor> {
        self.steps.as_ref()
    }

    fn steps_view(&mut self) -> StepsView {
        let old = std::mem::take(&mut self.view.steps);
        let Some(e) = &self.steps else { return old };
        let rows = e
            .rows()
            .into_iter()
            .map(|row| {
                // The line that adds a step says to which list.
                let (heading, intro) = if row.first || row.add { e.heading(row.group) } else { ("", "") };
                StepRow { heading: heading.to_string(), intro: if row.first { intro.to_string() } else { String::new() }, row }
            })
            .collect();
        let (typing, text, caret) = e.typing().unwrap_or_default();
        StepsView {
            rows,
            body: if e.has_steps() { String::new() } else { e.body().to_string() },
            chosen: e.chosen(),
            typing,
            text: text.to_string(),
            caret,
            can_undo: e.can_undo(),
            can_redo: e.can_redo(),
            ..old
        }
    }

    fn step(&mut self, snap: &Snapshot, seq: u32, what: StepMsg) {
        let Some(e) = self.steps.as_mut() else { return };
        self.view.steps.seq = seq;
        self.view.steps.said.clear();
        self.view.steps.suggestions.clear();
        // Suggestions follow what is typed; a caret that only moves closes them.
        let was = e.typing().map(|t| t.1.to_string());
        let mut suggest = false;
        match what {
            StepMsg::Open(key) => e.open(key),
            StepMsg::Choose(key) => e.choose(key),
            StepMsg::Go(by) => e.go(by),
            StepMsg::Text { text, caret } => {
                suggest = was.is_some_and(|w| w != text);
                if self.typed.replace(std::time::Instant::now()).is_some_and(|t| t.elapsed() > TYPING_PAUSE) {
                    e.pause();
                }
                e.type_text(&text, caret);
            }
            StepMsg::Enter { text, from, to } => e.enter(&text, from, to),
            StepMsg::Backspace => e.backspace(),
            StepMsg::Leave => e.leave(),
            StepMsg::Pick(n) => {
                if let Some((_, text, caret)) = e.typing() {
                    let (ctx, found) = suggestions(snap, text, caret);
                    let done = steps::apply_completion(text, ctx.as_ref(), found.get(n));
                    e.pause();
                    e.type_text(&done.text, done.caret);
                    e.pause();
                    // A folder leads to the next level.
                    suggest = done.text.chars().nth(done.caret.wrapping_sub(1)) == Some('/');
                }
            }
            StepMsg::Quiet => self.quiet = e.typing().and_then(|(_, t, c)| steps::completion_context(t, c)).map(|c| c.start),
            StepMsg::Do { id, what } => self.view.steps.said = e.act(id, what),
            StepMsg::Drop { id, over, after } => e.drop_at(id, over, after),
            StepMsg::Undo => e.undo(),
            StepMsg::Redo => e.redo(),
        }
        if let Some((_, text, caret)) = e.typing().filter(|_| suggest) {
            let (ctx, found) = suggestions(snap, text, caret);
            let at = ctx.as_ref().map(|c| c.start);
            if at != self.quiet {
                self.quiet = None;
                self.view.steps.suggestions = found.into_iter().map(|s| s.value).collect();
                self.view.steps.eager = ctx.is_some_and(|c| c.tick || c.kind == steps::CtxKind::Mention);
            }
        }
    }

    fn roster_changes(&self) -> Map<String, Value> {
        let r = &self.view.roster;
        let mut out = Map::new();
        let cur = |k: &str| self.agent_front.get(k).cloned().unwrap_or(Value::Null);
        if let Some(m) = r.models.iter().find(|c| c.on) {
            if cur("model").as_str() != Some(m.value.as_str()) {
                out.insert("model".into(), json!(m.value));
            }
        }
        if let Some(e) = r.efforts.iter().find(|c| c.on) {
            if cur("effort").as_str() != Some(e.value.as_str()) {
                out.insert("effort".into(), json!(e.value));
            }
        }
        let tools: Vec<String> = r.tools.iter().filter(|c| c.on).map(|c| c.value.clone()).collect();
        let had: Vec<String> = match cur("tools") {
            Value::Array(a) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            Value::String(s) => s.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
            _ => Vec::new(),
        };
        if tools != had && !(tools.is_empty() && had.is_empty()) {
            out.insert("tools".into(), json!(tools));
        }
        let d = r.description.trim();
        if cur("description").as_str().map(str::trim) != Some(d) && !d.is_empty() {
            out.insert("description".into(), json!(d));
        }
        out
    }

    fn group_tools(&mut self) {
        let r = &self.view.roster;
        let category = |c: &Choice| {
            let known = self.categories.get(tool_name(&c.value)).map(String::as_str);
            known.unwrap_or(if c.value.starts_with("mcp__") { "mcp" } else { "other" }).to_string()
        };
        let mut shown: Vec<(usize, String, &Choice)> = r
            .tools
            .iter()
            .filter(|c| (c.on || !r.tools_chosen_only) && crate::table::matches(&c.label, &r.tool_search))
            .map(|c| {
                let cat = category(c);
                let at = CATEGORIES.iter().position(|k| **k == cat).unwrap_or(CATEGORIES.len() - 1);
                (at, category_name(CATEGORIES[at]), c)
            })
            .collect();
        shown.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| crate::table::natural_cmp(&a.2.label, &b.2.label)));
        let mut groups: Vec<ToolGroup> = Vec::new();
        for (_, name, c) in shown {
            match groups.last_mut() {
                Some(g) if g.name == name => g.tools.push(c.clone()),
                _ => groups.push(ToolGroup { name, tools: vec![c.clone()] }),
            }
        }
        let on = r.tools.iter().filter(|c| c.on).count();
        self.view.roster.tool_groups = groups;
        self.view.roster.tools_on = on;
    }

    /// The entry of the list that the id names.
    fn reference_entry(&self) -> Option<&Value> {
        let r = &self.view.reference;
        let (list, key) = if r.kind == "tool" { ("tools", "name") } else { ("models", "id") };
        let id = r.id.trim();
        self.reference.get("vendors")?.get(&r.vendor)?.get(list)?.as_array()?.iter().find(|e| e.get(key).and_then(Value::as_str) == Some(id))
    }

    /// Fill the fields from the entry the id names, or clear them for a new one.
    fn reference_fill(&mut self, id: &str) {
        self.view.reference.id = id.to_string();
        self.view.reference.op = "upsert".into();
        self.view.reference.picked = !id.is_empty() && self.reference_entry().is_some();
        let (label, note, category) = self.reference_record(self.reference_entry());
        let r = &mut self.view.reference;
        (r.label, r.note, r.category) = (label, note, category);
        r.rev = r.rev.wrapping_add(1);
    }

    /// The label, note and category of `entry` as the fields show them; empty ones for no entry.
    fn reference_record(&self, entry: Option<&Value>) -> (String, String, String) {
        let s = |k: &str| entry.and_then(|e| e.get(k)).and_then(Value::as_str).unwrap_or_default().to_string();
        if self.view.reference.kind != "tool" {
            return (s("label"), s("note"), String::new());
        }
        let category = s("category");
        (String::new(), said_of(&s("desc")), if category.is_empty() { "other".into() } else { category })
    }

    /// Why the id cannot be saved; "" while it is empty or fine.
    fn reference_problem(&self) -> String {
        let id = self.view.reference.id.trim();
        if id.is_empty() || crate::agentedit::check_id("model", id).is_ok() {
            return String::new();
        }
        if id.len() > crate::agentedit::SLUG_CAP {
            return trf("At most {} characters.", &[&crate::agentedit::SLUG_CAP]);
        }
        tr("Only letters, digits, dash, underscore, dot and colon.")
    }

    /// What a save would do, in words, and whether it would do anything.
    fn reference_summary(&self) -> (Vec<String>, bool) {
        let r = &self.view.reference;
        let id = r.id.trim();
        if id.is_empty() || !r.id_problem.is_empty() {
            return (Vec::new(), false);
        }
        let vendor = r.vendor_choices.iter().find(|v| v.id == r.vendor).map_or(r.vendor.as_str(), |v| v.name.as_str());
        let tool = r.kind == "tool";
        let have = self.reference_entry();
        if r.op == "delete" {
            return match have {
                None => (Vec::new(), false),
                Some(_) if tool => (vec![trf("Removes the tool {} from {}.", &[&id, &vendor])], true),
                Some(_) => (vec![trf("Removes the model {} from {}.", &[&id, &vendor])], true),
            };
        }
        let fields: &[(&str, String, String)] = &if tool {
            [("desc", tr("What it does"), r.note.trim().to_string()), ("category", tr("Group"), r.category.clone())]
        } else {
            [("label", tr("Name shown"), r.label.trim().to_string()), ("note", tr("Note"), r.note.trim().to_string())]
        };
        let said = |k: &str, v: &str| if k == "category" { category_name(v) } else { v.to_string() };
        let mut lines = Vec::new();
        for (key, name, now) in fields {
            let was = have.and_then(|e| e.get(*key)).and_then(Value::as_str).unwrap_or_default().trim();
            let was = if *key == "desc" { said_of(was) } else { was.to_string() };
            // An empty field is not written, so it changes nothing.
            if now.is_empty() || *now == was {
                continue;
            }
            lines.push(if was.is_empty() { trf("{}: {}", &[name, &said(key, now)]) } else { trf("{}: {} (was: {})", &[name, &said(key, now), &said(key, &was)]) });
        }
        let first = match (have.is_some(), tool) {
            (true, _) if lines.is_empty() => return (Vec::new(), false),
            (true, true) => trf("Changes the tool {} of {}.", &[&id, &vendor]),
            (true, false) => trf("Changes the model {} of {}.", &[&id, &vendor]),
            (false, true) => trf("Adds the tool {} to {}.", &[&id, &vendor]),
            (false, false) => trf("Adds the model {} to {}.", &[&id, &vendor]),
        };
        lines.insert(0, first);
        (lines, true)
    }

    fn reference_body(&self) -> Option<Value> {
        let r = &self.view.reference;
        if r.id.trim().is_empty() {
            return None;
        }
        let id_key = if r.kind == "tool" { "name" } else { "id" };
        let mut entry = Map::new();
        if r.op == "upsert" {
            entry.insert(id_key.into(), json!(r.id.trim()));
            // A tool has a description and a category where a model has a label and a note.
            let fields = if r.kind == "tool" { [("desc", &r.note), ("category", &r.category)] } else { [("label", &r.label), ("note", &r.note)] };
            // The shipped sentence is shown translated; saving another field must not keep it as text
            // of this folder in that language.
            let shipped = self.reference_entry().and_then(|e| e.get("desc")).and_then(Value::as_str).unwrap_or_default();
            for (key, v) in fields {
                if key == "desc" && !shipped.is_empty() && v.trim() == said_of(shipped) {
                    entry.insert(key.into(), json!(shipped));
                } else if !v.trim().is_empty() {
                    entry.insert(key.into(), json!(v.trim()));
                }
            }
        }
        Some(json!({ "op": r.op, "kind": r.kind, "vendor": r.vendor, "id": r.id.trim(), "entry": entry }))
    }

    /// The entries as a table, in the order of the list: the name, what tells it apart, and whether
    /// it is the shipped one.
    fn reference_rows(&self) -> Vec<Row> {
        let r = &self.view.reference;
        let tool = r.kind == "tool";
        let (list, key) = if tool { ("tools", "name") } else { ("models", "id") };
        let here = self.overlay.get("vendors").and_then(|v| v.get(&r.vendor)).and_then(|v| v.get(list));
        let entries = self.reference.get("vendors").and_then(|v| v.get(&r.vendor)).and_then(|v| v.get(list)).and_then(Value::as_array);
        let text = |e: &Value, k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        entries
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, e)| !text(e, key).is_empty())
            .map(|(n, e)| {
                let id = text(e, key);
                let filter = if here.and_then(|h| h.get(&id)).is_some() { "here" } else { "shipped" };
                let label = text(e, "label");
                Row {
                    cells: vec![if label.is_empty() { id.clone() } else { label }, if tool { tool_tip(&id, Some(&text(e, "desc"))) } else { id.clone() }, source_name(filter)],
                    key: id,
                    rank: n as i64,
                    filter: filter.into(),
                    group: if tool { category_name(&text(e, "category")) } else { String::new() },
                    tone: if filter == "here" { "attention" } else { "neutral" }.into(),
                    ..Row::default()
                }
            })
            .collect()
    }

    /// The list as it is on disk now.
    fn read_reference(&mut self) -> Result<(), String> {
        self.reference = crate::agentedit::merged(&self.root)?;
        self.overlay = crate::agentedit::load_overrides(&self.root);
        self.original = std::fs::read_to_string(&self.path).unwrap_or_default();
        Ok(())
    }

    /// Saved: the dialog stays, on the entry that was saved, or on a new one after a removal.
    fn reference_saved(&mut self) {
        let r = &self.view.reference;
        let id = r.id.trim().to_string();
        let said = if r.op == "delete" { trf("{} is removed.", &[&id]) } else { trf("{} is saved.", &[&id]) };
        if let Err(e) = self.read_reference() {
            self.view.problem = e;
            return;
        }
        let there = self.reference_entry().is_some();
        self.reference_fill(if there { &id } else { "" });
        self.view.reference.saved = said;
    }

    fn open_steps(&mut self, snap: &Snapshot, id: &str) -> Result<(), String> {
        let n = node(snap, id)?;
        let name = bare_name(&n.id).to_string();
        let ok = !name.is_empty()
            && !name.starts_with('.')
            && !name.contains("..")
            && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if n.kind != NodeKind::Command || !ok {
            return Err(trf("{} is not a command the step editor can open.", &[&id]));
        }
        let path = snap.root.join(".claude").join("commands").join(format!("{name}.md"));
        let path = crate::contain::writable_file(&snap.root, &path)?;
        let text = read_capped(&path)?;
        self.steps = Some(stepedit::Editor::new(steps::parse(&text)));
        self.original = text;
        self.path = path;
        self.view.open = Open::Steps;
        self.view.title = trf("Steps of /{}", &[&name]);
        self.view.file = format!(".claude/commands/{name}.md");
        Ok(())
    }

    /// The seat's fields, and what its vendor offers for each.
    fn set_roster(&mut self, name: &str, front: &Map<String, Value>, reference: &Value) {
        let s = |k: &str| front.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let model = s("model");
        let vendors = reference.get("vendors").and_then(Value::as_object).cloned().unwrap_or_default();
        // The vendor whose model list holds the seat's model; Claude Code otherwise.
        let vendor = vendors
            .iter()
            .find(|(_, v)| {
                v.get("models").and_then(Value::as_array).is_some_and(|m| m.iter().any(|x| x.get("id").and_then(Value::as_str) == Some(&model)))
            })
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| "claude-code".into());
        let vref = vendors.get(&vendor).cloned().unwrap_or(Value::Null);
        let list = |k: &str| vref.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let mut models: Vec<Choice> = vref
            .get("models")
            .and_then(Value::as_array)
            .map(|m| {
                m.iter()
                    .filter_map(|x| {
                        let id = x.get("id")?.as_str()?.to_string();
                        let label = x.get("label").and_then(Value::as_str).unwrap_or(&id).to_string();
                        Some(Choice { on: id == model, value: id, label, ..Choice::default() })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !model.is_empty() && !models.iter().any(|c| c.on) {
            models.push(Choice { value: model.clone(), label: model.clone(), on: true, ..Choice::default() });
        }
        // The vendor's own effort levels; one with none (Codex, Gemini, Z.AI) offers no effort.
        let effort = s("effort");
        let efforts = vref
            .get("efforts")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .map(|e| Choice { value: e.to_string(), label: e.to_string(), on: e == effort, ..Choice::default() })
                    .collect()
            })
            .unwrap_or_default();
        let had: Vec<String> = match front.get("tools") {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            Some(Value::String(t)) => t.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
            _ => Vec::new(),
        };
        let said: std::collections::HashMap<String, String> = list("tools")
            .iter()
            .filter_map(|x| Some((x.get("name")?.as_str()?.to_string(), x.get("desc")?.as_str()?.to_string())))
            .collect();
        let tip = |entry: &str| tool_tip(entry, said.get(tool_name(entry)).map(String::as_str));
        let mut tools: Vec<Choice> = vref
            .get("tools")
            .and_then(Value::as_array)
            .map(|m| {
                m.iter()
                    .filter_map(|x| {
                        let name = x.get("name")?.as_str()?.to_string();
                        Some(Choice { on: had.contains(&name), label: name.clone(), tip: tip(&name), value: name })
                    })
                    .collect()
            })
            .unwrap_or_default();
        // The seat's own order first, so an untouched list compares equal; then the rest.
        let mut ordered: Vec<Choice> = had
            .iter()
            .map(|h| Choice { value: h.clone(), label: h.clone(), on: true, tip: tip(h) })
            .collect();
        tools.retain(|c| !had.contains(&c.value));
        ordered.extend(tools);
        self.categories = list("tools")
            .iter()
            .filter_map(|x| Some((x.get("name")?.as_str()?.to_string(), x.get("category")?.as_str()?.to_string())))
            .collect();
        let shown = provider(&vendor, vref.get("label").and_then(Value::as_str));
        self.view.roster = RosterView {
            name: name.to_string(),
            vendor,
            models,
            efforts,
            tools: ordered,
            description: s("description"),
            vendor_name: shown.name,
            vendor_icon: shown.icon.into(),
            ..RosterView::default()
        };
    }

    fn open_roster(&mut self, snap: &Snapshot, id: &str) -> Result<(), String> {
        let n = node(snap, id)?;
        if n.kind != NodeKind::Agent {
            return Err(trf("{} is not an agent.", &[&id]));
        }
        let name = bare_name(&n.id).to_string();
        let path = crate::agentedit::resolve_agent(&snap.root, &name)?;
        let text = read_capped(&path)?;
        let front = crate::agentedit::read_frontmatter(&text)?;
        let reference = crate::agentedit::merged(&snap.root)?;
        self.set_roster(&name, &front, &reference);
        self.agent_front = front;
        self.original = text;
        self.path = path;
        self.view.open = Open::Roster;
        self.view.title = trf("Agent {}", &[&name]);
        self.view.file = format!(".claude/agents/{name}.md");
        Ok(())
    }

    /// An empty new entry of `kind` for `vendor`.
    fn set_reference(&mut self, reference: Value, kind: &str, vendor: &str) {
        let vendors = vendor_ids(&reference);
        self.view.reference = ReferenceView {
            op: "upsert".into(),
            kind: kind.into(),
            vendor: vendor.into(),
            vendor_choices: vendors
                .iter()
                .map(|id| {
                    let p = provider(id, reference["vendors"][id].get("label").and_then(Value::as_str));
                    VendorChoice { id: id.clone(), name: p.name, icon: p.icon.into() }
                })
                .collect(),
            vendors,
            rev: self.view.reference.rev,
            ..ReferenceView::default()
        };
        self.entries = table::Query::grouped();
        self.reference = reference;
        self.reference_fill("");
    }

    fn open_reference(&mut self, snap: &Snapshot) -> Result<(), String> {
        let reference = crate::agentedit::merged(&snap.root)?;
        let vendors = vendor_ids(&reference);
        let first = vendors.first().cloned().unwrap_or_default();
        self.set_reference(reference, "model", &first);
        let path = crate::agentedit::overrides_path(&snap.root);
        self.overlay = crate::agentedit::load_overrides(&snap.root);
        self.original = std::fs::read_to_string(&path).unwrap_or_default();
        self.path = path;
        self.view.open = Open::Reference;
        self.view.title = tr("Models and tools");
        self.view.file = ".claude/state/references.json".into();
        Ok(())
    }

    fn open_instruction(&mut self, snap: &Snapshot, id: &str) -> Result<(), String> {
        let n = node(snap, id)?;
        let rel = n.file.clone().ok_or_else(|| trf("{} has no file.", &[&id]))?;
        let (key, name) = match crate::instruction::from_rel(&rel) {
            Some((s, name)) => (s.key.to_string(), name),
            None => {
                let file = rel.rsplit('/').next().unwrap_or("");
                let s = crate::instruction::FILES
                    .iter()
                    .find(|s| s.nested && s.path == file && crate::instruction::nested_rel_ok(&rel, s.path))
                    .ok_or_else(|| trf("{} is not an instruction file this editor knows.", &[&rel]))?;
                (s.key.to_string(), rel.clone())
            }
        };
        let path = crate::instruction::build(&snap.root, &key, &name)?;
        let path = crate::contain::writable_file(&snap.root, &path)?;
        let text = read_capped(&path)?;
        self.view.text = text.replace("\r\n", "\n");
        self.original = text;
        self.path = path;
        self.instruction = (key, name);
        self.view.open = Open::Instruction;
        self.view.title = trf("Edit {}", &[&rel]);
        self.view.file = rel;
        Ok(())
    }

    /// The file still reads as it did when the editor opened it.
    fn unchanged_on_disk(&self) -> Result<(), String> {
        let now = std::fs::read_to_string(&self.path).unwrap_or_default();
        if now != self.original {
            return Err(tr("The file changed on disk since this editor opened it. Close the editor and open it again to edit the current text."));
        }
        Ok(())
    }

    fn save(&mut self) -> Result<String, String> {
        if !self.view.changed {
            return Err(tr("Nothing to save: the file would not change."));
        }
        match self.view.open {
            Open::Steps => {
                if let Some(e) = self.steps.as_mut() {
                    e.leave();
                }
                let out = self.proposed()?;
                let _held = crate::journal::lock(&self.root)?;
                self.unchanged_on_disk()?;
                if out.trim().is_empty() {
                    return Err(tr("refused: the command would be empty - disable it instead"));
                }
                crate::toggle::atomic_write(&self.path, &out).map_err(|e| trf("write failed: {}", &[&e]))?;
                Ok(trf("wrote {}", &[&self.view.file]))
            }
            Open::Roster => {
                self.unchanged_on_disk()?;
                let changes = self.roster_changes();
                crate::agentedit::write_agent(&self.root, &self.view.roster.name, &Value::Object(changes))
            }
            Open::Reference => {
                let body = self.reference_body().ok_or_else(|| tr("Give the entry an id first."))?;
                crate::agentedit::write_override(&self.root, &body)
            }
            Open::Instruction => {
                let _held = crate::journal::lock(&self.root)?;
                self.unchanged_on_disk()?;
                let (key, name) = &self.instruction;
                crate::instruction::write(&self.root, key, name, &self.view.text)
            }
            Open::None => Err(tr("No editor is open.")),
        }
    }

    fn prepare_toggle(&mut self, snap: &Snapshot, id: &str) -> Result<(), String> {
        let n = node(snap, id)?;
        let (kind, name) = toggle_target(n).ok_or_else(|| trf("{} cannot be switched off or on.", &[&id]))?;
        let enable = n.disabled;
        let hard = !enable && crate::toggle::is_hard(kind, &name);
        // Shown before a control is switched off; switching one on needs no warning.
        let protects = if enable { None } else { crate::toggle::soft_reason(kind, &name) };
        self.view.toggle = Some(ToggleView {
            node: n.id.clone(),
            kind: kind.into(),
            enable,
            tier: if hard { Tier::Hard } else { Tier::Soft },
            phrase: if hard { format!("disable {name}") } else { String::new() },
            protects: protects.map(tr).unwrap_or_default(),
            files: toggle_files(&snap.root, kind, &name, enable),
            name,
            reason: String::new(),
            problem: String::new(),
        });
        Ok(())
    }

    fn run_toggle(&mut self, root: &Path, typed: &str) {
        let Some(t) = self.view.toggle.as_mut() else { return };
        let phrase = if t.tier == Tier::Hard { typed } else { "" };
        match crate::toggle::toggle(root, &t.kind, &t.name, t.enable, &t.reason, true, phrase) {
            Ok(msg) => {
                self.view.notice = msg;
                self.view.toggle = None;
            }
            // The gate wants the phrase: raise the confirmation to it.
            Err(e) if e.code == 403 && !t.enable && t.tier == Tier::Soft => {
                t.tier = Tier::Hard;
                t.phrase = format!("disable {}", t.name);
                t.problem = e.msg;
            }
            Err(e) => t.problem = e.msg,
        }
    }
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(&crate::scan::sort_keys_deep(v)).unwrap_or_default()
}

/// What the caret is in the middle of, and the names, commands and paths of the graph for it.
fn suggestions(snap: &Snapshot, text: &str, caret: usize) -> (Option<steps::CompletionCtx>, Vec<steps::Suggestion>) {
    let Some(ctx) = steps::completion_context(text, caret) else { return (None, Vec::new()) };
    let nodes: Vec<steps::NodeRef> = snap
        .model
        .nodes
        .iter()
        .map(|n| steps::NodeRef { id: n.id.clone(), kind: n.kind.as_str().to_string(), file: n.file.clone().unwrap_or_default() })
        .collect();
    let found = steps::rank_suggestions(&steps::suggestions_from_graph(&nodes), &ctx, steps::RANK_LIMIT);
    (Some(ctx), found)
}

impl State {
    /// An editor or the toggle's question is open: an edit that is not written yet.
    pub fn is_open(&self) -> bool {
        self.view.open != Open::None || self.view.toggle.is_some()
    }

    /// Something was typed or chosen that is not written, here or in the seat this one was opened from.
    pub fn has_draft(&self) -> bool {
        self.view.dirty || self.parent.as_ref().is_some_and(|seat| seat.has_draft())
    }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    // Nothing here needs the environment; the change that waited for "Discard" passes it on.
    #[allow(clippy::only_used_in_recursion)]
    fn update(state: &mut State, msg: Msg, snap: &Snapshot, env: &Env) {
        state.view.problem.clear();
        let opened = |state: &mut State, r: Result<(), String>| {
            if let Err(e) = r {
                state.view.problem = e;
                state.view.open = Open::None;
            }
        };
        // Another editor over an unsaved one: the same question as closing it. Only "Models and
        // tools" keeps the seat it is opened from.
        let nested = matches!(msg, Msg::OpenReference) && state.view.open == Open::Roster;
        let opens = matches!(msg, Msg::OpenSteps(_) | Msg::OpenRoster(_) | Msg::OpenReference | Msg::OpenInstruction(_));
        if opens && !nested && state.view.dirty {
            state.next = None;
            state.view.asking = true;
            return;
        }
        // Another entry takes the place of the one in the form: what was typed there is lost, so it
        // is asked about like closing.
        let r = &state.view.reference;
        let replaces = match &msg {
            Msg::ReferencePick(id) => !r.picked || r.id != *id || r.op == "delete",
            Msg::ReferenceField { field, value } => match field.as_str() {
                "kind" => r.kind != *value,
                "vendor" => r.vendor != *value,
                _ => false,
            },
            _ => false,
        };
        if replaces && state.view.open == Open::Reference && state.view.dirty {
            state.next = Some(msg);
            state.view.asking = true;
            return;
        }
        if matches!(msg, Msg::ReferencePick(_) | Msg::ReferenceField { .. }) {
            state.view.reference.saved.clear();
        }
        match msg {
            Msg::OpenReference if nested => {
                let seat = std::mem::take(state);
                state.root = snap.root.clone();
                let r = state.open_reference(snap);
                match r {
                    Ok(()) => {
                        state.parent = Some(Box::new(seat));
                        state.view.nested = true;
                    }
                    Err(e) => {
                        *state = seat;
                        state.view.problem = e;
                    }
                }
            }
            Msg::OpenSteps(id) => {
                state.reset();
                state.root = snap.root.clone();
                let r = state.open_steps(snap, &id);
                opened(state, r);
            }
            Msg::OpenRoster(id) => {
                state.reset();
                state.root = snap.root.clone();
                let r = state.open_roster(snap, &id);
                opened(state, r);
            }
            Msg::OpenReference => {
                state.reset();
                state.root = snap.root.clone();
                let r = state.open_reference(snap);
                opened(state, r);
            }
            Msg::OpenInstruction(id) => {
                state.reset();
                state.root = snap.root.clone();
                let r = state.open_instruction(snap, &id);
                opened(state, r);
            }
            Msg::Step { seq, what } => state.step(snap, seq, what),
            Msg::StepsKeep => match read_capped(&state.path) {
                Ok(text) => state.original = text,
                Err(e) => state.view.problem = e,
            },
            Msg::StepsAgain => {
                let seq = state.view.steps.seq;
                match read_capped(&state.path) {
                    Ok(text) => {
                        state.steps = Some(stepedit::Editor::new(steps::parse(&text)));
                        state.original = text;
                        state.view.steps = StepsView { seq, ..StepsView::default() };
                    }
                    Err(e) => state.view.problem = e,
                }
            }
            Msg::RosterModel(m) => {
                for c in &mut state.view.roster.models {
                    c.on = c.value == m;
                }
            }
            Msg::RosterEffort(e) => {
                for c in &mut state.view.roster.efforts {
                    c.on = c.value == e;
                }
            }
            Msg::RosterTool { name, on } => {
                if let Some(c) = state.view.roster.tools.iter_mut().find(|c| c.value == name) {
                    c.on = on;
                }
            }
            Msg::RosterToolSearch(q) => state.view.roster.tool_search = q,
            Msg::RosterToolsChosen(on) => state.view.roster.tools_chosen_only = on,
            Msg::RosterDescription(d) => state.view.roster.description = d,
            // The one in the form already, with nothing to lose: it stays.
            Msg::ReferencePick(_) if !replaces => {}
            Msg::ReferencePick(id) => state.reference_fill(&id),
            Msg::ReferenceTable(m) => state.entries.update(m),
            Msg::ReferenceField { field, value } => {
                let r = &mut state.view.reference;
                match field.as_str() {
                    "op" if matches!(value.as_str(), "upsert" | "delete") => {
                        r.op = value;
                        // Only an entry that is there can be removed.
                        if r.op == "delete" && state.reference_entry().is_none() {
                            state.reference_fill("");
                        }
                    }
                    "kind" if matches!(value.as_str(), "model" | "tool") && r.kind != value => {
                        r.kind = value;
                        state.entries = table::Query::grouped();
                        state.reference_fill("");
                    }
                    "vendor" if r.vendors.contains(&value) && r.vendor != value => {
                        r.vendor = value;
                        state.entries = table::Query::grouped();
                        state.reference_fill("");
                    }
                    "category" if CATEGORIES.contains(&value.as_str()) => r.category = value,
                    "id" => r.id = value,
                    "label" => r.label = value,
                    "note" => r.note = value,
                    _ => {}
                }
            }
            Msg::InstructionText(t) => state.view.text = t,
            Msg::Toggle(id) => {
                if let Err(e) = state.prepare_toggle(snap, &id) {
                    state.view.notice = e;
                }
            }
            Msg::ToggleReason(r) => {
                if let Some(t) = state.view.toggle.as_mut() {
                    t.reason = r.replace(['\r', '\n'], " ");
                }
            }
            Msg::ToggleConfirm(typed) => state.run_toggle(&snap.root, &typed),
            Msg::ToggleCancel => state.view.toggle = None,
            Msg::Save => match state.save() {
                Ok(_) if state.view.open == Open::Reference => state.reference_saved(),
                Ok(msg) => {
                    // What was saved is no draft any more; the seat behind it still is.
                    state.leave();
                    state.view.notice = msg;
                }
                Err(e) => state.view.problem = e,
            },
            Msg::Close if state.view.open != Open::None && state.view.dirty => {
                state.next = None;
                state.view.asking = true;
            }
            Msg::Discard if state.next.is_some() => {
                state.view.asking = false;
                state.reference_fill("");
                state.refresh();
                if let Some(m) = state.next.take() {
                    Page::update(state, m, snap, env);
                }
            }
            Msg::Close | Msg::Discard => state.leave(),
            Msg::KeepEditing => {
                state.next = None;
                state.view.asking = false;
            }
            Msg::Dismiss => state.view.notice.clear(),
        }
        if state.view.open != Open::None {
            let problem = std::mem::take(&mut state.view.problem);
            state.refresh();
            if state.view.problem.is_empty() {
                state.view.problem = problem;
            }
        }
    }

    fn build(_snap: &Snapshot, state: &State, _env: &Env) -> View {
        let mut v = state.view.clone();
        // A folder that changed is built again, so this is seen when it happens and not at the save.
        if v.open == Open::Steps && !state.path.as_os_str().is_empty() {
            if let Ok(now) = read_capped(&state.path) {
                if now != state.original {
                    v.steps.stale = true;
                    v.changed = false;
                    v.diff = state.proposed().map(|t| state.change(&now, &t)).unwrap_or_default();
                }
            }
        }
        v
    }

    fn placeholder(_p: Placeholder) -> View {
        View::default()
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", || preset_steps(false)),
            ("error", || {
                let mut v = preset_steps(true);
                v.problem = tr("The file changed on disk since this editor opened it. Close the editor and open it again to edit the current text.");
                v
            }),
            ("steps", || preset_steps(true)),
            ("roster", preset_roster),
            ("instruction", preset_instruction),
            // As long as real ones are, with tools of MCP servers and one nobody knows.
            ("roster-long", || {
                let mut st = roster_state();
                let front = crate::agentedit::read_frontmatter(LONG_SEAT).unwrap_or_default();
                st.original = LONG_SEAT.to_string();
                st.agent_front = front.clone();
                st.view.title = trf("Agent {}", &[&"security-reviewer"]);
                st.view.file = ".claude/agents/security-reviewer.md".into();
                st.set_roster("security-reviewer", &front, &crate::agentedit::seed_value().unwrap_or(Value::Null));
                st.refresh();
                st.view
            }),
            ("roster-chosen", || {
                let mut st = roster_state();
                st.view.roster.tools_chosen_only = true;
                st.refresh();
                st.view
            }),
            ("roster-search", || {
                let mut st = roster_state();
                st.view.roster.tool_search = "web".into();
                st.refresh();
                st.view
            }),
            ("reference", || preset_reference("upsert", "model", "gemini-cli", "gemini-4-pro", "Gemini 4 Pro", "added by hand until the list ships it")),
            ("reference-change", || preset_reference("upsert", "tool", "claude-code", "WebFetch", "", "Reads one page of the web")),
            ("reference-remove", || preset_reference("delete", "model", "openai-codex", "gpt-5.4-mini", "", "")),
            ("reference-empty", || preset_reference("upsert", "model", "zai-glm", "", "", "")),
            ("discard", || {
                let mut v = preset_roster();
                v.asking = true;
                v
            }),
            ("toggle-hard", || preset_toggle("hook", "protect-secrets", true)),
            ("toggle-soft", || preset_toggle("rule", "testing", false)),
        ]
    }
}

const DEPLOY: &str = include_str!("../../../../tests/fixture/.claude/commands/deploy.md");
const APP_DEV: &str = include_str!("../../../../tests/fixture/.claude/agents/app-dev.md");
const AGENTS: &str = include_str!("../../../../tests/fixture/AGENTS.md");

fn steps_state() -> State {
    let mut st = State { original: DEPLOY.to_string(), steps: Some(stepedit::Editor::new(steps::parse(DEPLOY))), ..State::default() };
    st.view.open = Open::Steps;
    st
}

fn preset_steps(edited: bool) -> View {
    let mut st = steps_state();
    st.view.title = trf("Steps of /{}", &[&"deploy"]);
    st.view.file = ".claude/commands/deploy.md".into();
    if edited {
        if let Some(e) = st.steps.as_mut() {
            e.act(1, Do::Down);
            e.act(3, Do::Off);
            e.open(5);
            let text = "Deploy from the merged commit with `check";
            e.type_text(text, text.len());
        }
        st.view.steps.suggestions = vec!["check-env".into(), "check-board".into()];
        st.view.steps.eager = true;
    }
    st.refresh();
    st.view
}

const LONG_SEAT: &str = "---\nname: security-reviewer\ndescription: Reviews a change for security before it is merged. Use it after every change to authentication, authorization, session handling, file upload, payment, personal data, or anything that builds a query, a shell command or a path from what a user sent. It reads the diff and the code around it, follows each input from where it enters to where it is used, and reports only what it can show with a file and a line. It does not edit code and does not run the application. It compares the change with the rules in .claude/rules/security.md and with the findings of earlier reviews, says which of them are fixed, and marks each new one as high, medium or low with the reason. Do not use it for style, naming or performance: code-reviewer does that.\nmodel: opus\neffort: high\nmaxTurns: 30\ntools: Read, Grep, Glob, Agent(code-reviewer), mcp__github__get_pull_request, mcp__sentry, Teleport\n---\nbody\n";

fn roster_state() -> State {
    let front = crate::agentedit::read_frontmatter(APP_DEV).unwrap_or_default();
    let mut st = State { original: APP_DEV.to_string(), ..State::default() };
    st.set_roster("app-dev", &front, &crate::agentedit::seed_value().unwrap_or(Value::Null));
    st.agent_front = front;
    st.view.open = Open::Roster;
    st.view.title = trf("Agent {}", &[&"app-dev"]);
    st.view.file = ".claude/agents/app-dev.md".into();
    for c in &mut st.view.roster.models {
        c.on = c.value == "opus";
    }
    for c in &mut st.view.roster.tools {
        c.on = c.on || ["Edit", "Write", "Grep"].contains(&c.value.as_str());
    }
    st
}

fn preset_roster() -> View {
    let mut st = roster_state();
    st.refresh();
    st.view
}

fn preset_instruction() -> View {
    let mut st = State { original: AGENTS.to_string(), ..State::default() };
    st.view.open = Open::Instruction;
    st.view.title = trf("Edit {}", &[&"AGENTS.md"]);
    st.view.file = "AGENTS.md".into();
    st.view.text = AGENTS.replace("\r\n", "\n").replacen("# ", "# Contract: ", 1);
    st.refresh();
    st.view
}

fn preset_reference(op: &str, kind: &str, vendor: &str, id: &str, label: &str, note: &str) -> View {
    let mut st = State::default();
    st.view.open = Open::Reference;
    st.view.title = tr("Models and tools");
    st.view.file = ".claude/state/references.json".into();
    st.set_reference(crate::agentedit::seed_value().unwrap_or(Value::Null), kind, vendor);
    st.reference_fill(id);
    // One entry changed here, so both kinds of source are in the picture.
    st.overlay = json!({ "vendors": { vendor: { "models": { "gpt-5.4-mini": {} }, "tools": { "WebFetch": {} } } } });
    let r = &mut st.view.reference;
    r.op = op.into();
    if !label.is_empty() {
        r.label = label.into();
    }
    if !note.is_empty() {
        r.note = note.into();
    }
    st.refresh();
    st.view
}

fn preset_toggle(kind: &str, name: &str, hard: bool) -> View {
    let dir = dir_of(kind);
    let ext = if kind == "hook" { "sh" } else { "md" };
    let mut files = vec![trf("move {} to {}", &[&format!(".claude/{dir}/{name}.{ext}"), &format!(".claude/disabled/{dir}/{name}.{ext}")])];
    if kind == "hook" {
        files.push(".claude/settings.json".into());
    }
    files.push(".claude/disabled.json".into());
    View {
        toggle: Some(ToggleView {
            node: format!("{kind}:{name}"),
            kind: kind.into(),
            name: name.into(),
            enable: false,
            tier: if hard { Tier::Hard } else { Tier::Soft },
            phrase: if hard { format!("disable {name}") } else { String::new() },
            protects: crate::toggle::soft_reason(kind, name).map(tr).unwrap_or_default(),
            files,
            reason: String::new(),
            problem: String::new(),
        }),
        ..View::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_shows_only_the_change_with_context() {
        let old = (1..=20).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let new = old.replace("line 10", "line ten");
        let d = diff(&old, &new, 2);
        let kinds: Vec<DiffKind> = d.iter().map(|l| l.kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == DiffKind::Removed).count(), 1);
        assert_eq!(kinds.iter().filter(|k| **k == DiffKind::Added).count(), 1);
        assert_eq!(kinds.first(), Some(&DiffKind::Skipped));
        assert_eq!(kinds.last(), Some(&DiffKind::Skipped));
        assert!(diff("a\nb\n", "a\nb\n", 3).is_empty());
        assert_eq!(diff("a\n", "a\r\n", 3)[0].kind, DiffKind::Skipped);
        let order: Vec<DiffKind> = diff("x\nold\ny\n", "x\nnew\ny\n", 1).iter().map(|l| l.kind).collect();
        assert_eq!(order, [DiffKind::Same, DiffKind::Removed, DiffKind::Added, DiffKind::Same]);
    }

    fn field(st: &mut State, f: &str, v: &str) {
        let env = Env::new(std::sync::Arc::new(crate::config::Config::default()));
        Page::update(st, Msg::ReferenceField { field: f.into(), value: v.into() }, &Snapshot::empty(), &env);
    }

    fn reference() -> State {
        let mut st = State::default();
        st.view.open = Open::Reference;
        st.set_reference(crate::agentedit::seed_value().unwrap(), "model", "claude-code");
        st
    }

    #[test]
    fn another_vendor_or_kind_starts_a_new_entry() {
        let env = Env::new(std::sync::Arc::new(crate::config::Config::default()));
        let mut st = reference();
        Page::update(&mut st, Msg::ReferencePick("fable".into()), &Snapshot::empty(), &env);
        assert_eq!((st.view.reference.id.as_str(), st.view.reference.label.as_str()), ("fable", "Claude Fable"));
        assert!(st.view.reference.exists && !st.view.changed, "a picked entry is not a change yet");
        let rev = st.view.reference.rev;
        field(&mut st, "vendor", "gemini-cli");
        let r = &st.view.reference;
        assert_eq!((r.id.as_str(), r.label.as_str(), r.note.as_str()), ("", "", ""), "the id of another vendor stayed");
        assert!(r.rev != rev && r.summary.is_empty() && !st.view.changed);
        field(&mut st, "id", "gemini-9");
        // What was typed is asked about first, and kept when the user says so.
        field(&mut st, "kind", "tool");
        assert!(st.view.asking && st.view.reference.kind == "model" && st.view.reference.id == "gemini-9");
        let does = |st: &mut State, m: Msg| Page::update(st, m, &Snapshot::empty(), &env);
        does(&mut st, Msg::KeepEditing);
        assert!(!st.view.asking && st.view.reference.id == "gemini-9");
        field(&mut st, "kind", "tool");
        does(&mut st, Msg::Discard);
        assert!(!st.view.asking && st.view.open == Open::Reference, "the dialog was closed instead");
        assert_eq!((st.view.reference.kind.as_str(), st.view.reference.id.as_str()), ("tool", ""));
        // Closing after that is only asked for by something new, and closes.
        does(&mut st, Msg::ReferencePick("read_file".into()));
        assert!(!st.view.asking);
        does(&mut st, Msg::Close);
        assert_eq!(st.view.open, Open::None);
        let mut st = reference();
        field(&mut st, "kind", "tool");
        // The same choice again keeps what was typed.
        field(&mut st, "id", "a_tool");
        field(&mut st, "kind", "tool");
        assert_eq!(st.view.reference.id, "a_tool");
    }

    #[test]
    fn the_list_says_where_an_entry_comes_from_and_a_pick_never_drops_an_edit() {
        let env = Env::new(std::sync::Arc::new(crate::config::Config::default()));
        let does = |st: &mut State, m: Msg| Page::update(st, m, &Snapshot::empty(), &env);
        let mut st = reference();
        st.overlay = json!({ "vendors": { "claude-code": { "models": { "fable": { "label": "Claude Fable" } } } } });
        does(&mut st, Msg::ReferencePick("fable".into()));
        let r = &st.view.reference;
        let line = |id: &str| r.table.lines.iter().find(|l| l.key == id).unwrap().cells.clone();
        assert_eq!(line("fable"), ["Claude Fable".to_string(), "fable".into(), tr("This folder")]);
        assert_eq!(line("opus")[2], tr("Shipped"));
        assert_eq!((r.heading.as_str(), r.source.as_str(), r.picked), ("Claude Fable", tr("This folder").as_str(), true));
        assert_eq!(r.chips.iter().map(|c| c.count).collect::<Vec<_>>(), [r.table.total, 1]);
        assert!(!r.table.grouped, "models have no groups");
        // Half an edit, then a click on another line: asked, not lost.
        field(&mut st, "label", "Something else");
        does(&mut st, Msg::ReferencePick("opus".into()));
        assert!(st.view.asking && st.view.reference.label == "Something else");
        does(&mut st, Msg::Discard);
        assert_eq!((st.view.reference.id.as_str(), st.view.asking, st.view.dirty), ("opus", false, false));
        // The line that is open already is no other entry.
        field(&mut st, "note", "mine");
        does(&mut st, Msg::ReferencePick("opus".into()));
        assert!(!st.view.asking && st.view.reference.note == "mine");
        // Tools are grouped by what they do, and searched by it.
        let mut st = reference();
        field(&mut st, "kind", "tool");
        assert!(st.view.reference.table.grouped && st.view.reference.table.lines[0].group);
        does(&mut st, Msg::ReferenceTable(table::Msg::Search("webfetch".into())));
        assert_eq!(st.view.reference.table.matched, 1);
    }

    #[test]
    fn the_change_is_told_in_words_and_a_tool_keeps_its_own_fields() {
        let mut st = reference();
        field(&mut st, "vendor", "gemini-cli");
        field(&mut st, "id", "gemini-9");
        field(&mut st, "label", "Gemini 9");
        assert_eq!(st.view.reference.summary, ["Adds the model gemini-9 to Gemini.", "Name shown: Gemini 9"]);
        field(&mut st, "id", "gemini-2.5-pro");
        assert_eq!(st.view.reference.summary, ["Changes the model gemini-2.5-pro of Gemini.", "Name shown: Gemini 9 (was: Gemini 2.5 Pro)"]);
        field(&mut st, "op", "delete");
        assert_eq!((st.view.reference.summary[0].as_str(), st.view.changed), ("Removes the model gemini-2.5-pro from Gemini.", true));
        let mut st = reference();
        field(&mut st, "vendor", "gemini-cli");
        field(&mut st, "kind", "tool");
        field(&mut st, "id", "my_tool");
        field(&mut st, "note", "Does a thing");
        field(&mut st, "category", "web");
        let body = st.reference_body().unwrap();
        assert_eq!(body["entry"], json!({ "name": "my_tool", "desc": "Does a thing", "category": "web" }), "the overlay keeps only these fields of a tool");
        // Nothing to remove: the id is not in the list.
        field(&mut st, "op", "delete");
        assert!(st.view.reference.id.is_empty() && !st.view.changed);
    }

    /// A repository with one seat, and the seat open in the editor.
    fn seat() -> (crate::testkit::Sandbox, Snapshot, State) {
        let dir = crate::testkit::Sandbox::new();
        let root = dir.dir.join("repo");
        let agents = root.join(".claude/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(agents.join("app-dev.md"), APP_DEV).unwrap();
        let snap = Snapshot { root, ..Snapshot::empty() };
        let mut st = roster_state();
        st.root = snap.root.clone();
        st.path = agents.join("app-dev.md");
        // As the file has it: `roster_state` ticks more.
        st.set_roster("app-dev", &st.agent_front.clone(), &crate::agentedit::seed_value().unwrap());
        st.refresh();
        (dir, snap, st)
    }

    fn does(st: &mut State, snap: &Snapshot, m: Msg) {
        let env = Env::new(std::sync::Arc::new(crate::config::Config::default()));
        Page::update(st, m, snap, &env);
    }

    #[test]
    fn models_and_tools_gives_the_unsaved_seat_back() {
        let (_dir, snap, mut st) = seat();
        assert!(!st.view.dirty && !st.view.changed);
        does(&mut st, &snap, Msg::RosterDescription("Another description".into()));
        does(&mut st, &snap, Msg::RosterTool { name: "WebFetch".into(), on: true });
        let draft = st.view.roster.clone();
        // Cancelled: nothing of the seat moved.
        does(&mut st, &snap, Msg::OpenReference);
        assert_eq!(st.view.open, Open::Reference, "{}", st.view.problem);
        does(&mut st, &snap, Msg::Close);
        assert_eq!((st.view.open, &st.view.roster), (Open::Roster, &draft));
        // Saved: the new model is offered, and the draft is still there.
        does(&mut st, &snap, Msg::OpenReference);
        for (f, v) in [("vendor", "claude-code"), ("id", "opus-next"), ("label", "Opus Next")] {
            does(&mut st, &snap, Msg::ReferenceField { field: f.into(), value: v.into() });
        }
        does(&mut st, &snap, Msg::Save);
        // It stays on the saved entry, says so, and lists it as this folder's own.
        let r = &st.view.reference;
        assert_eq!((st.view.open, r.id.as_str(), st.view.dirty), (Open::Reference, "opus-next", false), "{}", st.view.problem);
        assert!(r.saved.contains("opus-next") && r.source == tr("This folder"));
        does(&mut st, &snap, Msg::Close);
        let r = &st.view.roster;
        assert_eq!(st.view.open, Open::Roster, "{}", st.view.problem);
        assert!(r.models.iter().any(|m| m.label == "Opus Next"), "the new model is not offered");
        assert_eq!(r.models.iter().filter(|m| m.on).collect::<Vec<_>>(), draft.models.iter().filter(|m| m.on).collect::<Vec<_>>());
        assert_eq!((r.description.as_str(), &r.tools), ("Another description", &draft.tools));
        assert!(st.view.changed && st.view.dirty);
        // And the seat itself still saves.
        does(&mut st, &snap, Msg::Save);
        assert_eq!(st.view.open, Open::None, "{}", st.view.problem);
        assert!(std::fs::read_to_string(snap.root.join(".claude/agents/app-dev.md")).unwrap().contains("Another description"));
    }

    #[test]
    fn a_changed_draft_is_never_dropped_without_asking() {
        // One sandbox at a time: they are serialised by a lock.
        {
            let (_dir, snap, mut st) = seat();
            does(&mut st, &snap, Msg::Close);
            assert_eq!(st.view.open, Open::None, "an unchanged editor closes at once");
        }
        let (_dir, snap, mut st) = seat();
        does(&mut st, &snap, Msg::RosterDescription("Changed".into()));
        does(&mut st, &snap, Msg::Close);
        assert!(st.view.asking && st.view.open == Open::Roster);
        does(&mut st, &snap, Msg::KeepEditing);
        assert!(!st.view.asking && st.view.roster.description == "Changed");
        does(&mut st, &snap, Msg::OpenInstruction("instruction:AGENTS.md".into()));
        assert!(st.view.asking && st.view.open == Open::Roster, "another editor replaced the draft");
        does(&mut st, &snap, Msg::Discard);
        assert_eq!((st.view.open, st.view.asking), (Open::None, false));

        // A draft that cannot be saved is a draft too.
        let mut st = reference();
        field(&mut st, "note", "half an entry");
        assert!(st.view.dirty && !st.view.changed);
        field(&mut st, "note", "");
        assert!(!st.view.dirty);
        field(&mut st, "id", "not an id");
        assert!(st.view.dirty && !st.view.changed && !st.view.reference.id_problem.is_empty());

        let mut st = steps_state();
        let step = |st: &mut State, what| does(st, &snap, Msg::Step { seq: 1, what });
        step(&mut st, StepMsg::Open(1));
        assert!(!st.view.dirty, "opening a step is no change");
        step(&mut st, StepMsg::Text { text: "Typed".into(), caret: 5 });
        assert!(st.view.dirty && st.view.changed, "text typed into a step is lost on close");
        step(&mut st, StepMsg::Undo);
        assert!(!st.view.dirty && !st.view.changed, "undone to the start, and it can be saved");
        step(&mut st, StepMsg::Leave);
        step(&mut st, StepMsg::Do { id: 1, what: Do::Off });
        step(&mut st, StepMsg::Open(1));
        step(&mut st, StepMsg::Text { text: "a --> b".into(), caret: 7 });
        assert!(st.view.dirty && !st.view.changed && st.view.problem.contains("-->"), "{}", st.view.problem);
        does(&mut st, &snap, Msg::Close);
        assert!(st.view.asking);
    }

    #[test]
    fn suggestions_come_at_the_caret_and_stay_closed_when_closed() {
        let sb = crate::testkit::Sandbox::new();
        let snap = crate::snapshot::SnapshotService::open(&sb.repo("fixture")).unwrap().current();
        let mut st = steps_state();
        let step = |st: &mut State, what| does(st, &snap, Msg::Step { seq: 7, what });
        let say = |t: &str, at: &str| StepMsg::Text { text: t.into(), caret: t[..t.find(at).unwrap() + at.len()].chars().count() };
        step(&mut st, StepMsg::Open(1));
        // In the middle of the text, after characters of more than one byte.
        step(&mut st, say("\u{65e5}\u{672c} `app-d now", "`app-d"));
        assert_eq!(st.view.steps.suggestions.first().map(String::as_str), Some("app-dev"));
        assert!(st.view.steps.eager && st.view.steps.seq == 7);
        step(&mut st, StepMsg::Pick(0));
        assert_eq!((st.view.steps.text.as_str(), st.view.steps.caret), ("\u{65e5}\u{672c} `app-dev` now", 12));
        assert!(st.view.steps.suggestions.is_empty());
        step(&mut st, say("see `ap", "`ap"));
        assert!(!st.view.steps.suggestions.is_empty());
        step(&mut st, StepMsg::Quiet);
        step(&mut st, say("see `app", "`app"));
        assert!(st.view.steps.suggestions.is_empty(), "closed, and back with the next letter");
        step(&mut st, say("see `app` or @", "@"));
        assert!(!st.view.steps.suggestions.is_empty());
        step(&mut st, say("run /dep", "/dep"));
        assert!(!st.view.steps.suggestions.is_empty() && !st.view.steps.eager, "Enter would take a command nobody chose");
    }

    #[test]
    fn the_tools_are_grouped_searched_and_counted() {
        let mut st = roster_state();
        st.refresh();
        let total = |v: &View| v.roster.tool_groups.iter().map(|g| g.tools.len()).sum::<usize>();
        assert!(st.view.roster.tools.len() >= 40, "the preset is smaller than a real seat");
        assert_eq!(total(&st.view), st.view.roster.tools.len(), "a tool is missing from the groups");
        assert_eq!(st.view.roster.tool_groups[0].name, "Reading");
        for g in &st.view.roster.tool_groups {
            assert!(g.tools.windows(2).all(|w| crate::table::natural_cmp(&w[0].label, &w[1].label).is_lt()), "{} is not in order", g.name);
        }
        st.view.roster.tools_chosen_only = true;
        st.refresh();
        assert_eq!(total(&st.view), st.view.roster.tools_on);
        assert!(st.view.roster.tools_on > 0);
        st.view.roster.tools_chosen_only = false;
        st.view.roster.tool_search = "WEB".into();
        st.refresh();
        let names: Vec<&str> = st.view.roster.tool_groups.iter().flat_map(|g| g.tools.iter().map(|t| t.label.as_str())).collect();
        assert_eq!(names, ["WebFetch", "WebSearch"]);
    }

    /// Every tool the app ships has a sentence of its own and a group (in Japanese:
    /// tests/tool_text_test.rs).
    #[test]
    fn every_shipped_tool_says_what_it_does() {
        let seed = crate::agentedit::seed_value().unwrap();
        let mut n = 0;
        for (vendor, v) in seed["vendors"].as_object().unwrap() {
            for t in v["tools"].as_array().into_iter().flatten() {
                let (name, desc) = (t["name"].as_str().unwrap(), t["desc"].as_str().unwrap_or_default());
                assert!(desc.ends_with('.') && !desc.contains(['`', '\n']) && !desc.contains("See "), "{vendor} {name}: not one plain sentence: {desc}");
                assert!(CATEGORIES.contains(&t["category"].as_str().unwrap()), "{vendor} {name}: no such group");
                n += 1;
            }
        }
        assert!(n >= 90, "only {n} tools were looked at");
        let mut st = roster_state();
        st.refresh();
        assert!(st.view.roster.tools.iter().all(|t| !t.tip.is_empty()));
        // A long rest is a list nobody reads.
        let rest = st.view.roster.tool_groups.last().unwrap();
        assert!(rest.name == "Other tools" && rest.tools.len() <= 4, "{} holds {}", rest.name, rest.tools.len());
    }

    /// Another group for a shipped tool keeps the shipped sentence, whatever language it is shown in.
    #[test]
    fn a_shipped_sentence_is_saved_as_it_was_shipped() {
        let mut st = State { reference: crate::agentedit::seed_value().unwrap(), ..State::default() };
        st.view.reference.kind = "tool".into();
        st.view.reference.vendor = "claude-code".into();
        st.reference_fill("Bash");
        assert_eq!(st.view.reference.note, "Runs shell commands in your environment.");
        st.view.reference.category = "other".into();
        let (lines, changed) = st.reference_summary();
        assert!(changed && lines.len() == 2, "only the group changes: {lines:?}");
        assert_eq!(st.reference_body().unwrap()["entry"]["desc"], "Runs shell commands in your environment.");
    }

    #[test]
    fn a_tool_that_is_not_shipped_says_where_it_comes_from() {
        assert_eq!(tool_tip("mcp__github__create_issue", None), "A tool of the MCP server github.");
        assert_eq!(tool_tip("mcp__github", None), "All tools of the MCP server github.");
        assert_eq!(tool_tip("mcp__github__*", None), "All tools of the MCP server github.");
        assert_eq!(tool_tip("Teleport", None), "Harness View does not know this tool.");
        assert_eq!(tool_tip("Teleport", Some("Moves the team.")), "Moves the team.");
        let seed = crate::agentedit::seed_value().unwrap();
        let front = crate::agentedit::read_frontmatter("---\nname: a\ntools: Agent(reviewer), mcp__github__create_issue\n---\nbody\n").unwrap();
        let mut st = State::default();
        st.view.open = Open::Roster;
        st.set_roster("a", &front, &seed);
        st.refresh();
        let of = |name: &str| st.view.roster.tool_groups.iter().find(|g| g.tools.iter().any(|t| t.value == name)).unwrap();
        assert_eq!((of("Agent(reviewer)").name.as_str(), of("mcp__github__create_issue").name.as_str()), ("Agents", "MCP servers"));
        assert!(of("Agent(reviewer)").tools.iter().all(|t| !t.tip.contains("does not know")));
    }

    #[test]
    fn every_preset_builds() {
        for (name, f) in Page::presets() {
            let v = f();
            if *name == "steps" {
                assert!(v.changed && !v.diff.is_empty(), "{name}");
            }
        }
    }
}
