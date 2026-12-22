//! UI behaviour tests on Slint's headless testing backend: the real window, wired the way the
//! app wires it, with the worker replaced by a channel the test reads. Each test drives the UI
//! the way a user or the worker would and checks what reached hv-core or the screen.

use crate::pages::{self, editors, Ctx};
use crate::worker::{Activated, Cmd, Mail, Out};
use crate::{AppWindow, ChoiceItem, ConfirmDialogState, Dialogs, EditorState, Pick};
use hv_core::view::editors::{Msg, Open, View};
use hv_core::view::text::unbroken;
use hv_core::view::tabs::{Tab, TabId};
use hv_core::view::{Built, Canvas, HarnessLook, Msg as PageMsg, PageId, Placeholder};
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
fn window() -> (hv_core::testkit::Sandbox, AppWindow, Receiver<Mail>) {
    let sb = hv_core::testkit::Sandbox::new();
    if !BACKEND.with(|b| b.replace(true)) {
        i_slint_backend_testing::init_no_event_loop();
    }
    let ui = AppWindow::new().unwrap();
    let (tx, rx) = channel();
    pages::wire(&ui, &Ctx { tx });
    crate::confirm::wire(&ui);
    crate::toasts::wire(&ui);
    ui.show().unwrap();
    (sb, ui, rx)
}

fn tab(id: u64, name: &str) -> Tab {
    Tab {
        id: TabId(id),
        name: name.into(),
        path: format!("/work/{name}"),
        ..Tab::default()
    }
}

