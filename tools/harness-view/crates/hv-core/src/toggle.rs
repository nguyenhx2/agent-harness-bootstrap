//! Runtime enable/disable for rules, commands and hooks, sharing one contract
//! with the harness's own harness-toggle.py (the reference implementation):
//!   - rules/commands move between .claude/<kind>s/X.md and .claude/disabled/<kind>s/X.md
//!   - hooks additionally have their settings.json registration objects removed
//!     and stored verbatim (with event/matcher/group_index/hook_index) in
//!     .claude/disabled.json, so enabling restores them exactly where they were
//!   - .claude/disabled.json is the committed record; atomic writes, sorted
//!     keys, trailing newline, never a timestamp
//!   - settings.json is rewritten with indent 2 PRESERVING key order (order is
//!     semantic there); disabled.json is the only file written with sorted keys
//! Safety tiers match harness-toggle.py:
//!   HARD  - refused (403) unless `confirm_hard` carries the exact phrase
//!           `disable <name>`. The CLI requires the USER to type that phrase and
//!           forbids the model from composing it; the browser has no model in
//!           the loop at all, so the page prompts for it and sends what the
//!           human typed. Same phrase, same gate, two front ends.
//!   SOFT  - refused (409) unless the caller passes an explicit acknowledgement
//! Every toggle holds the repository's mutation lock and writes a journal of the
//! original files and the moves before it changes anything, so a toggle killed
//! half way is rolled back on the next run (journal.rs; same contract as
//! harness-toggle.py).
//! Agents ARE toggleable (a parked seat quarantines to .claude/disabled/agents/),
//! but every seat is at least SOFT, and the seats the harness structurally
//! assumes - the sole spawner and the review gates - are HARD.

use crate::i18n::n_;
use crate::scan::sort_keys_deep;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct ToggleError {
    pub code: u16,
    pub msg: String,
}

fn err(code: u16, msg: impl Into<String>) -> ToggleError {
    ToggleError { code, msg: msg.into() }
}

/// The items that need the typed phrase. Compare with `is_hard`, never `==`.
pub const HARD: &[(&str, &str)] = &[
    ("hook", "protect-secrets"),
    ("hook", "guard-agent-spawn"),
    ("hook", "protect-harness"),
    ("rule", "security-privacy"),
    ("rule", "agent-guardrails"),
    ("command", "review-changes"),
    ("command", "spec-lock"),
    // The seats the rest of the harness is built around. Only the orchestrator
    // holds Agent, so parking it removes dispatch entirely; the review seats are
    // the code-review gate that /harness-tune may rescope but never remove.
    ("agent", "orchestrator"),
    ("agent", "code-reviewer"),
    ("agent", "security-reviewer"),
    ("agent", "reviewer"),
    ("agent", "checker"),
    ("agent", "spec-guardian"),
];

/// Whether `kind/name` is HARD-protected. Case does not count, as in harness-toggle.py: on Windows
/// and macOS `Protect-Secrets` names the same file, so it must meet the same gate.
pub fn is_hard(kind: &str, name: &str) -> bool {
    HARD.iter().any(|(k, n)| *k == kind && n.eq_ignore_ascii_case(name))
}

/// The phrase a HARD-protected item needs before it will move. The CLI takes it
/// as `--confirm "disable <name>"` typed by the user; the page prompts for it.
fn hard_phrase(name: &str) -> String {
    format!("disable {name}")
}

/// SOFT-protected items and what each one does, mirroring harness-toggle.py's SOFT set (which
/// requires --yes). Each text is a sentence the app shows, translated, before it switches one off.
const SOFT: &[(&str, &str, &str)] = &[
    ("hook", "guard-main-commit", n_("It blocks direct commits to the default branch.")),
    ("hook", "check-commit-msg", n_("It enforces the conventional-commit contract.")),
    ("hook", "protect-adr", n_("It protects accepted ADRs from silent edits.")),
    ("rule", "ai-governance", n_("It carries the AI-governance ground rules.")),
    ("rule", "ci", n_("It keeps CI checks, deploys and secrets behind their gates.")),
];

