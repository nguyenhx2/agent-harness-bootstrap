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

use super::{Env, PageView, Placeholder};
use crate::i18n::{tr, trf};
use crate::model::{Node, NodeKind};
use crate::snapshot::Snapshot;
use crate::steps;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub enum Msg {
    /// Open the step editor for a command node.
    OpenSteps(String),
    StepMove { group: usize, from: usize, to: usize },
    StepEnabled { group: usize, index: usize, on: bool },
    StepRetitle { group: usize, index: usize, text: String },
    /// The text typed into the new-step box (completion follows its end).
    InsertText(String),
    /// Complete the new-step text with suggestion `n` of the current list.
    PickSuggestion(usize),
    /// Insert the new-step text into `group` at `index`.
    StepInsert { group: usize, index: usize },
    /// Open the roster editor for an agent node.
    OpenRoster(String),
    RosterModel(String),
    RosterEffort(String),
    RosterTool { name: String, on: bool },
    RosterDescription(String),
    /// Open the reference editor (the model and tool lists the roster picks from).
    OpenReference,
    /// A field of the reference change: op, kind, vendor, id, label, note.
    ReferenceField { field: String, value: String },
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
    Close,
    /// Forget the last result message.
    Dismiss,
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
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepRow {
    pub group: usize,
    pub index: usize,
    pub num: String,
    /// The step's source text, what the retitle box starts from.
    pub text: String,
    /// The text as it reads: a line break the author made only to wrap the source is a space.
    pub shown: String,
    pub enabled: bool,
    /// False when the step holds the comment terminator and so cannot be switched off.
    pub can_disable: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepGroup {
    pub heading: String,
    pub intro: String,
    pub steps: Vec<StepRow>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepsView {
    pub groups: Vec<StepGroup>,
    /// The command has no numbered list: its prose, shown as it is.
    pub body: String,
    pub insert_text: String,
    pub suggestions: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub on: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RosterView {
    pub name: String,
    pub vendor: String,
    pub models: Vec<Choice>,
    pub efforts: Vec<Choice>,
    pub tools: Vec<Choice>,
    pub description: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReferenceView {
    pub op: String,
    pub kind: String,
    pub vendor: String,
    pub id: String,
    pub label: String,
    pub note: String,
    pub vendors: Vec<String>,
    /// The entries of the chosen vendor and kind, for picking one to edit or delete.
    pub entries: Vec<Choice>,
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
    /// What it protects, for a protected item; "".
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
    pub diff: Vec<DiffLine>,
    pub changed: bool,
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
    parsed: Option<steps::Parsed>,
    agent_front: Map<String, Value>,
    reference: Value,
    instruction: (String, String),
    view: View,
}

pub struct Page;

/// Largest file an editor opens: the caps of the writers it saves through.
pub const EDIT_CAP: u64 = 512 * 1024;

/// The items `toggle::toggle` refuses to disable without the typed phrase. A guess for the plan
/// only; the gate decides, and a test proves this list and the gate agree.
pub const HARD: &[(&str, &str)] = &[
    ("hook", "protect-secrets"),
    ("hook", "guard-agent-spawn"),
    ("hook", "protect-harness"),
    ("rule", "security-privacy"),
    ("rule", "agent-guardrails"),
    ("command", "review-changes"),
    ("agent", "orchestrator"),
    ("agent", "code-reviewer"),
    ("agent", "security-reviewer"),
    ("agent", "reviewer"),
    ("agent", "spec-guardian"),
];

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
                mid.push(DiffLine { kind: DiffKind::Same, text: am[i].to_string() });
                i += 1;
                j += 1;
            } else if i < n && (j == m || t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1]) {
                // A removal before the addition that replaces it, as a unified diff reads.
                mid.push(DiffLine { kind: DiffKind::Removed, text: am[i].to_string() });
                i += 1;
            } else {
                mid.push(DiffLine { kind: DiffKind::Added, text: bm[j].to_string() });
                j += 1;
            }
        }
    } else {
        mid.extend(am.iter().map(|l| DiffLine { kind: DiffKind::Removed, text: l.to_string() }));
        mid.extend(bm.iter().map(|l| DiffLine { kind: DiffKind::Added, text: l.to_string() }));
    }
    let mut all: Vec<DiffLine> = a[..pre].iter().map(|l| DiffLine { kind: DiffKind::Same, text: l.to_string() }).collect();
    all.extend(mid);
    all.extend(a[a.len() - suf..].iter().map(|l| DiffLine { kind: DiffKind::Same, text: l.to_string() }));
    if !all.iter().any(|l| l.kind != DiffKind::Same) {
        // Only line endings or a final newline differ.
        return if old == new { Vec::new() } else { vec![DiffLine { kind: DiffKind::Skipped, text: tr("only line endings change") }] };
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
                out.push(DiffLine { kind: DiffKind::Skipped, text: trf("{} unchanged lines", &[&skipped]) });
                skipped = 0;
            }
            out.push(l);
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        out.push(DiffLine { kind: DiffKind::Skipped, text: trf("{} unchanged lines", &[&skipped]) });
    }
    out
}

