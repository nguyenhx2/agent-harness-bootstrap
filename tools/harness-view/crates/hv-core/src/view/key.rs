//! The Key of the harness graph: what every mark on it means, a drawn sample beside a sentence.
//! The rows come from the tables that draw the graph (`LEGEND_ORDER`, `EVENT_BADGES`, `TONES`,
//! `STYLES`, `EDGE_TYPES`), and a mark with no sentence here fails a test, so the graph cannot
//! draw something the Key does not explain.

use super::harness::{EVENT_BADGES, LEGEND_ORDER, edge_label, kind_label};
use crate::i18n::{tr, trf};
use crate::layout::STYLES;

/// One line: a sample the page draws with the graph's own parts, and what it means.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// "node", "badge", "line", "word" or "keys".
    pub sample: &'static str,
    /// The node's kind, the badge's tone or the line's style.
    pub value: String,
    /// The words on the sample.
    pub label: String,
    /// The badge on a sample node.
    pub badge: String,
    /// How a sample node is drawn: "", "folded", "selected", "hit", "dim" or "off".
    pub state: &'static str,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    pub title: String,
    pub rows: Vec<Row>,
}

/// Every edge type the scanner writes.
pub const EDGE_TYPES: [&str; 18] = [
    "briefs", "cites", "delegates", "enforces", "escalates", "gates", "imports", "invokes", "owns", "references", "refers",
    "reviews", "routes", "runs", "sources", "spawns", "triggers", "uses",
];

/// The badges that are not hook events: the tone that colours each, with an example of its words.
pub const TONES: [(&str, &str); 13] = [
    ("block", "PRE"),
    ("lib", "LIB"),
    ("off", "OFF"),
    ("tiers", "TIERS"),
    ("tier:Direct", "DIRECT"),
    ("tier:Standard", "STANDARD"),
    ("tier:Guarded", "GUARDED"),
    ("board:Active", "ACTIVE"),
    ("board:Blocked", "BLOCKED"),
    ("board:Pending", "PENDING"),
    ("board:Done", "DONE"),
    ("board:Canceled", "CANCELED"),
    ("drift", "DRIFT"),
];

fn kind_note(kind: &str) -> Option<String> {
    Some(match kind {
        "instruction" => tr("An instruction file, such as AGENTS.md: read at the start of every session"),
        "agent" => tr("An agent, from .claude/agents"),
        "rule" => tr("A rule, from .claude/rules"),
        "review" => tr("A review checklist: read by the agents that review, never loaded into a session"),
        "command" => tr("A slash command"),
        "hook" => tr("A hook: a script that runs by itself on an event"),
        "gate" => tr("The merge request, where reviews happen"),
        "human" => tr("You: the one who approves the merge and starts the commands"),
        "settings" => tr("The settings file that registers the hooks"),
        "script" => tr("A script that a hook or a command runs"),
        "skill" => tr("An installed skill"),
        "module" => tr("A part of the source code, from the code graph"),
        "task" => tr("A task on the board"),
        "doc" => tr("A document"),
        "state" => tr("A file that holds the state of the harness"),
        _ => return None,
    })
}

fn event_note(event: &str) -> Option<String> {
    Some(match event {
        "PreToolUse" => tr("The hook runs before a tool is used"),
        "PostToolUse" => tr("After a tool was used"),
        "PostToolUseFailure" => tr("After a tool failed"),
        "PermissionRequest" => tr("When a permission is asked for"),
        "UserPromptSubmit" => tr("When you send a prompt"),
        "SessionStart" => tr("When a session starts"),
        "SessionEnd" => tr("When a session ends"),
        "Stop" => tr("When the agent finishes its answer"),
        "SubagentStart" => tr("When a subagent starts"),
        "SubagentStop" => tr("When a subagent finishes"),
        "PreCompact" => tr("Before the conversation is compacted"),
        "ConfigChange" => tr("When a settings file changes"),
        "Notification" => tr("When a notification is sent"),
        _ => return None,
    })
}

