//! Facts of a thing (ADR 0018): a label in words, and a value that is text, Markdown or a list of
//! chips, each of which leads to the node, the task or the file it names. One model for the detail
//! pane of a node, for the head of a Markdown file and for the preview of the Plan page.

use super::harness::kind_label;
use super::links::Go;
use super::plan::read::owners;
use crate::code::Code;
use crate::frontmatter::{self, Field};
use crate::i18n::tr;
use crate::markdown::{self, Block};
use crate::model::{Graph, NodeKind};
use crate::scan::as_list;
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Text(String),
    /// A path, an id or a command: drawn in the monospace font.
    Mono(String),
    Rich(Vec<Block>),
    /// None of them: an empty list.
    Chips(Vec<Chip>),
    /// A map or a list of maps, as YAML.
    Code(Arc<Code>),
    /// A comment on a line of its own in the head of a file.
    Comment(String),
}

impl Default for Said {
    fn default() -> Said {
        Said::Text(String::new())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fact {
    pub label: String,
    /// What the file calls it, for the tooltip; "" when nothing in a file does.
    pub key: String,
    pub said: Said,
    /// A comment beside the value in the file.
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chip {
    pub text: String,
    /// `Go::href`, or "" for a chip that is only text.
    pub go: String,
    /// The kind of the node it leads to, for its icon.
    pub kind: String,
    /// What its menu is of: a kind and a key of `Target::parse`.
    pub menu: (String, String),
    /// What the tooltip adds: the title of a task.
    pub tip: String,
    /// Why it leads nowhere although it should; "" when that is nothing to note.
    pub missing: String,
}

impl Chip {
    pub fn text(text: impl Into<String>) -> Chip {
        Chip { text: text.into(), ..Chip::default() }
    }

    pub fn node(text: impl Into<String>, id: &str, kind: &str) -> Chip {
        Chip { go: Go::Node(id.into()).href(), kind: kind.into(), menu: ("node".into(), id.into()), ..Chip::text(text) }
    }

    pub fn file(rel: &str) -> Chip {
        Chip { go: Go::File(rel.into()).href(), kind: "doc".into(), menu: ("file".into(), rel.into()), ..Chip::text(rel) }
    }
}

impl Fact {
    pub fn new(key: &str, said: Said) -> Fact {
        Fact { label: label(key), key: key.into(), said, ..Fact::default() }
    }

    /// One of its chips leads to a node, a task or a file.
    fn leads(&self) -> bool {
        matches!(&self.said, Said::Chips(c) if c.iter().any(|c| !c.go.is_empty()))
    }
}

/// The key of a file in words. One without words of its own is split where it is written together.
pub fn label(key: &str) -> String {
    match key {
        "name" => tr("Name"),
        "title" => tr("Title"),
        "model" => tr("Model"),
        "effort" => tr("Effort"),
        "tier" => tr("Tier"),
        "maxTurns" | "max-turns" => tr("Max turns"),
        "tools" | "allowed-tools" => tr("Tools"),
        "disallowedTools" => tr("Disallowed tools"),
        "description" => tr("Description"),
        "permissionMode" => tr("Permission mode"),
        "color" => tr("Color"),
        "memory" => tr("Memory"),
        "isolation" => tr("Isolation"),
        "background" => tr("Runs in the background"),
        "omitClaudeMd" => tr("Leaves out CLAUDE.md"),
        "initialPrompt" => tr("First prompt"),
        "skills" => tr("Skills"),
        "mcpServers" => tr("MCP servers"),
        "hooks" => tr("Hooks"),
        "otherHooks" => tr("Other hooks"),
        "cacheTtl" => tr("Cache lifetime"),
        "spawns" => tr("Can start"),
        "spawnAllowlist" => tr("Built-in agents it can start"),
        "registered" => tr("Registered"),
        "blocking" => tr("Can block"),
        "library" => tr("Loaded by other hooks"),
        "event" => tr("Event"),
        "events" => tr("Events"),
        "matcher" => tr("Matcher"),
        "scope" => tr("Only for"),
        "scoped" => tr("Only for some files"),
        "paths" => tr("Paths"),
        "files" => tr("Files"),
        "bytes" => tr("Size in bytes"),
        "source" => tr("Source"),
        "note" => tr("Note"),
        "verified" => tr("Verified"),
        "edit" => tr("Edit"),
        "owner" => tr("Owner"),
        "status" => tr("Status"),
        "deps" | "depends_on" => tr("Waits for"),
        "priority" => tr("Priority"),
        "phase" => tr("Phase"),
        "fr" => tr("Requirement"),
        "created" => tr("Created"),
        "tags" => tr("Tags"),
        "board" => tr("Board"),
        "mission" => tr("Mission"),
        "attempts" => tr("Attempts"),
        "drift" => tr("Disagrees"),
        "tiers" => tr("Tiers"),
        _ => split_words(key),
    }
}

/// `cacheTtl_of-x` as "Cache ttl of x".
fn split_words(key: &str) -> String {
    let mut out = String::new();
    let mut before = ' ';
    for c in key.chars() {
        if c == '_' || c == '-' {
            out.push(' ');
        } else if c.is_uppercase() && before.is_lowercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else if out.is_empty() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        before = c;
    }
    out
}

/// The node called `name` among those of `kinds`.
fn named<'a>(g: &'a Graph, kinds: &[NodeKind], name: &str) -> Option<&'a crate::model::Node> {
    let name = name.trim().trim_start_matches('/');
    g.nodes.iter().find(|n| kinds.contains(&n.kind) && (n.id.split_once(':').is_some_and(|x| x.1 == name) || n.label.trim_start_matches('/') == name))
}

/// The chip of `item`, an entry of the list `key`.
fn chip(g: &Graph, key: &str, item: &str) -> Chip {
    let to = |kinds: &[NodeKind], name: &str| named(g, kinds, name).map(|n| Chip::node(item, &n.id, n.kind.as_str()));
    let found = match key {
        "skills" => to(&[NodeKind::Skill], item),
        "owner" | "agent" | "spawns" | "scope" => to(&[NodeKind::Agent], item),
        "commands" => to(&[NodeKind::Command], item),
        "deps" | "depends_on" => {
            let task = |n: &&crate::model::Node| n.kind == NodeKind::Task && (n.label == item || super::plan::read::file_id(&n.label) == item);
            g.nodes.iter().find(task).map(|n| Chip::node(item, &n.id, "task"))
        }
        // "PreToolUse Edit -> scope-guard".
        "hooks" | "otherHooks" => to(&[NodeKind::Hook], item.rsplit("-> ").next().unwrap_or(item)),
        // "Agent(writer)", "Skill(pdf)": a call that names one thing.
        "tools" | "allowed-tools" | "disallowedTools" => item.strip_suffix(')').and_then(|x| x.split_once('(')).and_then(|(tool, name)| match tool {
            "Agent" | "Task" => to(&[NodeKind::Agent], name),
            "Skill" => to(&[NodeKind::Skill], name),
            _ => None,
        }),
        "files" | "paths" | "file" => g.nodes.iter().find(|n| n.file.as_deref() == Some(item)).map(|n| Chip::node(item, &n.id, n.kind.as_str())),
        _ => None,
    };
    found.unwrap_or_else(|| Chip {
        missing: if key == "skills" { tr("Not in this harness. It can be installed for the user, or come from a plugin.") } else { String::new() },
        ..Chip::text(item)
    })
}

/// The entries of a list written on one line.
pub fn list(text: &str) -> Vec<String> {
    as_list(&Value::String(text.into())).into_iter().filter(|x| x != "-").collect()
}

/// The keys whose text is a list, in a file that writes it on one line.
fn is_list(key: &str) -> bool {
    matches!(key, "tools" | "allowed-tools" | "disallowedTools" | "skills" | "tags" | "deps" | "depends_on" | "paths" | "files" | "commands" | "mcpServers" | "spawns" | "fr" | "globs")
}

/// What the file `base` or the scanner says as `key`; `None` when that is nothing.
pub fn fact(g: &Graph, base: &str, key: &str, v: &Value) -> Option<Fact> {
    let chips = |list: Vec<String>| {
        let list: Vec<Chip> = list.iter().filter(|x| !x.is_empty() && *x != "-").map(|x| chip(g, key, x)).collect();
        (!list.is_empty()).then_some(Said::Chips(list))
    };
    let said = match v {
        Value::Null => None,
        Value::Number(n) => Some(Said::Text(n.to_string())),
        Value::Bool(b) => Some(Said::Text(if *b { tr("Yes") } else { tr("No") })),
        Value::Array(a) if a.iter().all(|x| !x.is_array() && !x.is_object()) => {
            let list: Vec<String> = a.iter().map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string())).collect();
            // Sentences, not names.
            if key == "drift" { Some(Said::Text(list.join("; "))).filter(|_| !list.is_empty()) } else { chips(list) }
        }
        Value::String(s) if s.trim().is_empty() => None,
        Value::String(s) if key == "description" => Some(Said::Rich(markdown::parse_at(base, s))),
        Value::String(s) if matches!(key, "owner" | "agent") => chips(owners(s)),
        Value::String(_) if is_list(key) => chips(as_list(v)),
        Value::String(s) if key == "status" => Some(Said::Text(super::plan::status_label(&super::plan::canonical_status(s)))),
        Value::String(s) if matches!(key, "board" | "file" | "matcher") => Some(Said::Mono(s.clone())),
        Value::String(s) => Some(Said::Text(s.clone())),
        other => Some(Said::Mono(other.to_string())),
    };
    said.map(|s| Fact::new(key, s))
}

