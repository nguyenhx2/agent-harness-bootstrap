//! UI behaviour tests on Slint's headless testing backend: the real window, wired the way the
//! app wires it, with the worker replaced by a channel the test reads. Each test drives the UI
//! the way a user or the worker would and checks what reached hv-core or the screen.

use crate::pages::{self, editors, Ctx};
use crate::worker::{Cmd, Out};
use crate::{AppWindow, ChoiceItem, ConfirmDialogState, Dialogs, EditorState, Pick};
use hv_core::view::editors::{Msg, Open, View};
use hv_core::view::text::unbroken;
use hv_core::view::{Built, Msg as PageMsg};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model};
use std::cell::Cell;
use std::sync::mpsc::{channel, Receiver};

thread_local! {
    static BACKEND: Cell<bool> = const { Cell::new(false) };
}

/// The window, wired as app.rs wires it, and what it sends to the worker. Wiring reads the
/// config (the Skills page does), so the window lives in a sandbox: without one, the test passed
/// only while another test happened to hold a sandbox. Bind the sandbox first so it drops last.
fn window() -> (hv_core::testkit::Sandbox, AppWindow, Receiver<Cmd>) {
    let sb = hv_core::testkit::Sandbox::new();
    if !BACKEND.with(|b| b.replace(true)) {
        i_slint_backend_testing::init_no_event_loop();
    }
    let ui = AppWindow::new().unwrap();
    let (tx, rx) = channel();
    pages::wire(&ui, &Ctx { tx });
    crate::confirm::wire(&ui);
    ui.show().unwrap();
    (sb, ui, rx)
}

fn editors_preset(name: &str) -> View {
    match hv_core::view::preset("editors", name).unwrap().into_iter().next() {
        Some(Built::Editors(v)) => v,
        _ => panic!("no editors preset {name}"),
    }
}

fn apply(ui: &AppWindow, v: View) {
    crate::state::with(|st| editors::apply(ui, st, v));
}

fn editor_msgs(rx: &Receiver<Cmd>) -> Vec<Msg> {
    rx.try_iter()
        .filter_map(|c| match c {
            Cmd::Page(PageMsg::Editors(m)) => Some(m),
            _ => None,
        })
        .collect()
}

fn press(ui: &AppWindow, key: Key) {
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

/// Whether an element with this accessible role and label is in the window now.
fn shown(ui: &AppWindow, role: AccessibleRole, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(ui, label).any(|e| e.accessible_role() == Some(role))
}

#[test]
fn esc_on_an_editor_asks_hv_core_and_a_draft_is_kept_until_it_is_discarded() {
    let (_sb, ui, rx) = window();
    let v = editors_preset("steps");
    assert_eq!(v.open, Open::Steps);
    apply(&ui, v.clone());
    assert_eq!(ui.global::<Dialogs>().get_open(), "steps");
    // The dialog is in the tree (and took the focus as it was created).
    assert!(shown(&ui, AccessibleRole::Groupbox, &ui.global::<EditorState>().get_title()));
    press(&ui, Key::Escape);
    let msgs = editor_msgs(&rx);
    assert!(msgs.iter().any(|m| matches!(m, Msg::Close)), "Esc did not reach hv-core");
    assert_eq!(ui.global::<Dialogs>().get_open(), "steps", "the draft was dropped before hv-core answered");

    // Closing the window over the draft asks too, and the window stays.
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(editor_msgs(&rx).iter().any(|m| matches!(m, Msg::Close)), "the window closed over a draft");
    assert!(ui.window().is_visible());

    // The question: Esc and Enter both keep the draft.
    let mut asking = v.clone();
    asking.asking = true;
    apply(&ui, asking.clone());
    assert!(shown(&ui, AccessibleRole::Groupbox, "Discard changes?"));
    press(&ui, Key::Escape);
    assert!(editor_msgs(&rx).iter().all(|m| matches!(m, Msg::KeepEditing)), "Esc on the question discarded the draft");
    press(&ui, Key::Return);
    let msgs = editor_msgs(&rx);
    assert!(!msgs.is_empty() && msgs.iter().all(|m| matches!(m, Msg::KeepEditing)), "Enter does not keep the draft: {msgs:?}");
    // Kept: the dialog has the keys again.
    apply(&ui, v);
    press(&ui, Key::Escape);
    assert!(editor_msgs(&rx).iter().any(|m| matches!(m, Msg::Close)), "the dialog lost the focus to the question");
    apply(&ui, asking);
    ElementHandle::find_by_accessible_label(&ui, "Discard").next().unwrap().invoke_accessible_default_action();
    assert!(editor_msgs(&rx).iter().any(|m| matches!(m, Msg::Discard)));
    // hv-core left the editor: the dialog goes.
    apply(&ui, View::default());
    assert_eq!(ui.global::<Dialogs>().get_open(), "");
}

fn element(ui: &AppWindow, role: AccessibleRole, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|e| e.accessible_role() == Some(role))
        .unwrap_or_else(|| panic!("no {role:?} {label:?}"))
}

#[test]
fn a_dialog_has_its_own_width_in_every_window() {
    let (_sb, ui, _rx) = window();
    // The seat editor holds the longest rows; the reference editor the next narrower card.
    for (preset, card) in [("roster", 880.0), ("reference", 720.0)] {
        apply(&ui, editors_preset(preset));
        for w in [480.0_f32, 1024.0, 1440.0, 2560.0] {
            ui.window().set_size(slint::LogicalSize::new(w, 900.0));
            ui.window().dispatch_event(WindowEvent::Resized { size: slint::LogicalSize::new(w, 900.0) });
            slint::platform::update_timers_and_animations();
            let title = ui.global::<EditorState>().get_title();
            let size = element(&ui, AccessibleRole::Groupbox, &title).size();
            // Under 640 the dialog takes the whole window.
            let want = if w < 640.0 { w } else { f32::min(card, w - 32.0) };
            assert!((size.width - want).abs() < 1.0, "{preset} in a {w} px window is {} wide, not {want}", size.width);
            assert!(size.height <= 900.0, "{preset} is taller than the window");
        }
    }
}