/// What a SOFT-protected item protects, or None when the item is unprotected.
///
/// The static SOFT table names individual rules and hooks. Agents are not in it
/// by name because the rule is categorical: parking ANY seat is a roster change,
/// and a routing row pointing at a seat that is not there is a dispatch to
/// nowhere. So every non-HARD agent is SOFT, whatever it is called.
pub(crate) fn soft_reason(kind: &str, name: &str) -> Option<&'static str> {
    if let Some((_, _, protects)) = SOFT.iter().find(|(k, n, _)| *k == kind && n.eq_ignore_ascii_case(name)) {
        return Some(protects);
    }
    if kind == "agent" {
        return Some(n_("It is a roster seat the orchestrator's routing table still lists, so parking it leaves a dispatch pointing at nothing."));
    }
    None
}

fn canon_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "rule" | "rules" => Some("rule"),
        "command" | "commands" | "cmd" => Some("command"),
        "hook" | "hooks" => Some("hook"),
        "agent" | "agents" => Some("agent"),
        _ => None,
    }
}

fn kind_dir(kind: &str) -> &'static str {
    match kind {
        "rule" => "rules",
        "command" => "commands",
        "agent" => "agents",
        _ => "hooks",
    }
}

/// Atomic replace: write a temp file then rename over the target. fs::rename
/// replaces the destination on both Windows and Unix, so the target never
/// stops existing.
///
/// The temp file is a sibling with a per-process, per-call name, created with
/// `create_new` so an existing file of that name - or a link planted there - is
/// never written through, and flushed to disk before the rename so a crash
/// cannot leave the target pointing at an empty file.
pub fn atomic_write(path: &Path, content: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = path.with_file_name(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()
    })();
    if let Err(e) = written.and_then(|_| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// A path toggle is about to write, move or create, refused (403) when it
/// resolves outside the repository through a link. See contain.rs.
fn guard(root: &Path, p: &Path) -> Result<PathBuf, ToggleError> {
    // The entry, not what a link at the end points to: a quarantined hook that
    // is a link moves as a link.
    crate::contain::entry_within_root(root, p).map_err(|m| err(403, m))
}

/// A harness file toggle is about to rewrite: contained, and not a link (403).
fn wguard(root: &Path, p: &Path) -> Result<PathBuf, ToggleError> {
    crate::contain::writable_file(root, p).map_err(|m| err(403, m))
}

/// Canonical form for disabled.json: sorted keys at every depth, indent 2,
/// trailing newline.
fn canonical_sorted(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(&sort_keys_deep(v)).unwrap_or_else(|_| "{}".into());
    s.push('\n');
    s
}

/// Canonical form for settings.json: indent 2, trailing newline, key order
/// preserved (NOT sorted - order is semantic there).
fn pretty_preserve(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".into());
    s.push('\n');
    s
}

fn load_disabled(root: &Path) -> Vec<Value> {
    let p = root.join(".claude").join("disabled.json");
    let entries = fs::read_to_string(&p)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("disabled").and_then(|d| d.as_array()).cloned())
        .unwrap_or_default();
    entries
        .into_iter()
        .filter(|e| {
            e.get("kind").and_then(|k| k.as_str()).is_some()
                && e.get("name").and_then(|n| n.as_str()).is_some()
        })
        .collect()
}

fn save_disabled(root: &Path, mut entries: Vec<Value>) -> Result<(), ToggleError> {
    entries.sort_by_key(|e| {
        format!(
            "{}/{}",
            e.get("kind").and_then(|k| k.as_str()).unwrap_or(""),
            e.get("name").and_then(|n| n.as_str()).unwrap_or("")
        )
    });
    let doc = json!({"disabled": entries, "version": 1});
    let p = wguard(root, &root.join(".claude").join("disabled.json"))?;
    atomic_write(&p, &canonical_sorted(&doc))
        .map_err(|e| err(500, format!("write disabled.json: {e}")))
}

