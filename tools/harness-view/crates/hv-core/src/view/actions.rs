//! Every action of the window, in one place: what it is called, its icon, its shortcut, and for a
//! thing on screen which actions it has and why one of them is not possible now.
//!
//! A menu, a button and a shortcut all name an `Act`. The menu of a thing is asked for with a
//! `Target` (a kind and a stable key, never a row number); `menu` answers from the folder as it is
//! at that moment, so a menu can never act on something else than what it was opened on. The window
//! runs the chosen entry (hv-app's src/actions.rs).
//!
//! To add an action: a variant of `Act` with its line in `spec`, its place in `menu`, and its arm
//! in hv-app's `run`. The compiler asks for the first and the last.

use super::harness::kind_label;
use super::assess::rule_of_group;
use super::plan::read::file_id;
use super::tabs::{Tab, TabId};
use super::{Env, PageId, PageView, States, detail, harness, skills};
use crate::i18n::{current, tr, trf};
use crate::layout::CLUSTER_PREFIX;
use crate::model::{Node, NodeKind};
use crate::snapshot::Snapshot;
use crate::stepedit::Do;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Act {
    // Folders.
    OpenFolder,
    ShowFolder,
    Reload,
    NextFolder,
    PreviousFolder,
    MoveLeft,
    MoveRight,
    CloseFolder,
    CloseOthers,
    CloseRight,
    ReopenFolder,
    Terminal,
    CompareWith,
    // The app.
    Settings,
    // Things of a folder.
    Details,
    OpenGroup,
    EditSeat,
    EditSteps,
    EditFile,
    SwitchOff,
    SwitchOn,
    HideKind,
    ShowInHarness,
    // The graph.
    Fit,
    ArrangeAgain,
    ExpandAll,
    CollapseAll,
    ShowKey,
    ShowList,
    ShowGraph,
    // Tools.
    OpenDocs,
    // Skills.
    InstallSkill,
    LookAgain,
    // Text to the clipboard, and files.
    CopyName,
    CopyId,
    CopyPath,
    CopyRule,
    CopyFix,
    CopyPrompt,
    CopyRow,
    Reveal,
    // The step editor (`Act::of_steps`).
    Undo,
    Redo,
    StepUp,
    StepDown,
    StepTop,
    StepBottom,
    StepList,
    StepDuplicate,
    StepAbove,
    StepBelow,
    StepOff,
    StepOn,
    StepDelete,
}

/// How an action looks wherever it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    /// What a menu and a button say.
    pub label: String,
    /// The name of its icon in `ui/icons`, without `.svg`.
    pub icon: &'static str,
    pub keys: Option<Keys>,
    pub tone: Tone,
}

/// What an action does to what is there, which is its colour in a menu and on a button (ADR 0014,
/// point 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    /// Deletes something, or loses it for good: red.
    Remove,
    /// Switches something off, stops it or parks it: amber.
    Off,
    /// Switches it on again, or brings it back: green.
    On,
}

impl Tone {
    /// The name the window knows it by (`Theme.tone-color`).
    pub fn as_str(self) -> &'static str {
        match self {
            Tone::Neutral => "",
            Tone::Remove => "remove",
            Tone::Off => "off",
            Tone::On => "on",
        }
    }
}

/// A shortcut. `ctrl` is Command on macOS, except with Tab, which is Control on every system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Tab,
    F(u8),
    Up,
    Down,
    Delete,
}

const fn ctrl(c: char) -> Option<Keys> {
    Some(Keys { ctrl: true, shift: false, alt: false, key: Key::Char(c) })
}

impl Keys {
    /// The way the system writes it.
    pub fn shown(self) -> String {
        self.shown_on(cfg!(target_os = "macos"))
    }

    fn shown_on(self, mac: bool) -> String {
        let mut out = String::new();
        let ctrl = if !mac { "Ctrl+" } else if self.key == Key::Tab { "\u{2303}" } else { "\u{2318}" };
        let shift = if mac { "\u{21e7}" } else { "Shift+" };
        if self.alt {
            out.push_str(if mac { "\u{2325}" } else { "Alt+" });
        }
        // macOS writes Shift before Command and after Control.
        for (on, text) in if mac && self.key != Key::Tab { [(self.shift, shift), (self.ctrl, ctrl)] } else { [(self.ctrl, ctrl), (self.shift, shift)] } {
            if on {
                out.push_str(text);
            }
        }
        match self.key {
            Key::Char(c) => out.extend(c.to_uppercase()),
            Key::Tab => out.push_str("Tab"),
            Key::F(n) => out.push_str(&format!("F{n}")),
            Key::Up => out.push('\u{2191}'),
            Key::Down => out.push('\u{2193}'),
            Key::Delete => out.push_str(if mac { "\u{2326}" } else { "Del" }),
        }
        out
    }
}

impl Act {
    pub const ALL: [Act; 54] = [
        Act::OpenFolder,
        Act::ShowFolder,
        Act::Reload,
        Act::NextFolder,
        Act::PreviousFolder,
        Act::MoveLeft,
        Act::MoveRight,
        Act::CloseFolder,
        Act::CloseOthers,
        Act::CloseRight,
        Act::ReopenFolder,
        Act::Terminal,
        Act::CompareWith,
        Act::Settings,
        Act::Details,
        Act::OpenGroup,
        Act::EditSeat,
        Act::EditSteps,
        Act::EditFile,
        Act::SwitchOff,
        Act::SwitchOn,
        Act::HideKind,
        Act::ShowInHarness,
        Act::Fit,
        Act::ArrangeAgain,
        Act::ExpandAll,
        Act::CollapseAll,
        Act::ShowKey,
        Act::ShowList,
        Act::ShowGraph,
        Act::OpenDocs,
        Act::InstallSkill,
        Act::LookAgain,
        Act::CopyName,
        Act::CopyId,
        Act::CopyPath,
        Act::CopyRule,
        Act::CopyFix,
        Act::CopyPrompt,
        Act::CopyRow,
        Act::Reveal,
        Act::Undo,
        Act::Redo,
        Act::StepUp,
        Act::StepDown,
        Act::StepTop,
        Act::StepBottom,
        Act::StepList,
        Act::StepDuplicate,
        Act::StepAbove,
        Act::StepBelow,
        Act::StepOff,
        Act::StepOn,
        Act::StepDelete,
    ];

