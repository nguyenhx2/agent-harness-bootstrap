//! A typed, read-only view of the harness graph `Value` that `scan::scan` produces
//! (`SCHEMA.md`). The `Value` stays the source of truth for the byte-stable outputs; this is what
//! the pages read. An unknown node or edge type is kept as `Other`, never dropped, so a newer
//! scanner does not make nodes vanish from an older view.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NodeKind {
    Agent,
    Rule,
    /// A review checklist, `.claude/review/*.md`.
    Review,
    Command,
    Hook,
    Settings,
    Script,
    Module,
    Task,
    Skill,
    Instruction,
    Gate,
    Human,
    Other(String),
}

impl NodeKind {
    pub fn parse(s: &str) -> NodeKind {
        match s {
            "agent" => NodeKind::Agent,
            "rule" => NodeKind::Rule,
            "review" => NodeKind::Review,
            "command" => NodeKind::Command,
            "hook" => NodeKind::Hook,
            "settings" => NodeKind::Settings,
            "script" => NodeKind::Script,
            "module" => NodeKind::Module,
            "task" => NodeKind::Task,
            "skill" => NodeKind::Skill,
            "instruction" => NodeKind::Instruction,
            "gate" => NodeKind::Gate,
            "human" => NodeKind::Human,
            other => NodeKind::Other(other.to_string()),
        }
    }

    /// The name as the graph file writes it.
    pub fn as_str(&self) -> &str {
        match self {
            NodeKind::Agent => "agent",
            NodeKind::Rule => "rule",
            NodeKind::Review => "review",
            NodeKind::Command => "command",
            NodeKind::Hook => "hook",
            NodeKind::Settings => "settings",
            NodeKind::Script => "script",
            NodeKind::Module => "module",
            NodeKind::Task => "task",
            NodeKind::Skill => "skill",
            NodeKind::Instruction => "instruction",
            NodeKind::Gate => "gate",
            NodeKind::Human => "human",
            NodeKind::Other(s) => s,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EdgeType {
    Briefs,
    Cites,
    Delegates,
    Enforces,
    Escalates,
    Gates,
    Imports,
    Invokes,
    Owns,
    References,
    Refers,
    Reviews,
    Routes,
    Runs,
    Sources,
    Spawns,
    Triggers,
    Uses,
    Other(String),
}

impl EdgeType {
    pub fn parse(s: &str) -> EdgeType {
        match s {
            "briefs" => EdgeType::Briefs,
            "cites" => EdgeType::Cites,
            "delegates" => EdgeType::Delegates,
            "enforces" => EdgeType::Enforces,
            "escalates" => EdgeType::Escalates,
            "gates" => EdgeType::Gates,
            "imports" => EdgeType::Imports,
            "invokes" => EdgeType::Invokes,
            "owns" => EdgeType::Owns,
            "references" => EdgeType::References,
            "refers" => EdgeType::Refers,
            "reviews" => EdgeType::Reviews,
            "routes" => EdgeType::Routes,
            "runs" => EdgeType::Runs,
            "sources" => EdgeType::Sources,
            "spawns" => EdgeType::Spawns,
            "triggers" => EdgeType::Triggers,
            "uses" => EdgeType::Uses,
            other => EdgeType::Other(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    pub label: String,
    /// Repository-relative file, when the node has one.
    pub file: Option<String>,
    pub disabled: bool,
    /// Kind-specific facts, as the scanner wrote them.
    pub meta: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub ty: EdgeType,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Graph {
    /// Read the graph. Entries without an id (or an edge without both ends) are skipped; nothing
    /// in a graph file can make this panic.
    pub fn from_value(v: &Value) -> Graph {
        let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).map(str::to_string);
        let nodes = v
            .get("nodes")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|n| {
                        let id = s(n, "id")?;
                        Some(Node {
                            label: s(n, "label").unwrap_or_else(|| id.clone()),
                            id,
                            kind: NodeKind::parse(&s(n, "type").unwrap_or_default()),
                            file: s(n, "file"),
                            disabled: n.get("disabled").and_then(Value::as_bool).unwrap_or(false),
                            meta: n.get("meta").cloned().unwrap_or(Value::Null),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let edges = v
            .get("edges")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|e| {
                        Some(Edge {
                            from: s(e, "from")?,
                            to: s(e, "to")?,
                            ty: EdgeType::parse(&s(e, "type").unwrap_or_default()),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Graph { nodes, edges }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_known_and_unknown_kinds_and_skips_broken_entries() {
        let v = json!({"nodes": [
            {"id": "agent:a", "type": "agent", "label": "a", "file": ".claude/agents/a.md"},
            {"id": "x:1", "type": "from-the-future"},
            {"type": "agent"},
            "not an object"
        ], "edges": [{"from": "agent:a", "to": "x:1", "type": "summons"}, {"from": "agent:a"}]});
        let g = Graph::from_value(&v);
        assert_eq!(g.nodes.len(), 2);
        assert_eq!(g.nodes[0].kind, NodeKind::Agent);
        assert_eq!(g.nodes[1].kind, NodeKind::Other("from-the-future".into()));
        assert_eq!(g.nodes[1].label, "x:1");
        assert_eq!(g.edges.len(), 1);
        assert_eq!(g.edges[0].ty, EdgeType::Other("summons".into()));
        assert_eq!(Graph::from_value(&json!(null)), Graph::default());
    }
}