/// Show a tab the way the worker does, on the Harness page with the fixture's graph.
fn activate(ui: &AppWindow, id: u64, harness: HarnessLook, fit_key: u64) {
    let mut views: Vec<Built> = PageId::ALL.into_iter().filter(|p| p.of_folder()).flat_map(|p| hv_core::view::placeholder(p, Placeholder::Loading)).collect();
    for mut v in hv_core::view::preset("harness", "normal").unwrap() {
        if let Built::Harness(h) = &mut v {
            h.fit_key = fit_key;
            h.selected = String::new();
        }
        views.push(v);
    }
    thread_local!(static BUILT: Cell<u64> = const { Cell::new(1000) });
    BUILT.set(BUILT.get() + 1);
    let a = Activated {
        tab: Some(TabId(id)),
        page: PageId::Harness,
        generation: BUILT.get(),
        views,
        harness,
        maps: Canvas::default(),
        selected: String::new(),
        node: String::new(),
    };
    crate::app::handle(ui, Out::Activated(Box::new(a)));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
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

fn editor_msgs(rx: &Receiver<Mail>) -> Vec<Msg> {
    rx.try_iter()
        .filter_map(|m| match m.cmd {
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
    let sent = |rx: &Receiver<Mail>| -> Vec<String> {
        rx.try_iter()
            .filter_map(|m| match m.cmd {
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
    let opened = |has_plan| Out::Tabs { tabs: vec![Tab { has_plan, ..tab(1, "example") }], active: Some(TabId(1)) };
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
    // hv-ui's build.rs bundles the catalogue through hv-core's phrase pass: the nav entry's @tr text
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

fn harness_msgs(rx: &Receiver<Mail>) -> Vec<hv_core::view::harness::Msg> {
    rx.try_iter()
        .filter_map(|m| match m.cmd {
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
        labelled(&ui, AccessibleRole::Button, "Close the Key").invoke_accessible_default_action();
        assert!(!shown(&ui, AccessibleRole::Groupbox, "Key"));
    }
}

#[test]
fn each_folder_gets_its_own_zoom_pan_and_pane_back() {
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    activate(&ui, 1, HarnessLook::default(), 11);
    let g = ui.global::<crate::HarnessState>();
    let fitted = g.get_zoom();
    // The user zooms, moves and widens the pane in the first folder, then leaves it.
    labelled(&ui, AccessibleRole::Button, "Zoom in (+)").invoke_accessible_default_action();
    g.set_pan_x(-33.0);
    g.set_pane_w(500.0);
    let zoom = g.get_zoom();
    assert!(zoom > fitted);
    ui.global::<crate::TabsState>().invoke_activate("2".into());
    let sent: Vec<Mail> = rx.try_iter().collect();
    let look = sent.iter().find_map(|m| match &m.cmd {
        Cmd::Look { harness, .. } => Some((m.tab, *harness)),
        _ => None,
    });
    let (of, look) = look.expect("how the folder looks was not kept");
    assert_eq!(of, Some(TabId(1)));
    assert_eq!((look.canvas.zoom, look.canvas.pan_x, look.pane_w, look.canvas.touched), (zoom, -33.0, 500.0, true));
    assert!(matches!(sent.last().unwrap().cmd, Cmd::Activate(TabId(2))));

    // The second folder's graph is fitted: it takes nothing over from the first.
    activate(&ui, 2, HarnessLook::default(), 22);
    assert_eq!((g.get_zoom(), g.get_pane_w(), g.get_touched()), (fitted, 380.0, false));
    // Back: as it was. A picture that changed meanwhile is fitted instead.
    activate(&ui, 1, look, 11);
    assert_eq!((g.get_zoom(), g.get_pan_x(), g.get_pane_w()), (zoom, -33.0, 500.0));
    activate(&ui, 2, HarnessLook::default(), 22);
    activate(&ui, 1, look, 12);
    assert_eq!((g.get_zoom(), g.get_touched()), (fitted, false));
}

#[test]
fn what_the_window_sends_and_shows_belongs_to_the_tab_on_screen() {
    let (_sb, ui, rx) = window();
    activate(&ui, 1, HarnessLook::default(), 11);
    rx.try_iter().count();
    // Asked for, not yet there: a click still means the folder that is on screen.
    ui.global::<crate::TabsState>().invoke_activate("2".into());
    ui.global::<crate::HarnessState>().invoke_select("agent:x".into());
    let of: Vec<_> = rx.try_iter().filter(|m| matches!(m.cmd, Cmd::Page(PageMsg::Harness(_)))).map(|m| m.tab).collect();
    assert_eq!(of, [Some(TabId(1))]);
    activate(&ui, 2, HarnessLook::default(), 22);
    rx.try_iter().count();
    ui.global::<crate::HarnessState>().invoke_select("agent:x".into());
    assert!(rx.try_iter().all(|m| m.tab == Some(TabId(2))));
    // A view of the first folder that was still on its way is not shown.
    let key = ui.global::<crate::HarnessState>().get_fit_key();
    let mut late = hv_core::view::preset("harness", "normal").unwrap();
    if let Some(Built::Harness(h)) = late.first_mut() {
        h.fit_key = 77;
    }
    crate::app::handle(&ui, Out::Built { tab: Some(TabId(1)), generation: 9999, views: late });
    assert_eq!(ui.global::<crate::HarnessState>().get_fit_key(), key, "a late view of another folder was shown");
}

#[test]
fn the_folder_stays_under_an_open_dialog_and_closing_a_running_one_asks() {
    let (_sb, ui, rx) = window();
    activate(&ui, 1, HarnessLook::default(), 11);
    let running = Tab { running: true, ..tab(1, "example") };
    crate::app::handle(&ui, Out::Tabs { tabs: vec![running, tab(2, "other")], active: Some(TabId(1)) });
    assert!(shown(&ui, AccessibleRole::Button, "example (running)"), "the strip does not name its tabs");
    rx.try_iter().count();
    ui.global::<Dialogs>().set_open("steps".into());
    ui.global::<crate::TabsState>().invoke_activate("2".into());
    assert_eq!(rx.try_iter().count(), 0, "the folder changed under an open editor");
    assert_ne!(ui.global::<crate::TabsState>().get_notice(), "");
    ui.global::<Dialogs>().set_open("".into());

    let ask = || Out::AskClose { tab: TabId(1), name: "example".into(), running: Some("Harness graph".into()), draft: false };
    crate::app::handle(&ui, ask());
    let c = ui.global::<ConfirmDialogState>();
    assert!(c.get_message().contains("Harness graph"));
    c.invoke_cancelled();
    assert_eq!((ui.global::<Dialogs>().get_open().as_str(), rx.try_iter().count()), ("", 0));
    crate::app::handle(&ui, ask());
    c.invoke_accepted();
    assert_eq!(ui.global::<Dialogs>().get_open(), "");
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Close { tab: TabId(1), sure: true })));
}

/// The plan dialog runs the plan it shows, in the folder it was made in.
#[test]
fn a_folder_change_closes_the_plan_of_the_folder_before() {
    let (_sb, ui, _rx) = window();
    activate(&ui, 1, HarnessLook::default(), 11);
    ui.global::<Dialogs>().set_open("op-plan".into());
    activate(&ui, 2, HarnessLook::default(), 22);
    assert_eq!(ui.global::<Dialogs>().get_open(), "");
}

#[test]
fn the_window_stays_open_over_a_draft_in_any_folder() {
    let (_sb, ui, rx) = window();
    activate(&ui, 1, HarnessLook::default(), 11);
    let strip = |one: bool, two: bool| Out::Tabs {
        tabs: vec![Tab { draft: one, ..tab(1, "example") }, Tab { draft: two, ..tab(2, "other") }],
        active: Some(TabId(1)),
    };
    let close = |m: &Mail| matches!(m.cmd, Cmd::Page(PageMsg::Editors(Msg::Close)));
    // In the background: that folder comes on screen, and its editor is asked to close.
    crate::app::handle(&ui, strip(false, true));
    assert!(shown(&ui, AccessibleRole::Button, "other (not saved)"));
    rx.try_iter().count();
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(ui.window().is_visible(), "the window closed over a draft in the background");
    let sent: Vec<Mail> = rx.try_iter().collect();
    let show = sent.iter().position(|m| matches!(m.cmd, Cmd::Activate(TabId(2)))).expect("the folder with the draft is shown");
    assert!(sent[show + 1..].iter().any(|m| m.tab == Some(TabId(2)) && close(m)), "its editor is not asked");
    assert!(ui.global::<crate::TabsState>().get_notice().contains("other"));
    // In the folder on screen, also when only hv-core knows of it (a seat behind another editor).
    crate::app::handle(&ui, strip(true, true));
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(ui.window().is_visible());
    let sent: Vec<Mail> = rx.try_iter().collect();
    assert!(sent.len() == 1 && sent[0].tab == Some(TabId(1)) && close(&sent[0]));
    // Nothing unsaved anywhere: it closes.
    crate::app::handle(&ui, strip(false, false));
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(!ui.window().is_visible());
    assert_eq!(rx.try_iter().count(), 0);
}

#[test]
fn several_copies_are_ticked_reviewed_and_confirmed_together() {
    use crate::jobs::skills::Job;
    use hv_core::view::skills::Msg as Skills;
    let (_sb, ui, rx) = window();
    let jobs = pages::skills::jobs_asked_for();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 2400.0));
    let show = |state: &str| crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "skills", state)));
    // Without what the job started by the window found by itself, which comes whenever it is done.
    let asked = || {
        let sent = rx.try_iter().filter_map(|m| if let Cmd::Page(PageMsg::Skills(m)) = m.cmd { Some(m) } else { None });
        sent.filter(|m| !matches!(m, Skills::Detected(_) | Skills::Busy(_))).collect::<Vec<_>>()
    };
    show("selected");
    asked();
    // The two ticked copies go to the job, not every one that could be updated.
    labelled(&ui, AccessibleRole::Button, "Update 2 copies").invoke_accessible_default_action();
    let Some(Job::Plan { copies, .. }) = jobs.try_iter().find(|j| matches!(j, Job::Plan { .. })) else { panic!("no plan was asked for") };
    assert_eq!(copies.len(), 2);
    let boxes = || ElementHandle::find_by_element_type_name(&ui, "Tick").collect::<Vec<_>>();
    let of = |label: &str| boxes().into_iter().find(|b| b.accessible_label().unwrap_or_default().contains(label)).unwrap_or_else(|| panic!("no box for {label}"));
    assert_eq!(of("Plugin").accessible_enabled(), Some(false), "a plugin copy can be ticked");
    let one = of("Cursor");
    let was = one.accessible_checked().unwrap();
    one.invoke_accessible_default_action();
    assert!(matches!(&asked()[..], [Skills::Select(dir, on)] if dir.to_string_lossy().contains(".cursor") && *on != was));
    labelled(&ui, AccessibleRole::Checkbox, "Select all that can be updated").invoke_accessible_default_action();
    assert!(matches!(&asked()[..], [Skills::SelectAll(true)]));
    // A box that was clicked still follows the list.
    let tick = || i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    let mut views = hv_core::view::preset("skills", "selected").unwrap();
    for v in &mut views {
        if let Built::Skills(v) = v {
            v.installs.iter_mut().for_each(|r| r.selected = false);
        }
    }
    crate::state::with(|st| pages::apply(&ui, st, u64::MAX, views));
    tick();
    assert_eq!(of("Cursor").accessible_checked(), Some(false));
    show("selected");
    tick();
    assert_eq!(of("Cursor").accessible_checked(), Some(was));

    // One review, one confirmation: only the copies that can be updated, each with its own choice.
    show("review");
    let g = ui.global::<crate::SkillsState>();
    use slint::Model;
    let copies: Vec<_> = g.get_plan_copies().iter().collect();
    assert_eq!(copies.iter().map(|c| c.failed).collect::<Vec<_>>(), [false, false, true]);
    g.invoke_set_replace_local(1, true);
    g.invoke_set_replace_local(2, true);
    assert!(matches!(&asked()[..], [Skills::ReplaceLocal(_, true)]), "a copy that cannot be updated has no choice");
    g.invoke_confirm_plan();
    let Some(Job::Apply(confirmed)) = jobs.try_iter().find(|j| matches!(j, Job::Apply(_))) else { panic!("nothing was confirmed") };
    let confirmed: Vec<_> = confirmed.iter().map(|(d, r)| (hv_core::paths::shown(d), *r)).collect();
    assert_eq!(confirmed, [(copies[0].path.replace('\u{2011}', "-"), false), (copies[1].path.replace('\u{2011}', "-"), true)]);
    show("results");
    for r in g.get_results().iter() {
        assert!(shown(&ui, AccessibleRole::Groupbox, &r.name), "no result for {}", r.name);
    }
    assert_eq!(g.get_results().row_count(), 3);
}

