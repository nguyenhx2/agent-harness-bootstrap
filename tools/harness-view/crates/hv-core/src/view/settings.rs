//! The Settings page, General section (language, theme, renderer, data folder). The Updates,
//! Activity and Skills sections belong to slices C1, C3 and C2; their view data lives in their
//! own modules (`about`, `activity`, `skills`), so this file stays the skeleton slice's.

use super::{Env, PageView, Placeholder};
use crate::config::Config;
use crate::i18n::{self, n_, tr};
use crate::paths::{self, DataMode};
use crate::snapshot::Snapshot;

pub enum Msg {
    SetTheme(String),
    SetRenderer(String),
    /// The theme of previews for the dark or the light look (`themes`).
    SetPreview { dark: bool, id: String },
    SetPreviewNumbers(bool),
    SetPreviewWrap(bool),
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
    /// Whether this copy is portable, in words.
    pub portable: String,
    /// What the data folder holds and what decides where it is.
    pub data_note: String,
    /// A portable copy that cannot write its data folder: why, shown on every page.
    pub data_problem: String,
    /// Shown when a setting could not be saved.
    pub problem: String,
}

pub struct Page;

const SAMPLE_PORTABLE: &str = "/media/usb/harness-view-linux-x64-portable/harness-view-data";

fn choices(list: &[(&str, &str)]) -> Vec<Choice> {
    list.iter().map(|(v, l)| Choice { value: (*v).into(), label: tr(l) }).collect()
}

/// The words for the data folder: is the copy portable, and what decides where the folder is.
fn data_words(portable: bool, mode: DataMode) -> (String, String) {
    let is = match (portable, mode) {
        (true, DataMode::HvHome) => tr("Yes, but HV_HOME decides the data folder"),
        (true, _) => tr("Yes"),
        (false, _) => tr("No"),
    };
    let note = match mode {
        DataMode::HvHome => tr("Settings, caches and the log. HV_HOME is set and names this folder."),
        DataMode::Portable => tr("Settings, caches and the log, kept beside the app. Move the whole program folder to take them along."),
        DataMode::PerUser => tr("Settings, caches and the log. Set HV_HOME to move it."),
    };
    (is, note)
}

fn view(config: &Config, data_dir: String, portable: bool, mode: DataMode) -> View {
    let (portable, data_note) = data_words(portable, mode);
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
        portable,
        data_note,
        data_problem: String::new(),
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
            Msg::SetPreview { dark, id } if crate::themes::THEMES.iter().any(|t| t.id == id) => {
                Config::update(|c| if dark { c.preview_dark = id } else { c.preview_light = id }).map(|_| ())
            }
            Msg::SetPreviewNumbers(on) => Config::update(|c| c.preview_numbers = on).map(|_| ()),
            Msg::SetPreviewWrap(on) => Config::update(|c| c.preview_wrap = on).map(|_| ()),
            _ => Ok(()),
        };
        if let Err(e) = r {
            crate::log::error(format!("settings: could not save: {e:#}"));
        }
    }

    fn build(_snap: &Snapshot, _state: &State, env: &Env) -> View {
        View {
            data_problem: paths::data_problem().unwrap_or_default(),
            ..view(&env.config, paths::shown(&paths::data_dir()), paths::is_portable(), paths::data_mode())
        }
    }

    fn placeholder(_p: Placeholder) -> View {
        View::default()
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || View::default()),
            ("empty", || view(&Config::default(), String::new(), false, DataMode::PerUser)),
            ("normal", || view(&Config::default(), "/home/user/.local/share/harness-view".into(), false, DataMode::PerUser)),
            ("portable", || view(&Config::default(), SAMPLE_PORTABLE.into(), true, DataMode::Portable)),
            ("unwritable", || View {
                data_problem: paths::describe_problem(std::path::Path::new(SAMPLE_PORTABLE), "Permission denied"),
                ..view(&Config::default(), SAMPLE_PORTABLE.into(), true, DataMode::Portable)
            }),
            ("error", || View {
                problem: tr("The settings could not be saved."),
                ..view(&Config::default(), "/home/user/.local/share/harness-view".into(), false, DataMode::PerUser)
            }),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_says_whether_the_copy_is_portable_and_what_decides_the_folder() {
        let words = [
            data_words(false, DataMode::PerUser),
            data_words(true, DataMode::Portable),
            data_words(true, DataMode::HvHome),
        ];
        assert_eq!((words[0].0.as_str(), words[1].0.as_str()), ("No", "Yes"));
        assert!(words[2].0.contains("HV_HOME") && words[2].1.contains("HV_HOME is set"));
        assert_ne!(words[0].1, words[1].1);
        let v = view(&Config::default(), "/a/b".into(), true, DataMode::Portable);
        assert_eq!(v.data_dir, "/a/b", "the path is shown in full");
    }
}
