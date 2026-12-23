//! The status bar (ADR 0017): what is true for the open folder and worth a glance, in words. The
//! worker makes it after everything it does and hands it on only when it differs, so nothing polls.

use super::{Env, PageId};
use crate::i18n::{self, tr, trf};
use crate::ops::RunState;
use crate::snapshot::Snapshot;
use serde_json::Value;

/// One fact; empty when there is nothing to say or the page on screen says it already.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Item {
    pub text: String,
    /// The whole sentence, with what a click does.
    pub tip: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub running: Item,
    pub read: Item,
    pub score: Item,
    pub graph: Item,
    pub activity: Item,
    pub language: Item,
    pub look: Item,
}

/// When a folder was read, on the clock of the machine. A time and not an age: nothing has to
/// count it up.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadAt {
    pub time: String,
    pub date: String,
}

impl ReadAt {
    pub fn now() -> ReadAt {
        let t = chrono::Local::now();
        ReadAt { time: t.format("%H:%M").to_string(), date: t.format("%Y-%m-%d\u{a0}%H:%M:%S").to_string() }
    }
}

pub struct Facts<'a> {
    /// The open folder as last read; `None` with no folder, or one that could not be read.
    pub snap: Option<&'a Snapshot>,
    pub reading: bool,
    pub read_at: Option<&'a ReadAt>,
    pub page: PageId,
    pub env: &'a Env,
}

pub fn view(f: &Facts) -> View {
    let item = |text: String, tip: String| Item { text, tip };
    let config = &f.env.config;
    let mut v = View {
        language: item(
            i18n::LANGUAGES.iter().find(|(c, _)| *c == i18n::current()).map(|(_, n)| (*n).to_string()).unwrap_or_default(),
            tr("The language of the window. Opens Settings."),
        ),
        look: item(
            match config.theme.as_str() {
                "light" => tr("Light"),
                "dark" => tr("Dark"),
                _ => tr("System"),
            },
            tr("The look of the window: light, dark or as the system. Opens Settings."),
        ),
        ..View::default()
    };
    if let Some(e) = f.env.operation.as_ref().filter(|e| e.state == RunState::Running) {
        let title = tr(&e.title);
        v.running = item(title.clone(), trf("Running: {}. Opens Operations.", &[&title]));
    }
    if f.reading {
        v.read = item(tr("Reading the folder..."), tr("The folder is being read."));
    } else if let Some(at) = f.read_at {
        v.read = item(trf("Read at {}", &[&at.time]), trf("The folder was read on {}. Click to read it again.", &[&at.date]));
    }
    let Some(snap) = f.snap else { return v };
    // The Assess page begins with the score, the Harness page with the counts.
    let score = snap.assessment.get("scores").and_then(|s| s.get("overall")).and_then(Value::as_u64);
    if let Some(score) = score.filter(|_| f.page != PageId::Assess) {
        let findings = snap.assessment.get("findings").and_then(Value::as_array).map_or(0, Vec::len);
        v.score = item(
            trf("Score {}, findings {}", &[&score, &findings]),
            trf("Score of the harness: {} of 100. Findings: {}. Opens Assess.", &[&score, &findings]),
        );
    }
    if f.page != PageId::Harness {
        let (nodes, links) = (snap.model.nodes.len(), snap.model.edges.len());
        v.graph = item(trf("Nodes {}, links {}", &[&nodes, &links]), trf("Nodes of the harness: {}. Links between them: {}. Opens Harness.", &[&nodes, &links]));
    }
    if f.page != PageId::Activity {
        let on = config.repo(&snap.root).activity;
        v.activity = item(
            if on { tr("Activity on") } else { tr("Activity off") },
            if on { tr("The app follows the work of agents in this folder. Opens Activity.") } else { tr("The app does not follow the work of agents in this folder. Opens Activity.") },
        );
    }
    v
}

/// The bar of a development preset: a folder of ordinary size.
pub fn preset(page: PageId, open: bool, env: &Env) -> View {
    if !open {
        return view(&Facts { snap: None, reading: false, read_at: None, page, env });
    }
    let nodes = |n: usize, what: &str| serde_json::Value::Array(vec![serde_json::json!({ "id": what, "from": "a", "to": "b", "type": what, "label": what }); n]);
    let snap = Snapshot {
        assessment: serde_json::json!({ "scores": { "overall": 84 }, "findings": vec![0; 12] }).into(),
        model: crate::model::Graph::from_value(&serde_json::json!({ "nodes": nodes(148, "rule"), "edges": nodes(312, "wires") })).into(),
        ..Snapshot::empty()
    };
    let at = ReadAt { time: "14:05".into(), date: "2026-12-23\u{a0}14:05:12".into() };
    view(&Facts { snap: Some(&snap), reading: false, read_at: Some(&at), page, env })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::testkit::large;
    use std::sync::Arc;

    #[test]
    fn the_bar_says_what_the_page_does_not() {
        let env = Env::new(Arc::new(Config::default()));
        let snap = large::snapshot();
        let at = ReadAt { time: "14:05".into(), date: "2026-12-23".into() };
        let on = |page| view(&Facts { snap: Some(&snap), reading: false, read_at: Some(&at), page, env: &env });
        let plan = on(PageId::Plan);
        assert_eq!(plan.read.text, "Read at 14:05");
        assert_eq!(plan.graph.text, format!("Nodes {}, links {}", snap.model.nodes.len(), snap.model.edges.len()));
        assert!(plan.score.text.ends_with("findings 60") && plan.activity.text == "Activity off" && plan.running.text.is_empty());
        assert_eq!((on(PageId::Assess).score, on(PageId::Harness).graph, on(PageId::Activity).activity), Default::default());
        let none = view(&Facts { snap: None, reading: true, read_at: None, page: PageId::Assess, env: &env });
        assert_eq!((none.read.text.as_str(), none.graph.text.as_str(), none.look.text.as_str()), ("Reading the folder...", "", "System"));
    }
}
