//! The gallery of the shared controls (ui/gallery.slint), in debug builds only:
//! `HV_DEV_PRESET=gallery` shows every control of ui/common in every state it has, or
//! `gallery:<part>` one part of it. Its tables are drawn by the code every page uses.

use crate::GalleryWindow;
use crate::convert::s;
use crate::dev::Dev;
use crate::table::Table;
use hv_core::i18n;
use hv_core::table::{Query, Row, view};
use hv_core::view::assess::Chip;
use slint::ComponentHandle;

const LONG: &str = "a-rule-name-of-eighty-characters-that-nobody-shortened-because-it-says-everything";

fn row(key: &str, cells: &[&str], tone: &str, group: &str) -> Row {
    Row { key: key.into(), cells: cells.iter().map(|c| c.to_string()).collect(), tone: tone.into(), group: group.into(), ..Row::default() }
}

/// 130 files in three folders, one with a long name and one in Japanese.
fn files() -> Vec<Row> {
    let states = [("Added", "success"), ("Replaced", "attention"), ("Your change is kept", "caution"), ("Already this version", "neutral")];
    let mut rows: Vec<Row> = (1..=128)
        .map(|n| {
            let (what, tone) = states[n % 4];
            row(&n.to_string(), &[&format!("step-{n}.md"), what], tone, ["assets", "references/steps", "scripts"][n % 3])
        })
        .collect();
    rows.push(row("long", &[&format!("{LONG}.md"), "Added"], "success", "assets"));
    rows.push(row("ja", &["\u{8a2d}\u{8a08}\u{66f8}\u{306e}\u{30ec}\u{30d3}\u{30e5}\u{30fc}\u{624b}\u{9806}.md", "Added"], "success", "assets"));
    rows
}

pub fn fill(ui: &GalleryWindow) {
    crate::pages::wire_pickers(&ui.global::<crate::Pick>());
    let chip = |key: &str, label: &str, count, on| Chip { key: key.into(), label: label.into(), count, on };
    let chips = [chip("", "All files", 130, true), chip("yours", "Your changes", 32, false)];
    ui.set_grouped(Table::default().data(&view(&files(), &Query::grouped(), 50), &chips, 0));
    let found = [
        row("1", &["high", "The hook that guards secrets is not registered", "SAF-10"], "high", ""),
        row("2", &["medium", LONG, "CON-01"], "medium", ""),
        row("3", &["low", "A rule is loaded by nothing", "ROU-04"], "low", ""),
    ];
    let mut v = view(&found, &Query::default(), 50);
    v.tick(&["2".to_string()].into());
    ui.set_ticked(Table::default().data(&v, &[], 1));
    let none = Query { search: "no such task".into(), ..Query::default() };
    ui.set_none(Table::default().data(&view(&found, &none, 50), &[], 0));
}

