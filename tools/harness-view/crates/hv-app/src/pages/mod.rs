//! One module per page (ADR 0002), each with exactly `wire(ui, ctx)` and `apply(ui, st, view)`.
//! This file only dispatches; a page slice edits its own module and never this one.

use crate::state::UiState;
use crate::worker::{Cmd, Mail, Post};
use crate::{AppWindow, ChoiceItem, Pick};
use hv_core::view::Built;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::sync::mpsc::Sender;

pub mod about;
pub mod activity;
pub mod assess;
pub mod compare;
pub mod detail;
pub mod editors;
pub mod harness;
pub mod maps;
pub mod operations;
pub mod plan;
pub mod settings;
pub mod skills;
pub mod tools;

/// What a page's callbacks need: the way to the worker, for the tab on screen when they fire.
#[derive(Clone)]
pub struct Ctx {
    pub tx: Sender<Mail>,
}

impl Ctx {
    pub fn send(&self, cmd: Cmd) {
        self.here().send(cmd);
    }

    /// The way to the worker for the tab on screen now, whichever is when it is used: for a job
    /// this tab starts, and across a file dialog.
    pub fn here(&self) -> Post {
        Post { tx: self.tx.clone(), tab: crate::state::shown() }
    }

    /// The way to the worker for a job that belongs to the app and not to a folder.
    pub fn app(&self) -> Post {
        Post { tx: self.tx.clone(), tab: None }
    }
}

/// The lookups of the shared pickers (ui/common/picker.slint): pure, and the same matching the
/// tables use.
pub fn wire_pickers(g: &Pick) {
    g.on_match(|list: ModelRc<ChoiceItem>, query| {
        let hits: Vec<i32> = list
            .iter()
            .enumerate()
            .filter(|(_, c)| hv_core::table::matches(&format!("{} {}", c.label, c.detail), &query))
            .map(|(i, _)| i as i32)
            .collect();
        ModelRc::new(VecModel::from(hits))
    });
    g.on_index(|list: ModelRc<ChoiceItem>, value| list.iter().position(|c| c.value == value).map_or(-1, |i| i as i32));
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    wire_pickers(&ui.global::<Pick>());
    harness::wire(ui, ctx);
    detail::wire(ui, ctx);
    editors::wire(ui, ctx);
    assess::wire(ui, ctx);
    plan::wire(ui, ctx);
    maps::wire(ui, ctx);
    activity::wire(ui, ctx);
    operations::wire(ui, ctx);
    skills::wire(ui, ctx);
    settings::wire(ui, ctx);
    about::wire(ui, ctx);
    compare::wire(ui, ctx);
    tools::wire(ui, ctx);
    crate::tabs::wire(ui, ctx);
    crate::actions::wire(ui, ctx);
    crate::code::wire(ui, ctx);
    crate::statusbar::wire(ui, ctx);
}

/// Apply views built at `generation`; a view older than what its part last showed is dropped.
pub fn apply(ui: &AppWindow, st: &mut UiState, generation: u64, views: Vec<Built>) {
    for v in views {
        let part = match &v {
            Built::Harness(_) => "harness",
            Built::Detail(_) => "detail",
            Built::Editors(_) => "editors",
            Built::Assess(_) => "assess",
            Built::Plan(_) => "plan",
            Built::Maps(_) => "maps",
            Built::Activity(_) => "activity",
            Built::Operations(_) => "operations",
            Built::Skills(_) => "skills",
            Built::Settings(_) => "settings",
            Built::About(_) => "about",
            Built::Compare(_) => "compare",
            Built::Tools(_) => "tools",
        };
        if !st.fresh(part, generation) {
            continue;
        }
        match v {
            Built::Harness(v) => harness::apply(ui, st, v),
            Built::Detail(v) => detail::apply(ui, st, v),
            Built::Editors(v) => editors::apply(ui, st, v),
            Built::Assess(v) => assess::apply(ui, st, v),
            Built::Plan(v) => plan::apply(ui, st, v),
            Built::Maps(v) => maps::apply(ui, st, v),
            Built::Activity(v) => activity::apply(ui, st, v),
            Built::Operations(v) => operations::apply(ui, st, v),
            Built::Skills(v) => skills::apply(ui, st, v),
            Built::Settings(v) => settings::apply(ui, st, v),
            Built::About(v) => about::apply(ui, st, v),
            Built::Compare(v) => compare::apply(ui, st, v),
            Built::Tools(v) => tools::apply(ui, st, v),
        }
    }
}