    /// Only of the step editor: found by `step_shortcut` and by no page.
    pub fn of_steps(self) -> bool {
        matches!(self, Act::Undo | Act::Redo) || self.step(0).is_some()
    }

    /// What it does to a step; `list`: where `StepList` goes.
    pub fn step(self, list: usize) -> Option<Do> {
        Some(match self {
            Act::StepUp => Do::Up,
            Act::StepDown => Do::Down,
            Act::StepTop => Do::Top,
            Act::StepBottom => Do::Bottom,
            Act::StepList => Do::List(list),
            Act::StepDuplicate => Do::Duplicate,
            Act::StepAbove => Do::Above,
            Act::StepBelow => Do::Below,
            Act::StepOff => Do::Off,
            Act::StepOn => Do::On,
            Act::StepDelete => Do::Delete,
            _ => return None,
        })
    }

    /// The name the window knows it by: `open-folder`.
    pub fn as_str(self) -> &'static str {
        match self {
            Act::OpenFolder => "open-folder",
            Act::ShowFolder => "show-folder",
            Act::Reload => "reload",
            Act::NextFolder => "next-folder",
            Act::PreviousFolder => "previous-folder",
            Act::MoveLeft => "move-left",
            Act::MoveRight => "move-right",
            Act::CloseFolder => "close-folder",
            Act::CloseOthers => "close-others",
            Act::CloseRight => "close-right",
            Act::ReopenFolder => "reopen-folder",
            Act::Terminal => "terminal",
            Act::CompareWith => "compare-with",
            Act::Settings => "settings",
            Act::Details => "details",
            Act::OpenGroup => "open-group",
            Act::EditSeat => "edit-seat",
            Act::EditSteps => "edit-steps",
            Act::EditFile => "edit-file",
            Act::SwitchOff => "switch-off",
            Act::SwitchOn => "switch-on",
            Act::HideKind => "hide-kind",
            Act::ShowInHarness => "show-in-harness",
            Act::Fit => "fit",
            Act::ArrangeAgain => "arrange-again",
            Act::ExpandAll => "expand-all",
            Act::CollapseAll => "collapse-all",
            Act::ShowKey => "show-key",
            Act::ShowList => "show-list",
            Act::ShowGraph => "show-graph",
            Act::OpenDocs => "open-docs",
            Act::InstallSkill => "install-skill",
            Act::LookAgain => "look-again",
            Act::CopyName => "copy-name",
            Act::CopyId => "copy-id",
            Act::CopyPath => "copy-path",
            Act::CopyRule => "copy-rule",
            Act::CopyFix => "copy-fix",
            Act::CopyPrompt => "copy-prompt",
            Act::CopyRow => "copy-row",
            Act::Reveal => "reveal",
            Act::Undo => "undo",
            Act::Redo => "redo",
            Act::StepUp => "step-up",
            Act::StepDown => "step-down",
            Act::StepTop => "step-top",
            Act::StepBottom => "step-bottom",
            Act::StepList => "step-list",
            Act::StepDuplicate => "step-duplicate",
            Act::StepAbove => "step-above",
            Act::StepBelow => "step-below",
            Act::StepOff => "step-off",
            Act::StepOn => "step-on",
            Act::StepDelete => "step-delete",
        }
    }

    pub fn parse(s: &str) -> Option<Act> {
        Act::ALL.into_iter().find(|a| a.as_str() == s)
    }

    pub fn spec(self) -> Spec {
        let shift = |c| Some(Keys { ctrl: true, shift: true, alt: false, key: Key::Char(c) });
        let tab = |shift| Some(Keys { ctrl: true, shift, alt: false, key: Key::Tab });
        let f5 = Some(Keys { ctrl: false, shift: false, alt: false, key: Key::F(5) });
        let alt = |key| Some(Keys { ctrl: false, shift: false, alt: true, key });
        let del = Some(Keys { ctrl: false, shift: false, alt: false, key: Key::Delete });
        let (label, icon, keys) = match self {
            Act::OpenFolder => (tr("Open another folder"), "plus", ctrl('o')),
            Act::ShowFolder => (tr("Show this folder"), "folder", None),
            Act::Reload => (tr("Reload"), "arrow-path", f5),
            Act::NextFolder => (tr("Next folder"), "chevron-right", tab(false)),
            Act::PreviousFolder => (tr("Previous folder"), "chevron-left", tab(true)),
            Act::MoveLeft => (tr("Move the tab left"), "chevron-left", None),
            Act::MoveRight => (tr("Move the tab right"), "chevron-right", None),
            Act::CloseFolder => (tr("Close"), "x-mark", ctrl('w')),
            Act::CloseOthers => (tr("Close the others"), "", None),
            Act::CloseRight => (tr("Close those to the right"), "", None),
            Act::ReopenFolder => (tr("Reopen the folder closed last"), "arrow-uturn-left", shift('t')),
            Act::Terminal => (tr("Open a terminal here"), "command-line", None),
            Act::CompareWith => (tr("Compare with another folder"), "view-columns", None),
            Act::Settings => (tr("Settings"), "cog-6-tooth", ctrl(',')),
            Act::Details => (tr("Show the details"), "information-circle", None),
            Act::OpenGroup => (tr("Open this group"), "chevron-double-down", None),
            Act::EditSeat => (tr("Edit agent"), "pencil-square", None),
            Act::EditSteps => (tr("Edit steps"), "pencil-square", None),
            Act::EditFile => (tr("Edit file"), "pencil-square", None),
            Act::SwitchOff => (tr("Disable"), "no-symbol", None),
            Act::SwitchOn => (tr("Enable"), "check-circle", None),
            Act::HideKind => (tr("Hide this type"), "eye-slash", None),
            Act::ShowInHarness => (tr("Show in the harness"), "share", None),
            Act::Fit => (tr("Fit the graph to the panel"), "arrows-pointing-out", None),
            Act::ArrangeAgain => (tr("Arrange again"), "arrange", None),
            Act::ExpandAll => (tr("Expand all types"), "chevron-double-down", None),
            Act::CollapseAll => (tr("Collapse all types"), "chevron-double-up", None),
            Act::ShowKey => (tr("Show the Key"), "question-mark-circle", None),
            Act::ShowList => (tr("Show as a list"), "list-bullet", None),
            Act::ShowGraph => (tr("Show as a graph"), "share", None),
            Act::OpenDocs => (tr("Open its documentation"), "book-open", None),
            Act::InstallSkill => (tr("Install or update"), "arrow-down-tray", None),
            Act::LookAgain => (tr("Look again"), "arrow-path", None),
            Act::CopyName => (tr("Copy the name"), "clipboard-document", None),
            Act::CopyId => (tr("Copy the id"), "clipboard-document", None),
            Act::CopyPath => (tr("Copy the path"), "clipboard-document", None),
            Act::CopyRule => (tr("Copy the rule id"), "clipboard-document", None),
            Act::CopyFix => (tr("Copy the fix"), "clipboard-document", None),
            Act::CopyPrompt => (tr("Copy a prompt that fixes it"), "clipboard-document", None),
            Act::CopyRow => (tr("Copy the row"), "clipboard-document", None),
            Act::Reveal => (tr("Show in the file manager"), "folder-open", None),
            Act::Undo => (tr("Undo"), "arrow-uturn-left", ctrl('z')),
            Act::Redo => (tr("Redo"), "arrow-uturn-right", shift('z')),
            Act::StepUp => (tr("Move up"), "chevron-up", alt(Key::Up)),
            Act::StepDown => (tr("Move down"), "chevron-down", alt(Key::Down)),
            Act::StepTop => (tr("Move to the top"), "chevron-double-up", None),
            Act::StepBottom => (tr("Move to the bottom"), "chevron-double-down", None),
            Act::StepList => (tr("Move to the other list"), "arrows-right-left", None),
            Act::StepDuplicate => (tr("Duplicate"), "document-duplicate", None),
            Act::StepAbove => (tr("Insert a step above"), "plus", None),
            Act::StepBelow => (tr("Insert a step below"), "plus", None),
            Act::StepOff => (tr("Switch off"), "eye-slash", None),
            Act::StepOn => (tr("Switch on"), "eye", None),
            Act::StepDelete => (tr("Delete"), "trash", del),
        };
        Spec { label, icon, keys, tone: self.tone() }
    }

    /// Every action is named here, so a new one does not compile before somebody chose its tone.
    pub fn tone(self) -> Tone {
        match self {
            Act::StepDelete => Tone::Remove,
            Act::SwitchOff | Act::StepOff => Tone::Off,
            Act::SwitchOn | Act::StepOn => Tone::On,
            // Closing a folder deletes nothing; it asks when something would be lost.
            Act::OpenFolder | Act::ShowFolder | Act::Reload | Act::NextFolder | Act::PreviousFolder | Act::MoveLeft | Act::MoveRight
            | Act::CloseFolder | Act::CloseOthers | Act::CloseRight | Act::ReopenFolder | Act::Terminal | Act::CompareWith | Act::Settings
            | Act::Details | Act::OpenGroup | Act::EditSeat | Act::EditSteps | Act::EditFile | Act::HideKind | Act::ShowInHarness
            | Act::Fit | Act::ArrangeAgain | Act::ExpandAll | Act::CollapseAll | Act::ShowKey | Act::ShowList | Act::ShowGraph
            | Act::OpenDocs | Act::InstallSkill | Act::LookAgain | Act::CopyName | Act::CopyId | Act::CopyPath | Act::CopyRule
            | Act::CopyFix | Act::CopyPrompt | Act::CopyRow | Act::Reveal | Act::Undo | Act::Redo
            | Act::StepUp | Act::StepDown | Act::StepTop | Act::StepBottom | Act::StepList | Act::StepDuplicate | Act::StepAbove
            | Act::StepBelow => Tone::Neutral,
        }
    }
}