/// Read a file an editor opens, under the cap.
fn read_capped(path: &Path) -> Result<String, String> {
    let len = std::fs::metadata(path).map_err(|e| format!("could not read {}: {e}", path.display()))?.len();
    if len > EDIT_CAP {
        return Err(trf("This file is larger than the {} KB an editor opens.", &[&(EDIT_CAP / 1024)]));
    }
    std::fs::read_to_string(path).map_err(|e| format!("could not read {}: {e}", path.display()))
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

    /// The text a save would write, for the open editor.
    fn proposed(&self) -> Result<String, String> {
        match self.view.open {
            Open::Steps => Ok(self.parsed.as_ref().map(steps::serialize).unwrap_or_default()),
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

    fn refresh(&mut self) {
        match self.proposed() {
            Ok(new) => {
                self.view.diff = diff(&self.original, &new, 3);
                self.view.changed = new != self.original;
            }
            Err(e) => {
                self.view.diff.clear();
                self.view.changed = false;
                self.view.problem = e;
            }
        }
        if self.view.open == Open::Steps {
            self.view.steps = self.steps_view();
        }
        if self.view.open == Open::Reference {
            self.view.reference.change = self.reference_body().map(|b| pretty(&b)).unwrap_or_default();
            self.view.changed = !self.view.reference.id.trim().is_empty();
            self.view.reference.entries = self.reference_entries();
        }
    }

    fn steps_view(&self) -> StepsView {
        let mut v = std::mem::take(&mut self.view.steps.clone());
        let Some(p) = &self.parsed else { return v };
        v.body = if p.has_steps { String::new() } else { p.body.clone() };
        v.groups = p
            .groups
            .iter()
            .enumerate()
            .filter(|(_, g)| !g.steps.is_empty())
            .map(|(gi, g)| StepGroup {
                heading: g.heading.clone().unwrap_or_default(),
                intro: g.intro.clone(),
                steps: g
                    .steps
                    .iter()
                    .enumerate()
                    .map(|(i, s)| StepRow {
                        group: gi,
                        index: i,
                        // A list the editor changed is renumbered on save; show it as it will be.
                        num: if g.dirty { (i + 1).to_string() } else { s.num.clone() },
                        text: s.text_body.clone(),
                        shown: keep_hyphens(&soft_breaks(&s.text_body)),
                        enabled: !s.disabled,
                        can_disable: steps::can_disable_step(s),
                    })
                    .collect(),
            })
            .collect();
        v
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

    fn reference_body(&self) -> Option<Value> {
        let r = &self.view.reference;
        if r.id.trim().is_empty() {
            return None;
        }
        let id_key = if r.kind == "tool" { "name" } else { "id" };
        let mut entry = Map::new();
        if r.op == "upsert" {
            entry.insert(id_key.into(), json!(r.id.trim()));
            if !r.label.trim().is_empty() {
                entry.insert("label".into(), json!(r.label.trim()));
            }
            if !r.note.trim().is_empty() {
                entry.insert("note".into(), json!(r.note.trim()));
            }
        }
        Some(json!({ "op": r.op, "kind": r.kind, "vendor": r.vendor, "id": r.id.trim(), "entry": entry }))
    }

    fn reference_entries(&self) -> Vec<Choice> {
        let r = &self.view.reference;
        let list = if r.kind == "tool" { "tools" } else { "models" };
        let key = if r.kind == "tool" { "name" } else { "id" };
        self.reference
            .get("vendors")
            .and_then(|v| v.get(&r.vendor))
            .and_then(|v| v.get(list))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|e| {
                        let value = e.get(key)?.as_str()?.to_string();
                        let label = e.get("label").and_then(Value::as_str).unwrap_or(&value).to_string();
                        Some(Choice { on: value == r.id, value, label })
                    })
                    .collect()
            })
            .unwrap_or_default()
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
        self.parsed = Some(steps::parse(&text));
        self.original = text;
        self.path = path;
        self.view.open = Open::Steps;
        self.view.title = trf("Steps of /{}", &[&name]);
        self.view.file = format!(".claude/commands/{name}.md");
        Ok(())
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
        let mut models: Vec<Choice> = vref
            .get("models")
            .and_then(Value::as_array)
            .map(|m| {
                m.iter()
                    .filter_map(|x| {
                        let id = x.get("id")?.as_str()?.to_string();
                        let label = x.get("label").and_then(Value::as_str).unwrap_or(&id).to_string();
                        Some(Choice { on: id == model, value: id, label })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !model.is_empty() && !models.iter().any(|c| c.on) {
            models.push(Choice { value: model.clone(), label: model.clone(), on: true });
        }
        let effort = s("effort");
        let efforts = ["low", "medium", "high", "xhigh", "max"]
            .iter()
            .map(|e| Choice { value: e.to_string(), label: e.to_string(), on: *e == effort })
            .collect();
        let had: Vec<String> = match front.get("tools") {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            Some(Value::String(t)) => t.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
            _ => Vec::new(),
        };
        let mut tools: Vec<Choice> = vref
            .get("tools")
            .and_then(Value::as_array)
            .map(|m| {
                m.iter()
                    .filter_map(|x| {
                        let name = x.get("name")?.as_str()?.to_string();
                        Some(Choice { on: had.contains(&name), label: name.clone(), value: name })
                    })
                    .collect()
            })
            .unwrap_or_default();
        // The seat's own order first, so an untouched list compares equal; then the rest.
        let mut ordered: Vec<Choice> = had
            .iter()
            .map(|h| Choice { value: h.clone(), label: h.clone(), on: true })
            .collect();
        tools.retain(|c| !had.contains(&c.value));
        ordered.extend(tools);
        self.view.roster = RosterView { name: name.clone(), vendor, models, efforts, tools: ordered, description: s("description") };
        self.agent_front = front;
        self.original = text;
        self.path = path;
        self.view.open = Open::Roster;
        self.view.title = trf("Seat {}", &[&name]);
        self.view.file = format!(".claude/agents/{name}.md");
        Ok(())
    }

    fn open_reference(&mut self, snap: &Snapshot) -> Result<(), String> {
        let reference = crate::agentedit::merged(&snap.root)?;
        let vendors: Vec<String> = reference.get("vendors").and_then(Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default();
        self.view.reference = ReferenceView {
            op: "upsert".into(),
            kind: "model".into(),
            vendor: vendors.first().cloned().unwrap_or_default(),
            vendors,
            ..ReferenceView::default()
        };
        self.reference = reference;
        let path = crate::agentedit::overrides_path(&snap.root);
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
                let out = self.proposed()?;
                let _held = crate::journal::lock(&self.root)?;
                self.unchanged_on_disk()?;
                if out.trim().is_empty() {
                    return Err(tr("refused: the command would be empty - disable it instead"));
                }
                crate::toggle::atomic_write(&self.path, &out).map_err(|e| format!("write failed: {e}"))?;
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
        let hard = !enable && HARD.iter().any(|(k, x)| *k == kind && *x == name);
        self.view.toggle = Some(ToggleView {
            node: n.id.clone(),
            kind: kind.into(),
            enable,
            tier: if hard { Tier::Hard } else { Tier::Soft },
            phrase: if hard { format!("disable {name}") } else { String::new() },
            protects: String::new(),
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

/// A hyphen inside a word as a non-breaking hyphen (U+2011), for display only: a name such as
/// `code-reviewer` wraps before or after itself, never at its hyphen.
pub fn keep_hyphens(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    c.iter()
        .enumerate()
        .map(|(i, &ch)| {
            let word = |k: Option<&char>| k.is_some_and(|x| x.is_alphanumeric());
            if ch == '-' && i > 0 && word(c.get(i - 1)) && word(c.get(i + 1)) {
                '\u{2011}'
            } else {
                ch
            }
        })
        .collect()
}

/// Join the lines of a paragraph, as Markdown reads them; a blank line, a list item, a table row,
/// a quote, a heading or a code fence keeps its own line.
pub fn soft_breaks(text: &str) -> String {
    let mut out = String::new();
    let mut fence = false;
    let mut prev_blank = true;
    for line in text.split('\n') {
        let t = line.trim_start();
        let own = t.is_empty()
            || fence
            || t.starts_with("```")
            || t.starts_with(['-', '*', '+', '|', '>', '#'])
            || t.split_once(['.', ')']).is_some_and(|(n, _)| !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()));
        if t.starts_with("```") {
            fence = !fence;
        }
        if !out.is_empty() {
            out.push(if own || prev_blank || fence { '\n' } else { ' ' });
        }
        out.push_str(if own { line } else { t });
        prev_blank = t.is_empty();
    }
    out
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(&crate::scan::sort_keys_deep(v)).unwrap_or_default()
}

/// Suggestions for the new-step box: graph names, commands and paths matching the token at the
/// end of `text`.
fn suggestions(snap: &Snapshot, text: &str) -> Vec<String> {
    let caret = text.chars().count();
    let Some(ctx) = steps::completion_context(text, caret) else { return Vec::new() };
    let nodes: Vec<steps::NodeRef> = snap
        .model
        .nodes
        .iter()
        .map(|n| steps::NodeRef { id: n.id.clone(), kind: n.kind.as_str().to_string(), file: n.file.clone().unwrap_or_default() })
        .collect();
    let items = steps::suggestions_from_graph(&nodes);
    steps::rank_suggestions(&items, &ctx, steps::RANK_LIMIT).into_iter().map(|s| s.value).collect()
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, snap: &Snapshot, _env: &Env) {
        state.view.problem.clear();
        let opened = |state: &mut State, r: Result<(), String>| {
            if let Err(e) = r {
                state.view.problem = e;
                state.view.open = Open::None;
            }
        };
        match msg {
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
            Msg::StepMove { group, from, to } => {
                if let Some(p) = state.parsed.as_mut() {
                    if let Err(e) = steps::reorder(p, group, from, to) {
                        state.view.problem = e;
                    }
                }
            }
            Msg::StepEnabled { group, index, on } => {
                if let Some(p) = state.parsed.as_mut() {
                    if let Err(e) = steps::set_enabled(p, group, index, on) {
                        state.view.problem = e;
                    }
                }
            }
            Msg::StepRetitle { group, index, text } => {
                if let Some(p) = state.parsed.as_mut() {
                    if let Err(e) = steps::retitle(p, group, index, &text) {
                        state.view.problem = e;
                    }
                }
            }
            Msg::InsertText(text) => {
                state.view.steps.suggestions = suggestions(snap, &text);
                state.view.steps.insert_text = text;
            }
            Msg::PickSuggestion(n) => {
                let text = state.view.steps.insert_text.clone();
                let caret = text.chars().count();
                let ctx = steps::completion_context(&text, caret);
                let nodes: Vec<steps::NodeRef> = snap
                    .model
                    .nodes
                    .iter()
                    .map(|x| steps::NodeRef { id: x.id.clone(), kind: x.kind.as_str().to_string(), file: x.file.clone().unwrap_or_default() })
                    .collect();
                let items = steps::suggestions_from_graph(&nodes);
                let ranked = ctx.as_ref().map(|c| steps::rank_suggestions(&items, c, steps::RANK_LIMIT)).unwrap_or_default();
                let done = steps::apply_completion(&text, ctx.as_ref(), ranked.get(n));
                state.view.steps.insert_text = done.text;
                state.view.steps.suggestions.clear();
            }
            Msg::StepInsert { group, index } => {
                let text = state.view.steps.insert_text.trim().to_string();
                if let Some(issue) = steps::step_text_issue(&text) {
                    state.view.problem = issue.to_string();
                } else if let Some(g) = state.parsed.as_mut().and_then(|p| p.groups.get_mut(group)) {
                    match steps::insert_step(g, index, &text) {
                        Ok(_) => {
                            state.view.steps.insert_text.clear();
                            state.view.steps.suggestions.clear();
                        }
                        Err(e) => state.view.problem = e,
                    }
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
            Msg::RosterDescription(d) => state.view.roster.description = d,
            Msg::ReferenceField { field, value } => {
                let r = &mut state.view.reference;
                match field.as_str() {
                    "op" if matches!(value.as_str(), "upsert" | "delete") => r.op = value,
                    "kind" if matches!(value.as_str(), "model" | "tool") => r.kind = value,
                    "vendor" if r.vendors.contains(&value) => r.vendor = value,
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
                Ok(msg) => {
                    state.reset();
                    state.view.notice = msg;
                }
                Err(e) => state.view.problem = e,
            },
            Msg::Close => state.reset(),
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
        state.view.clone()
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
            ("reference", preset_reference),
            ("toggle-hard", || preset_toggle("hook", "protect-secrets", true)),
            ("toggle-soft", || preset_toggle("rule", "testing", false)),
        ]
    }
}

const DEPLOY: &str = include_str!("../../../../tests/fixture/.claude/commands/deploy.md");
const APP_DEV: &str = include_str!("../../../../tests/fixture/.claude/agents/app-dev.md");
const AGENTS: &str = include_str!("../../../../tests/fixture/AGENTS.md");

fn preset_steps(edited: bool) -> View {
    let mut st = State { original: DEPLOY.to_string(), parsed: Some(steps::parse(DEPLOY)), ..State::default() };
    st.view.open = Open::Steps;
    st.view.title = "Steps of /deploy".into();
    st.view.file = ".claude/commands/deploy.md".into();
    if edited {
        if let Some(p) = st.parsed.as_mut() {
            let g = p.groups.iter().position(|g| g.steps.len() > 1).unwrap_or(0);
            let _ = steps::reorder(p, g, 0, 1);
            let _ = steps::set_enabled(p, g, 2, false);
        }
        st.view.steps.insert_text = "Run `check".into();
        st.view.steps.suggestions = vec!["check-env".into()];
    }
    st.refresh();
    st.view
}

fn preset_roster() -> View {
    let front = crate::agentedit::read_frontmatter(APP_DEV).unwrap_or_default();
    let mut st = State { original: APP_DEV.to_string(), agent_front: front, ..State::default() };
    st.view.open = Open::Roster;
    st.view.title = "Seat app-dev".into();
    st.view.file = ".claude/agents/app-dev.md".into();
    let reference = crate::agentedit::seed_value().unwrap_or(Value::Null);
    let cc = reference.get("vendors").and_then(|v| v.get("claude-code")).cloned().unwrap_or(Value::Null);
    let list = |k: &str, key: &str| -> Vec<String> {
        cc.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.get(key)?.as_str().map(str::to_string)).collect()).unwrap_or_default()
    };
    st.view.roster = RosterView {
        name: "app-dev".into(),
        vendor: "claude-code".into(),
        models: list("models", "id").into_iter().map(|m| Choice { on: m == "opus", label: m.clone(), value: m }).collect(),
        efforts: ["low", "medium", "high", "xhigh", "max"].iter().map(|e| Choice { value: e.to_string(), label: e.to_string(), on: *e == "high" }).collect(),
        tools: list("tools", "name").into_iter().map(|t| Choice { on: ["Read", "Edit", "Write", "Bash", "Grep", "Glob"].contains(&t.as_str()), label: t.clone(), value: t }).collect(),
        description: st.agent_front.get("description").and_then(Value::as_str).unwrap_or_default().to_string(),
    };
    st.refresh();
    st.view
}

fn preset_instruction() -> View {
    let mut st = State { original: AGENTS.to_string(), ..State::default() };
    st.view.open = Open::Instruction;
    st.view.title = "Edit AGENTS.md".into();
    st.view.file = "AGENTS.md".into();
    st.view.text = AGENTS.replace("\r\n", "\n").replacen("# ", "# Contract: ", 1);
    st.refresh();
    st.view
}

fn preset_reference() -> View {
    let reference = crate::agentedit::seed_value().unwrap_or(Value::Null);
    let vendors: Vec<String> = reference.get("vendors").and_then(Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let mut st = State { reference, ..State::default() };
    st.view.open = Open::Reference;
    st.view.title = "Models and tools".into();
    st.view.file = ".claude/state/references.json".into();
    st.view.reference = ReferenceView {
        op: "upsert".into(),
        kind: "model".into(),
        vendor: "claude-code".into(),
        vendors,
        id: "sonnet-next".into(),
        label: "Claude Sonnet (next)".into(),
        note: "added by hand until the reference ships it".into(),
        ..ReferenceView::default()
    };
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
            protects: String::new(),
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

    #[test]
    fn soft_breaks_join_a_paragraph_and_keep_structure() {
        assert_eq!(soft_breaks("one\ntwo\n\n- a\n- b\n```\nx\ny\n```"), "one two\n\n- a\n- b\n```\nx\ny\n```");
        assert_eq!(soft_breaks("a\n   b"), "a b");
        assert_eq!(soft_breaks("a\n2. b"), "a\n2. b");
        assert_eq!(keep_hyphens("`code-reviewer` - x-"), "`code\u{2011}reviewer` - x-");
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
