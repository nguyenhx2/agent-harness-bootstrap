//! Settings, General: language (applied at once, without a restart), theme, renderer, data folder.

use crate::convert::{s, txt};
use crate::pages::Ctx;
use crate::state::UiState;
use crate::worker::Cmd;
use crate::{AppWindow, DataFolder, SettingsGeneralState};
use hv_core::view::settings::{Msg, View};
use hv_core::view::Msg as PageMsg;
use slint::ComponentHandle;

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<SettingsGeneralState>();
    crate::state::with(|st| {
        g.set_languages(st.settings.languages.model());
        g.set_themes(st.settings.themes.model());
        g.set_renderers(st.settings.renderers.model());
    });
    let c = ctx.clone();
    g.on_set_language(move |i| {
        let code = crate::state::with(|st| st.settings.language_codes.get(i as usize).cloned());
        if let Some(code) = code {
            c.send(Cmd::SetLanguage(code));
        }
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_set_theme(move |i| {
        let code = crate::state::with(|st| st.settings.theme_codes.get(i as usize).cloned());
        if let Some(code) = code {
            if let Some(ui) = weak.upgrade() {
                ui.set_theme(s(&code));
            }
            c.send(Cmd::Page(PageMsg::Settings(Msg::SetTheme(code))));
        }
    });
    let c = ctx.clone();
    g.on_set_renderer(move |i| {
        let code = crate::state::with(|st| st.settings.renderer_codes.get(i as usize).cloned());
        if let Some(code) = code {
            c.send(Cmd::Page(PageMsg::Settings(Msg::SetRenderer(code))));
        }
    });
}

pub fn apply(ui: &AppWindow, st: &mut UiState, v: View) {
    let g = ui.global::<SettingsGeneralState>();
    let index = |list: &[hv_core::view::settings::Choice], value: &str| {
        list.iter().position(|c| c.value == value).unwrap_or(0) as i32
    };
    st.settings.language_codes = v.languages.iter().map(|c| c.value.clone()).collect();
    st.settings.theme_codes = v.themes.iter().map(|c| c.value.clone()).collect();
    st.settings.renderer_codes = v.renderers.iter().map(|c| c.value.clone()).collect();
    st.settings.languages.sync(v.languages.iter().map(|c| txt(&c.label)).collect());
    st.settings.themes.sync(v.themes.iter().map(|c| txt(&c.label)).collect());
    st.settings.renderers.sync(v.renderers.iter().map(|c| txt(&c.label)).collect());
    g.set_language(index(&v.languages, &v.language));
    g.set_theme(index(&v.themes, &v.theme));
    g.set_renderer(index(&v.renderers, &v.renderer));
    g.set_data_dir(txt(crate::dev::shown_data_dir().unwrap_or(v.data_dir)));
    g.set_portable(txt(&v.portable));
    g.set_data_note(txt(&v.data_note));
    ui.global::<DataFolder>().set_problem(txt(&v.data_problem));
    g.set_problem(txt(&v.problem));
}