/// What a key press asks for: the action, and for Ctrl+1 to Ctrl+9 the number of the folder.
/// `text` is the key as Slint names it, `ctrl` its `control` modifier (Command on macOS) and `meta`
/// its `meta` (Control on macOS).
pub fn shortcut(text: &str, ctrl: bool, shift: bool, alt: bool, meta: bool) -> Option<(Act, Option<usize>)> {
    if alt {
        return None;
    }
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return None };
    let tab = matches!(c, '\t' | '\u{19}');
    let ctrl = match (cfg!(target_os = "macos"), tab) {
        (true, true) => meta && !ctrl,
        _ if meta => return None,
        _ => ctrl,
    };
    if ctrl && !shift && ('1'..='9').contains(&c) {
        return Some((Act::ShowFolder, c.to_digit(10).map(|n| n as usize)));
    }
    let key = match c {
        '\t' | '\u{19}' => Key::Tab,
        // F1 to F12.
        '\u{f704}'..='\u{f70f}' => Key::F((c as u32 - 0xf703) as u8),
        c => Key::Char(c.to_lowercase().next().unwrap_or(c)),
    };
    let pressed = Keys { ctrl, shift, alt: false, key };
    // Ctrl+T opens a tab in every program that has them.
    if pressed == (Keys { ctrl: true, shift: false, alt: false, key: Key::Char('t') }) {
        return Some((Act::OpenFolder, None));
    }
    Act::ALL.into_iter().find(|a| !a.of_steps() && a.spec().keys == Some(pressed)).map(|a| (a, None))
}

