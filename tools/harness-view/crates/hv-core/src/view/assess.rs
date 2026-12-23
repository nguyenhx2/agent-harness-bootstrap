//! The Assess page: an overview (score, category bars, what to fix first), the findings as a table
//! with a detail beside it, what changed since a saved report, and how the score is computed. Built
//! from `Snapshot.assessment`, which is exactly `assess --json`, so the page and the CLI cannot
//! disagree about a score.
//!
//! The page also makes the prompt for an AI agent (`crate::prompt`, issue #111): for one finding,
//! a rule, the ticked findings or all of them (`What`).
//!
//! Text comes from the assessment in the current language (`title` or `title_ja` and so on), the
//! way the CLI picks it; the rubric keeps its own `[en, ja]` pairs (ADR 0003).

use super::{Env, PageView, Placeholder};
use crate::i18n::{current, tr, trf};
use crate::snapshot::Snapshot;
use crate::table::{self, Query, Row};
use crate::{assess, prompt, rubric};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// The parts of the page, in the order of their tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Overview,
    Findings,
    Changes,
    Scoring,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Overview, Tab::Findings, Tab::Changes, Tab::Scoring];

    pub fn index(self) -> i32 {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0) as i32
    }

    pub fn from_index(i: i32) -> Tab {
        usize::try_from(i).ok().and_then(|i| Tab::ALL.get(i).copied()).unwrap_or_default()
    }
}

/// Which findings a prompt is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// The finding with this key.
    One(String),
    /// Every finding of this rule.
    Rule(String),
    /// The ticked ones.
    Ticked,
    All,
    /// The findings about the task board, which the Plan page lists.
    Board,
}

pub enum Msg {
    Show(Tab),
    /// The table of findings.
    Table(table::Msg),
    /// The table of changes since a saved report.
    ChangesTable(table::Msg),
    /// The findings with these words in them: a category of the overview.
    Find(String),
    Tick(String, bool),
    /// Tick, or not, every finding the search and the filter leave, on every page.
    TickShown(bool),
    ClearTicks,
    /// Show this finding in the detail; "" closes it.
    Open(String),
    /// Show the prompt before it is copied; `None` closes it.
    Preview(Option<What>),
    /// The language prompts are written in: "en" or "ja".
    PromptLang(String),
    /// Compare with a report saved by `assess --json`.
    Compare(PathBuf),
    ClearCompare,
}

#[derive(Debug)]
pub struct State {
    pub tab: Tab,
    pub query: Query,
    pub changes_query: Query,
    /// The keys of the ticked findings.
    pub ticked: BTreeSet<String>,
    /// The key of the finding in the detail, or "".
    pub open: String,
    pub preview: Option<What>,
    /// The saved report and the name it is shown by.
    pub compare: Option<(String, Value)>,
    pub compare_problem: String,
}

impl Default for State {
    fn default() -> State {
        State {
            tab: Tab::default(),
            query: Query::grouped(),
            changes_query: Query::default(),
            ticked: BTreeSet::new(),
            open: String::new(),
            preview: None,
            compare: None,
            compare_problem: String::new(),
        }
    }
}

impl State {
    fn pick(&self, a: &Value, what: &What) -> prompt::Pick {
        match what {
            What::One(k) => prompt::Pick::One(k.clone()),
            What::Rule(id) => prompt::Pick::Rule(id.clone()),
            What::Ticked => prompt::Pick::Keys(self.ticked.clone()),
            What::All => prompt::Pick::Shown { severity: String::new() },
            What::Board => prompt::Pick::Keys(
                list(a, "findings").iter().filter(|f| text(f, "rubric").starts_with("BRD-")).map(|f| text(f, "key")).collect(),
            ),
        }
    }

    /// The prompt for `what`; its text is empty when there is no such finding any more.
    pub fn prompt(&self, a: &Value, what: &What, ja: bool, program: Option<PathBuf>) -> prompt::Prompt {
        prompt::build(a, &self.pick(a, what), &prompt::Options { ja, program, ..prompt::Options::default() })
    }
}

/// Whether the user wants prompts in Japanese.
pub fn prompt_ja(env: &Env) -> bool {
    env.config.prompt_lang == "ja"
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
    pub severity: String,
    pub text: String,
    pub count: i64,
    pub effort: i64,
    pub overall_after: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Finding {
    pub key: String,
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
    pub table: table::View,
    pub chips: Vec<Chip>,
    pub problem: String,
}

/// A count above a table, and the filter it sets when it is clicked.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chip {
    pub key: String,
    pub label: String,
    pub count: usize,
    pub on: bool,
}

