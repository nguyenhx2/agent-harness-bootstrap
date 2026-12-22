//! The Compare page as plain data: two sources, the sections, and the rows to show. It reads
//! digests and never a snapshot, so it is not a `PageView` yet: the worker has to scan a source
//! on a job thread and send `Msg::Loaded`, which comes with the folder tabs.
//!
//! Section, property and state names are the enums of `crate::compare`; the slice that draws the
//! page gives them their words in the UI language.

use crate::compare::{self, diff, Comparison, Domain, Filter, Property, Row, Side, SortKey, State as RowState};
use crate::i18n::current;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    A,
    B,
}

pub enum Msg {
    /// Compare this folder; `Loaded` follows when its digest is there.
    Choose(Which, PathBuf),
    /// The digest of a folder, or why there is none. Ignored when another folder was chosen
    /// in the meantime.
    Loaded(PathBuf, Box<Side>),
    Swap,
    /// None: every section.
    Section(Option<Domain>),
    OnlyDifferences(bool),
    Search(String),
    /// The same column again turns the order round.
    Sort(SortKey),
}

#[derive(Debug, Default)]
struct Source {
    folder: Option<PathBuf>,
    /// None until `Loaded`.
    side: Option<Side>,
}

#[derive(Debug)]
pub struct State {
    a: Source,
    b: Source,
    pub section: Option<Domain>,
    pub only_differences: bool,
    pub search: String,
    pub sort: SortKey,
    pub descending: bool,
    /// Of the two loaded sides; computed once per load, not per keystroke in the search.
    result: Option<Comparison>,
}

impl Default for State {
    fn default() -> State {
        State {
            a: Source::default(),
            b: Source::default(),
            section: None,
            only_differences: true,
            search: String::new(),
            sort: SortKey::default(),
            descending: false,
            result: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum SourceStatus {
    #[default]
    NotChosen,
    Loading,
    Ready,
    /// Could not be scanned; the reason.
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourceView {
    pub name: String,
    pub folder: String,
    pub status: SourceStatus,
    pub score: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SectionView {
    pub domain: Domain,
    /// Objects that differ, and objects that could not be compared.
    pub differences: usize,
    pub unknown: usize,
    pub objects: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    pub domain: Domain,
    /// Stable within the domain: what a table keys its selection on, with `property`.
    pub object: String,
    /// Repository text: shown as it is, never as markup.
    pub label: String,
    pub property: Option<Property>,
    /// "" when the folder has no such object or does not set the property.
    pub a: String,
    pub b: String,
    pub state: RowState,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// The node "Show in A" and "Show in B" open, or "".
    pub node_a: String,
    pub node_b: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub a: SourceView,
    pub b: SourceView,
    pub score_difference: Option<i64>,
    pub differences: usize,
    /// Only the domains one of the folders has something in.
    pub sections: Vec<SectionView>,
    pub section: Option<Domain>,
    pub only_differences: bool,
    pub search: String,
    pub rows: Vec<RowView>,
    /// Rows before section, switch and search.
    pub total_rows: usize,
}

pub fn update(state: &mut State, msg: Msg) {
    match msg {
        Msg::Choose(which, folder) => {
            let s = if which == Which::A { &mut state.a } else { &mut state.b };
            *s = Source { folder: Some(folder), side: None };
            state.result = None;
        }
        Msg::Loaded(folder, side) => {
            // Both sources may be the same folder.
            for s in [&mut state.a, &mut state.b] {
                if s.folder.as_ref() == Some(&folder) {
                    s.side = Some((*side).clone());
                }
            }
            recompute(state);
        }
        Msg::Swap => {
            std::mem::swap(&mut state.a, &mut state.b);
            recompute(state);
        }
        Msg::Section(d) => state.section = d,
        Msg::OnlyDifferences(on) => state.only_differences = on,
        Msg::Search(s) => state.search = s,
        Msg::Sort(k) => {
            state.descending = k == state.sort && !state.descending;
            state.sort = k;
        }
    }
}

fn recompute(state: &mut State) {
    state.result = state.a.side.as_ref().zip(state.b.side.as_ref()).map(|(a, b)| diff(a, b));
}

pub fn build(state: &State) -> View {
    let mut v = View {
        a: source(&state.a),
        b: source(&state.b),
        section: state.section,
        only_differences: state.only_differences,
        search: state.search.clone(),
        ..View::default()
    };
    let Some(c) = &state.result else { return v };
    v.score_difference = c.summary.score_difference;
    v.differences = c.summary.differences();
    v.sections = c
        .summary
        .domains
        .iter()
        .map(|(domain, n)| SectionView {
            domain: *domain,
            differences: n.differences(),
            unknown: n.of(RowState::NotAssessed) + n.of(RowState::Unavailable),
            objects: RowState::ALL.iter().map(|s| n.of(*s)).sum(),
        })
        .collect();
    v.total_rows = c.rows.len();
    let f = Filter { domain: state.section, only_differences: state.only_differences, search: state.search.clone(), state: None };
    let mut rows = compare::filter(&c.rows, &f);
    compare::sort(&mut rows, state.sort, state.descending);
    v.rows = rows.into_iter().map(row).collect();
    v
}

fn source(s: &Source) -> SourceView {
    let Some(folder) = &s.folder else { return SourceView::default() };
    let mut v = SourceView {
        name: folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        folder: folder.display().to_string(),
        status: SourceStatus::Loading,
        score: None,
    };
    match &s.side {
        Some(Side::Ready(d)) => {
            v = SourceView { name: d.name.clone(), folder: d.root.clone(), status: SourceStatus::Ready, score: d.overall }
        }
        Some(Side::Failed(why)) => v.status = SourceStatus::Failed(why.clone()),
        Some(Side::Missing) | None => {}
    }
    v
}

fn row(r: &Row) -> RowView {
    let text = |v: &Option<compare::Value>| v.as_ref().map(|v| v.to_string()).unwrap_or_default();
    let node = |p: &Option<compare::Place>| p.as_ref().and_then(|p| p.node.clone()).unwrap_or_default();
    RowView {
        domain: r.domain,
        object: r.object.clone(),
        label: r.label[usize::from(current() == "ja")].clone(),
        property: r.property,
        a: text(&r.a),
        b: text(&r.b),
        state: r.state,
        added: r.added.clone(),
        removed: r.removed.clone(),
        node_a: node(&r.place_a),
        node_b: node(&r.place_b),
    }
}