/// A field of the head of the file `base`. Nothing of it is lost: an empty one is a fact too.
pub fn of_field(g: &Graph, base: &str, f: &Field) -> Fact {
    let known = |v: Value| if f.key.is_empty() { None } else { fact(g, base, &f.key, &v).map(|x| x.said) };
    let said = match &f.value {
        frontmatter::Value::Text(t) => known(Value::String(t.clone())).unwrap_or_else(|| Said::Text(t.clone())),
        frontmatter::Value::List(l) => known(l.iter().map(String::as_str).collect()).unwrap_or(Said::Chips(Vec::new())),
        frontmatter::Value::Block(c) => Said::Code(c.clone()),
        frontmatter::Value::Note(t) => Said::Comment(t.clone()),
    };
    Fact { note: f.note.clone(), ..if f.key.is_empty() { Fact { said, ..Fact::default() } } else { Fact::new(&f.key, said) } }
}

/// The facts of a node and those of the head of its file, each value in one of them: what leads
/// somewhere stays with the node, the rest with the file. Two names of one thing count as one
/// (`max-turns`, `maxTurns`): they have the same words.
pub fn apart(mut node: Vec<Fact>, mut head: Vec<Fact>) -> (Vec<Fact>, Vec<Fact>) {
    node.retain(|f| f.key.is_empty() || f.leads() || !head.iter().any(|h| h.label == f.label));
    head.retain(|h| {
        let twin = node.iter_mut().find(|f| !f.key.is_empty() && f.label == h.label);
        // A block says more than the names in it.
        match twin.filter(|_| !matches!(h.said, Said::Code(_))) {
            Some(f) => {
                f.note = h.note.clone();
                false
            }
            None => true,
        }
    });
    (node, head)
}

