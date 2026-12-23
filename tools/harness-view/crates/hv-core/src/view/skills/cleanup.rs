//! The clean-up on the Skills page (#114): what competes with what, the review of the copies that may
//! go, and the copies that were moved away and can be put back.
//!
//! `skills::copies` decides what is proposed and why; here it becomes text, and the user's choices
//! are kept. A copy the app may not move cannot be chosen, whatever the page asks.

use super::{copy_state, scope_text, CopyView, Phase, PlanView, State};
use crate::i18n::{tr, trf};
use crate::skills::copies::{conflicts, explain, rule, Advice, Loads, Seen};
use crate::skills::removed::{Kept, MoveError};
use crate::skills::{display_name, Scope, Tool};
use crate::table;
use crate::view::assess::Chip;
use std::path::{Path, PathBuf};

/// One copy of the review.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub advice: Advice,
    /// The user wants it moved away.
    pub chosen: bool,
    pub result: Option<Result<(), MoveError>>,
}

#[derive(Debug, Clone, Default)]
pub struct Cleanup {
    pub items: Vec<Item>,
    pub phase: Phase,
}

impl Cleanup {
    pub fn new(advice: Vec<Advice>) -> Cleanup {
        let items = advice.into_iter().map(|a| Item { chosen: a.propose && a.may_remove && a.changed.is_empty(), advice: a, result: None }).collect();
        Cleanup { items, phase: Phase::Asking }
    }

    pub fn choose(&mut self, dir: &Path, on: bool) {
        if self.phase != Phase::Asking {
            return;
        }
        for i in self.items.iter_mut().filter(|i| i.advice.dir == dir && i.advice.may_remove) {
            i.chosen = on;
        }
    }

    pub fn moved(&mut self, dir: &Path, result: Result<(), MoveError>) {
        for i in self.items.iter_mut().filter(|i| i.advice.dir == dir && i.chosen) {
            i.result = Some(result.clone());
        }
    }

    pub fn finish(&mut self) {
        let chosen = self.items.iter().filter(|i| i.chosen).count();
        let good = self.items.iter().filter(|i| matches!(i.result, Some(Ok(())))).count();
        self.phase = if good == chosen { Phase::Done } else if good > 0 { Phase::Partly } else { Phase::Failed };
    }

    fn failed(&self, i: &Item) -> bool {
        self.phase.is_over() && i.chosen && !matches!(i.result, Some(Ok(())))
    }
}

/// A message about what was put back or emptied, until the next thing is done.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub good: bool,
    pub title: String,
    pub text: String,
}

