//! Seats: who reviews, who may spawn whom, and the subagent frontmatter fields.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

use super::hooks::{cap, hook_regs, HookReg};
use super::text::{as_list, description, split_top, strip_comment, unquote};
use super::{rel, Build};

const REVIEWERS: &[&str] = &[
    "code-reviewer",
    "merge-manager",
    "reviewer",
    "security-reviewer",
    "spec-guardian",
];

/// A seat whose job is to judge work rather than produce it. The fixed names are
/// the scaffolder's; the suffixes catch the same role under another spelling
/// (`security-privacy-reviewer`, `fact-checker`); `checker` is the skill's own
/// review gate for research, strategy and docs repositories, and `editor` the
/// one a writing repository usually names.
pub fn is_review_seat(name: &str) -> bool {
    REVIEWERS.contains(&name)
        || name == "editor"
        || name == "checker"
        || ["reviewer", "-checker", "auditor", "critic", "verifier"]
            .iter()
            .any(|s| name.ends_with(s))
}

/// The seats an `Agent(a, b)` (or legacy `Task(a, b)`) grant names. None when
/// the tool list grants spawning without naming anyone, or not at all.
pub fn spawn_targets(tools: &[String]) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut named = false;
    for t in tools {
        for head in ["Agent(", "Task("] {
            if let Some(inner) = t.strip_prefix(head).and_then(|r| r.strip_suffix(')')) {
                named = true;
                out.extend(split_top(inner).into_iter().map(|x| unquote(&x)).filter(|x| !x.is_empty()));
            }
        }
    }
    if named {
        out.sort();
        out.dedup();
        Some(out)
    } else {
        None
    }
}

/// The subagent frontmatter fields beyond model/effort/maxTurns/tools/description
/// (code.claude.com/docs/en/sub-agents, "Supported frontmatter fields"). Each is
/// added only when the file sets it, flattened to a string, a bool or a list of
/// strings so every viewer can print it without knowing the field.
pub(super) fn agent_meta_extra(
    stem: &str,
    fm: &BTreeMap<String, Value>,
    tree: &Map<String, Value>,
    meta: &mut Map<String, Value>,
) {
    let flat = |k: &str| match fm.get(k) {
        Some(Value::String(s)) => Some(unquote(&strip_comment(s))),
        _ => None,
    };
    if let Some(n) = flat("name") {
        // Claude Code dispatches by `name:`, not by the file name. Say so when
        // they differ, or the graph names a seat nobody can call.
        if !n.is_empty() && n != stem {
            meta.insert("name".into(), json!(n));
        }
    }
    for k in ["permissionMode", "memory", "isolation", "color"] {
        if let Some(v) = flat(k).filter(|v| !v.is_empty()) {
            meta.insert(k.into(), json!(v));
        }
    }
    for k in ["background", "omitClaudeMd"] {
        match flat(k).as_deref() {
            Some("true") => {
                meta.insert(k.into(), json!(true));
            }
            Some("false") => {
                meta.insert(k.into(), json!(false));
            }
            Some(v) if !v.is_empty() => {
                meta.insert(k.into(), json!(v));
            }
            _ => {}
        }
    }
    if let Some(Value::String(p)) = tree.get("initialPrompt") {
        if !p.trim().is_empty() {
            meta.insert("initialPrompt".into(), json!(cap(p, 300)));
        }
    }
    for k in ["disallowedTools", "skills"] {
        if let Some(v) = fm.get(k) {
            let list = as_list(v);
            if !list.is_empty() {
                meta.insert(k.into(), json!(list));
            }
        }
    }
    // mcpServers: a list of server names, inline definitions keyed by name, or both
    let mut servers: Vec<String> = Vec::new();
    match tree.get("mcpServers") {
        Some(Value::Array(a)) => {
            for x in a {
                match x {
                    Value::String(s) => servers.push(s.clone()),
                    Value::Object(m) => servers.extend(m.keys().cloned()),
                    _ => {}
                }
            }
        }
        Some(Value::Object(m)) => servers.extend(m.keys().cloned()),
        Some(Value::String(s)) => servers.extend(as_list(&Value::String(s.clone()))),
        _ => {}
    }
    if !servers.is_empty() {
        meta.insert("mcpServers".into(), json!(servers));
    }
    if let Some(h) = tree.get("hooks") {
        let regs: Vec<String> = hook_regs("", h).iter().map(HookReg::summary).collect();
        if !regs.is_empty() {
            meta.insert("hooks".into(), json!(regs));
        }
    }
    let ttl = tree
        .get("experimental")
        .and_then(|e| e.get("cacheTtl"))
        .and_then(|v| v.as_str())
        .map(String::from)
        .or_else(|| flat("experimental.cacheTtl"));
    if let Some(t) = ttl.filter(|t| !t.is_empty()) {
        meta.insert("cacheTtl".into(), json!(t));
    }
    if let Some(Value::Array(tools)) = meta.get("tools") {
        let tools: Vec<String> = tools.iter().filter_map(|t| t.as_str().map(String::from)).collect();
        if let Some(t) = spawn_targets(&tools) {
            meta.insert("spawns".into(), json!(t));
        }
    }
}

/// Seats: both trees, because a seat can be parked under disabled/agents and still belongs in
/// the graph, greyed out (harness-graph.py scans both trees; parity depends on it).
pub(super) fn collect(b: &mut Build) {
    for (dir_tail, dis) in [(".claude/agents", false), (".claude/disabled/agents", true)] {
        for name in b.md_stems(&b.root.join(dir_tail)) {
            let path = b.root.join(dir_tail).join(format!("{name}.md"));
            let (_, fm) = b.frontmatter(&path);
            let mut meta = Map::new();
            for key in ["model", "effort"] {
                if let Some(Value::String(v)) = fm.get(key) {
                    meta.insert(key.to_string(), Value::String(v.clone()));
                }
            }
            for key in ["maxTurns", "max-turns"] {
                if let Some(Value::String(v)) = fm.get(key) {
                    if let Ok(n) = v.parse::<i64>() {
                        meta.insert("maxTurns".to_string(), json!(n));
                    }
                }
            }
            for key in ["tools", "allowed-tools"] {
                if let Some(v) = fm.get(key) {
                    let list = as_list(v);
                    if !list.is_empty() {
                        meta.insert("tools".to_string(), Value::Array(list.into_iter().map(Value::String).collect()));
                        break;
                    }
                }
            }
            if let Some(d) = description(&fm) {
                meta.insert("description".to_string(), Value::String(d));
            }
            let tree = b.frontmatter_tree(&path);
            agent_meta_extra(&name, &fm, &tree, &mut meta);
            if !dis {
                if let Some(h) = tree.get("hooks") {
                    for r in hook_regs(&format!("agent:{name}"), h) {
                        b.agent_regs.push(r);
                    }
                }
            }
            b.nodes.insert(
                format!("agent:{name}"),
                json!({
                    "id": format!("agent:{name}"),
                    "type": "agent",
                    "label": name,
                    "file": rel(b.root, &format!("{dir_tail}/{name}.md")),
                    "disabled": dis,
                    "meta": Value::Object(meta),
                }),
            );
            if !dis {
                b.agent_names.push(name);
            }
        }
    }
}