/// What a key press asks of the step editor; the arguments are those of `shortcut`. `typing`: the
/// keys are a field's, so Delete takes a letter.
pub fn step_shortcut(text: &str, ctrl: bool, shift: bool, alt: bool, meta: bool, typing: bool) -> Option<Act> {
    let mut chars = text.chars();
    let (Some(c), None, false) = (chars.next(), chars.next(), meta) else { return None };
    let key = match c {
        '\u{f700}' => Key::Up,
        '\u{f701}' => Key::Down,
        '\u{7f}' => Key::Delete,
        c => Key::Char(c.to_lowercase().next().unwrap_or(c)),
    };
    let pressed = Keys { ctrl, shift, alt, key };
    // Redo has two names on Windows and Linux.
    if !cfg!(target_os = "macos") && Some(pressed) == self::ctrl('y') {
        return Some(Act::Redo);
    }
    Act::ALL.into_iter().find(|a| a.of_steps() && a.spec().keys == Some(pressed)).filter(|a| !typing || *a != Act::StepDelete)
}

/// What a menu is opened on. A key is what the thing is called in the folder, not where it stands
/// on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Every open folder, and opening one.
    Folders,
    Tab(TabId),
    /// The empty part of the graph.
    Canvas,
    /// A node of the harness by id, a folded card among them, in the graph or in a list.
    Node(String),
    /// A node of the Maps page.
    MapNode(String),
    /// The seat (agent node) by id.
    Seat(String),
    /// A file of the folder, relative to its root.
    File(String),
    /// A finding by the `key` of the assessment.
    Finding(String),
    /// All findings of a rule, by its id or by the group of the table that starts with it.
    Rule(String),
    /// A task by its id or its node's.
    Task(String),
    /// An AI tool by its id in `Snapshot.tools`.
    Tool(String),
    /// One copy of a skill, by the row's key on the Skills page.
    Copy(String),
    /// A step of the open editor by its key (`stepedit`).
    Step(i32),
    /// A row with nothing of its own to do: its text.
    Row(String),
}

impl Target {
    /// `kind` as the window writes it.
    pub fn parse(kind: &str, key: &str) -> Option<Target> {
        let key = key.to_string();
        Some(match kind {
            "folders" => Target::Folders,
            "tab" => Target::Tab(TabId(key.parse().ok()?)),
            "canvas" => Target::Canvas,
            "node" => Target::Node(key),
            "map-node" => Target::MapNode(key),
            "seat" => Target::Seat(key),
            "file" => Target::File(key),
            // A group of the harness list (view::tree): a folder is a path; a kind, and the nodes
            // without a file, are not, and have what the page has.
            "group" if key.starts_with(':') => Target::Canvas,
            "group" => Target::File(key),
            "finding" => Target::Finding(key),
            "rule" => Target::Rule(key),
            "task" => Target::Task(key),
            "tool" => Target::Tool(key),
            "skill" => Target::Copy(key),
            "step" => Target::Step(key.parse().ok()?),
            "row" => Target::Row(key),
            _ => return None,
        })
    }
}

/// One line of a menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub act: Act,
    pub label: String,
    /// What a line under the label adds; empty for most.
    pub note: String,
    /// Why it cannot be done now, in the UI language; empty when it can.
    pub why: String,
    /// What it is done with: a tab, a node id, a path, the text to copy.
    pub arg: String,
    /// The one that holds now (the folder on screen).
    pub checked: bool,
    /// It starts a group: a line is drawn above it.
    pub first: bool,
}

impl Entry {
    /// `act` as it is called, done with `arg`.
    pub fn new(act: Act, arg: impl Into<String>) -> Entry {
        Entry { act, label: act.spec().label, note: String::new(), why: String::new(), arg: arg.into(), checked: false, first: false }
    }

    fn unless(mut self, not: bool, why: impl FnOnce() -> String) -> Entry {
        if not {
            self.why = why();
        }
        self
    }

    fn first(mut self) -> Entry {
        self.first = true;
        self
    }

    pub fn enabled(&self) -> bool {
        self.why.is_empty()
    }
}

/// What a menu is answered from.
pub struct Facts<'a> {
    pub tabs: &'a [Tab],
    pub active: Option<TabId>,
    /// A closed folder can be opened again.
    pub can_reopen: bool,
    pub page: PageId,
    /// The folder on screen; the empty one with no folder open.
    pub snap: &'a Snapshot,
    pub states: &'a States,
    pub skills: &'a skills::State,
    pub env: &'a Env,
}

/// The menu of `target`: empty when it is not there any more.
pub fn menu(target: &Target, f: &Facts) -> Vec<Entry> {
    match target {
        Target::Folders => folders(f),
        Target::Tab(id) => tab(*id, f),
        Target::Canvas => canvas(f),
        Target::Node(id) => match f.snap.model.node(id) {
            Some(n) => node(n, f, true),
            None => group(id, f),
        },
        Target::MapNode(id) => map_node(id, f),
        Target::Seat(id) => f.snap.model.node(id).filter(|n| n.kind == NodeKind::Agent).map(|n| node(n, f, false)).unwrap_or_default(),
        Target::File(rel) => file(rel, f, false),
        Target::Finding(key) => finding(key, f),
        Target::Rule(key) => rule(rule_of_group(key), f),
        Target::Task(id) => task(id, f),
        Target::Tool(id) => tool(id, f),
        Target::Copy(key) => copy(key, f),
        Target::Step(id) => step(*id, f),
        Target::Row(text) if text.is_empty() => Vec::new(),
        Target::Row(text) => vec![Entry::new(Act::CopyRow, text)],
    }
}

/// The marks of a folder in words, as its tab and the list of folders say them.
pub fn state_words(t: &Tab) -> String {
    let mut out = Vec::new();
    for (on, word) in [
        (t.missing, tr("missing")),
        (!t.failed.is_empty() && !t.missing, tr("cannot be read")),
        (t.running, tr("running")),
        (t.draft, tr("not saved")),
        (t.busy, tr("reading")),
        (t.changed, tr("changed")),
    ] {
        if on {
            out.push(word);
        }
    }
    out.join(", ")
}