/// One copy that takes part in a conflict.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rival {
    /// "For you, in every folder".
    pub what_for: String,
    pub path: String,
    pub version: String,
    /// It is the newest, where they differ.
    pub newest: bool,
    pub old: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConflictView {
    /// "Claude Code loads Harness Bootstrap from 2 places".
    pub title: String,
    pub text: String,
    /// An old copy can be the one that is used.
    pub old: bool,
    pub copies: Vec<Rival>,
    /// The page of the tool's documentation this rests on.
    pub source: String,
    /// The tool's own command that settles it, to copy.
    pub command: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeptRow {
    pub id: String,
    pub name: String,
    pub path: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeptView {
    pub rows: Vec<KeptRow>,
    /// How many there are, how much space they take, and where they are.
    pub summary: String,
}

fn purpose(s: Scope) -> String {
    match s {
        Scope::Project => tr("Goes with this folder, for everyone who works in it"),
        Scope::User => tr("For you, in every folder"),
        Scope::Plugin => tr("Comes with a plugin, which its tool updates"),
    }
}

/// Why it is not sure that `tool` loads this copy; empty when it is.
fn doubt(s: &Seen, tool: Tool) -> String {
    if !s.readers.contains(&(tool, Loads::Maybe)) {
        return String::new();
    }
    match (tool, s.install.scope) {
        (_, Scope::Plugin) => tr("the app cannot tell whether the plugin is on"),
        (Tool::Cursor, _) => tr("read while Cursor's setting for the skills of other tools is on"),
        _ => tr("its documentation no longer names this folder"),
    }
}

/// A plugin that is off and still keeps the commands of a skill folder from loading.
fn shut_out(s: &Seen) -> Option<ConflictView> {
    let t = s.taken.as_ref().filter(|t| !t.on)?;
    let (tool, name) = (Tool::ClaudeCode.label(), display_name(&s.install.skill));
    Some(ConflictView {
        title: trf("{0} does not load the extra commands of {1}", &[&tool, &name]),
        text: trf("The plugin {} is turned off and still holds the name. The skill in the folder below works, its extra commands do not. They load after the plugin is uninstalled.", &[&t.by]),
        old: true,
        copies: vec![Rival {
            what_for: purpose(s.install.scope),
            path: crate::paths::shown(&s.install.path),
            version: s.install.version.clone().unwrap_or_else(|| tr("Version unknown")),
            ..Rival::default()
        }],
        source: crate::skills::copies::NAME_TAKEN.to_string(),
        command: t.command.clone(),
    })
}

pub fn conflict_views(seen: &[Seen]) -> Vec<ConflictView> {
    let mut out = competing(seen);
    out.extend(seen.iter().filter_map(shut_out));
    out
}

fn competing(seen: &[Seen]) -> Vec<ConflictView> {
    conflicts(seen)
        .iter()
        .map(|c| ConflictView {
            title: trf("{0} loads {1} from {2} places", &[&c.tool.label(), &display_name(&c.skill), &c.copies.len()]),
            text: explain(c, seen),
            old: c.old,
            copies: c
                .copies
                .iter()
                .filter_map(|p| seen.iter().find(|s| &s.install.path == p))
                .map(|s| {
                    let (what, doubt) = (purpose(s.install.scope), doubt(s, c.tool));
                    let differs = c.newest.is_some() && s.install.version.is_some();
                    Rival {
                        what_for: if doubt.is_empty() { what } else { trf("{} ({})", &[&what, &doubt]) },
                        path: crate::paths::shown(&s.install.path),
                        version: s.install.version.clone().unwrap_or_else(|| tr("Version unknown")),
                        newest: differs && s.install.version == c.newest,
                        old: differs && s.install.version != c.newest,
                    }
                })
                .collect(),
            source: rule(c.tool).source.to_string(),
            command: String::new(),
        })
        .collect()
}

/// "12.3 MB", "340 KB".
pub fn bytes_text(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1}\u{a0}MB", n as f64 / 1_048_576.0)
    } else {
        format!("{}\u{a0}KB", n.div_ceil(1024))
    }
}

fn day(secs: u64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(secs as i64, 0).single().map(|t| t.format("%Y-%m-%d\u{a0}%H:%M").to_string()).unwrap_or_default()
}

fn with_version(skill: &str, version: Option<&str>) -> String {
    match version {
        Some(v) => format!("{} {v}", display_name(skill)),
        None => display_name(skill).to_string(),
    }
}

pub fn kept_view(kept: &[Kept], place: &str) -> KeptView {
    if kept.is_empty() {
        return KeptView::default();
    }
    let total = bytes_text(kept.iter().map(|k| k.bytes).sum());
    KeptView {
        summary: trf("They take {0} in {1}. No tool loads them from there.", &[&total, &place]),
        rows: kept
            .iter()
            .map(|k| KeptRow {
                id: k.id.clone(),
                name: with_version(&k.skill, k.version.as_deref()),
                path: crate::paths::shown(&k.from),
                detail: trf("Moved away on {}, {}", &[&day(k.removed_at), &bytes_text(k.bytes)]),
            })
            .collect(),
    }
}

/// The tools that would be left without a skill they load now.
fn left_without(seen: &[Seen], c: &Cleanup) -> Vec<String> {
    let goes = |s: &&Seen| c.items.iter().any(|i| i.chosen && i.advice.dir == s.install.path);
    let mut out = Vec::new();
    for skill in crate::skills::SKILLS {
        for tool in [Tool::ClaudeCode, Tool::Codex, Tool::Cursor] {
            let mut of = seen.iter().filter(|s| s.install.skill == skill && s.readers.iter().any(|(t, _)| *t == tool)).peekable();
            if of.peek().is_some() && of.all(|s| goes(&s)) {
                out.push(trf("{0} in {1}", &[&display_name(skill), &tool.label()]));
            }
        }
    }
    out
}