/// A folder is shown without its `\\?\` form, and asked for as it is.
#[test]
fn a_skill_is_asked_for_by_its_folder_and_not_by_the_path_shown() {
    use crate::jobs::skills::Job;
    let (_sb, ui, _rx) = window();
    let jobs = pages::skills::jobs_asked_for();
    let mut views = hv_core::view::preset("skills", "normal").unwrap();
    let mut row = None;
    for v in &mut views {
        if let hv_core::view::Built::Skills(v) = v {
            v.targets[0].place = std::path::PathBuf::from(r"\\?\C:\work\alpha\.claude\skills\spec-builder");
            row = Some(v.targets[0].clone());
        }
    }
    let row = row.unwrap();
    crate::state::with(|st| pages::apply(&ui, st, u64::MAX, views));
    ui.global::<crate::SkillsState>().invoke_act(row.key.as_str().into());
    let Some(Job::Plan { copies, .. }) = jobs.try_iter().find(|j| matches!(j, Job::Plan { .. })) else { panic!("no plan was asked for") };
    assert_eq!(copies, [(row.place, row.skill_id)]);
}

fn show_preset(ui: &AppWindow, page: &str, state: &str) {
    crate::state::with(|st| assert!(crate::dev::apply_preset(ui, st, page, state), "no preset {page}:{state}"));
    pass(20);
}