fn tone_note(tone: &str) -> Option<String> {
    Some(match tone {
        "block" => tr("Dark red: this hook can stop the action"),
        "lib" => tr("Not a hook of its own: a helper that other hooks load"),
        "off" => tr("Switched off, or a hook that no settings file registers"),
        "tiers" => tr("This file holds the table that sends work to a tier"),
        "tier:Direct" => tr("The agent of the Direct tier: small changes, done at once"),
        "tier:Standard" => tr("The agent of the Standard tier: normal work"),
        "tier:Guarded" => tr("The agent of the Guarded tier: work with the most checks"),
        "board:Active" => tr("A task in progress"),
        "board:Blocked" => tr("A task that waits for something"),
        "board:Pending" => tr("A task not started yet"),
        "board:Done" => tr("A finished task"),
        "board:Canceled" => tr("A task that was given up"),
        "drift" => tr("The board disagrees with itself about this task"),
        _ => return None,
    })
}

fn style_note(style: &str) -> Option<String> {
    Some(match style {
        "base" => tr("A link: the arrow goes from the one that names, runs or starts something to that thing"),
        "lit" => tr("Blue: a link of the node you point at or selected"),
        "dim" => tr("Fainter: not a link of the selected node"),
        "off" => tr("Very faint, with nothing selected: one end is switched off"),
        _ => return None,
    })
}

fn edge_note(edge: &str) -> Option<String> {
    Some(match edge {
        "briefs" => tr("The instruction file names the agent"),
        "cites" => tr("Points to a rule or a checklist to read"),
        "delegates" => tr("A command, or an agent that may start this one, hands it work"),
        "enforces" => tr("The hook checks that the rule is followed"),
        "escalates" => tr("The merge request waits for your approval"),
        "gates" => tr("The rule limits what the agent may do"),
        "imports" => tr("One instruction file loads the other"),
        "invokes" => tr("You start the command"),
        "owns" => tr("The agent is responsible for the task or the module"),
        "references" => tr("The task or the module uses the module"),
        "refers" => tr("Mentions the other one"),
        "reviews" => tr("The agent reviews the merge request"),
        "routes" => tr("The tier table sends work to the agent"),
        "runs" => tr("Runs the script"),
        "sources" => tr("The hook loads the helper"),
        "spawns" => tr("The agent may start the other agent"),
        "triggers" => tr("Registers the hook, so that it runs"),
        "uses" => tr("Uses the skill"),
        _ => return None,
    })
}

