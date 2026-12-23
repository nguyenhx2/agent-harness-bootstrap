//! What differs between the harnesses of two folders (issue #108). Pure: two digests in, rows
//! out. Nothing here writes, and text from a scanned repository stays a plain string.
//!
//! `HarnessDigest` (digest.rs) is the small part of a `Snapshot` a comparison needs, so two
//! folders never both have to stay in memory. `diff` pairs its objects by a stable identity and
//! compares them property by property. What could not be read or was not assessed says so: it is
//! never reported as identical, and never as removed.

mod digest;
mod print;

pub use digest::{finding_identity, line_check, HarnessDigest, Object};
pub use print::{to_json, to_text};

use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};

/// The kinds of thing a comparison covers, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Domain {
    Score,
    Seats,
    Rules,
    Hooks,
    Gates,
    Commands,
    Skills,
    Settings,
    Instructions,
    Reviews,
    Scripts,
    Findings,
}

impl Domain {
    pub const ALL: [Domain; 12] = [
        Domain::Score,
        Domain::Seats,
        Domain::Rules,
        Domain::Hooks,
        Domain::Gates,
        Domain::Commands,
        Domain::Skills,
        Domain::Settings,
        Domain::Instructions,
        Domain::Reviews,
        Domain::Scripts,
        Domain::Findings,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Domain::Score => "score",
            Domain::Seats => "seats",
            Domain::Rules => "rules",
            Domain::Hooks => "hooks",
            Domain::Gates => "gates",
            Domain::Commands => "commands",
            Domain::Skills => "skills",
            Domain::Settings => "settings",
            Domain::Instructions => "instructions",
            Domain::Reviews => "review checklists",
            Domain::Scripts => "scripts",
            Domain::Findings => "findings",
        }
    }
}

/// One compared fact. The order is the order of the rows within an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Property {
    Enabled,
    // Seats.
    DispatchName,
    Model,
    Effort,
    MaxTurns,
    Tools,
    DisallowedTools,
    Spawns,
    PermissionMode,
    Tier,
    Skills,
    McpServers,
    SeatHooks,
    Memory,
    Isolation,
    Background,
    OmitClaudeMd,
    CacheTtl,
    // Rules.
    Loads,
    Paths,
    // Hooks and gates.
    Registration,
    BlocksCalls,
    Events,
    Command,
    GatedBy,
    Reviewers,
    EscalatesTo,
    // Settings.
    Deny,
    Ask,
    Allow,
    DefaultMode,
    BypassMode,
    AllHooksOff,
    Sandbox,
    ProjectMcp,
    ExtraFolders,
    // Skills.
    OwnAgents,
    OwnScripts,
    // The assessment.
    Score,
    CappedBySafety,
    Purposes,
    Severity,
    Occurrences,
    // Files.
    Description,
    Content,
    ContentPs1,
}