fn pass(ms: u64) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
}

fn key(ui: &AppWindow, text: &str) {
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: text.into() });
}

fn assess_preset(state: &str) -> hv_core::view::assess::View {
    match hv_core::view::preset("assess", state).unwrap().into_iter().next() {
        Some(Built::Assess(v)) => v,
        _ => panic!("no assess preset {state}"),
    }
}

/// Every place that offers a prompt asks for its own findings, by key and never by row (#111).
#[test]
fn every_copy_button_asks_for_its_own_findings() {
    use hv_core::view::assess::What;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 1600.0));
    let copied = || rx.try_iter().filter_map(|m| if let Cmd::CopyPrompt(w) = m.cmd { Some(w) } else { None }).collect::<Vec<_>>();
    let click = |label: &str| labelled(&ui, AccessibleRole::Button, label).invoke_accessible_default_action();
    let v = assess_preset("selected");
    show_preset(&ui, "assess", "normal");
    click(&format!("Copy prompt for all {} findings", v.findings.len()));
    assert_eq!(copied(), [What::All]);
    show_preset(&ui, "assess", "selected");
    click(&format!("Copy prompt for the {} selected", v.ticked));
    assert_eq!(copied(), [What::Ticked]);
    let g = ui.global::<crate::AssessState>();
    let lines: Vec<crate::TableLine> = g.get_findings().lines.iter().collect();
    let line = lines.iter().find(|l| !l.group).unwrap();
    click(&format!("Copy prompt: {}", line.spoken));
    assert_eq!(copied(), [What::One(line.key.to_string())]);
    let group = lines.iter().find(|l| l.group).unwrap();
    click(&format!("Copy prompt: {}", group.spoken));
    let rule = group.key.split(' ').next().unwrap().to_string();
    assert_eq!(copied(), [What::Rule(rule)]);
    // The detail beside the table has its own.
    let d = v.detail.unwrap().finding.key;
    assert_eq!(g.get_detail().key, d.as_str());
    click("Copy prompt");
    assert_eq!(copied(), [What::One(d)]);
}