/// Show it, or write its picture, as the dev variables ask.
pub fn run(dev: &Dev, part: &str) -> Result<(), slint::PlatformError> {
    let used = i18n::set_language(dev.lang.as_deref().unwrap_or("en"));
    let ui = GalleryWindow::new()?;
    if let Err(e) = slint::select_bundled_translation(if used == "en" { "" } else { used }) {
        hv_core::log::warn(format!("translation {used}: {e}"));
    }
    ui.set_ui_font(s(i18n::ui_font(used)));
    ui.set_theme(s(dev.theme.as_deref().unwrap_or_default()));
    ui.set_only(s(if part == "normal" { "" } else { part }));
    fill(&ui);
    let (w, h) = dev.size.unwrap_or((1280, 800));
    ui.window().set_size(slint::LogicalSize::new(w as f32, h as f32));
    if let Some(out) = dev.snapshot.clone() {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(1200), move || {
            if let Some(ui) = weak.upgrade() {
                crate::dev::write_snapshot(ui.window(), &out);
            }
            let _ = slint::quit_event_loop();
        });
    }
    ui.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use i_slint_backend_testing::ElementHandle;

    /// As tall as the page: what is scrolled away is not found.
    fn at(w: f32) -> GalleryWindow {
        crate::ui_tests::backend();
        let ui = GalleryWindow::new().unwrap();
        fill(&ui);
        ui.window().set_size(slint::LogicalSize::new(w, 9000.0));
        ui.show().unwrap();
        for _ in 0..3 {
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        }
        ui
    }

    /// (type, label, x, width, height) of every shared control on the page.
    fn controls(ui: &GalleryWindow, kinds: &[&str]) -> Vec<(String, String, f32, f32, f32)> {
        kinds
            .iter()
            .flat_map(|k| ElementHandle::find_by_element_type_name(ui, k).map(|e| (k.to_string(), e)).collect::<Vec<_>>())
            .map(|(k, e)| (k, e.accessible_label().unwrap_or_default().to_string(), e.absolute_position().x, e.size().width, e.size().height))
            .collect()
    }

    const FIXED: [&str; 9] = ["Btn", "ActBtn", "Disclosure", "CountChip", "FilterChip", "StatusPill", "Picker", "Segmented", "RowAction"];

    /// Drawn only inside another control or only while something happens, so not shown by themselves.
    const NOT_SHOWN: [&str; 11] = [
        "NewsDot", "CloseCountdown", "ScrollThumb", "ScrollBar", "DataTable", "ColumnHeader", "Tick", "TipTrigger", "EchoLayer", // parts of others
        "MenuArea", "ActionBtn", // take their words from the worker's registry of actions
        "PaneSplitter", // a line to drag
    ];

    /// Every tool of the table has its drawing, under the name the table gives it, and every logo
    /// file loads.
    #[test]
    fn every_tool_of_the_table_has_its_logo() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
        let control = std::fs::read_to_string(ui.join("common/toollogo.slint")).unwrap();
        let table: serde_json::Value = serde_json::from_str(hv_core::tools::table::TABLE).unwrap();
        for t in table["tools"].as_array().unwrap() {
            let (id, name) = (t["id"].as_str().unwrap(), t["name"].as_str().unwrap());
            assert!(control.contains(&format!("tool == \"{id}\" ? \"{name}\"")), "{id} is not named {name:?} in toollogo.slint");
            assert!(control.contains(&format!("logos/tool-{id}.svg")), "toollogo.slint draws no mark for {id}");
        }
        for f in std::fs::read_dir(ui.join("logos")).unwrap() {
            let f = f.unwrap().path();
            if f.extension().is_some_and(|x| x == "svg") {
                let size = slint::Image::load_from_path(&f).unwrap_or_else(|_| panic!("{} does not load", f.display())).size();
                assert!(size.width > 0 && size.height > 0, "{} has no size", f.display());
            }
        }
    }

    #[test]
    fn every_shared_control_is_in_the_gallery() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
        let page = std::fs::read_to_string(ui.join("gallery.slint")).unwrap();
        let words: std::collections::BTreeSet<&str> = page.split(|c: char| !c.is_alphanumeric()).collect();
        let mut seen = 0;
        for f in std::fs::read_dir(ui.join("common")).unwrap() {
            let f = f.unwrap().path();
            for line in std::fs::read_to_string(&f).unwrap().lines() {
                let Some(name) = line.strip_prefix("export component ").and_then(|l| l.split_whitespace().next()) else { continue };
                seen += 1;
                assert!(words.contains(name) || NOT_SHOWN.contains(&name), "{name} of {} is not in the gallery", f.display());
            }
        }
        assert!(seen > 30, "only {seen} controls were read");
    }

    #[test]
    fn a_control_has_one_height_everywhere() {
        let ui = at(1440.0);
        let all = controls(&ui, &["Btn", "ActBtn", "Disclosure", "Picker", "Segmented", "LineEdit"]);
        assert!(all.len() > 30, "the gallery shows only {} controls: {all:?}", all.len());
        for (kind, label, _, _, h) in &all {
            assert!((h - 32.0).abs() < 0.5, "{kind} {label:?} is {h} px high");
        }
        let small = |k: &str, want: f32| {
            let of = controls(&ui, &[k]);
            assert!(!of.is_empty() && of.iter().all(|c| (c.4 - want).abs() < 0.5), "{k}: {of:?}");
        };
        small("StatusPill", 24.0);
        small("RowAction", 28.0);
        let chips: Vec<i32> = controls(&ui, &["CountChip", "FilterChip"]).iter().map(|c| c.4 as i32).collect();
        assert!(chips.windows(2).all(|w| w[0] == w[1]), "chips of different heights: {chips:?}");
    }

    /// A button, a chip or a picker is as wide as its text in every window: it goes to the next line
    /// and is never squeezed, and nothing sticks out of the window.
    #[test]
    fn a_narrow_window_moves_the_controls_and_squeezes_none() {
        let wide = controls(&at(1440.0), &FIXED);
        for w in [1024.0, 480.0, 375.0] {
            let ui = at(w);
            let now = controls(&ui, &FIXED);
            assert_eq!(now.len(), wide.len(), "at {w} px");
            for ((kind, label, x, width, _), before) in now.iter().zip(&wide) {
                assert_eq!((kind, label), (&before.0, &before.1));
                // The picture-only form a table's button takes is asked for by the table.
                assert!((width - before.3).abs() < 1.0, "{kind} {label:?} is {width} px wide at {w}, {} at 1440", before.3);
                assert!(*x >= 0.0 && x + width <= w + 0.5, "{kind} {label:?} ends at {} in a {w} px window", x + width);
            }
            for (kind, label, x, width, _) in controls(&ui, &["InfoBar", "SettingsCard", "AboutCard", "EmptyNote", "TablePane", "DetailPane", "CheckList", "CodeBlock", "FormField"]) {
                assert!(x >= 0.0 && x + width <= w + 0.5, "{kind} {label:?} ends at {} in a {w} px window", x + width);
                assert!(width > w * 0.8, "{kind} {label:?} is {width} px wide in a {w} px window");
            }
        }
    }
}