impl Property {
    pub fn as_str(self) -> &'static str {
        match self {
            Property::Enabled => "enabled",
            Property::DispatchName => "dispatch name",
            Property::Model => "model",
            Property::Effort => "effort",
            Property::MaxTurns => "max turns",
            Property::Tools => "tools",
            Property::DisallowedTools => "disallowed tools",
            Property::Spawns => "may start",
            Property::PermissionMode => "permission mode",
            Property::Tier => "tier",
            Property::Skills => "skills",
            Property::McpServers => "MCP servers",
            Property::SeatHooks => "own hooks",
            Property::Memory => "memory",
            Property::Isolation => "isolation",
            Property::Background => "background",
            Property::OmitClaudeMd => "omits CLAUDE.md",
            Property::CacheTtl => "cache TTL",
            Property::Loads => "loads",
            Property::Paths => "paths",
            Property::Registration => "registration",
            Property::BlocksCalls => "blocks calls",
            Property::Events => "events",
            Property::Command => "command",
            Property::GatedBy => "gated by",
            Property::Reviewers => "reviewers",
            Property::EscalatesTo => "escalates to",
            Property::Deny => "deny",
            Property::Ask => "ask",
            Property::Allow => "allow",
            Property::DefaultMode => "default mode",
            Property::BypassMode => "bypass mode",
            Property::AllHooksOff => "all hooks off",
            Property::Sandbox => "sandbox",
            Property::ProjectMcp => "all project MCP servers",
            Property::ExtraFolders => "additional folders",
            Property::OwnAgents => "own agents",
            Property::OwnScripts => "own scripts",
            Property::Score => "score",
            Property::CappedBySafety => "capped by safety",
            Property::Purposes => "purposes",
            Property::Severity => "severity",
            Property::Occurrences => "occurrences",
            Property::Description => "description",
            Property::Content => "content",
            Property::ContentPs1 => "content (.ps1)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Number(i64),
    Flag(bool),
    Set(BTreeSet<String>),
    /// Entries with no identity of their own, sorted: the inline commands of one event and
    /// matcher. When more than one is left unmatched, which became which cannot be told.
    Unnamed(Vec<String>),
    /// SHA-256 of a file's bytes with CRLF read as LF.
    Hash(String),
    /// What is worth knowing of an object only one folder has.
    Object(Vec<(Property, Value)>),
    /// The rule or category does not apply to this repository.
    NotAssessed,
    /// The folder, or the file the value comes from, could not be read.
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    Identical,
    Changed,
    OnlyA,
    OnlyB,
    NotAssessed,
    Unavailable,
    Ambiguous,
}

impl State {
    pub const ALL: [State; 7] = [
        State::Identical,
        State::Changed,
        State::OnlyA,
        State::OnlyB,
        State::NotAssessed,
        State::Unavailable,
        State::Ambiguous,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            State::Identical => "identical",
            State::Changed => "changed",
            State::OnlyA => "only in A",
            State::OnlyB => "only in B",
            State::NotAssessed => "not assessed",
            State::Unavailable => "unavailable",
            State::Ambiguous => "ambiguous",
        }
    }

    /// The two sides are known to differ. `NotAssessed` and `Unavailable` are neither a
    /// difference nor identical.
    pub fn is_difference(self) -> bool {
        matches!(self, State::Changed | State::OnlyA | State::OnlyB | State::Ambiguous)
    }
}

/// One folder of a comparison.
#[derive(Debug, Clone, PartialEq)]
pub enum Side {
    Ready(HarnessDigest),
    /// The scan failed; the reason.
    Failed(String),
    /// Nothing has been scanned.
    Missing,
}

impl Side {
    pub fn digest(&self) -> Option<&HarnessDigest> {
        match self {
            Side::Ready(d) => Some(d),
            _ => None,
        }
    }
}

/// Where a row's object is in one folder, for "Show in A" and "Show in B".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    pub node: Option<String>,
    /// Repository-relative file; `file:line` for a finding.
    pub file: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub domain: Domain,
    /// The identity both folders share; unique within the domain.
    pub object: String,
    /// What to show for it, in English and Japanese.
    pub label: [String; 2],
    /// None: the row is about the object itself, which one folder does not have.
    pub property: Option<Property>,
    /// None: the folder does not have the object, or does not set the property.
    pub a: Option<Value>,
    pub b: Option<Value>,
    pub state: State,
    /// For a set: in B and not in A, and the reverse.
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub place_a: Option<Place>,
    pub place_b: Option<Place>,
}

/// Objects per state in one domain. An object with a changed property is one changed object.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counts(BTreeMap<State, usize>);

