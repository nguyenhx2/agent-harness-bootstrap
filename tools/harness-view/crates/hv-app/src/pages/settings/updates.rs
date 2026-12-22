//! Settings, Updates (slice C1): the automatic-check switch and a check on demand. Its values are
//! set by `pages::about::apply` (the view is `view::about`, built with the Settings page); this
//! file only wires the callbacks.

use crate::pages::Ctx;
use crate::worker::Cmd;
use crate::{AppWindow, SettingsUpdatesState};
use hv_core::view::about::Msg;
use hv_core::view::Msg as PageMsg;
use slint::ComponentHandle;

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<SettingsUpdatesState>();
    let c = ctx.clone();
    g.on_set_enabled(move |on| c.send(Cmd::Page(PageMsg::About(Msg::SetEnabled(on)))));
    g.on_check_now(crate::pages::about::send_check);
}
