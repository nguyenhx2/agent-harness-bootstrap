//! Settings, Activity (slice C3): turning activity off for a repository and the text switch.
//! Its values are set by `pages::activity::apply` (the view is `view::activity`, built with the
//! Settings page); this file only wires the callbacks.

use crate::pages::Ctx;
use crate::worker::Cmd;
use crate::{AppWindow, SettingsActivityState};
use hv_core::view::activity::Msg;
use hv_core::view::Msg as PageMsg;
use slint::ComponentHandle;

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<SettingsActivityState>();
    let c = ctx.clone();
    g.on_revoke(move |id| c.send(Cmd::Page(PageMsg::Activity(Msg::Revoke(id.to_string())))));
    let c = ctx.clone();
    g.on_set_text(move |on| c.send(Cmd::Page(PageMsg::Activity(Msg::SetText(on)))));
}
