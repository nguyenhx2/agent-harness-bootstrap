//! The Settings page, General section (language, theme, renderer, data folder). The Updates,
//! Activity and Skills sections belong to slices C1, C3 and C2; their view data lives in their
//! own modules (`about`, `activity`, `skills`), so this file stays the skeleton slice's.

use super::{Env, PageView, Placeholder};
use crate::config::Config;
use crate::i18n::{self, n_, tr};
use crate::snapshot::Snapshot;

pub enum Msg {
    SetTheme(String),
    SetRenderer(String),
}

#[derive(Debug, Default)]
pub struct State;

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub languages: Vec<Choice>,
    pub language: String,
    pub themes: Vec<Choice>,
    pub theme: String,
    pub renderers: Vec<Choice>,
    pub renderer: String,
    pub data_dir: String,
    /// Shown when a setting could not be saved.
    pub problem: String,
}

pub struct Page;

fn choices(list: &[(&str, &str)]) -> Vec<Choice> {
    list.iter().map(|(v, l)| Choice { value: (*v).into(), label: tr(l) }).collect()
}

fn view(config: &Config, data_dir: String) -> View {
    let mut languages = vec![Choice { value: "system".into(), label: tr("Same as the system") }];
    languages.extend(i18n::LANGUAGES.iter().map(|(c, n)| Choice { value: (*c).into(), label: (*n).into() }));
    View {
        languages,
        language: config.language.clone(),
        themes: choices(&[("system", n_("Same as the system")), ("light", n_("Light")), ("dark", n_("Dark"))]),
        theme: config.theme.clone(),
        renderers: choices(&[("default", n_("Default (GPU)")), ("software", n_("Software (no GPU needed)"))]),
        renderer: config.renderer.clone(),
        data_dir,
        problem: String::new(),
    }
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;
    const NEEDS_REPOSITORY: bool = false;

    fn update(_state: &mut State, msg: Msg, _snap: &Snapshot, _env: &Env) {
        let r = match msg {
            Msg::SetTheme(t) if ["system", "light", "dark"].contains(&t.as_str()) => {
                Config::update(|c| c.theme = t).map(|_| ())
            }
            Msg::SetRenderer(r) if ["default", "software"].contains(&r.as_str()) => {
                Config::update(|c| c.renderer = r).map(|_| ())
            }
            _ => Ok(()),
        };
        if let Err(e) = r {
            crate::log::error(format!("settings: could not save: {e:#}"));
        }
    }

    fn build(_snap: &Snapshot, _state: &State, env: &Env) -> View {
        view(&env.config, crate::paths::data_dir().display().to_string())
    }

    fn placeholder(_p: Placeholder) -> View {
        View::default()
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || View::default()),
            ("empty", || view(&Config::default(), String::new())),
            ("normal", || view(&Config::default(), "/home/user/.local/share/harness-view".into())),
            ("error", || View {
                problem: tr("The settings could not be saved."),
                ..view(&Config::default(), "/home/user/.local/share/harness-view".into())
            }),
        ]
    }
}
