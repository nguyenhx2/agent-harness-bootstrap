//! Hook registrations: settings.json's and a seat's own frontmatter share one shape.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

use super::{rel, Build};

/// Pull the hook script name out of a registration command string.
/// The `hooks/<name>.sh` (or `.ps1`) occurrence wins over any other `hooks/`
/// in the line, so an argument such as `.claude/hooks/data` after the script
/// cannot rename it; failing that, the last occurrence, as before.
pub fn hook_name_from_command(cmd: &str) -> Option<String> {
    let norm = cmd.replace('\\', "/");
    let mut last = None;
    let mut start = 0;
    while let Some(i) = norm[start..].find("hooks/") {
        let at = start + i + "hooks/".len();
        let name: String = norm[at..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !name.is_empty() {
            let after = &norm[at + name.len()..];
            if after.starts_with(".sh") || after.starts_with(".ps1") {
                return Some(name);
            }
            last = Some(name);
        }
        start = at;
    }
    last
}

/// Events whose hook gates a tool call: exit 2 stops the call or refuses the
/// permission. A hook is `blocking` when any of its registrations is on one of
/// these. Stop and UserPromptSubmit hooks can exit 2 as well, but most of them
/// are advisory (a graph refresh, a log line), and badging every one of them
/// "blocks the call" would say something the event alone cannot prove.
pub const TOOL_GATE_EVENTS: &[&str] = &["PreToolUse", "PermissionRequest"];

/// One hook registration, from settings.json or from a seat's own frontmatter.
pub struct HookReg {
    /// `settings` or `agent:<name>`
    pub source: String,
    pub event: String,
    pub matcher: String,
    /// The command, or for a prompt/agent/http hook its type and text.
    pub command: String,
    /// The `.claude/hooks/<name>` the command runs, when it runs one.
    pub hook: Option<String>,
}

impl HookReg {
    /// `PreToolUse Agent -> spawn-guard`, the form the viewer shows.
    pub fn summary(&self) -> String {
        let target = match &self.hook {
            Some(h) => h.clone(),
            None => cap(&self.command, 120),
        };
        if self.matcher == "*" || self.matcher.is_empty() {
            format!("{} -> {target}", self.event)
        } else {
            format!("{} {} -> {target}", self.event, self.matcher)
        }
    }
}

pub(crate) fn cap(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() > n {
        s.chars().take(n).collect::<String>() + "..."
    } else {
        s.to_string()
    }
}

/// Every registration in a `hooks:` value - settings.json's and a subagent
/// frontmatter's share one shape: event -> [{matcher, hooks: [{type, command}]}].
pub fn hook_regs(source: &str, hooks: &Value) -> Vec<HookReg> {
    let mut out = Vec::new();
    let Some(events) = hooks.as_object() else { return out };
    for (event, groups) in events {
        for group in groups.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let matcher = group.get("matcher").and_then(|m| m.as_str()).unwrap_or("*");
            for h in group.get("hooks").and_then(|x| x.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
                let ty = h.get("type").and_then(|t| t.as_str()).unwrap_or("command");
                let cmd = h.get("command").and_then(|c| c.as_str());
                let command = match cmd {
                    Some(c) => c.to_string(),
                    None => {
                        let body = ["prompt", "url"]
                            .iter()
                            .find_map(|k| h.get(*k).and_then(|x| x.as_str()))
                            .unwrap_or("");
                        format!("{ty}: {body}")
                    }
                };
                out.push(HookReg {
                    source: source.to_string(),
                    event: event.clone(),
                    matcher: matcher.to_string(),
                    hook: cmd.and_then(hook_name_from_command),
                    command,
                });
            }
        }
    }
    out
}

/// Registrations declared in the active seats' own frontmatter. Public for the
/// assessment, which must see a registration whose hook file is missing - and
/// a missing file produces no node to find it through.
pub fn agent_hook_regs(root: &Path) -> Vec<HookReg> {
    agent_hook_regs_with(&super::Files::new(root))
}

/// `agent_hook_regs` read through a scan's file cache.
pub fn agent_hook_regs_with(fx: &super::Files) -> Vec<HookReg> {
    let root = fx.root();
    let mut out = Vec::new();
    let b = super::Build::reader(fx);
    for name in b.md_stems(&root.join(".claude/agents")) {
        if let Some(h) = b.frontmatter_tree(&root.join(".claude/agents").join(format!("{name}.md"))).get("hooks") {
            out.extend(hook_regs(&format!("agent:{name}"), h));
        }
    }
    out
}