/// Refuse a move whose destination is already taken. `fs::rename` replaces an
/// existing file without a word, and the journal records only the source - so a
/// quarantined copy left behind, or an active file recreated after a disable,
/// would be overwritten and lost for good. Called for every move before the
/// journal is written (nothing changes), and again by `move_file` itself.
fn refuse_occupied(root: &Path, to: &Path) -> Result<(), ToggleError> {
    // symlink_metadata, not exists(): a dangling link is still in the way.
    if fs::symlink_metadata(to).is_ok() {
        let shown = crate::journal::rel(root, to).unwrap_or_else(|_| crate::paths::shown(to));
        return Err(err(
            409,
            format!(
                "refused: {shown} already exists, and moving onto it would destroy it - \
                 compare the two copies and remove the one you do not want first"
            ),
        ));
    }
    Ok(())
}

fn move_file(root: &Path, from: &Path, to: &Path) -> Result<(), ToggleError> {
    let from = &guard(root, from)?;
    let to = &guard(root, to)?;
    // The lock serialises every mutation this tool makes, so between this check
    // and the rename only an outside process could create `to`.
    refuse_occupied(root, to)?;
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| err(500, format!("mkdir: {e}")))?;
    }
    fs::rename(from, to).map_err(|e| err(500, format!("move {} -> {}: {e}", crate::paths::shown(from), crate::paths::shown(to))))
}

/// Files belonging to an item on the given side, in harness-toggle.py's order:
/// for hooks the .sh flavor first, then .ps1; only files that exist.
fn item_files(root: &Path, kind: &str, name: &str, disabled: bool) -> Vec<PathBuf> {
    let sub = kind_dir(kind);
    let base = if disabled {
        root.join(".claude").join("disabled").join(sub)
    } else {
        root.join(".claude").join(sub)
    };
    if kind == "hook" {
        ["sh", "ps1"]
            .iter()
            .map(|ext| base.join(format!("{name}.{ext}")))
            .filter(|p| p.is_file())
            .collect()
    } else {
        let p = base.join(format!("{name}.md"));
        if p.is_file() {
            vec![p]
        } else {
            Vec::new()
        }
    }
}

/// Remove every hook object whose command references hooks/<name>. and return
/// the removed objects with their coordinates, matching harness-toggle.py:
/// [{event, matcher, group_index, hook_index, hook}]. Groups left without
/// hooks are dropped; event keys are kept even when their group list empties.
fn strip_registration(settings: &mut Map<String, Value>, hook_name: &str) -> Vec<Value> {
    let mut removed = Vec::new();
    // Case does not count here either: the registration may spell the file another way.
    let needle = format!("hooks/{hook_name}.").to_lowercase();
    let Some(events) = settings.get_mut("hooks").and_then(|h| h.as_object_mut()) else {
        return removed;
    };
    for (event, arr) in events.iter_mut() {
        let Some(groups) = arr.as_array_mut() else { continue };
        for (gi, group) in groups.iter_mut().enumerate() {
            let Some(g) = group.as_object_mut() else { continue };
            let matcher = g
                .get("matcher")
                .and_then(|m| m.as_str())
                .unwrap_or("*")
                .to_string();
            let hooks_in = g
                .get("hooks")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default();
            let mut kept = Vec::new();
            for (hi, h) in hooks_in.into_iter().enumerate() {
                let cmd = h
                    .get("command")
                    .and_then(|c| c.as_str())
                    .unwrap_or("")
                    .replace('\\', "/")
                    .to_lowercase();
                if cmd.contains(&needle) {
                    removed.push(json!({
                        "event": event, "matcher": matcher,
                        "group_index": gi, "hook_index": hi, "hook": h
                    }));
                } else {
                    kept.push(h);
                }
            }
            g.insert("hooks".into(), Value::Array(kept));
        }
        // drop groups with no hooks left; keep the event key itself
        let filtered: Vec<Value> = groups
            .iter()
            .filter(|g| {
                !g.is_object()
                    || g.get("hooks")
                        .and_then(|x| x.as_array())
                        .map(|a| !a.is_empty())
                        .unwrap_or(false)
            })
            .cloned()
            .collect();
        *arr = Value::Array(filtered);
    }
    removed
}