#[test]
fn a_picker_filters_by_name_and_id_and_esc_closes_only_its_list() {
    let (_sb, ui, rx) = window();
    let p = ui.global::<Pick>();
    let item = |value: &str, label: &str| ChoiceItem { value: value.into(), label: label.into(), detail: value.into(), ..ChoiceItem::default() };
    let list = slint::ModelRc::new(slint::VecModel::from(vec![item("opus", "Claude Opus"), item("glm-5.2", "GLM 5.2"), item("glm-5", "GLM 5")]));
    let hits = |q: &str| p.invoke_match(list.clone(), q.into()).iter().collect::<Vec<i32>>();
    assert_eq!(hits(""), [0, 1, 2]);
    assert_eq!(hits("GLM"), [1, 2]);
    assert_eq!(hits("claude op"), [0]);
    assert_eq!(hits("5.2"), [1]);
    assert!(hits("nothing").is_empty());
    assert_eq!((p.invoke_index(list.clone(), "glm-5".into()), p.invoke_index(list, "x".into())), (2, -1));

    apply(&ui, editors_preset("reference"));
    element(&ui, AccessibleRole::Combobox, "Vendor").invoke_accessible_expand_action();
    assert!(shown(&ui, AccessibleRole::ListItem, "OpenAI"), "the list did not open");
    press(&ui, Key::Escape);
    assert!(!shown(&ui, AccessibleRole::ListItem, "OpenAI"), "Esc left the list open");
    assert!(!editor_msgs(&rx).iter().any(|m| matches!(m, Msg::Close)), "Esc on a list closed the dialog under it");
    // By keyboard: open, one down, take.
    element(&ui, AccessibleRole::Combobox, "Vendor").invoke_accessible_expand_action();
    press(&ui, Key::UpArrow);
    press(&ui, Key::Return);
    let picked: Vec<Msg> = editor_msgs(&rx);
    assert!(matches!(&picked[..], [Msg::ReferenceField { field, .. }] if field == "vendor"), "{picked:?}");
}

#[test]
fn the_plan_table_sorts_folds_and_filters_through_hv_core() {
    let (_sb, ui, rx) = window();
    let presets = <hv_core::view::skills::Page as hv_core::view::PageView>::presets();
    let v = presets.iter().find(|(n, _)| *n == "plan").unwrap().1();
    ui.global::<crate::Nav>().set_page(6);
    crate::state::with(|st| crate::pages::skills::apply(&ui, st, v));
    let sent = |rx: &Receiver<Cmd>| -> Vec<String> {
        rx.try_iter()
            .filter_map(|c| match c {
                Cmd::Page(PageMsg::Skills(hv_core::view::skills::Msg::PlanTable(m))) => Some(format!("{m:?}")),
                _ => None,
            })
            .collect()
    };
    sent(&rx);
    element(&ui, AccessibleRole::Button, "What happens").invoke_accessible_default_action();
    assert_eq!(sent(&rx), ["Sort(1)"]);
    let table = ui.global::<crate::SkillsState>().get_table_lines();
    let group = table.iter().find(|l| l.group).expect("the plan is grouped");
    let label = format!("{}, {} file{}", group.shown, group.count, if group.count == 1 { "" } else { "s" });
    element(&ui, AccessibleRole::ListItem, &label).invoke_accessible_default_action();
    assert_eq!(sent(&rx), [format!("Fold({:?})", group.key.as_str())]);
    let chip = ui.global::<crate::SkillsState>().get_plan_chips().iter().nth(1).unwrap();
    element(&ui, AccessibleRole::Button, &format!("{} {}", chip.label, chip.count)).invoke_accessible_default_action();
    assert_eq!(sent(&rx), ["Filter(\"yours\")"]);
}

#[test]
fn the_toggle_asks_in_the_confirm_dialog_and_closes_only_when_hv_core_is_done() {
    let (_sb, ui, rx) = window();
    let v = editors_preset("toggle-hard");
    let t = v.toggle.clone().unwrap();
    apply(&ui, v.clone());
    let c = ui.global::<ConfirmDialogState>();
    assert_eq!(ui.global::<Dialogs>().get_open(), "confirm");
    assert_eq!(c.get_purpose(), "toggle");
    let items: Vec<String> = c.get_items().iter().map(|f| f.to_string()).collect();
    let want: Vec<String> = t.files.iter().map(|f| unbroken(f)).collect();
    assert!(!want.is_empty());
    assert_eq!(items, want, "the dialog does not list the files the toggle changes");
    assert_eq!(c.get_phrase(), t.phrase.as_str(), "a protected item must ask for the phrase");

    // Confirm: the reason and the typed phrase go to hv-core; the dialog waits for its answer.
    c.set_note("not needed here".into());
    c.set_typed(t.phrase.as_str().into());
    c.invoke_accepted();
    let msgs = editor_msgs(&rx);
    assert!(msgs.iter().any(|m| matches!(m, Msg::ToggleReason(r) if r == "not needed here")));
    assert!(msgs.iter().any(|m| matches!(m, Msg::ToggleConfirm(p) if *p == t.phrase)));
    assert_eq!(ui.global::<Dialogs>().get_open(), "confirm");

    // Refused: the dialog stays, with the reason.
    let mut failed = v.clone();
    failed.toggle.as_mut().unwrap().problem = "refused: the file changed".into();
    apply(&ui, failed);
    assert_eq!(ui.global::<Dialogs>().get_open(), "confirm", "a failed toggle closed the dialog");
    assert_eq!(c.get_problem(), "refused: the file changed");

    // Done: hv-core drops the toggle, and the dialog goes with it.
    let mut done = v.clone();
    done.toggle = None;
    apply(&ui, done);
    assert_eq!(ui.global::<Dialogs>().get_open(), "", "the dialog outlived a finished toggle");
    assert_eq!(c.get_purpose(), "");
}