/// The rows of the Key, in the UI language.
pub fn groups() -> Vec<Group> {
    let row = |sample: &'static str, value: &str, label: String, text: Option<String>| Row {
        sample,
        value: value.into(),
        label,
        text: text.unwrap_or_default(),
        ..Row::default()
    };
    let node = |state: &'static str, badge: &str, text: String| Row {
        sample: "node",
        value: "agent".into(),
        label: kind_label("agent"),
        badge: badge.into(),
        state,
        text,
    };
    let keys = |label: String, text: String| Row { sample: "keys", label, text, ..Row::default() };
    vec![
        Group {
            title: tr("Nodes: the colour is the type"),
            rows: LEGEND_ORDER.iter().map(|k| row("node", k, kind_label(k), kind_note(k))).collect(),
        },
        Group {
            title: tr("How a node is drawn"),
            rows: vec![
                node("selected", "", tr("Selected: its details are in the pane beside the graph")),
                node("hit", "", tr("Matches the search")),
                node("dim", "", tr("Faded: no link to the selected node")),
                node("off", &tr("OFF"), tr("Grey and struck through: switched off")),
                node("folded", "12", tr("A folded type: one card for all its nodes, with their number. Click to open it")),
            ],
        },
        Group {
            title: tr("Badges on a hook: the event it runs on"),
            rows: EVENT_BADGES
                .iter()
                .map(|(event, short)| row("badge", "event", short.to_string(), event_note(event)))
                .chain(TONES.iter().take(3).map(|(tone, word)| row("badge", tone, tr(word), tone_note(tone))))
                .collect(),
        },
        Group {
            title: tr("Badges on other nodes"),
            rows: TONES.iter().skip(3).map(|(tone, word)| row("badge", tone, tr(word), tone_note(tone))).collect(),
        },
        Group {
            title: tr("Lines"),
            rows: ["base", "lit", "dim", "off"]
                .iter()
                .filter(|s| STYLES.contains(s))
                .map(|s| row("line", s, String::new(), style_note(s)))
                .collect(),
        },
        Group {
            title: tr("Words on the lines of the selected node"),
            rows: EDGE_TYPES
                .iter()
                .map(|e| row("word", "", edge_label(e), edge_note(e)))
                .chain([row("word", "", tr("names"), Some(tr("The text names the command, the agent or the hook. That alone does not say that it starts it"))),
                    row("word", "", trf("all {0}: {1}", &[&18, &edge_label("gates")]), Some(tr("On the heading of a column: the same link to every node under it, drawn as one line")))])
                .collect(),
        },
        Group {
            title: tr("Moving around"),
            rows: vec![
                keys(tr("Wheel"), tr("Zoom at the pointer")),
                keys(tr("Drag the background"), tr("Move the view")),
                keys(tr("Drag a node"), tr("Put it somewhere else. Arrange again puts it back")),
                keys(tr("Point at a node"), tr("Light its links")),
                keys(tr("Click a node"), tr("Select it and show its details. A click on the background clears that")),
                keys(tr("Arrow keys"), tr("Go to the next linked node that way")),
                keys(tr("Enter"), tr("Show the details of the selected node, or open the folded card")),
                keys(tr("+ and -"), tr("Zoom in and out")),
                keys("0".into(), tr("Fit the graph to the panel")),
                keys(tr("Esc"), tr("Close the Key, then the details, then clear the selection")),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::harness::{badges_graph, input_from};
    use crate::model::{EdgeType, Graph, NodeKind};
    use std::collections::BTreeSet;

    const FIXTURE: &str = include_str!("../../../../tests/golden/fixture/graph.json");
    const KIT_FIXTURE: &str = include_str!("../../../../tests/golden/kit-fixture/graph.json");

    /// Every type, badge, line style and edge kind that the graph draws has a row with a sentence.
    #[test]
    fn the_key_explains_everything_the_graph_draws() {
        let groups = groups();
        let rows: Vec<&Row> = groups.iter().flat_map(|g| &g.rows).collect();
        for r in &rows {
            assert!(!r.text.is_empty(), "no sentence for {} {} {}", r.sample, r.value, r.label);
        }
        let has = |sample: &str, value: &str| rows.iter().any(|r| r.sample == sample && r.value == value && r.state.is_empty());
        let words: BTreeSet<&str> = rows.iter().filter(|r| r.sample == "word").map(|r| r.label.as_str()).collect();
        let badges: BTreeSet<&str> = rows.iter().filter(|r| r.sample == "badge").map(|r| r.label.as_str()).collect();
        for style in STYLES {
            assert!(has("line", style), "no line of style {style}");
        }
        // What real graphs contain, through the code that draws them.
        for json in [FIXTURE.to_string(), KIT_FIXTURE.to_string(), badges_graph().to_string()] {
            let v = serde_json::from_str(&json).unwrap();
            let i = input_from(&v, &Graph::from_value(&v), &BTreeSet::new());
            for n in i.nodes.iter().filter(|n| n.kind != "from-the-future") {
                assert!(has("node", &n.kind), "no node of type {}", n.kind);
                if !n.tone.is_empty() {
                    assert!(has("badge", &n.tone), "no badge of tone {}", n.tone);
                    let known = n.tone != "event" && n.tone != "block" || n.badge == "SOMETHINGNEW" || badges.contains(n.badge.as_str());
                    assert!(known, "no badge {}", n.badge);
                }
            }
            for e in &i.edges {
                assert!(words.contains(e.word.as_str()), "no row for {} ({})", e.word, e.kind);
            }
        }
        for k in LEGEND_ORDER {
            assert!(has("node", k), "no node of type {k}");
        }
    }

    /// The tables are the scanner's own names: a type added there without a row here goes red.
    #[test]
    fn the_tables_know_every_type_of_the_model() {
        for e in EDGE_TYPES {
            assert!(!matches!(EdgeType::parse(e), EdgeType::Other(_)), "{e} is no edge type");
        }
        // Every string the scanner writes as an edge type or a node type, read from its source.
        let model = include_str!("../model.rs");
        let names = |after: &str| -> Vec<String> {
            let body = &model[model.find(after).expect(after)..];
            let body = &body[..body.find("other =>").expect("the last arm")];
            body.split('"').skip(1).step_by(2).map(String::from).collect()
        };
        let edges = names("pub fn parse(s: &str) -> EdgeType");
        assert_eq!(edges.len(), EDGE_TYPES.len());
        assert!(edges.iter().all(|e| EDGE_TYPES.contains(&e.as_str())), "{edges:?}");
        let kinds = names("pub fn parse(s: &str) -> NodeKind");
        assert!(kinds.len() > 10 && kinds.iter().all(|k| LEGEND_ORDER.contains(&k.as_str())), "{kinds:?}");
        assert!(kinds.iter().all(|k| !matches!(NodeKind::parse(k), NodeKind::Other(_))));
    }
}
