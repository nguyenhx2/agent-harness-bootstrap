//! The status bar (ui/statusbar.slint): the words come from the worker (`view::status`), and only
//! when one of them changed.

use crate::convert::{s, txt};
use crate::pages::Ctx;
use crate::worker::Cmd;
use crate::{AppWindow, StatusItem, StatusState};
use hv_core::view::status::{Item, View};
use slint::ComponentHandle;

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<StatusState>();
    g.set_version(s(hv_core::VERSION));
    let c = ctx.clone();
    g.on_reload(move || c.send(Cmd::Reload));
}

pub fn apply(ui: &AppWindow, v: &View) {
    let g = ui.global::<StatusState>();
    let item = |i: &Item| StatusItem { text: txt(&i.text), tip: txt(&i.tip) };
    g.set_running(item(&v.running));
    g.set_read(item(&v.read));
    g.set_score(item(&v.score));
    g.set_graph(item(&v.graph));
    g.set_activity(item(&v.activity));
    g.set_language(item(&v.language));
    g.set_look(item(&v.look));
}