#[test]
fn a_cancelled_toggle_is_not_reopened_by_a_view_built_before_the_cancel() {
    let (_sb, ui, rx) = window();
    let v = editors_preset("toggle-soft");
    apply(&ui, v.clone());
    assert_eq!(ui.global::<Dialogs>().get_open(), "confirm");
    press(&ui, Key::Escape);
    assert_eq!(ui.global::<Dialogs>().get_open(), "");
    assert!(editor_msgs(&rx).iter().any(|m| matches!(m, Msg::ToggleCancel)));
    // The worker had not seen the cancel yet: its view still holds the toggle.
    apply(&ui, v);
    assert_eq!(ui.global::<Dialogs>().get_open(), "", "a stale view reopened the cancelled toggle");
    // Nor does it write its question back into the closed dialog, where the next one would start.
    let c = ui.global::<ConfirmDialogState>();
    assert_eq!(c.get_purpose(), "");
    assert_eq!(c.get_note_label(), "", "a stale view refilled the closed dialog");
}

#[test]
fn the_plan_entry_follows_has_plan() {
    let (_sb, ui, _rx) = window();
    let opened = |has_plan| Out::Opened { root: "/work/example".into(), name: "example".into(), has_plan };
    crate::app::handle(&ui, opened(true));
    assert!(shown(&ui, AccessibleRole::Tab, "Plan"), "a repository with a plan shows no Plan entry");
    crate::app::handle(&ui, opened(false));
    assert!(!shown(&ui, AccessibleRole::Tab, "Plan"), "a repository without a plan shows a Plan entry");
    // The dev presets open the fixture repository, which has a plan.
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "assess", "normal")));
    assert!(shown(&ui, AccessibleRole::Tab, "Plan"), "a preset hides the Plan entry the fixture has");
}

/// The update dialog's notes in the middle of a gap: each line sits right under the one before.
/// The ScrollView stretched short notes to its own height, and the layout shared the spare room
/// out between the headings and texts.
#[test]
fn the_update_notes_have_no_gaps_at_any_width() {
    let (_sb, ui, _rx) = window();
    for (w, h) in [(1440.0, 900.0), (1024.0, 768.0), (375.0, 760.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, h));
        crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "dialog", "update")));
        let notes = ui.global::<crate::UpdateDialogState>().get_notes();
        let blocks: Vec<_> = notes.iter().flat_map(|n| [n.heading, n.text]).filter(|t| !t.is_empty()).collect();
        assert!(blocks.len() >= 4, "the preset has too few notes to show a gap: {blocks:?}");
        // The About page behind the dialog shows the same notes; the dialog's come last in the tree.
        let at: Vec<_> = blocks
            .iter()
            .map(|t| {
                let e = ElementHandle::find_by_accessible_label(&ui, t).last().unwrap_or_else(|| panic!("{t:?} is not shown at {w}"));
                (e.absolute_position().y, e.size().height)
            })
            .collect();
        for (i, p) in at.windows(2).enumerate() {
            let gap = p[1].0 - (p[0].0 + p[0].1);
            assert!((0.0..=12.5).contains(&gap), "{gap} px between {:?} and {:?} at {w} px", blocks[i], blocks[i + 1]);
        }
        // Nor may a text itself be stretched: one line of 14 px text is under 24 px tall.
        assert!(at[0].1 < 24.0, "the first heading is {} px tall at {w} px", at[0].1);
        ui.global::<Dialogs>().set_open("".into());
    }
}

/// A portable copy that cannot save says so on whatever page is open, and Settings shows the mode
/// and the whole path.
#[test]
fn settings_shows_a_portable_copy_and_every_page_its_problem() {
    let (_sb, ui, _rx) = window();
    let g = ui.global::<crate::SettingsGeneralState>();
    let bar = ui.global::<crate::DataFolder>();
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "settings", "normal")));
    assert_eq!((g.get_portable().as_str(), bar.get_problem().as_str()), ("No", ""));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "settings", "portable")));
    assert_eq!((g.get_portable().as_str(), bar.get_problem().as_str()), ("Yes", ""));
    let path = g.get_data_dir();
    // Shown with hyphens that do not break a line.
    assert!(path.replace('\u{2011}', "-").ends_with("-portable/harness-view-data"), "{path}");
    // Tall enough that the card is not scrolled out of view, where no element is found.
    for w in [1440.0, 1024.0, 375.0] {
        ui.window().set_size(slint::LogicalSize::new(w, 1600.0));
        let e = ElementHandle::find_by_accessible_label(&ui, &path).next().unwrap_or_else(|| panic!("the data folder is not shown in full at {w} px"));
        assert!(e.absolute_position().x + e.size().width <= w, "the data folder runs out of a {w} px window");
    }
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "settings", "unwritable")));
    let said = format!("Nothing can be saved. {}", bar.get_problem());
    for page in [7, 0, 8] {
        ui.global::<crate::Nav>().set_page(page);
        assert!(shown(&ui, AccessibleRole::Text, &said), "page {page} does not say that nothing can be saved");
    }
}

