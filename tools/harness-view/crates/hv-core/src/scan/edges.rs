//! Edges: the references read out of the files, who can start whom, who reviews, and which
//! scripts a command runs.

use serde_json::{json, Value};
use std::collections::BTreeSet;

use super::agents::is_review_seat;
use super::text::as_list;
use super::Build;
use crate::refs;

/// FNV-1a over strings fed one after another.
struct Fnv(u64);

impl Fnv {
    fn add(&mut self, s: &str) {
        for b in s.bytes() {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// Edges read out of the files themselves: what each agent, rule, command,
/// hook, skill and instruction file names. See `refs.rs` for what counts as a
/// reference. Runs once every node exists, so a reference can only resolve to a
/// node that is really there.
pub(super) fn content_edges(b: &mut Build) {
    let (root, fx) = (b.root, b.fx);
    let (nodes, edges) = (&mut b.nodes, &mut b.edges);
    let mut inv = refs::Inventory::default();
    for (id, n) in nodes.iter() {
        let ty = n.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let name = match id.split_once(':') {
            Some((_, rest)) => rest.to_string(),
            None => continue,
        };
        match ty {
            "agent" => inv.agent.insert(name),
            "skill" => inv.skill.insert(name),
            "rule" => inv.rule.insert(name),
            "command" => inv.command.insert(name),
            "hook" => inv.hook.insert(name),
            "script" => inv.script.insert(name),
            "review" => inv.review.insert(name),
            _ => false,
        };
    }
    let sources: Vec<(String, String, String)> = nodes
        .values()
        .filter_map(|n| {
            let ty = n.get("type")?.as_str()?;
            if !matches!(ty, "agent" | "rule" | "review" | "command" | "hook" | "skill" | "instruction") {
                return None;
            }
            Some((
                n.get("id")?.as_str()?.to_string(),
                ty.to_string(),
                n.get("file")?.as_str()?.to_string(),
            ))
        })
        .collect();
    // The inventory, as a key: a file's references are read again only when its text or the
    // set of names changes.
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    for (k, set) in [("a", &inv.agent), ("s", &inv.skill), ("r", &inv.rule), ("c", &inv.command), ("h", &inv.hook), ("x", &inv.script), ("v", &inv.review)] {
        h.add(k);
        for n in set {
            h.add("\u{0}");
            h.add(n);
        }
        h.add("\u{1}");
    }
    let inv_key = h.finish();
    for (id, kind, file) in &sources {
        let text = fx.text(&root.join(file)).unwrap_or_else(|| std::sync::Arc::from(""));
        for (to_kind, name) in fx.references(file, &text, &inv, inv_key).iter() {
            let (to_kind, name) = (*to_kind, name.clone());
            let to = refs::id_for(to_kind, &name);
            if &to == id {
                continue;
            }
            edges.push((id.clone(), to, refs::edge_type(kind, to_kind).into(), 0));
        }
        // Claude Code's own subagent field: `skills:` in the frontmatter preloads
        // those skills into the seat, which is a wire whatever the names look like.
        if kind == "agent" {
            if let Some(v) = fx.parsed("frontmatter", &root.join(file), super::text::frontmatter).1.get("skills") {
                for s in as_list(v) {
                    if inv.skill.contains(&s) {
                        edges.push((id.clone(), format!("skill:{s}"), "uses".into(), 0));
                    }
                }
            }
        }
    }
    // A hook nothing registers but another hook sources is a library, not a hook
    // that was switched off. Say so, or the viewer badges a shared helper OFF.
    let sourced: BTreeSet<String> = edges
        .iter()
        .filter(|e| e.2 == "sources")
        .map(|e| e.1.clone())
        .collect();
    for id in sourced {
        if let Some(Value::Object(n)) = nodes.get_mut(&id) {
            if let Some(Value::Object(m)) = n.get_mut("meta") {
                if m.get("registered") == Some(&Value::Bool(false)) {
                    m.insert("library".into(), Value::Bool(true));
                }
            }
        }
    }
}

pub(super) fn collect(b: &mut Build) {
    let root = b.root;
    // Who can start whom. `Agent(a, b)` in a seat's tools names exactly who it
    // may spawn; the orchestrator, or any seat holding a bare `Agent`, can spawn
    // every other seat on the roster.
    for agent in &b.agent_names {
        let m = b.nodes.get(&format!("agent:{agent}")).and_then(|n| n.get("meta"));
        let named: Option<Vec<String>> = m
            .and_then(|m| m.get("spawns"))
            .and_then(|s| s.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
        let bare = m
            .and_then(|m| m.get("tools"))
            .and_then(|t| t.as_array())
            .map(|a| a.iter().any(|t| matches!(t.as_str(), Some("Agent") | Some("Task"))))
            .unwrap_or(false);
        let targets: Vec<&String> = match &named {
            Some(list) => b.agent_names.iter().filter(|a| list.contains(a)).collect(),
            None if agent == "orchestrator" || bare => b.agent_names.iter().collect(),
            None => Vec::new(),
        };
        for t in targets {
            if t != agent {
                b.edges.push((format!("agent:{agent}"), format!("agent:{t}"), "spawns".into(), 0));
            }
        }
    }
    // orchestrator-kit's spawn-guard.sh admits, besides the roster, the built-in
    // agents listed one per line in .claude/hooks/spawn-allowlist. Built-ins are
    // not nodes, so the list rides on the seat whose guard reads it.
    let allow_path = b.claude.join("hooks").join("spawn-allowlist");
    if let Some(txt) = b.fx.text(&allow_path) {
        let allow: Vec<String> = txt
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let readers: BTreeSet<String> = b.agent_regs
            .iter()
            .filter(|r| {
                r.hook
                    .as_ref()
                    .and_then(|h| b.hook_files.get(h))
                    .and_then(|(f, _)| b.fx.text(&root.join(f)))
                    .map(|t| t.contains("spawn-allowlist"))
                    .unwrap_or(false)
            })
            .filter_map(|r| r.source.strip_prefix("agent:").map(String::from))
            .collect();
        let seats: Vec<String> = if readers.is_empty() {
            b.agent_names.iter().filter(|a| *a == "orchestrator").cloned().collect()
        } else {
            readers.into_iter().collect()
        };
        for s in seats {
            if let Some(Value::Object(n)) = b.nodes.get_mut(&format!("agent:{s}")) {
                if let Some(Value::Object(m)) = n.get_mut("meta") {
                    m.insert("spawnAllowlist".into(), json!(allow));
                }
            }
        }
    }
    for r in &b.agent_names {
        // active seats only - a parked agent file reviews nothing
        if is_review_seat(r) {
            b.edges.push((format!("agent:{r}"), "gate:merge-request".into(), "reviews".into(), 0));
        }
    }
    b.edges.push(("gate:merge-request".into(), "human".into(), "escalates".into(), 0));
    // invokes edges only for active commands; runs edges for every command
    // node including quarantined ones
    for cmd_id in &b.active_commands {
        b.edges.push(("human".into(), cmd_id.clone(), "invokes".into(), 0));
    }
    let command_ids: Vec<String> = b.nodes
        .values()
        .filter(|n| n.get("type").and_then(|t| t.as_str()) == Some("command"))
        .filter_map(|n| n.get("id").and_then(|i| i.as_str()).map(|s| s.to_string()))
        .collect();
    for cmd_id in &command_ids {
        if let Some(file) = b.nodes
            .get(cmd_id)
            .and_then(|n| n.get("file"))
            .and_then(|f| f.as_str())
        {
            if let Some(body) = b.fx.text(&root.join(file)) {
                // every ".claude/scripts/<name>.py" reference counts, whether or
                // not the script file exists yet - the edge records the wiring.
                // The ".claude/" prefix is required: commands also cite the SKILL's
                // own "<skill>/scripts/scaffold.py", which is not an installed script
                // and must not become a node or an edge.
                let norm = body.replace('\\', "/");
                let needle = ".claude/scripts/";
                let mut start = 0;
                while let Some(i) = norm[start..].find(needle) {
                    let at = start + i + needle.len();
                    let name: String = norm[at..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                        .collect();
                    start = at + name.len().max(1);
                    if !name.is_empty() && norm[start.min(norm.len())..].starts_with(".py") {
                        b.edges.push((cmd_id.clone(), format!("script:{name}"), "runs".into(), 0));
                    }
                }
            }
        }
    }
}