/// The table can be worked without a mouse: the arrows, Space, Enter and Ctrl+C.
#[test]
fn the_findings_table_ticks_opens_and_copies_from_the_keyboard() {
    use hv_core::view::assess::{Msg as Assess, What};
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "assess", "findings");
    let lines: Vec<crate::TableLine> = ui.global::<crate::AssessState>().get_findings().lines.iter().collect();
    assert!(lines[0].group && !lines[1].group);
    // A click on the tick of the first line gives the table the keys.
    let sent = || rx.try_iter().map(|m| m.cmd).collect::<Vec<_>>();
    sent();
    labelled(&ui, AccessibleRole::Checkbox, &format!("Select {}", lines[1].spoken)).invoke_accessible_default_action();
    let got = sent();
    assert!(matches!(&got[..], [Cmd::Page(PageMsg::Assess(Assess::Tick(k, true)))] if **k == *lines[1].key), "{} messages", got.len());
    key(&ui, " ");
    assert!(matches!(&sent()[..], [Cmd::Page(PageMsg::Assess(Assess::Tick(k, true)))] if **k == *lines[1].key), "Space does not tick");
    key(&ui, "\n");
    assert!(matches!(&sent()[..], [Cmd::Page(PageMsg::Assess(Assess::Open(k)))] if **k == *lines[1].key), "Enter does not open");
    let ctrl = slint::SharedString::from(Key::Control);
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
    key(&ui, "c");
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: ctrl });
    assert!(matches!(&sent()[..], [Cmd::CopyPrompt(What::One(k))] if **k == *lines[1].key), "Ctrl+C does not copy the prompt");
}

/// What the toast says is what is on the clipboard: how many findings, what was left out, and the
/// prompt itself when nothing could take it.
#[test]
fn the_toast_says_how_much_was_copied_and_offers_the_prompt_when_it_was_not() {
    use crate::jobs::clipboard::fake;
    use hv_core::prompt::Prompt;
    let (_sb, ui, _rx) = window();
    let toasts = || ui.global::<crate::Toasts>().get_list().iter().collect::<Vec<_>>();
    let say = |included: usize, total: usize| {
        crate::app::handle(&ui, Out::Prompt(Box::new(Prompt { text: format!("fix {included} of {total}"), included, total, chars: 1234 })));
        pass(20);
        toasts()
    };
    let plain = |t: &slint::SharedString| t.replace('\u{2011}', "-");
    let t = say(12, 12);
    assert_eq!(fake::TEXT.with(|t| t.borrow().clone()), "fix 12 of 12");
    assert!(t.len() == 1 && t[0].severity == "success" && t[0].message.contains("12 findings") && t[0].message.contains("1,234"), "{t:?}");
    // The limit left some out: it says so, and stays until it is dismissed.
    let t = say(9, 12);
    assert!(t.len() == 1 && t[0].severity == "caution" && t[0].title.contains("9 of 12") && t[0].message.contains("32,000"), "{t:?}");
    pass(20_000);
    assert_eq!(toasts().len(), 1);
    // A confirmation goes by itself.
    say(1, 1);
    pass(20_000);
    assert_eq!(toasts().len(), 0);
    // Nothing took it: the text can still be read and copied by hand.
    fake::BROKEN.with(|b| b.set(true));
    let t = say(3, 3);
    fake::BROKEN.with(|b| b.set(false));
    assert!(t[0].severity == "critical" && plain(&t[0].action) == "Show the prompt", "{t:?}");
    labelled(&ui, AccessibleRole::Button, "Show the prompt").invoke_accessible_default_action();
    pass(20);
    assert_eq!(ui.global::<Dialogs>().get_open(), "prompt");
    assert_eq!(ui.global::<crate::PromptDialogState>().get_text(), "fix 3 of 3");
    assert_eq!(toasts().len(), 0);
    // Findings that went meanwhile are not a success.
    let t = say(0, 0);
    assert_eq!(t[0].severity, "caution");
}