fn folders(f: &Facts) -> Vec<Entry> {
    let mut out: Vec<Entry> = f
        .tabs
        .iter()
        .map(|t| Entry {
            label: t.name.clone(),
            note: state_words(t),
            checked: Some(t.id) == f.active,
            ..Entry::new(Act::ShowFolder, t.id.0.to_string())
        })
        .collect();
    out.push(Entry::new(Act::OpenFolder, "").first());
    out.push(reopen(f));
    if let Some(t) = f.tabs.iter().find(|t| Some(t.id) == f.active) {
        out.push(Entry { label: trf("Close {}", &[&t.name]), ..Entry::new(Act::CloseFolder, t.id.0.to_string()) }.first());
    }
    out
}

fn reopen(f: &Facts) -> Entry {
    Entry::new(Act::ReopenFolder, "").unless(!f.can_reopen, || tr("No folder was closed since the app started."))
}

fn tab(id: TabId, f: &Facts) -> Vec<Entry> {
    let Some(at) = f.tabs.iter().position(|t| t.id == id) else { return Vec::new() };
    let t = &f.tabs[at];
    let me = id.0.to_string();
    let last = at + 1 == f.tabs.len();
    let mut out = Vec::new();
    // A folder in the background is read again when it is shown.
    out.push(match f.active == Some(id) {
        true => Entry::new(Act::Reload, &me).unless(t.busy, || tr("It is being read now.")),
        false => Entry::new(Act::ShowFolder, &me),
    });
    out.push(Entry::new(Act::CopyPath, &t.path).first());
    let gone = || tr("The folder is not there.");
    out.push(Entry::new(Act::Reveal, &t.path).unless(t.missing, gone));
    out.push(Entry::new(Act::Terminal, &t.path).unless(t.missing, gone));
    out.push(Entry::new(Act::CompareWith, &me).unless(t.missing, gone));
    if f.tabs.len() > 1 {
        out.push(Entry::new(Act::MoveLeft, &me).first().unless(at == 0, || tr("It is the first one.")));
        out.push(Entry::new(Act::MoveRight, &me).unless(last, || tr("It is the last one.")));
    }
    out.push(Entry::new(Act::CloseFolder, &me).first());
    if f.tabs.len() > 1 {
        out.push(Entry::new(Act::CloseOthers, &me));
        out.push(Entry::new(Act::CloseRight, &me).unless(last, || tr("There is none to the right.")));
    }
    out.push(reopen(f));
    out
}

fn step(id: i32, f: &Facts) -> Vec<Entry> {
    let Some((e, on)) = f.states.editors.steps().and_then(|e| Some((e, e.is_on(id)?))) else { return Vec::new() };
    let entry = |act: Act| {
        let why = act.step(0).and_then(|d| e.why(id, d)).unwrap_or_default();
        Entry { why, ..Entry::new(act, id.to_string()) }
    };
    let mut out = vec![entry(Act::StepUp), entry(Act::StepDown), entry(Act::StepTop), entry(Act::StepBottom)];
    out.extend(e.other_lists(id).into_iter().map(|(list, heading)| {
        let label = if heading.is_empty() { tr("Move to the list without a heading") } else { trf("Move to \u{201c}{}\u{201d}", &[&heading]) };
        Entry { label, ..Entry::new(Act::StepList, format!("{id}:{list}")) }
    }));
    out.push(entry(Act::StepAbove).first());
    out.push(entry(Act::StepBelow));
    out.push(entry(Act::StepDuplicate));
    out.push(entry(if on { Act::StepOff } else { Act::StepOn }).first());
    out.push(entry(Act::StepDelete).first());
    out
}

fn canvas(f: &Facts) -> Vec<Entry> {
    if f.snap.generation == 0 {
        return Vec::new();
    }
    if f.page != PageId::Harness {
        return vec![Entry::new(Act::Fit, "")];
    }
    let v = harness::Page::build(f.snap, &f.states.harness, f.env);
    let no_graph = || tr("The list has nothing to arrange.");
    let folded = Entry::new(Act::ExpandAll, "").first().unless(!v.can_expand, || tr("Every type is open already."));
    let open = Entry::new(Act::CollapseAll, "").unless(!v.can_collapse, || tr("Every type is folded already."));
    vec![
        Entry::new(Act::Fit, "").unless(v.list_mode, no_graph),
        Entry::new(Act::ArrangeAgain, "").unless(v.list_mode, no_graph),
        folded,
        open,
        Entry::new(if v.list_mode { Act::ShowGraph } else { Act::ShowList }, "").first(),
        Entry::new(Act::ShowKey, "").unless(v.list_mode, || tr("The Key explains the graph.")),
    ]
}

/// A folded card of the graph: `cluster:agent`.
fn group(id: &str, f: &Facts) -> Vec<Entry> {
    match id.strip_prefix(CLUSTER_PREFIX) {
        Some(kind) if f.snap.model.nodes.iter().any(|n| n.kind.as_str() == kind) => vec![Entry::new(Act::OpenGroup, id), hide(kind)],
        _ => Vec::new(),
    }
}

fn hide(kind: &str) -> Entry {
    Entry { label: trf("Hide this type: {}", &[&kind_label(kind)]), ..Entry::new(Act::HideKind, kind) }
}

