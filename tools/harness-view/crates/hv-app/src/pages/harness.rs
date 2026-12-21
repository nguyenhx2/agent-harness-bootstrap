//! The harness page's wiring. A stub of the skeleton slice; slice A1 owns this file.

use super::Ctx;
use crate::state::UiState;
use crate::AppWindow;
use hv_core::view::harness::View;

pub fn wire(_ui: &AppWindow, _ctx: &Ctx) {}

pub fn apply(_ui: &AppWindow, _st: &mut UiState, _v: View) {}