/// Reinsert stored registrations at their recorded positions, matching
/// harness-toggle.py: the group is found by matcher (created at group_index if
/// missing) and the hook object is inserted at hook_index.
fn restore_registration(settings: &mut Map<String, Value>, regs: &[Value]) {
    if !settings.get("hooks").is_some_and(|h| h.is_object()) {
        settings.insert("hooks".into(), json!({}));
    }
    let Some(events) = settings.get_mut("hooks").and_then(|h| h.as_object_mut()) else {
        return;
    };
    for reg in regs {
        let event = reg.get("event").and_then(|e| e.as_str()).unwrap_or("PostToolUse");
        let matcher = reg.get("matcher").and_then(|m| m.as_str()).unwrap_or("*");
        let group_index = reg.get("group_index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
        let hook_index = reg.get("hook_index").and_then(|i| i.as_u64()).unwrap_or(u64::MAX) as usize;
        let hook = reg.get("hook").cloned().unwrap_or(Value::Null);
        let arr = events
            .entry(event.to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        let Some(groups) = arr.as_array_mut() else { continue };
        let pos = groups.iter().position(|g| {
            g.get("matcher").and_then(|m| m.as_str()).unwrap_or("*") == matcher
        });
        let gi = match pos {
            Some(i) => i,
            None => {
                let group = json!({"matcher": matcher, "hooks": []});
                let at = group_index.min(groups.len());
                groups.insert(at, group);
                at
            }
        };
        if let Some(hooks) = groups[gi].get_mut("hooks").and_then(|x| x.as_array_mut()) {
            let at = hook_index.min(hooks.len());
            hooks.insert(at, hook);
        } else if let Some(g) = groups[gi].as_object_mut() {
            g.insert("hooks".into(), json!([hook]));
        }
    }
}

/// settings.json as the JSON object it must be, or None when there is none.
/// Anything else is refused rather than skipped: a hook moved out while its
/// registration stays behind is a broken harness, and indexing a JSON array or
/// string by key panics.
fn load_settings(root: &Path) -> Result<Option<Map<String, Value>>, ToggleError> {
    let sp = root.join(".claude").join("settings.json");
    let text = match fs::read_to_string(&sp) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err(500, format!("could not read .claude/settings.json: {e}"))),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(m)) => Ok(Some(m)),
        Ok(_) => Err(err(
            400,
            "refused: .claude/settings.json is not a JSON object, so no hook registration \
             can be read or written in it; fix the file before toggling a hook",
        )),
        Err(e) => Err(err(
            400,
            format!(
                "refused: .claude/settings.json does not parse ({e}); fix the file before \
                 toggling a hook"
            ),
        )),
    }
}

fn write_settings(root: &Path, settings: &Map<String, Value>) -> Result<(), ToggleError> {
    let sp = wguard(root, &root.join(".claude").join("settings.json"))?;
    atomic_write(&sp, &pretty_preserve(&Value::Object(settings.clone())))
        .map_err(|e| err(500, format!("write settings.json: {e}")))
}

/// Toggle one item. `confirm_soft` is the explicit acknowledgement required to
/// disable a SOFT-protected item (harness-toggle.py's --yes). `confirm_hard` is
/// the literal phrase `disable <name>` required for a HARD-protected one
/// (harness-toggle.py's --confirm), and must be what a human typed - the page
/// prompts for it and sends it verbatim, exactly as the CLI takes it.
pub fn toggle(
    root: &Path,
    kind: &str,
    name: &str,
    enable: bool,
    reason: &str,
    confirm_soft: bool,
    confirm_hard: &str,
) -> Result<String, ToggleError> {
    let kind = canon_kind(kind)
        .ok_or_else(|| err(400, "kind must be rule, command, hook or agent"))?;
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(err(400, "invalid name"));
    }
    if !enable {
        if is_hard(kind, name) {
            let want = hard_phrase(name);
            // Compared byte-for-byte and never trimmed or case-folded: the point
            // of the phrase is that someone typed exactly it, and a gate that
            // accepts "Disable X " accepts a paraphrase.
            if confirm_hard != want {
                return Err(err(
                    403,
                    format!(
                        "{kind}/{name} is HARD-protected. Disabling it removes a control the \
                         rest of the harness assumes.\nTo proceed, the phrase `{want}` must be \
                         typed literally and sent as confirm_hard. Never compose it on the \
                         user's behalf."
                    ),
                ));
            }
        }
        if let Some(protects) = soft_reason(kind, name) {
            if !confirm_soft {
                return Err(err(
                    409,
                    format!(
                        "{kind}/{name} is a protected control. {protects} \
                         Confirm the user asked for this (confirm_soft) to proceed."
                    ),
                ));
            }
        }
    }

    if enable {
        do_enable(root, kind, name)
    } else {
        do_disable(root, kind, name, reason)
    }
}