/// `in_graph`: with what only a node of the graph has.
fn node(n: &Node, f: &Facts, in_graph: bool) -> Vec<Entry> {
    let can = detail::actions(n);
    let mut out = vec![Entry::new(Act::Details, &n.id)];
    let off = || tr("It is switched off. Enable it to edit it.");
    let edit = match n.kind {
        NodeKind::Agent => Some((Act::EditSeat, can.roster)),
        NodeKind::Command => Some((Act::EditSteps, can.steps)),
        NodeKind::Instruction | NodeKind::Settings => Some((Act::EditFile, can.instruction)),
        _ => None,
    };
    let elsewhere = || tr("Only what is in the .claude folder can be changed here.");
    if let Some((act, may)) = edit {
        out.push(Entry::new(act, &n.id).unless(!may, || if n.disabled { off() } else { elsewhere() }));
    }
    match can.toggle {
        Some(true) => out.push(Entry::new(Act::SwitchOn, &n.id)),
        Some(false) => out.push(Entry::new(Act::SwitchOff, &n.id)),
        None if matches!(n.kind, NodeKind::Agent | NodeKind::Rule | NodeKind::Command | NodeKind::Hook) => {
            let library = n.meta.get("library").and_then(Value::as_bool) == Some(true);
            let why = || if library { tr("Other hooks load it; it is not registered itself.") } else { elsewhere() };
            out.push(Entry::new(Act::SwitchOff, &n.id).unless(true, why));
        }
        None => {}
    }
    if in_graph {
        out.push(hide(n.kind.as_str()));
    }
    out.push(Entry::new(Act::CopyName, harness::node_label(&n.id, &n.label)).first());
    match &n.file {
        Some(rel) => out.extend(file(rel, f, true)),
        None => out.push(Entry::new(Act::CopyPath, "").unless(true, || tr("It has no file of its own."))),
    }
    out
}

fn map_node(id: &str, f: &Facts) -> Vec<Entry> {
    if let Some(folder) = id.strip_prefix(CLUSTER_PREFIX) {
        return vec![Entry::new(Act::OpenGroup, id), Entry::new(Act::CopyName, folder).first()];
    }
    let mut out = Vec::new();
    if f.snap.model.node(id).is_some() {
        out.push(Entry::new(Act::ShowInHarness, id));
    }
    // A node of the code or docs map is a file more often than not.
    if f.snap.root.join(id).is_file() {
        out.extend(file(id, f, false));
    } else {
        out.push(Entry::new(Act::CopyId, id));
    }
    out
}

/// `rel` as an absolute path inside the folder, in the plain form.
fn whole(rel: &str, f: &Facts) -> Option<String> {
    crate::contain::within_root(&f.snap.root, &f.snap.root.join(rel)).ok().map(|p| crate::paths::shown(&p))
}

/// `after`: it follows the entries of the thing the file is of.
fn file(rel: &str, f: &Facts, after: bool) -> Vec<Entry> {
    if rel.is_empty() {
        return Vec::new();
    }
    let whole = whole(rel, f);
    let there = whole.as_ref().is_some_and(|p| std::path::Path::new(p).exists());
    let mut out = Vec::new();
    if !after && let Some(n) = f.snap.model.nodes.iter().find(|n| n.file.as_deref() == Some(rel)) {
        out.push(Entry::new(Act::ShowInHarness, &n.id));
    }
    out.push(Entry::new(Act::CopyPath, rel));
    out.push(Entry::new(Act::Reveal, whole.unwrap_or_default()).unless(!there, || tr("The file is not there.")));
    out
}

fn finding(key: &str, f: &Facts) -> Vec<Entry> {
    let all = f.snap.assessment.get("findings").and_then(Value::as_array);
    let Some(x) = all.into_iter().flatten().find(|x| x.get("key").and_then(Value::as_str) == Some(key)) else { return Vec::new() };
    let text = |k: &str| x.get(k).and_then(Value::as_str).unwrap_or_default();
    let node = text("node");
    let in_graph = f.snap.model.node(node).is_some();
    let ja = current() == "ja";
    let fix = if ja && !text("fix_ja").is_empty() { text("fix_ja") } else { text("fix") };
    let mut out = vec![
        Entry::new(Act::ShowInHarness, node).unless(!in_graph, || tr("It is not about one node.")),
        Entry::new(Act::CopyPrompt, key).first(),
        Entry::new(Act::CopyFix, fix),
        Entry::new(Act::CopyRule, text("rubric")),
    ];
    out.extend(file(text("file"), f, true));
    out
}

/// Every finding of one rule: a group of the findings table.
fn rule(id: &str, f: &Facts) -> Vec<Entry> {
    let all = f.snap.assessment.get("findings").and_then(Value::as_array);
    let n = all.into_iter().flatten().filter(|x| x.get("rubric").and_then(Value::as_str) == Some(id)).count();
    if n == 0 {
        return Vec::new();
    }
    vec![Entry { label: trf("Copy a prompt that fixes {}", &[&id]), ..Entry::new(Act::CopyPrompt, id) }, Entry::new(Act::CopyRule, id)]
}

fn task(id: &str, f: &Facts) -> Vec<Entry> {
    let node = f.snap.model.node(id).or_else(|| f.snap.model.node(&format!("task:{id}"))).or_else(|| {
        // The plan writes `TASK-007`, the file is `TASK-007-fix-login.md`.
        f.snap.model.nodes.iter().find(|n| n.kind == NodeKind::Task && file_id(&n.label) == id)
    });
    let shown = node.map_or(id, |n| n.label.as_str());
    let mut out = vec![
        Entry::new(Act::ShowInHarness, node.map(|n| n.id.as_str()).unwrap_or_default()).unless(node.is_none(), || tr("The plan names it, but it has no task file.")),
        Entry::new(Act::CopyId, shown).first(),
    ];
    if let Some(rel) = node.and_then(|n| n.file.as_deref()) {
        out.extend(file(rel, f, true));
    }
    out
}

fn tool(id: &str, f: &Facts) -> Vec<Entry> {
    let all = f.snap.tools.get("tools").and_then(Value::as_array);
    let Some(t) = all.into_iter().flatten().find(|t| t.get("id").and_then(Value::as_str) == Some(id)) else { return Vec::new() };
    let docs = t.pointer("/docs/url").and_then(Value::as_str).unwrap_or_default();
    let name = t.get("name").and_then(Value::as_str).unwrap_or(id);
    vec![Entry::new(Act::OpenDocs, docs), Entry::new(Act::CopyName, name).first()]
}