/// A chip for every row and one for each of `names` that has rows.
pub fn chips(rows: &[Row], filter: &str, all: String, names: &[(&str, String)]) -> Vec<Chip> {
    let chip = |key: &str, label: &str, count| Chip { key: key.into(), label: label.into(), count, on: key == filter };
    let of = names.iter().map(|(k, l)| chip(k, l, rows.iter().filter(|r| r.filter == *k).count()));
    // The chosen one stays when its last row went: it is what the empty table is narrowed to.
    [chip("", &all, rows.len())].into_iter().chain(of.filter(|c| c.count > 0 || c.on)).collect()
}

/// The finding beside the table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub finding: Finding,
    /// What full marks means for its rule.
    pub done: String,
    /// The findings of the same rule, this one included.
    pub same_rule: usize,
}

/// The prompt as it would be copied.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preview {
    pub text: String,
    pub included: usize,
    pub total: usize,
    pub chars: usize,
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
    pub tab: Tab,
    pub overall: Option<i64>,
    pub capped_by_safety: bool,
    /// "code, docs (roster)".
    pub purposes: String,
    pub counts: Counts,
    pub categories: Vec<Category>,
    pub fix_first: Vec<FixItem>,
    /// The AI tools this harness reaches, as the Tools page has them.
    pub works_with: super::tools::WorksWith,
    /// Every finding; the table below shows a page of them.
    pub findings: Vec<Finding>,
    pub table: table::View,
    pub chips: Vec<Chip>,
    /// How many are ticked, how many of these the search and the filter hide, and whether every
    /// one that is shown is ticked.
    pub ticked: usize,
    pub ticked_hidden: usize,
    pub all_ticked: bool,
    pub detail: Option<Detail>,
    pub preview: Option<Preview>,
    pub prompt_ja: bool,
    pub method: String,
    pub not_measured: Vec<String>,
    pub changes: Option<Changes>,
    /// Only while its tab is on screen.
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

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn finding(f: &Value) -> Finding {
    Finding {
        key: text(f, "key"),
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

const SEVERITIES: [&str; 4] = ["high", "medium", "low", "info"];

/// The four severities with their words in the UI language.
pub fn severities() -> [(&'static str, String); 4] {
    [("high", tr("high")), ("medium", tr("medium")), ("low", tr("low")), ("info", tr("info"))]
}

pub fn severity_word(s: &str) -> String {
    severities().into_iter().find(|x| x.0 == s).map_or_else(|| s.to_string(), |x| x.1)
}

pub fn severity_rank(s: &str) -> i64 {
    SEVERITIES.iter().position(|x| *x == s).unwrap_or(SEVERITIES.len()) as i64
}

/// The rows of the findings table: severity, finding, rule, category, place. Until a header is
/// clicked they stand as a prompt has them, the rules that gain the most first.
fn rows(a: &Value, findings: &[Finding]) -> Vec<Row> {
    let mut place: BTreeMap<String, i64> = BTreeMap::new();
    for x in list(a, "worklist") {
        let next = place.len() as i64;
        place.entry(text(x, "rubric")).or_insert(next);
    }
    let full: BTreeMap<&str, String> = rubric::RULES
        .iter()
        .map(|r| (r.id, super::text::code_quoted(r.full[usize::from(ja())], ja())))
        .collect();
    findings
        .iter()
        .enumerate()
        .map(|(i, f)| {
            // A rule that costs no points is not in the worklist: after the others.
            let rule = place.get(&f.rubric).copied().unwrap_or(10_000);
            Row {
                key: f.key.clone(),
                cells: vec![severity_word(&f.severity), f.title.clone(), f.rubric.clone(), f.category.clone(), f.evidence.clone()],
                rank: rule * 100_000 + i as i64,
                order: vec![(0, severity_rank(&f.severity))],
                filter: f.severity.clone(),
                group: match full.get(f.rubric.as_str()) {
                    Some(t) => format!("{} \u{b7} {t}", f.rubric),
                    None => f.rubric.clone(),
                },
                tone: f.severity.clone(),
                ..Row::default()
            }
        })
        .collect()
}

/// The rule a group of the findings table is of (`rows`).
pub fn rule_of_group(key: &str) -> &str {
    key.split(' ').next().unwrap_or(key)
}

fn change_rows(items: &[Change]) -> Vec<Row> {
    items
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let new = c.kind == "new";
            Row {
                key: i.to_string(),
                cells: vec![if new { tr("New") } else { tr("Fixed") }, c.title.clone(), c.rubric.clone()],
                rank: i as i64,
                filter: c.kind.clone(),
                tone: if new { "caution" } else { "success" }.into(),
                ..Row::default()
            }
        })
        .collect()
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
                    severity: text(x, "severity"),
                    text: prose(x, "full"),
                    count: int(x, "count"),
                    effort: int(x, "effort"),
                    overall_after: int(x, "overall_after"),
                })
                .collect()
        })
        .unwrap_or_default();
    let findings: Vec<Finding> = list(a, "findings").iter().map(finding).collect();
    let rows = rows(a, &findings);
    let mut table = table::view(&rows, &state.query, table::PAGE_SIZE);
    table.tick(&state.ticked);
    let shown: BTreeSet<&str> = table::matching(&rows, &state.query).iter().map(|r| r.key.as_str()).collect();
    // A finding that is gone is not ticked any more.
    let ticked: BTreeSet<&str> = rows.iter().map(|r| r.key.as_str()).filter(|k| state.ticked.contains(*k)).collect();
    let detail = findings.iter().find(|f| !state.open.is_empty() && f.key == state.open).map(|f| Detail {
        finding: f.clone(),
        done: list(a, "worklist").iter().find(|x| text(x, "rubric") == f.rubric).map(|x| prose(x, "full")).unwrap_or_default(),
        same_rule: findings.iter().filter(|x| x.rubric == f.rubric).count(),
    });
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
            table: table::view(&change_rows(&items), &state.changes_query, table::PAGE_SIZE),
            chips: chips(&change_rows(&items), &state.changes_query.filter, tr("All"), &[("new", tr("New")), ("fixed", tr("Fixed"))]),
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
        tab: state.tab,
        overall: scores.get("overall").and_then(Value::as_i64),
        capped_by_safety: scores.get("capped_by_safety").and_then(Value::as_bool).unwrap_or(false),
        purposes: trf("{} ({})", &[&list.iter().map(|p| purpose_name(p)).collect::<Vec<_>>().join(", "), &purpose_source(&text(&purposes, "source"))]),
        counts: Counts { high: int(&counts, "high"), medium: int(&counts, "medium"), low: int(&counts, "low"), info: int(&counts, "info") },
        categories,
        fix_first,
        works_with: Default::default(),
        chips: chips(&rows, &state.query.filter, tr("All"), &severities()),
        ticked: ticked.len(),
        ticked_hidden: ticked.difference(&shown).count(),
        all_ticked: !shown.is_empty() && shown.is_subset(&ticked),
        detail,
        preview: None,
        prompt_ja: false,
        table,
        findings,
        method: method_shown(&pick(&scores, "method")),
        not_measured: scores
            .get(if ja() { "not_measured_ja" } else { "not_measured" })
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
        changes,
        rubric: if state.tab == Tab::Scoring { rubric_rows() } else { Vec::new() },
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

    fn update(state: &mut State, msg: Msg, snap: &Snapshot, _env: &Env) {
        let keys: BTreeSet<String> = list(&snap.assessment, "findings").iter().map(|f| text(f, "key")).collect();
        state.ticked.retain(|k| keys.contains(k));
        match msg {
            Msg::Show(t) => state.tab = t,
            Msg::Table(m) => state.query.update(m),
            Msg::ChangesTable(m) => state.changes_query.update(m),
            Msg::Find(words) => {
                state.tab = Tab::Findings;
                state.query.update(table::Msg::Clear);
                state.query.update(table::Msg::Search(words));
            }
            Msg::Tick(k, on) => {
                if on && keys.contains(&k) {
                    state.ticked.insert(k);
                } else {
                    state.ticked.remove(&k);
                }
            }
            Msg::TickShown(on) => {
                let findings: Vec<Finding> = list(&snap.assessment, "findings").iter().map(finding).collect();
                for r in table::matching(&rows(&snap.assessment, &findings), &state.query) {
                    if on {
                        state.ticked.insert(r.key.clone());
                    } else {
                        state.ticked.remove(&r.key);
                    }
                }
            }
            Msg::ClearTicks => state.ticked.clear(),
            Msg::Open(k) => state.open = k,
            Msg::Preview(what) => state.preview = what,
            Msg::PromptLang(l) => {
                let l = if l == "ja" { "ja" } else { "en" };
                if let Err(e) = crate::config::Config::update(|c| c.prompt_lang = l.into()) {
                    crate::log::error(format!("prompt language: could not save: {e:#}"));
                }
            }
            Msg::Compare(path) => {
                state.tab = Tab::Changes;
                state.changes_query = Query::default();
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
        }
    }

    fn build(snap: &Snapshot, state: &State, env: &Env) -> View {
        let mut v = from_assessment(&snap.assessment, state);
        v.prompt_ja = prompt_ja(env);
        v.preview = preview(&snap.assessment, state, v.prompt_ja, prompt::program());
        v.diagnostics = snap.diagnostics.clone();
        v.works_with = super::tools::works_with(&snap.tools);
        v
    }

    fn placeholder(p: Placeholder) -> View {
        match p {
            Placeholder::Loading => View { status: Status::Loading, ..View::default() },
            Placeholder::NoRepository => View {
                status: Status::Empty,
                message: tr("Open a folder to see how its harness scores."),
                ..View::default()
            },
            Placeholder::Failed(why) => View { status: Status::Error, message: why, ..View::default() },
        }
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || Page::placeholder(Placeholder::Loading)),
            ("empty", || Page::placeholder(Placeholder::NoRepository)),
            ("normal", || View { works_with: super::tools::works_with(&super::tools::fixture()), ..from_assessment(&preset_assessment(FIXTURE), &State::default()) }),
            ("error", || {
                Page::placeholder(Placeholder::Failed(tr("This folder has no .claude/ folder, so there is no harness to assess.")))
            }),
            ("clean", || from_assessment(&preset_assessment(KIT_FIXTURE), &State::default())),
            ("findings", || preset(State { tab: Tab::Findings, ..State::default() })),
            ("filtered", || {
                let query = Query { filter: "low".into(), ..Query::default() };
                preset(State { tab: Tab::Findings, query, ..State::default() })
            }),
            ("no-match", || {
                let query = Query { search: "no such finding".into(), ..Query::default() };
                preset(State { tab: Tab::Findings, query, ..State::default() })
            }),
            ("selected", || {
                let ticked = preset_keys(3);
                let open = ticked.first().cloned().unwrap_or_default();
                preset(State { tab: Tab::Findings, ticked, open, ..State::default() })
            }),
            ("clean-findings", || from_assessment(&preset_assessment(KIT_FIXTURE), &State { tab: Tab::Findings, ..State::default() })),
            ("prompt", || preset(State { tab: Tab::Findings, preview: Some(What::All), ..State::default() })),
            ("no-compare", || preset(State { tab: Tab::Changes, ..State::default() })),
            ("compare", || {
                preset(State {
                    tab: Tab::Changes,
                    compare: Some(("assess-before.json".into(), preset_assessment(KIT_FIXTURE))),
                    ..State::default()
                })
            }),
            ("rubric", || preset(State { tab: Tab::Scoring, ..State::default() })),
            ("stale", || {
                let mut v = from_assessment(&preset_assessment(FIXTURE), &State::default());
                v.diagnostics = vec![tr("The last rebuild failed; this is the assessment from before it.")];
                v
            }),
        ]
    }
}