#[test]
fn the_bundled_japanese_catalogue_wraps_between_phrases() {
    let (_sb, ui, _rx) = window();
    slint::select_bundled_translation("ja").unwrap();
    // build.rs bundles the catalogue through hv-core's phrase pass: the nav entry's @tr text
    // is the katakana word held together, exactly as hv-core's `tr` would give it.
    let held = hv_core::view::cjk::join("\u{30cf}\u{30fc}\u{30cd}\u{30b9}");
    assert!(held.contains('\u{2060}'));
    let found = shown(&ui, AccessibleRole::Tab, &held);
    slint::select_bundled_translation("").unwrap();
    assert!(found, "the Harness entry is not {held:?} in the Japanese window");
}

/// The middle of an element, from the top of the window.
fn middle(e: &ElementHandle) -> f32 {
    e.absolute_position().y + e.size().height / 2.0
}

fn labelled(ui: &AppWindow, role: AccessibleRole, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label).find(|e| e.accessible_role() == Some(role)).unwrap_or_else(|| panic!("no {role:?} {label}"))
}

#[test]
fn a_settings_control_is_centred_on_its_card() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "settings", "normal")));
    for name in ["Language", "Theme", "Renderer"] {
        let card = middle(&labelled(&ui, AccessibleRole::Groupbox, name));
        let control = middle(&labelled(&ui, AccessibleRole::Combobox, name));
        assert!((card - control).abs() < 1.0, "{name}: the control is at {control}, its card's middle at {card}");
    }
}

#[test]
fn a_graph_larger_than_its_panel_says_where_it_goes_on() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1024.0, 768.0));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "normal")));
    let g = ui.global::<crate::HarnessState>();
    let hint = |label: &str| shown(&ui, AccessibleRole::Button, label);
    let press = |label: &str| labelled(&ui, AccessibleRole::Button, label).invoke_accessible_default_action();
    let fit = |w: f32, h: f32| {
        g.set_frame(crate::GraphFrame { w, h, ..Default::default() });
        g.set_fit_key(g.get_fit_key().wrapping_add(1));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    };
    fit(300.0, 200.0);
    for label in ["More below", "Back to the top", "More to the right", "Back to the left"] {
        assert!(!hint(label), "a graph that fits says {label}");
    }
    fit(3000.0, 1100.0);
    assert_eq!((g.get_pan_x(), g.get_pan_y()), (0.0, 0.0), "it does not open at its top left corner");
    assert!(hint("More below") && hint("More to the right") && !hint("Back to the top") && !hint("Back to the left"));
    // Page to each end: the hint goes, the way back comes.
    for _ in 0..5 {
        if hint("More below") {
            press("More below");
        }
    }
    assert!(!hint("More below") && hint("Back to the top"), "the bottom cannot be reached");
    for _ in 0..5 {
        if hint("Back to the top") {
            press("Back to the top");
        }
    }
    assert_eq!(g.get_pan_y(), 0.0);
}

/// Relative luminance and contrast (WCAG 2), with `c` drawn over `ground`.
fn over(c: slint::Color, ground: slint::Color) -> [f32; 3] {
    let (c, g) = (c.to_argb_f32(), ground.to_argb_f32());
    [c.red * c.alpha + g.red * (1.0 - c.alpha), c.green * c.alpha + g.green * (1.0 - c.alpha), c.blue * c.alpha + g.blue * (1.0 - c.alpha)]
}

/// Every kind colour of the graph against the label drawn on it, and the severity dots against the
/// card, read from the token file itself so a new kind cannot be forgotten.
#[test]
fn labels_can_be_read_on_every_colour_of_the_graph() {
    let theme = include_str!("../ui/common/theme.slint");
    let rgb = |h: &str| -> [f32; 3] {
        let v = u32::from_str_radix(h, 16).unwrap();
        [(v >> 16) & 255, (v >> 8) & 255, v & 255].map(|c| c as f32 / 255.0)
    };
    // `out property <color> NAME: dark ? #rrggbb : #rrggbb;`, as [dark, light].
    let pair = |line: &str| -> Option<(String, [[f32; 3]; 2])> {
        let (name, value) = line.trim().strip_prefix("out property <color> ")?.split_once(": dark ? #")?;
        let (dark, light) = value.split_once(" : #")?;
        Some((name.to_string(), [rgb(dark.get(..6)?), rgb(light.get(..6)?)]))
    };
    let all: Vec<_> = theme.lines().filter_map(pair).collect();
    let get = |n: &str| all.iter().find(|(k, _)| k == n).unwrap_or_else(|| panic!("no colour {n}")).1;
    let on = get("on-kind");
    let kinds: Vec<_> = all.iter().filter(|(n, _)| n.starts_with("kind-")).collect();
    assert!(kinds.len() >= 17, "only {} kind colours were read", kinds.len());
    for (name, fill) in kinds {
        for (i, mode) in ["dark", "light"].iter().enumerate() {
            let r = contrast(fill[i], on[i]);
            assert!(r >= 4.5, "{name} in {mode}: its label has a contrast of {r:.2}");
        }
    }
    let card = [rgb("2b2b2b"), rgb("ffffff")];
    for (name, dot) in all.iter().filter(|(n, _)| n.starts_with("severity-")) {
        for (i, mode) in ["dark", "light"].iter().enumerate() {
            let r = contrast(dot[i], card[i]);
            assert!(r >= 3.0, "{name} in {mode}: {r:.2} on a card");
        }
    }
}