/// A journal or lock failure as a toggle error: 409 when another change holds
/// the lock (repeat it), 500 for anything else.
fn jerr(m: String) -> ToggleError {
    if m.starts_with("another change") {
        err(409, m)
    } else if m.starts_with("refused") {
        err(403, m)
    } else {
        err(500, m)
    }
}

fn do_disable(root: &Path, kind: &str, name: &str, reason: &str) -> Result<String, ToggleError> {
    // Serialised and journaled: see journal.rs. Everything below is read under
    // the lock, so a concurrent toggle cannot slip between the read of
    // disabled.json and its rewrite.
    let mut held = crate::journal::lock(root).map_err(jerr)?;
    let files = item_files(root, kind, name, false);
    if files.is_empty() {
        return Err(err(404, format!("no active {kind} named `{name}`")));
    }
    let entries = load_disabled(root);
    if entries.iter().any(|e| {
        e.get("kind").and_then(|k| k.as_str()) == Some(kind)
            && e.get("name").and_then(|n| n.as_str()) == Some(name)
    }) {
        return Err(err(
            409,
            format!("{kind}/{name} is already listed in disabled.json"),
        ));
    }

    let sub = kind_dir(kind);
    let mut entry = Map::new();
    entry.insert("kind".into(), json!(kind));
    entry.insert("name".into(), json!(name));
    // the file actually present, not an assumed flavor (correct on a
    // ps1-only harness)
    let first_name = files[0].file_name().and_then(|x| x.to_str()).unwrap_or(name);
    entry.insert("from".into(), json!(format!(".claude/{sub}/{first_name}")));
    entry.insert("reason".into(), json!(reason));

    // Work out every change before making any of them.
    let mut new_settings = None;
    let mut removed_count = 0usize;
    if kind == "hook" {
        if let Some(mut settings) = load_settings(root)? {
            let regs = strip_registration(&mut settings, name);
            if !regs.is_empty() {
                removed_count = regs.len();
                entry.insert("registration".into(), Value::Array(regs));
                new_settings = Some(settings);
            }
        }
    }
    let qdir = root.join(".claude").join("disabled").join(sub);
    let mut moves = Vec::new();
    for f in &files {
        // item_files() built every path from `<name>.<ext>`, so a file name is
        // always there; a path without one is skipped, never unwrapped.
        let Some(fname) = f.file_name() else { continue };
        moves.push((guard(root, f)?, guard(root, &qdir.join(fname))?));
    }

    for (_, to) in &moves {
        refuse_occupied(root, to)?;
    }

    // The journal: the original settings.json and disabled.json, and the moves.
    // Written before anything changes, so an interruption at any later point is
    // rolled back to exactly this state.
    let mut plan = crate::journal::Plan::new("disable", format!("{kind}/{name}"));
    if new_settings.is_some() {
        plan.keep(root, &root.join(".claude").join("settings.json")).map_err(jerr)?;
    }
    plan.keep(root, &root.join(".claude").join("disabled.json")).map_err(jerr)?;
    for (from, to) in &moves {
        plan.moving(root, from, to).map_err(jerr)?;
    }
    plan.write(root).map_err(jerr)?;

    // settings first, then files: a mid-operation failure must never leave a
    // quarantined hook still registered (harness-toggle.py's order)
    let applied = (|| {
        if let Some(settings) = &new_settings {
            write_settings(root, settings)?;
            held.step().map_err(jerr)?;
        }
        for (from, to) in &moves {
            move_file(root, from, to)?;
            held.step().map_err(jerr)?;
        }
        let mut entries = entries;
        entries.push(Value::Object(entry));
        save_disabled(root, entries)?;
        held.step().map_err(jerr)
    })();
    if let Err(e) = applied {
        return Err(err(e.code, crate::journal::roll_back(root, &held, &e.msg)));
    }
    crate::journal::commit(root).map_err(jerr)?;
    Ok(if kind == "hook" {
        format!("disabled {kind}/{name} ({removed_count} registration(s) removed)")
    } else {
        format!("disabled {kind}/{name}")
    })
}

