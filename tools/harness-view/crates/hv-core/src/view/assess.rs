//! The Assess page: score and category bars, "fix these first", findings with severity and a
//! jump to the node, what changed since a saved report, and the rubric (IMPLEMENTATION.md
//! section 6). Built from `Snapshot.assessment`, which is exactly `assess --json`, so the page and
//! the CLI cannot disagree about a score.
//!
//! Text comes from the assessment in the current language (`title` or `title_ja` and so on), the
//! way the CLI picks it; the rubric keeps its own `[en, ja]` pairs (ADR 0003).

use super::{Env, PageView, Placeholder};
use crate::i18n::{current, tr, trf};
use crate::snapshot::Snapshot;
use crate::{assess, rubric};
use serde_json::Value;
use std::path::PathBuf;

pub enum Msg {
    /// "" for every severity, else one of high, medium, low, info.
    Filter(String),
    /// Compare with a report saved by `assess --json`.
    Compare(PathBuf),
    ClearCompare,
    ShowRubric(bool),
}

#[derive(Debug, Default)]
pub struct State {
    pub filter: String,
    /// The saved report and the name it is shown by.
    pub compare: Option<(String, Value)>,
    pub compare_problem: String,
    pub show_rubric: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    /// No repository is open.
    Empty,
    Normal,
    Error,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counts {
    pub high: i64,
    pub medium: i64,
    pub low: i64,
    pub info: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Category {
    pub name: String,
    pub label: String,
    /// `None` when the category does not apply ("n/a").
    pub score: Option<i64>,
    pub findings: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FixItem {
    pub rubric: String,
    pub text: String,
    pub count: i64,
    pub effort: i64,
    pub overall_after: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub severity: String,
    pub rubric: String,
    pub category: String,
    pub title: String,
    pub why: String,
    pub fix: String,
    /// `file:line`, or "" when the finding has no place.
    pub evidence: String,
    /// The graph node to jump to, or "".
    pub node: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// "new" or "fixed".
    pub kind: String,
    pub rubric: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changes {
    pub source: String,
    pub overall_from: String,
    pub overall_to: String,
    pub items: Vec<Change>,
    pub problem: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RubricRow {
    pub id: String,
    pub category: String,
    pub severity: String,
    pub weight: i64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub status: Status,
    /// For Empty and Error: what to tell the user, in the UI language.
    pub message: String,
    pub overall: Option<i64>,
    pub capped_by_safety: bool,
    /// "code, docs (roster)".
    pub purposes: String,
    pub counts: Counts,
    pub categories: Vec<Category>,
    pub fix_first: Vec<FixItem>,
    /// After the severity filter.
    pub findings: Vec<Finding>,
    pub total_findings: usize,
    pub filter: String,
    pub method: String,
    pub not_measured: Vec<String>,
    pub changes: Option<Changes>,
    pub show_rubric: bool,
    pub rubric: Vec<RubricRow>,
    /// Why the last rebuild failed, when the data shown is from the build before.
    pub diagnostics: Vec<String>,
}

pub struct Page;

/// How many worklist entries "fix these first" shows (the CLI shows the same three).
pub const FIX_FIRST: usize = 3;

fn ja() -> bool {
    current() == "ja"
}

/// `key` or `key_ja` of `v`, as the CLI picks it.
fn pick(v: &Value, key: &str) -> String {
    let ja_key = format!("{key}_ja");
    let s = if ja() { v.get(&ja_key).or_else(|| v.get(key)) } else { v.get(key) };
    s.and_then(Value::as_str).unwrap_or_default().to_string()
}

/// `pick`, with the rubric's inline code shown as quoted text (`text::code_quoted`): the page
/// draws plain text, where a backtick would show as itself.
fn prose(v: &Value, key: &str) -> String {
    super::text::code_quoted(&pick(v, key), ja())
}

/// The scoring method as the page shows it. `rubric::METHOD` is published byte for byte (RUBRIC.md,
/// `assess --json`), and its source lines carry runs of spaces and, in Japanese, the English
/// severity names; the page draws one space and the severity words of its own pills.
fn method_shown(method: &str) -> String {
    let mut out = method.split_whitespace().collect::<Vec<_>>().join(" ");
    for sev in ["high", "medium", "low", "info"] {
        let word = tr(sev);
        if word != sev {
            out = replace_word(&out, sev, &word);
        }
    }
    // A Japanese comma carries its own space.
    out.replace("\u{3001} ", "\u{3001}")
}

/// `text` with every whole-word `word` (not inside a longer ASCII word) replaced by `with`.
fn replace_word(text: &str, word: &str, with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(k) = rest.find(word) {
        let before = rest[..k].chars().next_back();
        let after = rest[k + word.len()..].chars().next();
        let letter = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        out.push_str(&rest[..k]);
        out.push_str(if letter(before) || letter(after) { word } else { with });
        rest = &rest[k + word.len()..];
    }
    out.push_str(rest);
    out
}

/// A repository purpose (`assess::purposes`) in the UI language.
fn purpose_name(p: &str) -> String {
    match p {
        "code" => tr("code"),
        "research" => tr("research"),
        "strategy" => tr("strategy"),
        "docs" => tr("docs"),
        other => other.to_string(),
    }
}

/// Where the purposes came from (`assess::purposes`), in the UI language.
fn purpose_source(s: &str) -> String {
    match s {
        "roster" => tr("read from the roster"),
        "vars.json" => tr("recorded in vars.json"),
        "default" => tr("the default"),
        other => other.to_string(),
    }
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn int(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn finding(f: &Value) -> Finding {
    Finding {
        severity: text(f, "severity"),
        rubric: text(f, "rubric"),
        category: pick(f, "category"),
        title: prose(f, "title"),
        why: prose(f, "why"),
        fix: prose(f, "fix"),
        evidence: text(f, "evidence"),
        node: text(f, "node"),
    }
}

/// The view of one assessment `a` (the `assess --json` value) under `state`.
pub fn from_assessment(a: &Value, state: &State) -> View {
    let scores = a.get("scores").cloned().unwrap_or(Value::Null);
    let counts = a.get("counts").cloned().unwrap_or(Value::Null);
    let categories = scores
        .get("categories")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(name, c)| Category {
                    name: name.clone(),
                    label: if ja() { c.get("label_ja").and_then(Value::as_str).unwrap_or(name).to_string() } else { name.clone() },
                    score: if c.get("applies").and_then(Value::as_bool) == Some(false) {
                        None
                    } else {
                        c.get("score").and_then(Value::as_i64)
                    },
                    findings: int(c, "findings"),
                })
                .collect()
        })
        .unwrap_or_default();
    let fix_first = a
        .get("worklist")
        .and_then(Value::as_array)
        .map(|w| {
            w.iter()
                .take(FIX_FIRST)
                .map(|x| FixItem {
                    rubric: text(x, "rubric"),
                    text: prose(x, "full"),
                    count: int(x, "count"),
                    effort: int(x, "effort"),
                    overall_after: int(x, "overall_after"),
                })
                .collect()
        })
        .unwrap_or_default();
    let all: Vec<Finding> =
        a.get("findings").and_then(Value::as_array).map(|l| l.iter().map(finding).collect()).unwrap_or_default();
    let total_findings = all.len();
    let findings =
        all.into_iter().filter(|f| state.filter.is_empty() || f.severity == state.filter).collect();
    let purposes = a.get("purposes").cloned().unwrap_or(Value::Null);
    let list: Vec<&str> =
        purposes.get("list").and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let changes = state.compare.as_ref().map(|(source, prev)| {
        let d = assess::diff(prev, a);
        let mut items = Vec::new();
        for (kind, key) in [("new", "new"), ("fixed", "fixed")] {
            for f in d.get(key).and_then(Value::as_array).into_iter().flatten() {
                items.push(Change { kind: kind.into(), rubric: text(f, "rubric"), title: prose(f, "title") });
            }
        }
        let show = |v: Option<&Value>| v.map(|v| v.to_string()).unwrap_or_default();
        Changes {
            source: source.clone(),
            overall_from: show(d.get("overall").and_then(|o| o.get("from"))),
            overall_to: show(d.get("overall").and_then(|o| o.get("to"))),
            items,
            problem: String::new(),
        }
    });
    let changes = match (&changes, state.compare_problem.is_empty()) {
        (None, false) => Some(Changes { problem: state.compare_problem.clone(), ..Changes::default() }),
        _ => changes,
    };
    View {
        status: Status::Normal,
        message: String::new(),
        overall: scores.get("overall").and_then(Value::as_i64),
        capped_by_safety: scores.get("capped_by_safety").and_then(Value::as_bool).unwrap_or(false),
        purposes: trf("{} ({})", &[&list.iter().map(|p| purpose_name(p)).collect::<Vec<_>>().join(", "), &purpose_source(&text(&purposes, "source"))]),
        counts: Counts { high: int(&counts, "high"), medium: int(&counts, "medium"), low: int(&counts, "low"), info: int(&counts, "info") },
        categories,
        fix_first,
        findings,
        total_findings,
        filter: state.filter.clone(),
        method: method_shown(&pick(&scores, "method")),
        not_measured: scores
            .get(if ja() { "not_measured_ja" } else { "not_measured" })
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
        changes,
        show_rubric: state.show_rubric,
        rubric: if state.show_rubric { rubric_rows() } else { Vec::new() },
        diagnostics: Vec::new(),
    }
}

fn rubric_rows() -> Vec<RubricRow> {
    let r = rubric::to_json();
    r.get("rules")
        .and_then(Value::as_array)
        .map(|rules| {
            rules
                .iter()
                .map(|x| RubricRow {
                    id: text(x, "id"),
                    category: pick(x, "category"),
                    severity: text(x, "severity"),
                    weight: int(x, "weight"),
                    text: prose(x, "full"),
                })
                .collect()
        })
        .unwrap_or_default()
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;

    fn update(state: &mut State, msg: Msg, _snap: &Snapshot, _env: &Env) {
        match msg {
            Msg::Filter(f) => {
                state.filter = if ["high", "medium", "low", "info"].contains(&f.as_str()) { f } else { String::new() }
            }
            Msg::Compare(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let read = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                match read {
                    Some(v) if v.get("findings").is_some() => {
                        state.compare = Some((name, v));
                        state.compare_problem.clear();
                    }
                    _ => {
                        state.compare = None;
                        state.compare_problem =
                            trf("{} is not a report written by harness-view assess --json.", &[&name]);
                    }
                }
            }
            Msg::ClearCompare => {
                state.compare = None;
                state.compare_problem.clear();
            }
            Msg::ShowRubric(on) => state.show_rubric = on,
        }
    }

    fn build(snap: &Snapshot, state: &State, _env: &Env) -> View {
        let mut v = from_assessment(&snap.assessment, state);
        v.diagnostics = snap.diagnostics.clone();
        v
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View { status: Status::Loading, ..View::default() },
            Placeholder::NoRepository => View {
                status: Status::Empty,
                message: tr("Open a repository to see how its harness scores."),
                ..View::default()
            },
            Placeholder::Failed(why) => View { status: Status::Error, message: why, ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", || from_assessment(&preset_assessment(FIXTURE), &State::default())),
            ("error", || {
                Page::placeholder(Placeholder::Failed(tr("This folder has no .claude/ folder, so there is no harness to assess.")))
            }),
            ("clean", || from_assessment(&preset_assessment(KIT_FIXTURE), &State::default())),
            ("filtered", || {
                from_assessment(&preset_assessment(FIXTURE), &State { filter: "low".into(), ..State::default() })
            }),
            ("compare", || {
                let state = State {
                    compare: Some(("assess-before.json".into(), preset_assessment(KIT_FIXTURE))),
                    ..State::default()
                };
                from_assessment(&preset_assessment(FIXTURE), &state)
            }),
            ("rubric", || {
                from_assessment(&preset_assessment(FIXTURE), &State { show_rubric: true, ..State::default() })
            }),
            ("stale", || {
                let mut v = from_assessment(&preset_assessment(FIXTURE), &State::default());
                v.diagnostics = vec![tr("The last rebuild failed; this is the assessment from before it.")];
                v
            }),
        ]
    }
}

/// The golden `assess --json` outputs of the two fixtures: preset data that never reads the
/// machine.
const FIXTURE: &str = include_str!("../../../../tests/golden/fixture/assess.json");
const KIT_FIXTURE: &str = include_str!("../../../../tests/golden/kit-fixture/assess.json");

fn preset_assessment(json: &str) -> Value {
    serde_json::from_str(json).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::{method_shown, replace_word};
    use crate::rubric;

    #[test]
    fn the_method_reads_as_one_paragraph_with_the_pages_severity_words() {
        for m in rubric::METHOD {
            let shown = method_shown(m);
            assert!(!shown.contains("  "), "a run of spaces is left: {shown}");
            assert!(!shown.contains("\u{3001} "), "a space after a Japanese comma: {shown}");
            assert_eq!(shown.split_whitespace().collect::<String>().replace('\u{3001}', ""), m.split_whitespace().collect::<String>().replace('\u{3001}', ""));
        }
        assert_eq!(replace_word("(high 12, medium 5) a highway", "high", "\u{9ad8}"), "(\u{9ad8} 12, medium 5) a highway");
        assert_eq!(replace_word("info 0, information", "info", "\u{60c5}\u{5831}"), "\u{60c5}\u{5831} 0, information");
    }
}