/// The prompt asked to be shown; none when its findings are gone.
fn preview(a: &Value, state: &State, ja: bool, program: Option<PathBuf>) -> Option<Preview> {
    let p = state.prompt(a, state.preview.as_ref()?, ja, program);
    (p.total > 0).then_some(Preview { text: p.text, included: p.included, total: p.total, chars: p.chars })
}

fn preset(state: State) -> View {
    let a = preset_assessment(FIXTURE);
    let mut v = from_assessment(&a, &state);
    v.preview = preview(&a, &state, false, None);
    v
}

/// The keys of the first `n` findings of the fixture.
fn preset_keys(n: usize) -> BTreeSet<String> {
    list(&preset_assessment(FIXTURE), "findings").iter().take(n).map(|f| text(f, "key")).collect()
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
    use super::*;
    use crate::table;

    fn large() -> (Snapshot, Env) {
        (crate::testkit::large::snapshot(), Env::new(std::sync::Arc::new(crate::config::Config::default())))
    }

    #[test]
    fn ticks_follow_the_filter_and_a_finding_that_is_gone_is_not_ticked() {
        let (mut snap, env) = large();
        let mut st = State::default();
        let tell = |st: &mut State, snap: &Snapshot, m: Msg| Page::update(st, m, snap, &env);
        tell(&mut st, &snap, Msg::Table(table::Msg::Filter("high".into())));
        tell(&mut st, &snap, Msg::TickShown(true));
        let v = Page::build(&snap, &st, &env);
        assert!(v.counts.high > 0 && v.ticked == v.counts.high as usize && v.all_ticked && v.ticked_hidden == 0);
        // Another filter: the ticks stay, and the page says that they are not shown.
        tell(&mut st, &snap, Msg::Table(table::Msg::Filter("medium".into())));
        let v = Page::build(&snap, &st, &env);
        assert_eq!((v.ticked, v.ticked_hidden, v.all_ticked), (v.counts.high as usize, v.counts.high as usize, false));
        let p = st.prompt(&snap.assessment, &What::Ticked, false, None);
        assert_eq!(p.total, v.ticked);
        // The harness is fixed in one place: its finding goes, and so does its tick.
        let gone = st.ticked.first().cloned().unwrap();
        let mut a = (*snap.assessment).clone();
        a["findings"].as_array_mut().unwrap().retain(|f| f["key"] != gone.as_str());
        snap.assessment = std::sync::Arc::new(a);
        assert_eq!(Page::build(&snap, &st, &env).ticked, v.ticked - 1);
        tell(&mut st, &snap, Msg::Show(Tab::Findings));
        assert!(!st.ticked.contains(&gone));
        tell(&mut st, &snap, Msg::ClearTicks);
        assert_eq!(Page::build(&snap, &st, &env).ticked, 0);
    }

    #[test]
    fn the_table_stands_in_the_order_of_the_prompt_and_every_group_names_its_rule() {
        let (snap, env) = large();
        let v = Page::build(&snap, &State { tab: Tab::Findings, ..State::default() }, &env);
        assert_eq!((v.table.total, v.table.pages, v.findings.len()), (60, 2, 60));
        let groups: Vec<&str> = v.table.lines.iter().filter(|l| l.group).map(|l| rule_of_group(&l.key)).collect();
        assert!(groups.iter().all(|g| prompt::known_rule(g)), "{groups:?}");
        let text = State::default().prompt(&snap.assessment, &What::All, false, None).text;
        let at: Vec<Option<usize>> = groups.iter().map(|g| text.find(&format!(". {g} ("))).collect();
        assert!(groups.len() > 5 && at.iter().all(Option::is_some) && at.is_sorted(), "{groups:?} {at:?}");
    }

    #[test]
    fn every_way_to_ask_for_a_prompt_takes_its_own_findings() {
        let (snap, _) = large();
        let a = &snap.assessment;
        let st = State { ticked: list(a, "findings").iter().take(4).map(|f| text(f, "key")).collect(), ..State::default() };
        let n = |w: What| st.prompt(a, &w, false, None).total;
        let of = |p: &str| list(a, "findings").iter().filter(|f| text(f, "rubric").starts_with(p)).count();
        let first = &list(a, "findings")[0];
        assert_eq!(n(What::One(text(first, "key"))), 1);
        assert_eq!(n(What::Rule(text(first, "rubric"))), of(&text(first, "rubric")));
        assert_eq!((n(What::Ticked), n(What::All)), (4, 60));
        assert!(n(What::Board) > 0 && n(What::Board) == of("BRD-"));
        assert_eq!(n(What::One("gone".into())), 0);
    }

    #[test]
    fn a_report_compared_opens_its_own_tab_and_lists_what_changed() {
        let a = preset_assessment(FIXTURE);
        let state = State { compare: Some(("before.json".into(), preset_assessment(KIT_FIXTURE))), ..State::default() };
        let c = from_assessment(&a, &state).changes.unwrap();
        assert_eq!(c.table.total, c.items.len());
        assert!(c.chips.iter().any(|x| x.key == "new" && x.count > 0));
    }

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