fn item_view(c: &Cleanup, i: &Item, next: bool) -> CopyView {
    let a = &i.advice;
    let asking = c.phase == Phase::Asking;
    let (state, state_text, summary) = match (&i.result, i.chosen) {
        (_, false) => ("ready", tr("Stays"), a.reason.clone()),
        (Some(Ok(())), _) => ("done", tr("Moved away"), tr("It can be put back from the Skills page.")),
        (Some(Err(e)), _) => ("failed", tr("Not moved"), e.describe()),
        (None, _) if c.phase.is_over() => ("failed", tr("Not moved"), tr("No answer came for this copy. Look again to see what is there now.")),
        (None, _) if c.phase == Phase::Writing => copy_state(next, a.reason.clone()),
        (None, _) => ("changed", tr("Will be moved away"), a.reason.clone()),
    };
    let whole = |s: &str| s.replace(' ', "\u{a0}");
    CopyView {
        name: format!("{}\u{a0}· {}\u{a0}· {}", whole(&with_version(&a.skill, a.version.as_deref())), whole(a.tool.label()), whole(&scope_text(a.scope))),
        path: crate::paths::shown(&a.dir),
        place: a.dir.clone(),
        skill_id: a.skill.clone(),
        summary,
        state,
        state_text,
        failed: c.failed(i),
        local_changes: a.changed.len(),
        can_choose: asking && a.may_remove,
        replace_local: i.chosen,
        command: if asking { a.command.clone() } else { String::new() },
    }
}

/// The files the user changed in the copies that stay for that reason.
fn changed_rows(c: &Cleanup) -> Vec<table::Row> {
    let mut out = Vec::new();
    for (n, i) in c.items.iter().enumerate() {
        let dir = crate::paths::shown(&i.advice.dir);
        for rel in &i.advice.changed {
            out.push(table::Row {
                key: format!("{n}/{rel}"),
                cells: vec![rel.clone(), tr("Changed or added by you")],
                short: rel.clone(),
                group: dir.clone(),
                filter: "yours".into(),
                tone: "caution".into(),
                ..table::Row::default()
            });
        }
    }
    out
}

pub fn plan_view(state: &State) -> Option<PlanView> {
    let c = state.cleanup.as_ref()?;
    let seen = state.inventory.as_ref().map_or(&[][..], |i| &i.seen);
    let chosen = c.items.iter().filter(|i| i.chosen).count();
    let good = c.items.iter().filter(|i| matches!(i.result, Some(Ok(())))).count();
    let next = c.items.iter().position(|i| i.chosen && i.result.is_none());
    let rows = changed_rows(c);
    let none = left_without(seen, c);
    let chips: Vec<Chip> = Vec::new();
    Some(PlanView {
        cleaning: true,
        title: tr("Clean up the copies"),
        phase: c.phase,
        outcome: match c.phase {
            Phase::Asking => String::new(),
            Phase::Writing => tr("Each copy is whole in one place at any moment. Leave the app open until it is done."),
            Phase::Done => trf("{} copies were moved away. They can be put back from the Skills page.", &[&good]),
            Phase::Partly => trf("{0} of {1} copies were moved away. Below is why the others were not.", &[&good, &chosen]),
            Phase::Failed => tr("Each copy below says why."),
        },
        copies: c.items.iter().enumerate().map(|(n, i)| item_view(c, i, next == Some(n))).collect(),
        summary: tr("Only the folders you choose are moved, into a folder of this app, and they can be put back."),
        warning: if none.is_empty() || c.phase != Phase::Asking { String::new() } else { trf("Nothing would be left of: {}.", &[&none.join(", ")]) },
        writes: chosen,
        failed: c.items.iter().filter(|i| c.failed(i)).count(),
        table: table::view(&rows, &state.table, table::PAGE_SIZE),
        chips,
        ..PlanView::default()
    })
}

/// The folders that were chosen, for the confirmation.
pub fn chosen(c: &Cleanup) -> Vec<PathBuf> {
    c.items.iter().filter(|i| i.chosen).map(|i| i.advice.dir.clone()).collect()
}