fn copy(key: &str, f: &Facts) -> Vec<Entry> {
    let v = skills::Page::build(f.snap, f.skills, f.env);
    let Some(r) = v.installs.iter().chain(&v.targets).find(|r| r.key == key) else { return Vec::new() };
    let mut act = Entry::new(Act::InstallSkill, r.place.to_string_lossy());
    if r.action.is_empty() {
        act.why = r.note.clone();
    } else {
        act.label = r.action.clone();
        act = act.unless(!v.can_act, || tr("Another change is running or waiting for an answer."));
    }
    let there = r.place.exists();
    vec![
        act,
        Entry::new(Act::LookAgain, "").unless(!v.can_act, || tr("Another change is running or waiting for an answer.")),
        Entry::new(Act::CopyPath, &r.path).first(),
        Entry::new(Act::Reveal, &r.path).unless(!there, || tr("It is not installed there yet.")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::snapshot::SnapshotService;
    use crate::testkit::Sandbox;
    use std::sync::Arc;

    fn a_tab(id: u64, name: &str) -> Tab {
        Tab { id: TabId(id), name: name.into(), path: format!("/work/{name}"), ..Tab::default() }
    }

    struct Bench {
        _sb: Sandbox,
        snap: Arc<Snapshot>,
        states: States,
        skills: skills::State,
        env: Env,
        tabs: Vec<Tab>,
    }

    impl Bench {
        fn new() -> Bench {
            let sb = Sandbox::new();
            let snap = SnapshotService::open(&sb.repo("fixture")).unwrap().current();
            let tabs = vec![a_tab(1, "a"), a_tab(2, "b"), a_tab(3, "c")];
            Bench { _sb: sb, snap, states: States::default(), skills: Default::default(), env: Env::new(Arc::new(Config::default())), tabs }
        }

        fn menu(&self, kind: &str, key: &str) -> Vec<Entry> {
            let f = Facts {
                tabs: &self.tabs,
                active: Some(TabId(1)),
                can_reopen: false,
                page: PageId::Harness,
                snap: &self.snap,
                states: &self.states,
                skills: &self.skills,
                env: &self.env,
            };
            menu(&Target::parse(kind, key).unwrap(), &f)
        }
    }

    fn get(m: &[Entry], act: Act) -> &Entry {
        m.iter().find(|e| e.act == act).unwrap_or_else(|| panic!("no {act:?} in {:?}", m.iter().map(|e| e.act).collect::<Vec<_>>()))
    }

    /// `tone` names every action, so none can be without one; here the words are held to it.
    #[test]
    fn an_action_that_takes_something_away_has_the_colour_for_it() {
        for a in Act::ALL {
            let label = a.spec().label;
            let starts = |words: &[&str]| words.iter().any(|w| label.starts_with(w));
            let need = if starts(&["Delete", "Remove", "Discard"]) {
                Tone::Remove
            } else if starts(&["Disable", "Turn off", "Switch off", "Stop"]) {
                Tone::Off
            } else if starts(&["Enable", "Turn on", "Switch on", "Put back"]) {
                Tone::On
            } else {
                Tone::Neutral
            };
            assert_eq!(a.spec().tone, need, "{a:?}: {label}");
        }
    }

    #[test]
    fn every_action_has_its_own_name_and_shortcut_and_an_icon_that_is_there() {
        let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hv-app/ui/icons");
        // A name the menu does not map is drawn as nothing.
        let menu = std::fs::read_to_string(icons.join("../common/menu.slint")).unwrap();
        for (i, a) in Act::ALL.into_iter().enumerate() {
            assert_eq!(Act::parse(a.as_str()), Some(a));
            let s = a.spec();
            assert!(!s.label.is_empty());
            assert!(s.icon.is_empty() || icons.join(format!("{}.svg", s.icon)).is_file(), "{a:?} has no icon {}", s.icon);
            assert!(s.icon.is_empty() || menu.contains(&format!("name == \"{}\"", s.icon)), "the menu does not draw {}", s.icon);
            for b in &Act::ALL[i + 1..] {
                assert_ne!(a.as_str(), b.as_str());
                assert!(s.keys.is_none() || s.keys != b.spec().keys, "{a:?} and {b:?} have one shortcut");
            }
        }
    }

    #[test]
    fn a_shortcut_is_what_the_menu_says_it_is() {
        let press = |t: &str, ctrl, shift| shortcut(t, ctrl, shift, false, false);
        assert_eq!(press("w", true, false), Some((Act::CloseFolder, None)));
        assert_eq!(press("W", true, true), None);
        assert_eq!(press("T", true, true), Some((Act::ReopenFolder, None)));
        assert_eq!(press("t", true, false), Some((Act::OpenFolder, None)));
        assert_eq!(press("3", true, false), Some((Act::ShowFolder, Some(3))));
        assert_eq!(press("\u{f708}", false, false), Some((Act::Reload, None)));
        // Typing is never an action.
        assert_eq!((press("w", false, false), press("3", false, false), press("ab", true, false)), (None, None, None));
        assert_eq!(shortcut("w", true, false, true, false), None, "AltGr types a letter");
        if !cfg!(target_os = "macos") {
            assert_eq!(press("\t", true, false), Some((Act::NextFolder, None)));
            assert_eq!(press("\u{19}", true, true), Some((Act::PreviousFolder, None)));
        }
        let k = Act::ReopenFolder.spec().keys.unwrap();
        assert_eq!((k.shown_on(false).as_str(), k.shown_on(true).as_str()), ("Ctrl+Shift+T", "\u{21e7}\u{2318}T"));
        assert_eq!(Act::Reload.spec().keys.unwrap().shown(), "F5");
    }

    #[test]
    fn the_step_editor_has_its_own_shortcuts_and_no_page_has_them() {
        let key = |a: Act| a.spec().keys.unwrap();
        assert_eq!((key(Act::StepUp).shown_on(false).as_str(), key(Act::StepUp).shown_on(true).as_str()), ("Alt+\u{2191}", "\u{2325}\u{2191}"));
        assert_eq!(key(Act::Redo).shown_on(true), "\u{21e7}\u{2318}Z");
        let press = |t: &str, ctrl, shift, alt, typing| step_shortcut(t, ctrl, shift, alt, false, typing);
        assert_eq!(press("\u{f700}", false, false, true, true), Some(Act::StepUp));
        assert_eq!(press("\u{f701}", false, false, false, true), None, "an arrow moves the caret");
        assert_eq!(press("z", true, false, false, true), Some(Act::Undo));
        assert_eq!(press("Z", true, true, false, true), Some(Act::Redo));
        assert_eq!((press("\u{7f}", false, false, false, false), press("\u{7f}", false, false, false, true)), (Some(Act::StepDelete), None));
        assert_eq!(press("z", false, false, false, false), None);
        assert_eq!((shortcut("z", true, false, false, false), shortcut("\u{7f}", false, false, false, false)), (None, None));
    }

    #[test]
    fn a_tab_offers_what_it_can_do_and_says_why_not() {
        let mut b = Bench::new();
        let m = b.menu("tab", "1");
        assert!(!m.iter().any(|e| e.act == Act::ShowFolder), "the folder on screen is offered again");
        assert!(!get(&m, Act::MoveLeft).enabled() && get(&m, Act::MoveRight).enabled());
        assert!(!get(&m, Act::ReopenFolder).enabled());
        let m = b.menu("tab", "3");
        assert_eq!(get(&m, Act::ShowFolder).arg, "3");
        assert!(!get(&m, Act::CloseRight).enabled() && get(&m, Act::CloseOthers).enabled());
        b.tabs[2].missing = true;
        assert!(!get(&b.menu("tab", "3"), Act::Reveal).enabled());
        assert!(b.menu("tab", "9").is_empty(), "a closed tab has a menu");
        b.tabs.truncate(1);
        assert!(!b.menu("tab", "1").iter().any(|e| e.act == Act::CloseOthers));
        assert_eq!(b.menu("folders", "").iter().filter(|e| e.act == Act::ShowFolder && e.checked).count(), 1);
    }

    #[test]
    fn a_node_offers_its_own_editor_and_its_file() {
        let b = Bench::new();
        let m = b.menu("node", "agent:app-dev");
        for a in [Act::Details, Act::EditSeat, Act::SwitchOff, Act::Reveal] {
            assert!(get(&m, a).enabled(), "{a:?}");
        }
        assert_eq!(get(&m, Act::CopyPath).arg, ".claude/agents/app-dev.md");
        assert!(get(&m, Act::Reveal).arg.ends_with("app-dev.md") && std::path::Path::new(&get(&m, Act::Reveal).arg).is_absolute());
        assert_eq!(get(&m, Act::HideKind).arg, "agent");
        assert!(!b.menu("seat", "agent:app-dev").iter().any(|e| e.act == Act::HideKind));
        assert!(b.menu("seat", "cmd:deploy").is_empty());
        assert!(get(&b.menu("node", "cmd:deploy"), Act::EditSteps).enabled());
        assert!(!get(&b.menu("node", "human"), Act::CopyPath).enabled());
        assert_eq!(get(&b.menu("node", "cluster:agent"), Act::OpenGroup).arg, "cluster:agent");
        assert!(b.menu("node", "agent:gone").is_empty() && b.menu("node", "cluster:gone").is_empty());
    }

    #[test]
    fn a_path_out_of_the_folder_is_not_shown_in_the_file_manager() {
        let b = Bench::new();
        assert!(!get(&b.menu("file", "../../secret.txt"), Act::Reveal).enabled());
        assert!(get(&b.menu("file", "../../secret.txt"), Act::Reveal).arg.is_empty());
        assert!(get(&b.menu("file", "AGENTS.md"), Act::Reveal).enabled());
        // A folder of the list is a path too; a kind there is not.
        let m = b.menu("group", ".claude/agents/");
        assert_eq!(get(&m, Act::CopyPath).arg, ".claude/agents/");
        assert!(get(&m, Act::Reveal).enabled() && std::path::Path::new(&get(&m, Act::Reveal).arg).is_dir());
        assert!(!get(&b.menu("group", "../"), Act::Reveal).enabled());
        assert_eq!(Target::parse("group", &crate::view::tree::kind_key("agent")), Some(Target::Canvas));
        assert_eq!(get(&b.menu("file", "AGENTS.md"), Act::ShowInHarness).arg, "instr:agents");
    }

    #[test]
    fn findings_tasks_and_the_canvas_have_theirs() {
        let mut b = Bench::new();
        let all = b.snap.assessment["findings"].as_array().unwrap();
        for f in all {
            let m = b.menu("finding", f["key"].as_str().unwrap());
            assert_eq!(get(&m, Act::CopyRule).arg, f["rubric"].as_str().unwrap());
            assert!(get(&m, Act::CopyPrompt).arg == f["key"].as_str().unwrap() && !get(&m, Act::CopyFix).arg.is_empty());
        }
        // A group of the findings table is its rule.
        assert_eq!(get(&b.menu("rule", "SAF-08 \u{b7} The deny list"), Act::CopyPrompt).arg, "SAF-08");
        assert!(b.menu("rule", "SAF-01").is_empty(), "a rule without a finding has a menu");
        assert!(!all.is_empty() && b.menu("finding", "gone").is_empty());
        for key in ["TASK-01", "task:TASK-01"] {
            assert_eq!(get(&b.menu("task", key), Act::ShowInHarness).arg, "task:TASK-01");
        }
        assert!(!get(&b.menu("task", "TASK-99"), Act::ShowInHarness).enabled());
        let m = b.menu("tool", "codex");
        assert!(get(&m, Act::OpenDocs).arg.starts_with("https://") && get(&m, Act::CopyName).arg == "Codex");
        assert!(b.menu("tool", "gone").is_empty());
        let m = b.menu("canvas", "");
        assert!(!get(&m, Act::ExpandAll).enabled() && get(&m, Act::CollapseAll).enabled() && get(&m, Act::ShowKey).enabled());
        b.states.harness.list = Some(true);
        let m = b.menu("canvas", "");
        assert!(!get(&m, Act::Fit).enabled() && get(&m, Act::ShowGraph).enabled());
    }
}