/// The facts of a node: what the scanner knows of it, then what its file says.
pub fn of_node(g: &Graph, n: &crate::model::Node) -> Vec<Fact> {
    let own = |label: String, said| Fact { label, said, ..Fact::default() };
    let mut out = vec![own(tr("Kind"), Said::Text(kind_label(n.kind.as_str()))), own(tr("Id"), Said::Mono(n.id.clone()))];
    if let Some(f) = &n.file {
        out.push(own(tr("File"), Said::Mono(f.clone())));
    }
    if n.disabled {
        out.push(own(tr("State"), Said::Text(tr("disabled"))));
    }
    let base = n.file.as_deref().unwrap_or_default();
    out.extend(n.meta.as_object().into_iter().flatten().filter_map(|(k, v)| fact(g, base, k, v)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn graph() -> Graph {
        Graph::from_value(&json!({"nodes": [
            {"id": "skill:pdf", "type": "skill", "label": "pdf", "file": ".claude/skills/pdf/SKILL.md"},
            {"id": "agent:writer", "type": "agent", "label": "writer", "file": ".claude/agents/writer.md"},
            {"id": "hook:scope-guard", "type": "hook", "label": "scope-guard", "file": ".claude/hooks/scope-guard.sh"},
            {"id": "cmd:deploy", "type": "command", "label": "/deploy", "file": ".claude/commands/deploy.md"},
            {"id": "task:TASK-007-x", "type": "task", "label": "TASK-007-x", "file": "docs/tasks/TASK-007-x.md"}
        ], "edges": []}))
    }

    fn chips(key: &str, v: Value) -> Vec<(String, String, bool)> {
        let Some(Fact { said: Said::Chips(c), .. }) = fact(&graph(), "", key, &v) else { panic!("{key} is no list") };
        c.into_iter().map(|c| (c.text, c.menu.1, !c.missing.is_empty())).collect()
    }

    #[test]
    fn what_a_list_names_leads_to_its_node_and_only_a_missing_skill_is_marked() {
        let is = |t: &str, id: &str, missing| (t.to_string(), id.to_string(), missing);
        assert_eq!(chips("skills", json!(["pdf", "gone"])), [is("pdf", "skill:pdf", false), is("gone", "", true)]);
        assert_eq!(chips("skills", json!("pdf, x:y")), [is("pdf", "skill:pdf", false), is("x:y", "", true)]);
        assert_eq!(chips("tools", json!(["Read", "Agent(writer)", "Bash(git push *)"])), [is("Read", "", false), is("Agent(writer)", "agent:writer", false), is("Bash(git push *)", "", false)]);
        assert_eq!(chips("tools", json!("Bash(a, b), Read")), [is("Bash(a, b)", "", false), is("Read", "", false)]);
        assert_eq!(chips("owner", json!("writer + lead")), [is("writer", "agent:writer", false), is("lead", "", false)]);
        assert_eq!(chips("hooks", json!(["PreToolUse Edit|Write -> scope-guard"]))[0].1, "hook:scope-guard");
        assert_eq!(chips("commands", json!(["deploy"]))[0].1, "cmd:deploy");
        assert_eq!(chips("deps", json!("TASK-007"))[0].1, "task:TASK-007-x");
        assert_eq!(chips("tags", json!("[task]")), [is("task", "", false)]);
        for nothing in [json!(""), json!([]), json!("-"), Value::Null] {
            assert_eq!(fact(&graph(), "", "deps", &nothing), None);
        }
    }

    /// Each value is said once; what leads somewhere is among the facts of the node, and nothing
    /// of the head is lost.
    #[test]
    fn a_value_is_with_the_node_or_with_its_file_and_not_in_both() {
        let g = graph();
        let node = |k: &str, v: Value| fact(&g, "", k, &v).unwrap();
        let facts = vec![
            Fact { label: "Id".into(), said: Said::Mono("agent:writer".into()), ..Fact::default() },
            node("description", json!("Writes.")),
            node("maxTurns", json!(40)),
            node("skills", json!(["pdf"])),
            node("hooks", json!(["PreToolUse Edit -> scope-guard"])),
            node("registered", json!(true)),
        ];
        let head = frontmatter::fields("name: writer\ndescription: Writes.\nmax-turns: 40 # enough\nskills: [pdf] # one\ntools: [Read, Edit]\nempty:\nnone: []\n# a remark\nhooks:\n  PreToolUse:\n    - matcher: Edit\n");
        let head: Vec<Fact> = head.iter().map(|f| of_field(&g, "", f)).collect();
        let (n, h) = apart(facts, head);
        let keys = |f: &[Fact]| f.iter().map(|f| f.key.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&n), ["", "skills", "hooks", "registered"]);
        assert_eq!(n[1].note, "one");
        assert_eq!(keys(&h), ["name", "description", "max-turns", "tools", "empty", "none", "", "hooks"]);
        assert_eq!((h[2].note.as_str(), &h[4].said, &h[5].said, &h[6].said), ("enough", &Said::Text(String::new()), &Said::Chips(Vec::new()), &Said::Comment("a remark".into())));
        assert!(matches!(&h[7].said, Said::Code(c) if c.text().contains("matcher")));
    }

    /// Every field the scanner writes has words of its own, not the split-up key.
    #[test]
    fn labels_read_as_words() {
        for g in ["fixture", "kit-fixture", "edge-cases"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden").join(g).join("graph.json");
            let g = Graph::from_value(&serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap());
            let source = include_str!("facts.rs");
            for k in g.nodes.iter().filter_map(|n| n.meta.as_object()).flat_map(|m| m.keys()) {
                let known = source.contains(&format!("\"{k}\" => {}(", "tr")) || source.contains(&format!("\"{k}\" | "));
                assert!(known && label(k) != *k, "{k} has no words");
            }
        }
        assert_eq!((label("maxTurns").as_str(), label("depends_on").as_str(), label("someNewKey").as_str()), ("Max turns", "Waits for", "Some new key"));
    }
}