/// The renderer keeps every glyph at every size it has drawn. Any zoom, reached by any steps, must
/// give text one of a few whole sizes, and never one larger than its share of the box.
#[test]
fn any_zoom_draws_text_in_a_few_whole_sizes() {
    let (_sb, ui, _rx) = window();
    let look = ui.global::<crate::GraphLook>();
    let mut sizes = std::collections::BTreeSet::new();
    let mut asked = 0;
    for start in 0..40 {
        let mut zoom = 0.15 + start as f32 * 0.0037;
        while zoom <= 3.0 {
            for base in [9.5, 10.2, 11.0, 12.0] {
                let px = look.invoke_whole_px(base, zoom);
                assert!(px >= 1.0 && (px <= base * zoom + 0.02 || px == 1.0), "{base} at {zoom}: {px}");
                sizes.insert((px * 100.0) as i32);
                asked += 1;
            }
            zoom *= 1.1;
        }
    }
    assert!(asked > 4000 && sizes.len() <= 36, "{} sizes for {asked} texts", sizes.len());
    // The fitted zoom draws a label at 11 px, not at 10 for a rounding error.
    assert_eq!(look.invoke_whole_px(12.0, 11.0 / 12.0), 11.0);
}

/// A node outside the trace is a ghost: its name still has the contrast of any text.
#[test]
fn a_ghost_node_can_still_be_read() {
    let (_sb, ui, _rx) = window();
    for theme in ["dark", "light"] {
        ui.set_theme(theme.into());
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        let t = ui.global::<crate::Theme>();
        let ground = t.get_graph_ground();
        let kinds = hv_core::view::harness::LEGEND_ORDER.iter().map(|k| (*k, t.invoke_kind_color((*k).into())));
        for (kind, colour) in kinds.chain([("disabled", t.get_kind_disabled()), ("other", t.get_kind_other())]) {
            let (fill, border) = (over(t.invoke_ghost_fill(colour), ground), over(t.invoke_ghost_border(colour), ground));
            let r = contrast(over(t.get_muted_text(), ground), fill);
            assert!(r >= 4.5, "{theme} {kind}: the name on a ghost has a contrast of {r:.2}");
            assert!(contrast(border, over(ground, ground)) > contrast(fill, over(ground, ground)), "{theme} {kind}: the border does not show");
        }
    }
}

/// Every kind of the legend has an icon of its own, and each file is there and says where it is from.
/// The renderer draws a rounded box that clips, and anything with an `opacity`, on a picture of its
/// own first. On the graph that picture has another size at every zoom step, so none may be there.
#[test]
fn nothing_on_the_graph_is_drawn_on_a_picture_of_its_own() {
    let files = [
        ("canvas", include_str!("../ui/graph/canvas.slint")),
        ("node", include_str!("../ui/graph/node.slint")),
        ("heading", include_str!("../ui/graph/heading.slint")),
    ];
    let mut boxes = 0;
    for (name, text) in files {
        // One entry per open brace: does this element clip, is it round?
        let mut open = vec![(false, false)];
        for (n, line) in text.lines().enumerate().map(|(n, l)| (n + 1, l.trim())).filter(|(_, l)| !l.starts_with("//")) {
            assert!(!line.starts_with("opacity:"), "{name}:{n}: an opacity");
            let top = open.last_mut().unwrap();
            top.0 |= line.starts_with("clip: true");
            top.1 |= line.starts_with("border-radius:");
            assert!(*top != (true, true), "{name}:{n}: a rounded box that clips");
            boxes += usize::from(line.starts_with("clip: true"));
            for c in line.chars() {
                match c {
                    '{' => open.push((false, false)),
                    '}' => drop(open.pop()),
                    _ => {}
                }
            }
        }
        assert_eq!(open.len(), 1, "{name}: the braces do not match");
    }
    assert!(boxes >= 3, "the clipping boxes are not found: {boxes}");
}

#[test]
fn every_kind_has_an_icon_with_a_known_source() {
    let theme = include_str!("../ui/common/theme.slint");
    let sources = include_str!("../ui/icons/SOURCES.md");
    let body = theme.split_once("function kind-icon(").unwrap().1.split_once("\n    }").unwrap().0;
    let mut seen = std::collections::BTreeSet::new();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/icons");
    for kind in hv_core::view::harness::LEGEND_ORDER {
        let line = body.lines().find(|l| l.contains(&format!("\"{kind}\""))).unwrap_or_else(|| panic!("{kind} has no icon"));
        let file = line.split_once("../icons/").unwrap().1.split_once('"').unwrap().0;
        assert!(seen.insert(file), "{file} stands for two kinds");
        // The graph draws the same icon as a line.
        let outline = crate::pages::harness::kind_outline(kind);
        let svg = std::fs::read_to_string(folder.join(file)).unwrap();
        assert!(outline.len() > 20 && svg.contains(&format!(" d=\"{outline}\"")), "{kind}: the graph draws another icon than {file}");
    }
    for file in body.match_indices("../icons/").map(|(i, m)| body[i + m.len()..].split_once('"').unwrap().0) {
        assert!(folder.join(file).is_file(), "{file} is not in ui/icons");
        assert!(sources.contains(&format!("| {file} |")), "{file} has no row in SOURCES.md");
    }
}

fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let lum = |c: [f32; 3]| {
        let l = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
        0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
    };
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn message_bars_and_scroll_thumbs_can_be_read_in_both_themes() {
    let (_sb, ui, _rx) = window();
    let rgb = slint::Color::from_rgb_u8;
    for (theme, ground, text) in [("dark", rgb(0x1c, 0x1c, 0x1c), rgb(255, 255, 255)), ("light", rgb(0xfa, 0xfa, 0xfa), rgb(0x1a, 0x1a, 0x1a))] {
        ui.set_theme(theme.into());
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        let t = ui.global::<crate::Theme>();
        assert_eq!(t.get_dark(), theme == "dark", "the theme did not change");
        for (name, bg, icon) in [
            ("success", t.get_info_success_bg(), t.get_success()),
            ("caution", t.get_info_caution_bg(), t.get_caution()),
            ("critical", t.get_info_critical_bg(), t.get_critical()),
        ] {
            let bar = over(bg, ground);
            assert!(contrast(over(text, ground), bar) >= 7.0, "{theme} {name}: text on the bar");
            assert!(contrast(over(icon, ground), bar) >= 4.5, "{theme} {name}: icon on the bar {}", contrast(over(icon, ground), bar));
        }
        let [r, g, b] = over(t.get_info_success_bg(), ground);
        assert!(g > r * 1.05 && g > b * 1.05 && (r - b).abs() < 0.06, "{theme}: the success bar is not green: {r} {g} {b}");
        if theme == "dark" {
            assert!(contrast(over(t.get_scroll_thumb(), ground), over(ground, ground)) >= 3.0, "the dark scroll thumb");
        }
    }
}

fn harness_msgs(rx: &Receiver<Cmd>) -> Vec<hv_core::view::harness::Msg> {
    rx.try_iter()
        .filter_map(|c| match c {
            Cmd::Page(PageMsg::Harness(m)) => Some(m),
            _ => None,
        })
        .collect()
}

/// The toolbar's buttons say what they do and do it, and none covers the part of the panel that
/// nodes are drawn in, at every window size.
#[test]
fn the_graph_toolbar_works_and_leaves_the_graph_free() {
    use hv_core::view::harness::Msg;
    let (_sb, ui, rx) = window();
    for (w, h) in [(1440.0, 900.0), (1024.0, 768.0), (375.0, 720.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, h));
        crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "normal")));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        let bar = labelled(&ui, AccessibleRole::Groupbox, "Graph tools");
        let (x, y) = (bar.absolute_position().x, bar.absolute_position().y);
        assert!(x >= 0.0 && x + bar.size().width <= w, "{w}: the toolbar runs from {x} to {}", x + bar.size().width);
        // A tall graph, paged to its end: the lowest node ends above the toolbar.
        let g = ui.global::<crate::HarnessState>();
        g.set_frame(crate::GraphFrame { w: 900.0, h: 1500.0, ..Default::default() });
        g.set_fit_key(g.get_fit_key().wrapping_add(1));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        for _ in 0..9 {
            if shown(&ui, AccessibleRole::Button, "More below") {
                labelled(&ui, AccessibleRole::Button, "More below").invoke_accessible_default_action();
            }
        }
        assert!(!shown(&ui, AccessibleRole::Button, "More below") && g.get_pan_y() < 0.0, "{w}: the end was not reached");
        let top = ElementHandle::find_by_element_type_name(&ui, "GraphCanvas").next().expect("the canvas").absolute_position().y;
        let top = top + if g.get_columns().row_count() > 0 { 28.0 } else { 0.0 };
        let end = top + g.get_pan_y() + 1500.0 * g.get_zoom();
        assert!(end <= y, "{w}: the graph ends at {end}, under the toolbar at {y}");
    }
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "normal")));
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    let g = ui.global::<crate::HarnessState>();
    let act = |label: &str| {
        ElementHandle::find_by_accessible_label(&ui, label).next().unwrap_or_else(|| panic!("no {label}")).invoke_accessible_default_action();
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    };
    // From a fitted view: the panel above was paged and resized.
    act("Fit the graph to the panel, with labels you can read (0)");
    let zoom = g.get_zoom();
    act("Zoom in (+)");
    assert!(g.get_zoom() > zoom);
    act(&format!("Zoom {}%. Click for 100%", (g.get_zoom() * 100.0).round()));
    assert!((g.get_zoom() - 1.0).abs() < 0.001);
    act("Fit the graph to the panel, with labels you can read (0)");
    assert_eq!(g.get_zoom(), zoom);
    harness_msgs(&rx);
    act("Arrange again: put every dragged node back where the arrangement places it");
    act("Collapse all: fold each type into one card with a count");
    let sent = harness_msgs(&rx);
    assert!(matches!(sent[..], [Msg::Arrange, Msg::FoldAll(true)]), "{} messages", sent.len());
    // Nothing is folded, so there is nothing to expand: the button is off and sends nothing.
    let expand = labelled(&ui, AccessibleRole::Button, "Expand all: show every node of every type");
    assert_eq!(expand.accessible_enabled(), Some(false));
    expand.invoke_accessible_default_action();
    assert!(harness_msgs(&rx).is_empty());
    // The menus, by keyboard: down to the second choice, Enter.
    for (button, want) in [("Arrangement: Organized. Click to choose how the nodes are placed", "hierarchical"), ("Lines: Curved. Click to choose how the links are drawn", "elbow")] {
        act(button);
        for key in [Key::DownArrow, Key::DownArrow, Key::Return] {
            press(&ui, key);
        }
        match &harness_msgs(&rx)[..] {
            [Msg::SetArrangement(a)] | [Msg::SetLines(a)] => assert_eq!(a, want),
            other => panic!("{button}: {} messages", other.len()),
        }
    }
}

