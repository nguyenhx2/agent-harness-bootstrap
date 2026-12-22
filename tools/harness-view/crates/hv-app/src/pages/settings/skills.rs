//! Settings, Skills (slice C2): the automatic-update switch. Its value is set by
//! `pages::skills::apply` (the view is `view::skills`, built with the Settings page); this file
//! only wires the callback.

use crate::pages::Ctx;
use crate::worker::Cmd;
use crate::{AppWindow, SettingsSkillsState};
use hv_core::view::skills::Msg;
use hv_core::view::Msg as PageMsg;
use slint::ComponentHandle;

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.global::<SettingsSkillsState>().on_set_auto_update(move |on| c.send(Cmd::Page(PageMsg::Skills(Msg::SetAutoUpdate(on)))));
}