/// The preview shows the text before anything is copied, copies what it shows, and closes with its
/// page.
#[test]
fn the_preview_copies_what_it_shows() {
    use crate::jobs::clipboard::fake;
    use hv_core::view::assess::Msg as Assess;
    let (_sb, ui, rx) = window();
    fake::TEXT.with(|t| t.borrow_mut().clear());
    show_preset(&ui, "assess", "prompt");
    let p = assess_preset("prompt").preview.unwrap();
    let g = ui.global::<crate::PromptDialogState>();
    assert_eq!(ui.global::<Dialogs>().get_open(), "prompt");
    assert_eq!(g.get_text(), p.text.as_str());
    assert!(fake::TEXT.with(|t| t.borrow().is_empty()), "a preview copied it");
    rx.try_iter().count();
    g.invoke_copy();
    assert_eq!(fake::TEXT.with(|t| t.borrow().clone()), p.text);
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Page(PageMsg::Assess(Assess::Preview(None))))), "hv-core still shows it");
    assert_eq!(ui.global::<Dialogs>().get_open(), "");
    // Open for one folder, and another one comes on screen.
    show_preset(&ui, "assess", "prompt");
    show_preset(&ui, "assess", "normal");
    assert_eq!(ui.global::<Dialogs>().get_open(), "");
}

/// A row opens the whole task; off, nothing yet, idle and running read differently.
#[test]
fn the_plan_opens_a_task_and_activity_says_what_state_it_is_in() {
    use hv_core::view::plan::Msg as Plan;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "plan", "normal");
    let g = ui.global::<crate::PlanState>();
    let line = g.get_tasks().lines.iter().find(|l| !l.group).unwrap();
    labelled(&ui, AccessibleRole::ListItem, &line.spoken).invoke_accessible_default_action();
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Page(PageMsg::Plan(Plan::Open(id))) if *id == *line.key)));
    show_preset(&ui, "plan", "task");
    assert!(shown(&ui, AccessibleRole::Groupbox, "TASK-01"));
    assert!(g.get_detail_blocks().row_count() > 3, "the task file is not shown");

    let button = |label: &str| shown(&ui, AccessibleRole::Button, label);
    show_preset(&ui, "activity", "empty");
    assert!(button("Turn on activity for this repository") && !button("Turn off"));
    show_preset(&ui, "activity", "nothing");
    assert!(shown(&ui, AccessibleRole::Groupbox, "Nothing yet") && button("Turn off"));
    show_preset(&ui, "activity", "idle");
    let says = |start: &str| ElementHandle::find_by_element_type_name(&ui, "NowBar").any(|e| e.accessible_label().is_some_and(|l| l.starts_with(start)));
    assert!(says("Nothing is running."));
    show_preset(&ui, "activity", "normal");
    assert!(says("1 session is running, 1 agent at work"));
}

/// A right click, or the Menu key, on a line of a table asks for the menu of that finding, task or
/// group, and its prompt is written by the worker like every other one.
#[test]
fn a_line_of_a_table_has_the_menu_of_what_it_shows() {
    use hv_core::view::actions::{Act, Target};
    use hv_core::view::assess::What;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "assess", "findings");
    let lines: Vec<crate::TableLine> = ui.global::<crate::AssessState>().get_findings().lines.iter().collect();
    let asked = || rx.try_iter().find_map(|m| if let Cmd::Menu { target, .. } = m.cmd { Some(target) } else { None });
    let right_click = |label: &str| {
        let e = labelled(&ui, AccessibleRole::ListItem, label);
        let (at, size) = (e.absolute_position(), e.size());
        let position = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        let button = slint::platform::PointerEventButton::Right;
        ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    right_click(&lines[1].spoken);
    assert_eq!(asked(), Some(Target::Finding(lines[1].key.to_string())));
    right_click(&lines[0].spoken);
    assert_eq!(asked(), Some(Target::Rule(lines[0].key.to_string())));
    // The Menu key works on the selected line.
    labelled(&ui, AccessibleRole::Checkbox, &format!("Select {}", lines[1].spoken)).invoke_accessible_default_action();
    press(&ui, Key::Menu);
    assert_eq!(asked(), Some(Target::Finding(lines[1].key.to_string())));
    let entry = |arg: &str| hv_core::view::actions::Entry { arg: arg.into(), ..hv_core::view::actions::Entry::new(Act::CopyPrompt, "") };
    for (arg, what) in [(lines[1].key.as_str(), What::One(lines[1].key.to_string())), ("SAF-08", What::Rule("SAF-08".into()))] {
        crate::actions::run(&ui, &entry(arg));
        assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::CopyPrompt(w) if w == what)), "{arg}");
    }
}