impl Counts {
    pub fn of(&self, s: State) -> usize {
        self.0.get(&s).copied().unwrap_or(0)
    }
    pub fn differences(&self) -> usize {
        self.0.iter().filter(|(s, _)| s.is_difference()).map(|(_, n)| n).sum()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub score_a: Option<i64>,
    pub score_b: Option<i64>,
    /// B minus A.
    pub score_difference: Option<i64>,
    /// Domains with at least one object on either side.
    pub domains: BTreeMap<Domain, Counts>,
}

impl Summary {
    /// The summary of `rows`, which are in the order of `diff`.
    pub fn of(rows: &[Row], score_a: Option<i64>, score_b: Option<i64>) -> Summary {
        let mut s = Summary { score_a, score_b, score_difference: score_a.zip(score_b).map(|(x, y)| y - x), ..Summary::default() };
        for object in rows.chunk_by(|x, y| (x.domain, &x.object) == (y.domain, &y.object)) {
            *s.domains.entry(object[0].domain).or_default().0.entry(object_state(object)).or_insert(0) += 1;
        }
        s
    }
    pub fn total(&self, s: State) -> usize {
        self.domains.values().map(|c| c.of(s)).sum()
    }
    pub fn differences(&self) -> usize {
        self.domains.values().map(Counts::differences).sum()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Comparison {
    pub summary: Summary,
    /// By domain, object, then property.
    pub rows: Vec<Row>,
}

/// One identity of two maps.
pub enum Pair<'a, T> {
    Both(&'a T, &'a T),
    OnlyA(&'a T),
    OnlyB(&'a T),
}

/// Pair two maps by key, in key order. Every matching in this program goes through here: the
/// objects of two folders, and the findings of two reports (`assess::diff`).
pub fn matched<'a, K: Ord, T>(a: &'a BTreeMap<K, T>, b: &'a BTreeMap<K, T>) -> BTreeMap<&'a K, Pair<'a, T>> {
    let mut out: BTreeMap<&K, Pair<T>> = a.iter().map(|(k, v)| (k, Pair::OnlyA(v))).collect();
    for (k, vb) in b {
        let pair = match a.get(k) {
            Some(va) => Pair::Both(va, vb),
            None => Pair::OnlyB(vb),
        };
        out.insert(k, pair);
    }
    out
}

/// A score of an `assess --json` report: a category's, or the overall one. Null when absent.
pub fn score(report: &Json, category: Option<&str>) -> Json {
    let scores = report.get("scores");
    let v = match category {
        Some(c) => scores.and_then(|s| s.get("categories")).and_then(|s| s.get(c)).and_then(|s| s.get("score")),
        None => scores.and_then(|s| s.get("overall")),
    };
    v.cloned().unwrap_or(Json::Null)
}

/// What differs between `a` and `b`. Swapping them swaps the values, "only in A" with "only in
/// B" and added with removed, and changes nothing else.
pub fn diff(a: &Side, b: &Side) -> Comparison {
    let none = BTreeMap::new();
    let (da, db) = (a.digest(), b.digest());
    let mut out = Comparison::default();
    let objects = matched(da.map_or(&none, |d| &d.objects), db.map_or(&none, |d| &d.objects));
    for ((domain, id), pair) in objects {
        let row = |label: &[String; 2]| Row {
            domain: *domain,
            object: id.clone(),
            label: label.clone(),
            property: None,
            a: None,
            b: None,
            state: State::Identical,
            added: Vec::new(),
            removed: Vec::new(),
            place_a: None,
            place_b: None,
        };
        match pair {
            Pair::Both(x, y) => {
                for (p, values) in matched(&x.properties, &y.properties) {
                    let (va, vb) = match values {
                        Pair::Both(va, vb) => (Some(va), Some(vb)),
                        Pair::OnlyA(va) => (Some(va), None),
                        Pair::OnlyB(vb) => (None, Some(vb)),
                    };
                    let unknown = |v: Option<&Value>, o: &Object| if v.is_none() && o.unreadable { Some(Value::Unavailable) } else { v.cloned() };
                    let (va, vb) = (unknown(va, x), unknown(vb, y));
                    let (state, added, removed) = compare(va.as_ref(), vb.as_ref());
                    out.rows.push(Row {
                        property: Some(*p),
                        a: va,
                        b: vb,
                        state,
                        added,
                        removed,
                        place_a: Some(x.place.clone()),
                        place_b: Some(y.place.clone()),
                        ..row(&x.label)
                    });
                }
            }
            Pair::OnlyA(x) => {
                let (state, other) = absent(db, *domain, x, State::OnlyA);
                out.rows.push(Row { a: Some(x.summary()), b: other, state, place_a: Some(x.place.clone()), ..row(&x.label) });
            }
            Pair::OnlyB(y) => {
                let (state, other) = absent(da, *domain, y, State::OnlyB);
                out.rows.push(Row { a: other, b: Some(y.summary()), state, place_b: Some(y.place.clone()), ..row(&y.label) });
            }
        }
    }
    out.summary = Summary::of(&out.rows, da.and_then(|d| d.overall), db.and_then(|d| d.overall));
    out
}

/// The state and value of a folder that does not have `o`: "only in the other one" (`only`)
/// holds when this folder was read and would have shown it.
fn absent(folder: Option<&HarnessDigest>, domain: Domain, o: &Object, only: State) -> (State, Option<Value>) {
    let Some(d) = folder else { return (State::Unavailable, Some(Value::Unavailable)) };
    if o.from_settings && d.settings_unreadable {
        return (State::Unavailable, Some(Value::Unavailable));
    }
    if domain == Domain::Findings && !d.assesses(o) {
        return (State::NotAssessed, Some(Value::NotAssessed));
    }
    (only, None)
}

/// Two values of one property: the state, and for a list what was added and removed.
fn compare(a: Option<&Value>, b: Option<&Value>) -> (State, Vec<String>, Vec<String>) {
    let plain = |s| (s, Vec::new(), Vec::new());
    if a == Some(&Value::Unavailable) || b == Some(&Value::Unavailable) {
        return plain(State::Unavailable);
    }
    if a == Some(&Value::NotAssessed) || b == Some(&Value::NotAssessed) {
        return plain(State::NotAssessed);
    }
    if a == b {
        return plain(State::Identical);
    }
    match (a, b) {
        (Some(Value::Set(x)), Some(Value::Set(y))) => {
            (State::Changed, y.difference(x).cloned().collect(), x.difference(y).cloned().collect())
        }
        (Some(Value::Unnamed(x)), Some(Value::Unnamed(y))) => {
            let (added, removed) = (without(y, x), without(x, y));
            let unclear = !added.is_empty() && !removed.is_empty() && added.len() + removed.len() > 2;
            (if unclear { State::Ambiguous } else { State::Changed }, added, removed)
        }
        _ => plain(State::Changed),
    }
}

/// `list` minus `other`, entry for entry.
fn without(list: &[String], other: &[String]) -> Vec<String> {
    let mut other: Vec<&String> = other.iter().collect();
    list.iter()
        .filter(|x| match other.iter().position(|y| y == x) {
            Some(k) => {
                other.swap_remove(k);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

/// A known difference decides an object's state; after that, whatever keeps it from being
/// identical.
fn object_state(rows: &[Row]) -> State {
    let has = |s: State| rows.iter().any(|r| r.state == s);
    [State::Changed, State::OnlyA, State::OnlyB, State::Ambiguous, State::Unavailable, State::NotAssessed]
        .into_iter()
        .find(|s| has(*s))
        .unwrap_or(State::Identical)
}

/// Which rows to show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub domain: Option<Domain>,
    pub state: Option<State>,
    /// Everything but identical: what could not be compared stays in sight.
    pub only_differences: bool,
    /// Case-insensitive, in the object, the property and both values.
    pub search: String,
}

pub fn filter<'a>(rows: &'a [Row], f: &Filter) -> Vec<&'a Row> {
    let q = f.search.trim().to_lowercase();
    rows.iter()
        .filter(|r| f.domain.is_none_or(|d| d == r.domain))
        .filter(|r| f.state.is_none_or(|s| s == r.state))
        .filter(|r| !f.only_differences || r.state != State::Identical)
        .filter(|r| {
            let value = |v: &Option<Value>| v.as_ref().is_some_and(|v| v.to_string().to_lowercase().contains(&q));
            q.is_empty()
                || r.object.to_lowercase().contains(&q)
                || r.label.iter().any(|l| l.to_lowercase().contains(&q))
                || r.property.is_some_and(|p| p.as_str().to_lowercase().contains(&q))
                || value(&r.a)
                || value(&r.b)
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortKey {
    /// Domain, object, property: the order `diff` gives.
    #[default]
    Object,
    Property,
    State,
}

/// Sort rows; ties keep the order of `diff` in both directions.
pub fn sort(rows: &mut [&Row], key: SortKey, descending: bool) {
    let natural = |x: &Row, y: &Row| (x.domain, &x.object, x.property).cmp(&(y.domain, &y.object, y.property));
    rows.sort_by(|x, y| {
        let o = match key {
            SortKey::Object => natural(x, y),
            SortKey::Property => x.property.cmp(&y.property),
            SortKey::State => x.state.cmp(&y.state),
        };
        (if descending { o.reverse() } else { o }).then_with(|| natural(x, y))
    });
}