fn do_enable(root: &Path, kind: &str, name: &str) -> Result<String, ToggleError> {
    let mut held = crate::journal::lock(root).map_err(jerr)?;
    let entries = load_disabled(root);
    let idx = entries.iter().position(|e| {
        e.get("kind").and_then(|k| k.as_str()) == Some(kind)
            && e.get("name").and_then(|n| n.as_str()) == Some(name)
    });
    let files = item_files(root, kind, name, true);
    // filesystem fallback: a quarantined file with no disabled.json record is
    // still enabled (harness-toggle.py behaves the same)
    if idx.is_none() && files.is_empty() {
        return Err(err(404, format!("{kind}/{name} is not disabled")));
    }

    let adir = guard(root, &root.join(".claude").join(kind_dir(kind)))?;
    let mut moves = Vec::new();
    for f in &files {
        let Some(fname) = f.file_name() else { continue };
        moves.push((guard(root, f)?, guard(root, &adir.join(fname))?));
    }
    for (_, to) in &moves {
        refuse_occupied(root, to)?;
    }
    let mut new_settings = None;
    if kind == "hook" {
        if let Some(i) = idx {
            let regs = entries[i]
                .get("registration")
                .and_then(|r| r.as_array())
                .cloned()
                .unwrap_or_default();
            if !regs.is_empty() {
                if let Some(mut settings) = load_settings(root)? {
                    restore_registration(&mut settings, &regs);
                    new_settings = Some(settings);
                }
            }
        }
    }

    let mut plan = crate::journal::Plan::new("enable", format!("{kind}/{name}"));
    if new_settings.is_some() {
        plan.keep(root, &root.join(".claude").join("settings.json")).map_err(jerr)?;
    }
    if idx.is_some() {
        plan.keep(root, &root.join(".claude").join("disabled.json")).map_err(jerr)?;
    }
    for (from, to) in &moves {
        plan.moving(root, from, to).map_err(jerr)?;
    }
    plan.write(root).map_err(jerr)?;

    let applied = (|| -> Result<(), ToggleError> {
        fs::create_dir_all(&adir).map_err(|e| err(500, format!("mkdir: {e}")))?;
        for (from, to) in &moves {
            move_file(root, from, to)?;
            held.step().map_err(jerr)?;
        }
        if let Some(settings) = &new_settings {
            write_settings(root, settings)?;
            held.step().map_err(jerr)?;
        }
        if let Some(i) = idx {
            let mut entries = entries;
            entries.remove(i);
            save_disabled(root, entries)?;
            held.step().map_err(jerr)?;
        }
        Ok(())
    })();
    if let Err(e) = applied {
        return Err(err(e.code, crate::journal::roll_back(root, &held, &e.msg)));
    }
    crate::journal::commit(root).map_err(jerr)?;
    Ok(format!("enabled {kind}/{name}"))
}

/// Rewrite settings.json in the same canonical form toggling uses (indent 2,
/// key order preserved, trailing newline), so a later disable/enable round
/// trip is byte-exact.
pub fn canonicalize_settings(root: &Path) -> std::io::Result<()> {
    let sp: PathBuf = root.join(".claude").join("settings.json");
    if sp.is_file() {
        let txt = fs::read_to_string(&sp)?;
        if let Ok(v) = serde_json::from_str::<Value>(&txt) {
            let sp = crate::contain::writable_file(root, &sp)
                .map_err(|m| std::io::Error::new(std::io::ErrorKind::PermissionDenied, m))?;
            atomic_write(&sp, &pretty_preserve(&v))?;
        }
    }
    Ok(())
}