/// The tree by keyboard: Right opens a folder or goes into it, Left closes it or goes to the one above,
/// Up, Down, Home and End move, Enter and Space open a folder and choose a node.
#[test]
fn the_file_tree_works_from_the_keyboard() {
    use hv_core::view::harness::Msg;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "tree")));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    let sent = || -> Vec<String> {
        let say = |m| match m {
            Msg::OpenGroup(k, on) => Some(format!("{}{k}", if on { "+" } else { "-" })),
            Msg::Select(id) => Some(id),
            _ => None,
        };
        harness_msgs(&rx).into_iter().filter_map(say).collect()
    };
    let go = |keys: &[Key]| {
        keys.iter().for_each(|k| press(&ui, *k));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        sent()
    };
    // The selected node is in view although the list opened at its top. The list makes its rows in one
    // turn and knows its height in the next.
    (0..3).for_each(|_| i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20)));
    let lines = || -> Vec<String> { ElementHandle::find_by_element_type_name(&ui, "FileLine").filter_map(|e| e.accessible_label()).map(String::from).collect() };
    assert!(shown(&ui, AccessibleRole::ListItem, &unbroken("load-testing/SKILL.md, skill")), "{:?}", lines());
    sent();
    assert_eq!(go(&[Key::Home]), Vec::<String>::new(), "keys do nothing before the list has the focus");
    // It stays in view, whole, when the list gets lower: nothing but the height changed.
    let bottom = |e: ElementHandle| e.absolute_position().y + e.size().height;
    for h in [900.0, 560.0, 900.0] {
        ui.window().set_size(slint::LogicalSize::new(1440.0, h));
        (0..3).for_each(|_| i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20)));
        let row = bottom(labelled(&ui, AccessibleRole::ListItem, &unbroken("load-testing/SKILL.md, skill")));
        let tree = bottom(ElementHandle::find_by_element_type_name(&ui, "FileTree").next().unwrap());
        assert!(row <= tree + 0.5, "{h}: the selected row ends at {row}, the list at {tree}");
    }
    labelled(&ui, AccessibleRole::ListItem, &unbroken("load-testing/SKILL.md, skill")).invoke_accessible_default_action();
    assert_eq!(sent(), ["skill:load-testing"]);
    // The window behaves as if the worker had not answered: a folder stays as it was.
    assert_eq!(go(&[Key::Home, Key::Return]), ["-.claude/"]);
    assert_eq!(go(&[Key::RightArrow, Key::Space]), ["-.claude/agents/"], "Right goes into an open folder");
    assert_eq!(go(&[Key::DownArrow, Key::Return]), ["agent:accessibility-dev"]);
    assert_eq!(go(&[Key::LeftArrow]), Vec::<String>::new(), "Left on a file only goes to its folder");
    assert_eq!(go(&[Key::LeftArrow]), ["-.claude/agents/"], "Left closes an open folder");
    assert_eq!(go(&[Key::DownArrow, Key::UpArrow, Key::Return]), ["-.claude/agents/"]);
    assert_eq!(go(&[Key::End, Key::Return]), ["gate:Merge request"]);
    // Closed in the worker's answer: Right opens it.
    let list = ui.global::<crate::HarnessState>().get_list();
    let mut first = list.row_data(0).unwrap();
    first.expanded = false;
    list.set_row_data(0, first);
    assert_eq!(go(&[Key::Home, Key::RightArrow]), ["+.claude/"]);
}

/// Every column has its heading in the window: named where there is room, never one over another, and
/// a click or the keyboard folds the column.
#[test]
fn a_heading_names_its_column_and_folds_it() {
    use hv_core::view::harness::Msg;
    let (_sb, ui, rx) = window();
    let heads = |ui: &AppWindow| -> Vec<ElementHandle> { ElementHandle::find_by_element_type_name(ui, "ColumnHeading").collect() };
    for (w, h) in [(1440.0, 900.0), (1024.0, 768.0), (480.0, 720.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, h));
        crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "quiet")));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        let mut at: Vec<(f32, f32)> = heads(&ui).iter().map(|e| (e.absolute_position().x, e.size().width)).collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Those of the columns in the window: nearly all, or two where it is narrow.
        assert!(at.len() >= if w >= 1440.0 { 6 } else { 2 }, "{w}: {at:?}");
        assert!(at.windows(2).all(|p| p[0].0 + p[0].1 <= p[1].0 + 0.5), "{w}: headings overlap: {at:?}");
        assert!(at.iter().all(|p| p.1 >= 34.0), "{w}: {at:?}");
    }
    // Zoomed out, a column is narrower than its name: the name goes, and nothing runs into the next.
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "quiet")));
    let spans = |zoom: f32| {
        ui.global::<crate::HarnessState>().set_zoom(zoom);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        let mut at: Vec<(f32, f32)> = heads(&ui).iter().map(|e| (e.absolute_position().x, e.size().width)).collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        at
    };
    let (named, at, farthest) = (spans(1.0), spans(0.3), spans(0.15));
    assert!(at.iter().map(|p| p.1).sum::<f32>() < named.iter().map(|p| p.1).sum::<f32>() - 100.0, "no name went: {named:?} {at:?}");
    for at in [at, farthest] {
        assert!(at.len() == 7 && at.windows(2).all(|p| p[0].0 + p[0].1 <= p[1].0 + 0.5), "headings overlap when zoomed out: {at:?}");
    }
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "quiet")));
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    let folds = || harness_msgs(&rx).into_iter().filter_map(|m| if let Msg::FoldColumn(c, on) = m { Some((c, on)) } else { None }).collect::<Vec<_>>();
    folds();
    labelled(&ui, AccessibleRole::Button, "Rules: 23").invoke_accessible_default_action();
    assert_eq!(folds(), [(2, true)]);
    // By keyboard: from the graph, Tab comes to a heading, and Space folds its column.
    let canvas = ElementHandle::find_by_element_type_name(&ui, "GraphCanvas").next().unwrap().absolute_position();
    let position = slint::LogicalPosition::new(canvas.x + 3.0, canvas.y + 200.0);
    let button = slint::platform::PointerEventButton::Left;
    let found = (1..40).any(|n| {
        ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
        (0..n).for_each(|_| press(&ui, Key::Tab));
        press(&ui, Key::Space);
        !folds().is_empty()
    });
    assert!(found, "no heading is reached by Tab");
}

