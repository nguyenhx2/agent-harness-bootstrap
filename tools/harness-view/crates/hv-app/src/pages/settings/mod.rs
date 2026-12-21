//! The Settings page: one module per section. General is the skeleton slice's; Updates (C1),
//! Activity (C3) and Skills (C2) are stubs their slices fill in.

use super::Ctx;
use crate::state::UiState;
use crate::AppWindow;
use hv_core::view::settings::View;

pub mod activity;
pub mod general;
pub mod skills;
pub mod updates;

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    general::wire(ui, ctx);
    updates::wire(ui, ctx);
    activity::wire(ui, ctx);
    skills::wire(ui, ctx);
}

pub fn apply(ui: &AppWindow, st: &mut UiState, v: View) {
    general::apply(ui, st, v);
}
