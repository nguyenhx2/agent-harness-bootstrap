//! What the UI thread keeps between updates: the `VecModel`s each page's lists live in (set on
//! the page's global once and then updated in place), and the generation each part last applied.

use crate::{AssessChange, AssessCategory, AssessFinding, AssessFix, AssessRule};
use slint::{Model, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// One page's rows: replaced in place, never rebuilt (ADR 0002).
pub struct Rows<T: Clone + PartialEq + 'static>(pub Rc<VecModel<T>>);

impl<T: Clone + PartialEq + 'static> Default for Rows<T> {
    fn default() -> Self {
        Rows(Rc::new(VecModel::default()))
    }
}

impl<T: Clone + PartialEq + 'static> Rows<T> {
    pub fn model(&self) -> slint::ModelRc<T> {
        slint::ModelRc::from(self.0.clone())
    }

    /// Make the model hold `rows`: changed rows are set, extra rows pushed or removed at the end.
    pub fn sync(&self, rows: Vec<T>) {
        let m = &self.0;
        let n = rows.len();
        for (i, r) in rows.into_iter().enumerate() {
            if i < m.row_count() {
                if m.row_data(i).as_ref() != Some(&r) {
                    m.set_row_data(i, r);
                }
            } else {
                m.push(r);
            }
        }
        while m.row_count() > n {
            m.remove(m.row_count() - 1);
        }
    }
}

#[derive(Default)]
pub struct AssessRows {
    pub categories: Rows<AssessCategory>,
    pub fix_first: Rows<AssessFix>,
    pub findings: Rows<AssessFinding>,
    pub changes: Rows<AssessChange>,
    pub rubric: Rows<AssessRule>,
    pub not_measured: Rows<slint::SharedString>,
}

#[derive(Default)]
pub struct SettingsRows {
    pub languages: Rows<slint::SharedString>,
    pub themes: Rows<slint::SharedString>,
    pub renderers: Rows<slint::SharedString>,
    /// The values behind the labels above, in the same order.
    pub language_codes: Vec<String>,
    pub theme_codes: Vec<String>,
    pub renderer_codes: Vec<String>,
}

#[derive(Default)]
pub struct UiState {
    pub assess: AssessRows,
    pub settings: SettingsRows,
    pub recent: Rows<slint::SharedString>,
    /// The generation each part last applied, by part name: an older view is dropped.
    pub applied: HashMap<&'static str, u64>,
}

impl UiState {
    /// True when a view of `part` at `generation` is new enough to apply.
    pub fn fresh(&mut self, part: &'static str, generation: u64) -> bool {
        let last = self.applied.entry(part).or_insert(0);
        if generation < *last {
            return false;
        }
        *last = generation;
        true
    }
}

thread_local! {
    pub static UI_STATE: RefCell<UiState> = RefCell::new(UiState::default());
}

pub fn with<R>(f: impl FnOnce(&mut UiState) -> R) -> R {
    UI_STATE.with(|s| f(&mut s.borrow_mut()))
}