/// Hooks: one node per name, across both flavors and the quarantine. A hook counts as disabled
/// only when ALL its flavor files are quarantined; the representative file is the .sh if
/// present, an active flavor beating a disabled one at equal extension (harness-graph.py's
/// tie-break). Then settings.json: which hooks are registered, and under what.
pub(super) fn collect(b: &mut Build) {
    let mut hook_variants: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for (dir_tail, disabled) in [(".claude/hooks".to_string(), false), (".claude/disabled/hooks".to_string(), true)] {
        if let Some(listing) = b.fx.list(&b.root.join(&dir_tail)) {
            let mut entries: Vec<String> = listing.iter().filter_map(|e| e.name.clone()).collect();
            entries.sort();
            for fname in entries {
                let stem = match fname.rsplit_once('.') {
                    Some((s, "sh")) | Some((s, "ps1")) => s.to_string(),
                    _ => continue,
                };
                let file = format!("{dir_tail}/{fname}");
                hook_variants.entry(stem).or_default().push((file, disabled));
            }
        }
    }
    for (stem, mut files) in hook_variants {
        let all_disabled = files.iter().all(|(_, d)| *d);
        files.sort_by_key(|(f, d)| (!f.ends_with(".sh"), *d, f.clone()));
        let dis = all_disabled || b.listed.contains(&format!("hook/{stem}"));
        b.hook_files.insert(stem, (files[0].0.clone(), dis));
    }

    let settings_path = b.claude.join("settings.json");
    let have_settings = settings_path.is_file();
    b.settings = b.fx.text(&settings_path).and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let settings_regs: Vec<HookReg> =
        b.settings.as_ref().and_then(|v| v.get("hooks")).map(|h| hook_regs("settings", h)).unwrap_or_default();
    if have_settings {
        let mut node = json!({"id": "settings", "type": "settings", "label": "settings.json",
                   "file": rel(b.root, ".claude/settings.json"), "disabled": false,
                   // Editable through the same key-and-name write path the
                   // instruction files use, which is why settings.json has an
                   // entry in instruction::FILES despite not being one.
                   "edit": {"key": "settings", "name": ""}});
        // Registrations that run no file in .claude/hooks/: an inline command, a
        // Python hook, a prompt or http hook. They fire all the same, and a
        // viewer that only drew hook files hid every SessionStart one-liner.
        let other: Vec<String> = settings_regs
            .iter()
            .filter(|r| r.hook.as_ref().map(|h| !b.hook_files.contains_key(h)).unwrap_or(true))
            .map(HookReg::summary)
            .collect();
        if !other.is_empty() {
            node["meta"] = json!({ "otherHooks": other });
        }
        b.nodes.insert("settings".into(), node);
    }

    for (name, (file, disabled)) in &b.hook_files {
        let id = format!("hook:{name}");
        let mut meta = Map::new();
        let regs: Vec<&HookReg> =
            settings_regs.iter().chain(b.agent_regs.iter()).filter(|r| r.hook.as_deref() == Some(name.as_str())).collect();
        let registered = !regs.is_empty();
        meta.insert("registered".into(), json!(registered));
        if let Some(first) = regs.first() {
            meta.insert("event".into(), json!(first.event));
            meta.insert("matcher".into(), json!(first.matcher));
            let gates = regs.iter().any(|r| TOOL_GATE_EVENTS.contains(&r.event.as_str()));
            meta.insert("blocking".into(), json!(gates));
        }
        // Registered more than once (two events, or settings plus a seat): list
        // every one, because the first alone under-reports what the hook guards.
        let mut seen: Vec<String> = Vec::new();
        for r in &regs {
            let s = if r.matcher == "*" { r.event.clone() } else { format!("{} {}", r.event, r.matcher) };
            if !seen.contains(&s) {
                seen.push(s);
            }
        }
        if seen.len() > 1 {
            meta.insert("events".into(), json!(seen));
        }
        // A hook a seat registers in its own frontmatter fires only while that
        // seat runs. `scope` names the seats; absent means session-wide.
        let mut scope: Vec<String> = regs.iter().filter_map(|r| r.source.strip_prefix("agent:").map(String::from)).collect();
        scope.sort();
        scope.dedup();
        if !scope.is_empty() {
            for a in &scope {
                b.edges.push((format!("agent:{a}"), id.clone(), "triggers".into(), 0));
            }
            if !regs.iter().any(|r| r.source == "settings") {
                meta.insert("scope".into(), json!(scope));
            }
        }
        b.nodes.insert(
            id.clone(),
            json!({"id": id, "type": "hook", "label": name,
                   "file": rel(b.root, file), "disabled": disabled, "meta": Value::Object(meta)}),
        );
        if have_settings && regs.iter().any(|r| r.source == "settings") {
            b.edges.push(("settings".into(), format!("hook:{name}"), "triggers".into(), 0));
        }
    }
}