/// With the software renderer the many lines wait while the graph moves, and then come back.
#[test]
fn many_lines_wait_while_the_graph_moves_and_come_back() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "normal")));
    let step = |ms| i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
    step(300);
    let g = ui.global::<crate::HarnessState>();
    let move_it = || g.set_pan_x(g.get_pan_x() + 5.0);
    move_it();
    step(20);
    assert!(!g.get_moving(), "the GPU draws them all the time");
    g.set_still_lines(true);
    for _ in 0..2 {
        move_it();
        step(20);
        assert!(g.get_moving(), "the lines are drawn at every step");
        step(400);
        assert!(!g.get_moving(), "the lines did not come back");
    }
}

/// The state of a running node stands beside it: not under the headings, not on the node above.
#[test]
fn the_state_of_a_node_is_said_beside_it() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "live")));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    for (state, node) in [("waiting", "code-reviewer"), ("running", "orchestrator"), ("blocked", "protect-secrets")] {
        let word = labelled(&ui, AccessibleRole::Text, state);
        let node = ElementHandle::find_by_element_type_name(&ui, "GraphNode").find(|e| e.accessible_label().is_some_and(|l| l.starts_with(&unbroken(node)))).unwrap();
        assert!((middle(&word) - middle(&node)).abs() < 1.5, "{state} is not on the line of its node");
        assert!(word.absolute_position().x + word.size().width <= node.absolute_position().x, "{state} lies on its node");
    }
}

/// A quiet graph says so in words, and one click on either button brings every line.
#[test]
fn a_quiet_graph_says_how_to_see_its_lines() {
    use hv_core::view::harness::Msg;
    let (_sb, ui, rx) = window();
    let lines = || harness_msgs(&rx).into_iter().filter_map(|m| if let Msg::AllLines(on) = m { Some(on) } else { None }).collect::<Vec<_>>();
    for (w, h) in [(1440.0, 900.0), (1024.0, 768.0), (480.0, 720.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, h));
        crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "quiet")));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        lines();
        labelled(&ui, AccessibleRole::Button, "Show all").invoke_accessible_default_action();
        labelled(&ui, AccessibleRole::Button, "Show all lines at once").invoke_accessible_default_action();
        assert_eq!(lines(), [true, true], "{w}");
        let hint = "511 links, shown when you point at a node";
        assert!(w < 1440.0 || shown(&ui, AccessibleRole::Text, hint), "{w}: the sentence is missing");
    }
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "normal")));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    lines();
    assert!(!shown(&ui, AccessibleRole::Button, "Show all"), "a small graph shows its lines");
    labelled(&ui, AccessibleRole::Button, "All lines are shown. Click to show only those of the node you point at").invoke_accessible_default_action();
    assert_eq!(lines(), [false]);
}

/// The Key opens beside the graph with every row, no text runs out of it, and it closes.
#[test]
fn the_key_shows_every_row_in_full() {
    let (_sb, ui, _rx) = window();
    let rows = hv_core::view::key::groups();
    // Tall enough for every row: one that is scrolled out of sight is not in the tree.
    for (w, h) in [(1440.0, 3600.0), (375.0, 6000.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, h));
        crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "normal")));
        labelled(&ui, AccessibleRole::Button, "Key: what the colours, badges and lines mean").invoke_accessible_default_action();
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        let panel = labelled(&ui, AccessibleRole::Groupbox, "Key");
        let right = panel.absolute_position().x + panel.size().width;
        assert!(panel.absolute_position().x >= 0.0 && right <= w, "{w}: the Key ends at {right}");
        for r in rows.iter().flat_map(|g| &g.rows) {
            let label = if r.label.is_empty() { unbroken(&r.text) } else { format!("{}: {}", unbroken(&r.label), unbroken(&r.text)) };
            let e = ElementHandle::find_by_accessible_label(&ui, &label).next().unwrap_or_else(|| panic!("{w}: no row {label}"));
            assert!(e.absolute_position().x + e.size().width <= right, "{w}: cut off: {label}");
            assert!(e.size().width > 60.0, "{w}: no room for {label}");
        }
        // A sample node carries the icon the graph draws, as path commands.
        let samples: Vec<_> = ui.global::<crate::HarnessState>().get_key_rows().iter().filter(|r| r.sample == "node").collect();
        assert!(samples.len() > 10 && samples.iter().all(|r| r.icon.to_lowercase().starts_with('m') && r.icon.len() > 20), "{samples:?}");
        labelled(&ui, AccessibleRole::Button, "Close the Key").invoke_accessible_default_action();
        assert!(!shown(&ui, AccessibleRole::Groupbox, "Key"));
    }
}
