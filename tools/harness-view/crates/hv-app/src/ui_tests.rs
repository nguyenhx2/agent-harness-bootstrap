//! UI behaviour tests on Slint's headless testing backend: the real window, wired the way the
//! app wires it, with the worker replaced by a channel the test reads. Each test drives the UI
//! the way a user or the worker would and checks what reached hv-core or the screen.

use crate::pages::{self, editors, Ctx};
use crate::worker::{Activated, Cmd, Mail, Out};
use crate::{AppWindow, ChoiceItem, ConfirmDialogState, Dialogs, EditorState, Pick};
use hv_core::view::actions::{Act, Target};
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
/// The headless window system, once a thread.
pub(crate) fn backend() {
    if !BACKEND.with(|b| b.replace(true)) {
        i_slint_backend_testing::init_no_event_loop();
    }
}

pub(crate) fn window() -> (hv_core::testkit::Sandbox, AppWindow, Receiver<Mail>) {
    let sb = hv_core::testkit::Sandbox::new();
    backend();
    let ui = AppWindow::new().unwrap();
    let (tx, rx) = channel();
    let ctx = Ctx { tx };
    pages::wire(&ui, &ctx);
    crate::app::wire_shell(&ui, &ctx, true);
    ui.show().unwrap();
    (sb, ui, rx)
}

pub(crate) fn tab(id: u64, name: &str) -> Tab {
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

pub(crate) fn apply(ui: &AppWindow, v: View) {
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

pub(crate) fn press(ui: &AppWindow, key: Key) {
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

/// Whether an element with this accessible role and label is in the window now.
pub(crate) fn shown(ui: &AppWindow, role: AccessibleRole, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(ui, label).any(|e| e.accessible_role() == Some(role))
}

#[test]
fn esc_on_an_editor_asks_hv_core_and_a_draft_is_kept_until_it_is_discarded() {
    let (_sb, ui, rx) = window();
    let mut v = editors_preset("steps");
    assert_eq!(v.open, Open::Steps);
    // From the list: in the field Esc leaves the field first (steps_tests).
    v.steps.typing = 0;
    v.steps.suggestions.clear();
    v.steps.rows.iter_mut().for_each(|r| r.row.typing = false);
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

pub(crate) fn element(ui: &AppWindow, role: AccessibleRole, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|e| e.accessible_role() == Some(role))
        .unwrap_or_else(|| panic!("no {role:?} {label:?}"))
}

#[test]
fn a_dialog_has_its_own_width_in_every_window() {
    let (_sb, ui, _rx) = window();
    // Both hold two things beside each other or long rows, so both take the widest card.
    for (preset, card) in [("roster", 880.0), ("reference", 880.0)] {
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
    let table = ui.global::<crate::SkillsState>().get_plan_files().lines;
    let group = table.iter().find(|l| l.group).expect("the plan is grouped");
    element(&ui, AccessibleRole::ListItem, &group.spoken).invoke_accessible_default_action();
    assert_eq!(sent(&rx), [format!("Fold({:?})", group.key.as_str())]);
    let chip = ui.global::<crate::SkillsState>().get_plan_files().chips.iter().nth(1).unwrap();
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

pub(crate) fn labelled(ui: &AppWindow, role: AccessibleRole, label: &str) -> ElementHandle {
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

/// The words of a toned button, on every ground it stands on, at rest, under the pointer and pressed.
#[test]
fn the_tone_of_a_button_can_be_read_in_both_themes() {
    let (_sb, ui, _rx) = window();
    for theme in ["dark", "light"] {
        ui.set_theme(theme.into());
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        let t = ui.global::<crate::Theme>();
        assert_eq!(t.get_dark(), theme == "dark", "the theme did not change");
        let neutral = t.invoke_tone_color("".into());
        let page = if theme == "dark" { slint::Color::from_rgb_u8(0x1c, 0x1c, 0x1c) } else { slint::Color::from_rgb_u8(0xfa, 0xfa, 0xfa) };
        for tone in ["remove", "off", "on"] {
            let ink = t.invoke_tone_color(tone.into());
            assert_ne!(ink, neutral, "{tone} has no colour");
            for (ground, g) in [
                ("page", page),
                ("pane", t.get_pane()),
                ("dialog", t.get_surface()),
                ("menu", t.get_flyout()),
                ("caution bar", t.get_info_caution_bg()),
                ("critical bar", t.get_info_critical_bg()),
                ("success bar", t.get_info_success_bg()),
            ] {
                let mut fills = vec![("a button", t.get_control_fill()), ("under the pointer", t.get_control_hover()), ("pressed", t.get_control_pressed())];
                if ground == "menu" {
                    fills = vec![("a row", g), ("the row", t.get_selected_fill()), ("pressed", t.get_subtle_pressed())];
                }
                for (state, fill) in fills {
                    let [r, gr, b] = over(fill, g);
                    let under = slint::Color::from_rgb_f32(r, gr, b);
                    let c = contrast(over(ink, under), over(under, under));
                    assert!(c >= 4.5, "{theme} {tone} on the {ground}, {state}: {c:.2}");
                }
            }
        }
    }
}

/// A field shows a description whole, and its dialog is the one thing that scrolls.
#[test]
fn a_description_is_shown_whole_and_grows_with_its_text() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 1800.0));
    let mut v = editors_preset("roster");
    let height = |ui: &AppWindow| {
        pass(50);
        labelled(ui, AccessibleRole::TextInput, "Description").size().height
    };
    let line = |n: usize| (0..n).map(|i| format!("Line {i} of a description.")).collect::<Vec<_>>().join("\n");
    v.roster.description = line(1);
    apply(&ui, v.clone());
    let one = height(&ui);
    ui.global::<EditorState>().set_description(line(8).into());
    let eight = height(&ui);
    assert!(eight > one + 40.0, "8 lines got {eight}, one got {one}");
    assert!(!shown(&ui, AccessibleRole::Button, "Show all of the text"), "8 lines are folded");
    ui.global::<EditorState>().set_description(line(60).into());
    assert!(height(&ui) <= 0.4 * 1800.0 + 1.0, "60 lines push the tools out of sight");
    labelled(&ui, AccessibleRole::Button, "Show all of the text").invoke_accessible_default_action();
    assert!(height(&ui) > 60.0 * 15.0, "the rest does not show");
}

/// The tooltip comes with the pointer and with the keyboard's focus.
#[test]
fn a_tool_says_what_it_does_under_the_pointer_and_with_the_keyboard() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 1400.0));
    apply(&ui, editors_preset("roster"));
    pass(50);
    let tip = || ui.global::<crate::TipHost>();
    let bash = labelled(&ui, AccessibleRole::Checkbox, "Bash");
    let at = slint::LogicalPosition::new(bash.absolute_position().x + 30.0, middle(&bash));
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: at });
    pass(700);
    assert!(tip().get_shown(), "no tooltip under the pointer");
    assert_eq!(tip().get_text(), "Runs shell commands in your environment.");
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: slint::LogicalPosition::new(2.0, 2.0) });
    pass(50);
    assert!(!tip().get_shown(), "the tooltip stays");
    for _ in 0..40 {
        press(&ui, Key::Tab);
        pass(700);
        if tip().get_shown() && tip().get_text() == "Reads the contents of files." {
            return;
        }
    }
    panic!("the keyboard never got the tooltip of Read");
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
    // Space is pressed on a heading and on nothing else. This used to press it after every number
    // of Tabs until a column folded: on the way it opened the menu of the arrangements, the click
    // that closed the menu left the focus on its button, and the walk from there ended on the
    // status bar, where on Linux, one stop further than on Windows, Space left the page.
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
    let mut walk = vec![focused(&ui)];
    assert!(walk[0].contains("GraphCanvas::keys"), "a click on the graph gave the focus to {}", walk[0]);
    while walk.len() < 40 && !walk[walk.len() - 1].contains("ColumnHeading::") {
        press(&ui, Key::Tab);
        walk.push(focused(&ui));
    }
    let way = walk.join("\n  ");
    assert!(walk[walk.len() - 1].contains("ColumnHeading::"), "no heading is reached by Tab from the graph. The focus went to:\n  {way}");
    // After the buttons of the graph itself, and before anything outside it.
    assert!(walk[1..walk.len() - 1].iter().all(|w| w.contains("ActBtn::") || w.contains("ToolBtn::")), "Tab left the graph before its headings:\n  {way}");
    folds();
    press(&ui, Key::Space);
    assert_eq!(folds().len(), 1, "Space on a heading did not fold its column. The focus went to:\n  {way}");
}

/// What has the focus: the names and ids of the item's elements, its label, and where it is. The
/// testing backend has no word for it, so this asks Slint's window.
pub(crate) fn focused(ui: &AppWindow) -> String {
    let Some(item) = i_slint_core::window::WindowInner::from_pub(ui.window()).focus_item.borrow().upgrade() else { return "nothing".into() };
    let names: Vec<String> = item.element_type_names_and_ids(0).unwrap_or_default().iter().map(|(t, id)| format!("{t} {id}")).collect();
    let label = item.accessible_string_property(i_slint_core::accessibility::AccessibleStringProperty::Label).unwrap_or_default();
    let at = item.map_to_window(Default::default());
    format!("{} {label:?} at {:.0},{:.0}", names.join(" < "), at.x, at.y)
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
    assert!(shown(&ui, AccessibleRole::Tab, "example (running)"), "the strip does not name its tabs");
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
    assert!(shown(&ui, AccessibleRole::Tab, "other (not saved)"));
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
        sent.filter(|m| !matches!(m, Skills::Detected(_) | Skills::Busy(_) | Skills::Kept(_))).collect::<Vec<_>>()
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
    assert_eq!(copies.iter().map(|c| c.state.to_string()).collect::<Vec<_>>(), ["changed", "changed", "failed"]);
    g.invoke_set_replace_local(1, true);
    g.invoke_set_replace_local(2, true);
    assert!(matches!(&asked()[..], [Skills::ReplaceLocal(_, true)]), "a copy that cannot be updated has no choice");
    // Back leaves it, and the ticks are the list's own.
    labelled(&ui, AccessibleRole::Button, "Back to the skills").invoke_accessible_default_action();
    assert!(matches!(&asked()[..], [Skills::CancelPlan]));
    let writes = hv_core::view::preset("skills", "review").unwrap().into_iter().find_map(|v| if let Built::Skills(v) = v { v.plan.map(|p| p.writes) } else { None }).unwrap();
    let write = format!("Write {writes} files");
    labelled(&ui, AccessibleRole::Button, &write).invoke_accessible_default_action();
    assert!(matches!(&asked()[..], [Skills::Confirmed]), "the page does not know that files are written now");
    let Some(Job::Apply(confirmed)) = jobs.try_iter().find(|j| matches!(j, Job::Apply(_))) else { panic!("nothing was confirmed") };
    let confirmed: Vec<_> = confirmed.iter().map(|(d, r)| (hv_core::paths::shown(d), *r)).collect();
    assert_eq!(confirmed, [(copies[0].path.replace('\u{2011}', "-"), false), (copies[1].path.replace('\u{2011}', "-"), true)]);
    // While it is written there is no way out and nothing to press twice.
    show("writing");
    tick();
    for b in ["Back to the skills", write.as_str()] {
        assert_eq!(labelled(&ui, AccessibleRole::Button, b).accessible_enabled(), Some(false), "{b}");
    }
    // Afterwards every copy is there with what came of it, and those that failed can be tried again.
    show("results");
    tick();
    assert_eq!(g.get_plan_copies().row_count(), 3);
    for r in g.get_plan_copies().iter() {
        assert!(shown(&ui, AccessibleRole::Groupbox, &r.name), "no result for {}", r.name);
    }
    labelled(&ui, AccessibleRole::Button, "Try 2 copies again").invoke_accessible_default_action();
    let Some(Job::Plan { copies: again, .. }) = jobs.try_iter().find(|j| matches!(j, Job::Plan { .. })) else { panic!("nothing was tried again") };
    let again: Vec<_> = again.iter().map(|(d, _)| hv_core::paths::shown(d)).collect();
    assert_eq!(again, [copies[1].path.replace('\u{2011}', "-"), copies[2].path.replace('\u{2011}', "-")]);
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

#[test]
fn a_comparison_is_narrowed_opened_and_followed_through_hv_core() {
    use hv_core::view::compare::{Msg, Page};
    let (_sb, ui, rx) = window();
    let show = |name: &str| {
        let presets = <Page as hv_core::view::PageView>::presets();
        let v = presets.iter().find(|(n, _)| *n == name).unwrap().1();
        crate::state::with(|st| crate::pages::compare::apply(&ui, st, v));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    };
    // The folders of a preset are nowhere, so the readings answer too: those are left out.
    let sent = || -> Vec<String> {
        rx.try_iter()
            .filter_map(|m| match m.cmd {
                Cmd::Page(PageMsg::Compare(m)) => Some(match m {
                    Msg::Look(n) => format!("look {n}"),
                    Msg::Table(m) => format!("{m:?}"),
                    Msg::Select(k) => format!("select {k}"),
                    Msg::Swap => "swap".into(),
                    _ => return None,
                }),
                Cmd::Show { root, node } => Some(format!("show {node} in {}", root.display())),
                _ => None,
            })
            .collect()
    };
    let button = |label: &str| element(&ui, AccessibleRole::Button, &unbroken(label)).invoke_accessible_default_action();
    let size = |w: f32| {
        ui.window().set_size(slint::LogicalSize::new(w, 900.0));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    };
    ui.global::<crate::Nav>().set_page(PageId::Compare.index());
    size(1440.0);
    show("normal");
    sent();
    button("1 high finding only in A");
    button("Only in A 3");
    button("Swap A and B");
    assert_eq!(sent(), ["look 0", "Filter(\"only in A\")", "swap"]);
    // A line says all of itself, and opens.
    let line = ui.global::<crate::CompareState>().get_table().lines.iter().find(|l| l.key.ends_with("app-dev\u{1f}tools")).unwrap();
    assert!(line.spoken.starts_with("app-dev, Tools, Changed, "), "{}", line.spoken);
    element(&ui, AccessibleRole::ListItem, &line.spoken).invoke_accessible_default_action();
    assert_eq!(sent(), [format!("select {}", line.key)]);

    // Beside the list where there is room, in its place where there is none.
    show("detail");
    let table = || ElementHandle::find_by_accessible_label(&ui, "Differences").any(|e| e.accessible_role() == Some(AccessibleRole::Table));
    assert!(table() && shown(&ui, AccessibleRole::Button, "Close the details"));
    size(1024.0);
    assert!(!table());
    button("Show in B");
    button("Back to the list");
    assert_eq!(sent(), ["show agent:app-dev in /home/user/work/docs-site", "select "]);

    // The menu of a tab speaks for its own tab, and the page opens.
    crate::app::handle(&ui, Out::Tabs { tabs: vec![tab(1, "one"), tab(2, "two")], active: Some(TabId(2)) });
    ui.global::<crate::Nav>().set_page(0);
    crate::actions::run(&ui, &hv_core::view::actions::Entry::new(hv_core::view::actions::Act::CompareWith, "2"));
    let mail = rx.try_iter().find(|m| matches!(m.cmd, Cmd::Page(PageMsg::Compare(Msg::With)))).expect("the comparison is asked for");
    assert_eq!((mail.tab, ui.global::<crate::Nav>().get_page()), (Some(TabId(2)), PageId::Compare.index()));
}

pub(crate) fn show_preset(ui: &AppWindow, page: &str, state: &str) {
    crate::state::with(|st| assert!(crate::dev::apply_preset(ui, st, page, state), "no preset {page}:{state}"));
    pass(20);
}

pub(crate) fn pass(ms: u64) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
}

pub(crate) fn key(ui: &AppWindow, text: &str) {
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
    // At the lower right, no higher than its text.
    let shape = || {
        let e = ElementHandle::find_by_element_type_name(&ui, "Toast").next().unwrap();
        (e.size().height, e.absolute_position().y + e.size().height, ui.window().size().to_logical(ui.window().scale_factor()).height)
    };
    let (high, bottom, window) = shape();
    assert!(high > 60.0 && high < 200.0 && bottom <= window - 26.0 && bottom > window - 66.0, "{high} px high, down to {bottom} of {window}");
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
    let line = g.get_rows().iter().find(|r| r.kind == 1).unwrap();
    labelled(&ui, AccessibleRole::ListItem, &line.spoken).invoke_accessible_default_action();
    let sent: Vec<_> = rx.try_iter().filter_map(|m| if let Cmd::Page(PageMsg::Plan(m)) = m.cmd { Some(m) } else { None }).collect();
    assert!(matches!(&sent[..], [Plan::In(g), Plan::OpenLink(to)] if *g == "phase:1" && *to == *line.go && to.starts_with("hv:task/")));
    show_preset(&ui, "plan", "task");
    assert!(shown(&ui, AccessibleRole::Groupbox, &unbroken("TASK-01")));
    assert!(g.get_detail_blocks().row_count() > 3, "the task file is not shown");

    let button = |label: &str| shown(&ui, AccessibleRole::Button, label);
    show_preset(&ui, "activity", "empty");
    assert!(button("Turn on activity for this folder") && !button("Turn off"));
    show_preset(&ui, "activity", "nothing");
    assert!(shown(&ui, AccessibleRole::Groupbox, "Nothing yet") && button("Turn off"));
    show_preset(&ui, "activity", "idle");
    let says = |start: &str| ElementHandle::find_by_element_type_name(&ui, "NowBar").any(|e| e.accessible_label().is_some_and(|l| l.starts_with(start)));
    assert!(says("Nothing is running."));
    show_preset(&ui, "activity", "normal");
    assert!(says("1 session is running, 1 agent at work"));
}

/// The Tools page: every tool a line that says all of it, and the whole of one beside it, with its
/// guards, limits, files and the pages it is based on. It has no button that writes.
#[test]
fn the_tools_page_opens_a_tool_and_says_what_stops_it() {
    use hv_core::view::actions::Target;
    use hv_core::view::tools::Msg as Tools;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 6000.0));
    let g = ui.global::<crate::ToolsState>();
    // A bar is read out with its title first; a space may be one that does not break.
    let plain = |t: &str| t.replace('\u{a0}', " ");
    let said = |t: &str| {
        let label = |e: ElementHandle| e.accessible_label().map(|l| plain(&l)).unwrap_or_default();
        ["Text", "InfoBar"].iter().any(|n| ElementHandle::find_by_element_type_name(&ui, n).map(label).any(|l| l == t || l.starts_with(&format!("{t}. "))))
    };
    show_preset(&ui, "tools", "normal");
    let line = g.get_table().lines.iter().find(|l| l.key == "antigravity").unwrap();
    assert_eq!(line.spoken, "Antigravity, Partly set up, Nothing in this folder stops a call, None, 5");
    let row = labelled(&ui, AccessibleRole::ListItem, &line.spoken);
    row.invoke_accessible_default_action();
    let sent = || rx.try_iter().filter_map(|m| if let Cmd::Page(PageMsg::Tools(m)) = m.cmd { Some(m) } else { None }).collect::<Vec<_>>();
    assert!(matches!(&sent()[..], [Tools::Open(id)] if id == "antigravity"));
    let at = row.absolute_position();
    let (position, button) = (slint::LogicalPosition::new(at.x + 40.0, at.y + 10.0), slint::platform::PointerEventButton::Right);
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Menu { target: Target::Tool(id), .. } if id == "antigravity")));
    assert!(!said("This harness has no guards"));

    show_preset(&ui, "tools", "tool-no-guard");
    assert!(shown(&ui, AccessibleRole::Groupbox, "Antigravity"));
    assert!(said("Nothing in this folder stops a call of this tool"), "the detail hides that nothing stops a call");
    for part in ["Instructions", "Rules", "Agents", "Skills", "Commands", "Guards", "Deny list", "On each computer", "Documentation"] {
        assert!(said(part), "no {part}");
    }
    assert_eq!(ElementHandle::find_by_accessible_label(&ui, "Limit").count(), 5);
    sent();
    let links: Vec<ElementHandle> = ElementHandle::find_by_element_type_name(&ui, "LinkText").collect();
    assert_eq!(links.len(), 8, "a part without its source");
    links[0].invoke_accessible_default_action();
    assert!(matches!(&sent()[..], [Tools::OpenLink(u)] if u.starts_with("https://antigravity.google/")));

    // "Set up" on AGENTS.md alone: what there is and is not stands above it.
    show_preset(&ui, "tools", "only-instructions");
    assert!(said("This harness has no guards") && said("This harness has: Instructions 1"));
    assert!(said("It does not have: Rules \u{b7} Agents \u{b7} Skills \u{b7} Commands \u{b7} Guards \u{b7} Deny list"));
    // From the overview of the assessment a tool opens on this page.
    show_preset(&ui, "assess", "normal");
    sent();
    labelled(&ui, AccessibleRole::Button, "Codex, Partly set up").invoke_accessible_default_action();
    assert!(matches!(&sent()[..], [Tools::Open(id)] if id == "codex"));
    assert_eq!(ui.global::<crate::Nav>().get_page(), PageId::Tools.index());
    // The open tool of a narrow window has the page, and still says it.
    ui.window().set_size(slint::LogicalSize::new(480.0, 6000.0));
    show_preset(&ui, "tools", "only-instructions-tool");
    assert!(shown(&ui, AccessibleRole::Button, "Back to the list") && said("This harness has no guards"));
}

/// The page of a change: the button is dead until the words are typed, one click hands the change to
/// the job once, and while files are written there is no way out of the page.
#[test]
fn a_tool_is_added_only_after_its_page_was_confirmed() {
    use hv_core::view::tools::{Msg as Tools, add};
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 4000.0));
    let g = ui.global::<crate::ToolChangeState>();
    let sent = || rx.try_iter().filter_map(|m| if let Cmd::Page(PageMsg::Tools(Tools::Add(m))) = m.cmd { Some(m) } else { None }).collect::<Vec<_>>();
    show_preset(&ui, "tools", "add-no-python");
    let button = labelled(&ui, AccessibleRole::Button, "Add OpenCode");
    assert_eq!(button.accessible_enabled(), Some(false));
    let said = |t: &str| ElementHandle::find_by_element_type_name(&ui, "Text").any(|e| e.accessible_label().is_some_and(|l| l.contains(t)));
    assert!(said("Python 3 was not found"));

    show_preset(&ui, "tools", "add-codex");
    assert_eq!(g.get_phrase(), "write hooks");
    sent();
    let write = || labelled(&ui, AccessibleRole::Button, "Change 4 files");
    assert_eq!(write().accessible_enabled(), Some(false), "it writes hooks without the words");
    g.set_typed("write hook".into());
    assert_eq!(write().accessible_enabled(), Some(false));
    write().invoke_accessible_default_action();
    assert!(sent().is_empty(), "a dead button wrote");
    g.set_typed("write hooks".into());
    assert_eq!(write().accessible_enabled(), Some(true));
    write().invoke_accessible_default_action();
    write().invoke_accessible_default_action();
    // The preset's plan has no folder, so the job's own answer is a refusal; the question was one.
    std::thread::sleep(std::time::Duration::from_millis(300));
    let all = sent();
    assert_eq!(all.iter().filter(|m| matches!(m, add::Msg::Confirmed(1))).count(), 1, "confirmed twice");
    assert_eq!(all.iter().filter(|m| matches!(m, add::Msg::Did(..))).count(), 1);
    // What the tool does not get stands above the files.
    let y = |role, name: &str| labelled(&ui, role, name).absolute_position().y;
    assert!(y(AccessibleRole::Groupbox, "What Codex does not get, or gets differently") < y(AccessibleRole::Groupbox, "Confirm the guards"));

    show_preset(&ui, "tools", "add-writing");
    assert_eq!(labelled(&ui, AccessibleRole::Button, "Back to the tools").accessible_enabled(), Some(false));
    show_preset(&ui, "tools", "add-unfinished");
    sent();
    labelled(&ui, AccessibleRole::Button, "Undo the last change").invoke_accessible_default_action();
    assert!(matches!(&sent()[..], [add::Msg::Begin(_, add::Ask::Undo)]));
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

/// Press and release a mouse button in the middle of `e`.
pub(crate) fn click(ui: &AppWindow, e: &ElementHandle, button: slint::platform::PointerEventButton) {
    let (p, s) = (e.absolute_position(), e.size());
    let position = slint::LogicalPosition::new(p.x + s.width / 2.0, p.y + s.height / 2.0);
    ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
}

/// A key with Ctrl, and Shift.
pub(crate) fn chord(ui: &AppWindow, key: &str, shift: bool) {
    let held = |k: Key, down: bool| {
        let text = k.into();
        ui.window().dispatch_event(if down { WindowEvent::KeyPressed { text } } else { WindowEvent::KeyReleased { text } });
    };
    held(Key::Control, true);
    if shift {
        held(Key::Shift, true);
    }
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    if shift {
        held(Key::Shift, false);
    }
    held(Key::Control, false);
}

pub(crate) fn wait() {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
}

pub(crate) fn strip(ui: &AppWindow, tabs: Vec<Tab>, active: u64) {
    crate::app::handle(ui, Out::Tabs { tabs, active: Some(TabId(active)) });
    wait();
}

/// What was asked of the worker for a thing: (target, true for a menu).
fn asked(rx: &Receiver<Mail>) -> Vec<(Target, Option<Act>)> {
    rx.try_iter()
        .filter_map(|m| match m.cmd {
            Cmd::Menu { target, .. } => Some((target, None)),
            Cmd::Act { target, act } => Some((target, Some(act))),
            _ => None,
        })
        .collect()
}

#[test]
fn many_folders_keep_their_mark_and_their_close_button_and_the_active_one_in_sight() {
    let (_sb, ui, _rx) = window();
    let name = |i: u64| format!("service-with-a-long-name-{i}");
    let many = || (1..=30).map(|i| Tab { changed: i == 2, ..tab(i, &name(i)) }).collect::<Vec<_>>();
    for w in [640.0, 1024.0, 1440.0] {
        ui.window().set_size(slint::LogicalSize::new(w, 800.0));
        for on in [1, 17, 30] {
            strip(&ui, many(), on);
            let label = if on == 2 { format!("{} (changed)", name(on)) } else { name(on) };
            let e = labelled(&ui, AccessibleRole::Tab, &unbroken(&label));
            let (x, width) = (e.absolute_position().x, e.size().width);
            let list = labelled(&ui, AccessibleRole::Button, "All open folders");
            assert!(x >= 0.0 && x + width <= list.absolute_position().x, "tab {on} is at {x} with {width} px in a {w} px window");
            assert!(list.absolute_position().x + list.size().width <= w, "the list of folders is out of the window");
            // Wide enough for some of the name, and the button that closes it.
            assert!(width >= 72.0 + 28.0, "tab {on} is {width} px wide");
            assert_eq!(e.size().height, 32.0);
        }
    }
    // With room for all of them, nothing is squeezed and nothing is stretched.
    ui.window().set_size(slint::LogicalSize::new(1440.0, 800.0));
    strip(&ui, vec![tab(1, "a"), tab(2, &name(2))], 1);
    let of = |n: &str| labelled(&ui, AccessibleRole::Tab, &unbroken(n)).size().width;
    assert!(of("a") < 80.0 && of(&name(2)) > 200.0, "{} {}", of("a"), of(&name(2)));
}

#[test]
fn folders_that_start_alike_show_where_they_differ() {
    let (_sb, ui, _rx) = window();
    let name = |i: u64| format!("service-with-a-long-name-{i}");
    let end = |w: f32, n: u64| {
        ui.window().set_size(slint::LogicalSize::new(w, 800.0));
        strip(&ui, (1..=n).map(|i| tab(i, &name(i))).collect(), 1);
        let ends: Vec<f32> = ElementHandle::find_by_element_id(&ui, "FolderTab::end").map(|e| e.size().width).collect();
        let tab = labelled(&ui, AccessibleRole::Tab, &unbroken(&name(2))).size().width;
        (ends, tab)
    };
    let (whole, roomy) = end(1440.0, 2);
    let (cut, tight) = end(1024.0, 12);
    assert!(tight < roomy - 40.0, "the names are not shortened here: {tight} of {roomy}");
    assert!(whole[1] > 5.0 && cut.len() >= 6, "{whole:?} {cut:?}");
    for w in &cut[1..6] {
        assert!(*w >= whole[1] - 0.5, "the end that differs is {w} px of {}", whole[1]);
    }
}

#[test]
fn the_review_of_a_skill_never_draws_the_files_over_the_copies() {
    let (_sb, ui, _rx) = window();
    for state in ["review", "writing", "results"] {
        show_preset(&ui, "skills", state);
        for w in [1440.0, 1024.0, 480.0, 375.0] {
            ui.window().set_size(slint::LogicalSize::new(w, 860.0));
            wait();
            let of = |k: &str| ElementHandle::find_by_element_type_name(&ui, k).map(|e| (e.absolute_position(), e.size())).collect::<Vec<_>>();
            let copies = of("CopyRow");
            assert_eq!(copies.len(), 3, "{state} at {w} px");
            for two in copies.windows(2) {
                assert!(two[0].0.y + two[0].1.height <= two[1].0.y, "{state} at {w} px: one copy is drawn over the next");
            }
            // The words of a copy end inside its card, and the files start under the last one.
            let words = ElementHandle::find_by_element_id(&ui, "CopyRow::lay").map(|e| e.size().height).collect::<Vec<_>>();
            for ((_, card), text) in copies.iter().zip(&words) {
                assert!(card.height + 0.5 >= *text, "{state} at {w} px: {} of {text} px", card.height);
            }
            let last = copies[2].0.y + copies[2].1.height;
            let files = of("TablePane").iter().map(|t| t.0.y).fold(f32::MAX, f32::min);
            assert!(last <= files, "{state} at {w} px: the files start at {files}, the copies end at {last}");
        }
    }
}

#[test]
fn the_model_list_and_its_form_stand_beside_each_other_or_one_above_the_other() {
    let (_sb, ui, rx) = window();
    apply(&ui, editors_preset("reference"));
    let of = |w: f32| {
        ui.window().set_size(slint::LogicalSize::new(w, 900.0));
        wait();
        let one = |k: &str| {
            let e = ElementHandle::find_by_element_type_name(&ui, k).next().unwrap_or_else(|| panic!("no {k} at {w} px"));
            (e.absolute_position(), e.size())
        };
        (one("EntryList"), one("EntryForm"))
    };
    for w in [1440.0, 1024.0] {
        let ((lp, ls), (fp, fs)) = of(w);
        assert!(lp.x + ls.width <= fp.x && (lp.y - fp.y).abs() < 1.0, "at {w} px");
        assert!((ls.width - fs.width).abs() < 1.0, "list {} form {}", ls.width, fs.width);
    }
    for w in [480.0, 375.0] {
        let ((lp, ls), (fp, fs)) = of(w);
        assert!(lp.y + ls.height <= fp.y && ls.width > w * 0.8 && fs.width > w * 0.8, "at {w} px");
    }
    // A line of the list is asked for by its id; hv-core decides whether an edit is in the way.
    editor_msgs(&rx);
    ui.global::<EditorState>().invoke_ref_pick("gpt-5.5".into());
    ui.global::<EditorState>().invoke_ref_ask("search".into(), "luna".into());
    let msgs = editor_msgs(&rx);
    assert!(matches!(&msgs[..], [Msg::ReferencePick(id), Msg::ReferenceTable(_)] if id == "gpt-5.5"), "{msgs:?}");
}

#[test]
fn a_folder_tab_works_with_the_mouse_and_with_the_keyboard() {
    use slint::platform::PointerEventButton as Button;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1024.0, 768.0));
    activate(&ui, 1, HarnessLook::default(), 11);
    let all = || vec![tab(1, "one"), Tab { missing: true, failed: "gone".into(), ..tab(2, "two") }, tab(3, "three")];
    strip(&ui, all(), 1);
    let at = |n: &str| labelled(&ui, AccessibleRole::Tab, n);
    rx.try_iter().count();
    click(&ui, &at("three"), Button::Left);
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Activate(TabId(3)))));
    // The mark is in words.
    click(&ui, &at("two (missing)"), Button::Middle);
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Close { tab: TabId(2), sure: false })));
    click(&ui, &at("three"), Button::Right);
    assert_eq!(asked(&rx), [(Target::Tab(TabId(3)), None)]);
    labelled(&ui, AccessibleRole::Button, "Close one").invoke_accessible_default_action();
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Close { tab: TabId(1), .. })));

    // The strip is the first stop for Tab, and one stop.
    ui.global::<crate::Nav>().invoke_navigate(8);
    wait();
    rx.try_iter().count();
    press(&ui, Key::Tab);
    press(&ui, Key::RightArrow);
    press(&ui, Key::Menu);
    assert_eq!(asked(&rx), [(Target::Tab(TabId(2)), None)]);
    press(&ui, Key::End);
    press(&ui, Key::Return);
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Activate(TabId(3)))));
    press(&ui, Key::Delete);
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Close { tab: TabId(3), .. })));
}

#[test]
fn shortcuts_reach_the_folders_from_every_page_and_not_from_under_a_dialog() {
    let (_sb, ui, rx) = window();
    activate(&ui, 1, HarnessLook::default(), 11);
    strip(&ui, vec![tab(1, "one"), tab(2, "two"), tab(3, "three")], 1);
    for page in 0..PageId::ALL.len() as i32 {
        ui.global::<crate::Nav>().invoke_navigate(page);
        wait();
        rx.try_iter().count();
        chord(&ui, "w", false);
        assert_eq!(asked(&rx), [(Target::Tab(TabId(1)), Some(Act::CloseFolder))], "Ctrl+W on page {page}");
        chord(&ui, "3", false);
        assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Activate(TabId(3)))), "Ctrl+3 on page {page}");
        chord(&ui, "T", true);
        assert_eq!(asked(&rx), [(Target::Folders, Some(Act::ReopenFolder))]);
        press(&ui, Key::F5);
        assert_eq!(asked(&rx), [(Target::Tab(TabId(1)), Some(Act::Reload))], "F5 on page {page}");
    }
    if !cfg!(target_os = "macos") {
        // Round the corner, both ways.
        chord(&ui, "\u{19}", true);
        assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Activate(TabId(3)))));
        chord(&ui, "\t", false);
        assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::Activate(TabId(2)))));
    }
    let d = ui.global::<Dialogs>();
    chord(&ui, "o", false);
    assert_eq!(d.get_open(), "repo");
    for open in ["repo", "confirm", "steps"] {
        d.set_open(open.into());
        wait();
        rx.try_iter().count();
        chord(&ui, "w", false);
        chord(&ui, "2", false);
        assert_eq!(rx.try_iter().filter(|m| !matches!(m.cmd, Cmd::Page(_))).count(), 0, "a shortcut worked under the dialog {open}");
        d.set_open("".into());
        wait();
    }
    chord(&ui, ",", false);
    assert_eq!(ui.global::<crate::Nav>().get_page(), 7, "the keys did not come back after a dialog");
}

fn entries(kind: &str, key: &str, ui: &AppWindow) -> Vec<hv_core::view::actions::Entry> {
    use hv_core::view::actions::{Facts, menu};
    let snap = hv_core::snapshot::Snapshot::empty();
    let env = hv_core::view::Env::new(std::sync::Arc::new(hv_core::config::Config::default()));
    let tabs: Vec<Tab> = ui.global::<crate::TabsState>().get_tabs().iter().map(|t| tab(t.id.parse().unwrap(), &t.name)).collect();
    let (states, skills) = Default::default();
    let f = Facts { tabs: &tabs, active: Some(TabId(1)), can_reopen: false, page: PageId::Harness, snap: &snap, states: &states, skills: &skills, env: &env };
    menu(&Target::parse(kind, key).unwrap(), &f)
}

#[test]
fn a_menu_opens_inside_the_window_says_why_not_and_does_what_is_chosen() {
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(800.0, 600.0));
    activate(&ui, 1, HarnessLook::default(), 11);
    strip(&ui, vec![tab(1, "one"), tab(2, "two")], 1);
    let line = |label: &str| ElementHandle::find_by_accessible_label(&ui, label).find(|e| e.accessible_role() == Some(AccessibleRole::ListItem));
    let open = |at| {
        let entries = entries("tab", "1", &ui);
        crate::app::handle(&ui, Out::Menu { tab: Some(TabId(1)), entries, at });
        wait();
    };
    // For a folder that left the screen since: nothing opens.
    crate::app::handle(&ui, Out::Menu { tab: Some(TabId(2)), entries: entries("tab", "1", &ui), at: (0.0, 0.0) });
    wait();
    assert!(line("Close the others").is_none(), "a menu of another folder opened");

    open((790.0, 590.0));
    // Ctrl+Shift+T, or Shift and Command on macOS.
    let reopen = format!("Reopen the folder closed last, {}", hv_core::view::actions::Act::ReopenFolder.spec().keys.unwrap().shown());
    let last = line(&reopen).expect("the menu is not shown, or without the shortcut");
    assert_eq!(last.accessible_enabled(), Some(false));
    assert_eq!(last.accessible_description().as_deref(), Some("No folder was closed since the app started."));
    for e in [line("Reload, F5").unwrap(), last] {
        let (p, s) = (e.absolute_position(), e.size());
        assert!(p.x >= 0.0 && p.y >= 0.0 && p.x + s.width <= 800.0 && p.y + s.height <= 600.0, "a line is at {p:?}, {s:?}");
    }
    rx.try_iter().count();
    // An entry that is not possible does nothing and stays; one that is does it and goes.
    line(&reopen).unwrap().invoke_accessible_default_action();
    assert!(line("Reload, F5").is_some());
    line("Close the others").unwrap().invoke_accessible_default_action();
    wait();
    assert!(rx.try_iter().any(|m| matches!(m.cmd, Cmd::CloseOthers { keep: TabId(1), right: false })));
    assert!(line("Reload, F5").is_none(), "the menu stayed open");

    // With the keyboard: the first line is chosen already, and Esc only closes.
    ui.global::<crate::InputMode>().set_keyboard(true);
    open((10.0, 40.0));
    press(&ui, Key::DownArrow);
    press(&ui, Key::Return);
    let copied = |act| crate::actions::HANDED.with(|h| h.borrow().iter().filter(|(a, _)| *a == act).map(|(_, t)| t.clone()).collect::<Vec<_>>());
    assert_eq!(copied(Act::CopyPath), ["/work/one"]);
    open((10.0, 40.0));
    rx.try_iter().count();
    press(&ui, Key::Escape);
    wait();
    assert!(line("Reload, F5").is_none() && rx.try_iter().count() == 0);
    // The keys are back where they were.
    chord(&ui, "w", false);
    assert_eq!(asked(&rx), [(Target::Tab(TabId(1)), Some(Act::CloseFolder))]);
}

#[test]
fn every_page_can_be_reached_at_every_size() {
    let (_sb, ui, _rx) = window();
    activate(&ui, 1, HarnessLook::default(), 11);
    strip(&ui, vec![Tab { has_plan: true, ..tab(1, "one") }], 1);
    let nav = ui.global::<crate::Nav>();
    let pages = ["Harness", "Assess", "Plan", "Maps", "Activity", "Operations", "Skills", "Settings", "About", "Compare", "Tools"];
    for (w, h) in [(360.0, 480.0), (480.0, 600.0), (640.0, 480.0), (1008.0, 480.0), (1440.0, 900.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, h));
        for (i, name) in pages.iter().enumerate() {
            nav.invoke_navigate(if i == 0 { 8 } else { 0 });
            wait();
            if w < 640.0 {
                assert!(!shown(&ui, AccessibleRole::Tab, name));
                labelled(&ui, AccessibleRole::Button, "Menu").invoke_accessible_default_action();
                wait();
            }
            let e = labelled(&ui, AccessibleRole::Tab, name);
            assert!(e.absolute_position().y + e.size().height <= h, "{name} is below a {w} x {h} window");
            click(&ui, &e, slint::platform::PointerEventButton::Left);
            wait();
            assert_eq!(nav.get_page(), i as i32, "{name} at {w} x {h}");
        }
    }
    // A newer version shows on the way to it, also in the narrow window.
    ui.global::<crate::UpdateNews>().set_state("available".into());
    assert!(shown(&ui, AccessibleRole::Tab, "About Update"));
    ui.window().set_size(slint::LogicalSize::new(480.0, 600.0));
    wait();
    assert!(shown(&ui, AccessibleRole::Button, "Menu (Update)"));
    // One that is installed and waits is told apart from it.
    ui.global::<crate::UpdateNews>().set_state("restart".into());
    assert!(shown(&ui, AccessibleRole::Button, "Menu (Restart)"));
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    wait();
    assert!(shown(&ui, AccessibleRole::Tab, "About Restart"));
}

/// Issue #113: the button on About asks what a closing window asks, has the folders written down,
/// and closes the window only when the new program runs.
#[test]
fn restarting_loses_nothing_and_a_program_that_does_not_start_keeps_the_window() {
    let (_sb, ui, rx) = window();
    let tabs = |running, draft| Out::Tabs { tabs: vec![Tab { running, draft, ..tab(1, "one") }], active: Some(TabId(1)) };
    let asked_to_save = |rx: &Receiver<Mail>| rx.try_iter().filter(|m| matches!(m.cmd, Cmd::SaveSession)).count();
    show_preset(&ui, "about", "installed");
    crate::app::handle(&ui, tabs(false, false));
    assert!(shown(&ui, AccessibleRole::Text, "99.1.0 is installed. Restart to use it."));
    let press = |ui: &AppWindow| labelled(ui, AccessibleRole::Button, "Restart").invoke_accessible_default_action();
    let a = ui.global::<crate::AboutState>();

    // An unsaved edit: the question of a closing window, and no restart.
    crate::app::handle(&ui, tabs(false, true));
    rx.try_iter().count();
    press(&ui);
    let sent: Vec<Mail> = rx.try_iter().collect();
    assert!(sent.iter().any(|m| matches!(m.cmd, Cmd::Page(PageMsg::Editors(Msg::Close)))));
    assert!(!sent.iter().any(|m| matches!(m.cmd, Cmd::SaveSession)) && !a.get_restarting());

    // A running operation: a restart and a closing window both ask, and Cancel leaves all as it is.
    crate::app::handle(&ui, tabs(true, false));
    let c = ui.global::<ConfirmDialogState>();
    for title in ["Close Harness View?", "Restart Harness View?"] {
        if title.starts_with("Close") {
            ui.window().dispatch_event(WindowEvent::CloseRequested);
        } else {
            press(&ui);
        }
        assert!(ui.window().is_visible(), "closed over a running operation");
        assert_eq!((ui.global::<Dialogs>().get_open().as_str(), c.get_title().as_str()), ("confirm", title));
        assert!(c.get_message().contains("one"));
        c.invoke_cancelled();
        assert_eq!((ui.global::<Dialogs>().get_open().as_str(), asked_to_save(&rx), a.get_restarting()), ("", 0, false));
    }
    press(&ui);
    c.invoke_accepted();
    assert!(asked_to_save(&rx) == 1 && a.get_restarting());
    wait();
    assert!(ElementHandle::find_by_accessible_label(&ui, "Restart").all(|e| e.accessible_role() != Some(AccessibleRole::Button)), "it can be pressed twice");

    // The folders were not written, or the new program did not start: this window stays and says so.
    for step in ["disk full", "it did not start"] {
        let failed = Err(step.to_string());
        if step == "disk full" { crate::restart::saved(&ui, failed) } else { crate::restart::started(&ui, failed) }
        assert!(ui.window().is_visible() && !a.get_restarting());
        assert!(ui.global::<crate::TabsState>().get_notice().contains(step));
    }
    // It started, but something was typed meanwhile: that is asked about before this one goes.
    crate::app::handle(&ui, tabs(false, true));
    crate::restart::started(&ui, Ok(()));
    assert!(ui.window().is_visible(), "an edit was lost");
    crate::app::handle(&ui, tabs(false, false));
    crate::restart::started(&ui, Ok(()));
    assert!(!ui.window().is_visible());
}

#[test]
fn a_page_title_stands_at_the_same_place_on_every_page() {
    let (_sb, ui, _rx) = window();
    for w in [480.0, 1024.0, 1700.0] {
        ui.window().set_size(slint::LogicalSize::new(w, 1100.0));
        let mut at = Vec::new();
        for (page, title) in [("harness", "Harness"), ("maps", "Maps"), ("operations", "Operations"), ("skills", "Skills"), ("settings", "Settings"), ("about", "About"), ("compare", "Compare"), ("tools", "Tools")] {
            crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, page, "normal")));
            wait();
            let e = labelled(&ui, AccessibleRole::Text, title);
            at.push((page, e.absolute_position().x, e.absolute_position().y, e.size().height));
        }
        assert!(at.iter().all(|a| (a.1, a.2, a.3) == (at[0].1, at[0].2, at[0].3)), "{at:?}");
        // Two columns from 1600 px, and of the same width.
        let of = |label: &str| {
            crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "settings", "normal")));
            wait();
            let e = labelled(&ui, AccessibleRole::Groupbox, label);
            (e.absolute_position().x, e.size().width)
        };
        let (left, right) = (of("Language"), of("Check for updates"));
        assert!((left.1 - right.1).abs() < 1.0, "{left:?} {right:?}");
        assert_eq!(right.0 > left.0 + left.1, w >= 1600.0, "{left:?} {right:?} at {w}");
    }
}

#[test]
fn an_action_does_what_its_button_does() {
    use hv_core::view::actions::Entry;
    use hv_core::view::harness::Msg as Graph;
    let (_sb, ui, rx) = window();
    activate(&ui, 1, HarnessLook::default(), 11);
    strip(&ui, vec![tab(1, "one"), tab(2, "two")], 1);
    let entry = |act: Act, arg: &str| {
        let of = entries("row", "x", &ui).remove(0);
        Entry { act, arg: arg.into(), ..of }
    };
    let run = |act: Act, arg: &str| {
        rx.try_iter().count();
        crate::actions::run(&ui, &entry(act, arg));
        wait();
        rx.try_iter().map(|m| m.cmd).collect::<Vec<_>>()
    };
    let graph = |sent: Vec<Cmd>| sent.into_iter().find_map(|c| if let Cmd::Page(PageMsg::Harness(m)) = c { Some(m) } else { None });
    let edit = |sent: Vec<Cmd>| sent.into_iter().find_map(|c| if let Cmd::Page(PageMsg::Editors(m)) = c { Some(m) } else { None });
    assert!(matches!(edit(run(Act::EditSeat, "agent:a")), Some(Msg::OpenRoster(id)) if id == "agent:a"));
    assert!(matches!(edit(run(Act::SwitchOff, "agent:a")), Some(Msg::Toggle(id)) if id == "agent:a"));
    assert!(matches!(graph(run(Act::HideKind, "rule")), Some(Graph::ShowKind(k, false)) if k == "rule"));
    assert!(matches!(graph(run(Act::CollapseAll, "")), Some(Graph::FoldAll(true))));
    assert!(matches!(graph(run(Act::ArrangeAgain, "")), Some(Graph::Arrange)));
    assert!(matches!(run(Act::MoveRight, "1")[..], [Cmd::Move { tab: TabId(1), to: 1 }]));
    let h = ui.global::<crate::HarnessState>();
    h.set_touched(true);
    run(Act::Fit, "");
    assert!(!h.get_touched(), "the graph was not fitted");
    ui.global::<crate::Nav>().invoke_navigate(1);
    run(Act::ShowInHarness, "agent:app-dev");
    assert_eq!((ui.global::<crate::Nav>().get_page(), ui.global::<crate::Selection>().get_node().as_str()), (0, "agent:app-dev"));
    // Not possible: nothing is done, and it says why.
    rx.try_iter().count();
    crate::app::handle(&ui, Out::Act { tab: Some(TabId(1)), entry: Entry { why: "Not now.".into(), ..entry(Act::SwitchOff, "agent:a") } });
    assert_eq!((rx.try_iter().count(), ui.global::<crate::TabsState>().get_notice().as_str()), (0, "Not now."));
    // A file is shown where it is, never opened: the path goes to the file manager as it is.
    run(Act::Reveal, "/work/one/a b.sh");
    crate::actions::HANDED.with(|h| assert_eq!(h.borrow().last(), Some(&(Act::Reveal, "/work/one/a b.sh".to_string()))));
}

#[test]
fn a_right_click_on_the_graph_asks_for_a_menu_and_leaves_the_graph_as_it_is() {
    use slint::platform::PointerEventButton as Button;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    activate(&ui, 1, HarnessLook::default(), 11);
    let h = ui.global::<crate::HarnessState>();
    let was = (h.get_pan_x(), h.get_pan_y(), h.get_zoom(), h.get_selected());
    rx.try_iter().count();
    let (mut nodes, mut ground, mut others) = (0, 0, 0);
    // All over the graph, with the button moved a little while it is down.
    for x in (180..1400).step_by(40) {
        for y in (260..800).step_by(20) {
            let position = slint::LogicalPosition::new(x as f32, y as f32);
            let moved = slint::LogicalPosition::new(x as f32 + 9.0, y as f32 + 9.0);
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: Button::Right });
            ui.window().dispatch_event(WindowEvent::PointerMoved { position: moved });
            ui.window().dispatch_event(WindowEvent::PointerReleased { position: moved, button: Button::Right });
        }
    }
    for m in rx.try_iter() {
        match m.cmd {
            Cmd::Menu { target: Target::Node(id), .. } if !id.is_empty() => nodes += 1,
            Cmd::Menu { target: Target::Canvas, .. } => ground += 1,
            Cmd::Page(PageMsg::Harness(_)) => others += 1,
            _ => {}
        }
    }
    assert!(nodes > 0 && ground > 0, "{nodes} menus of a node, {ground} of the canvas");
    assert_eq!(others, 0, "a right click did something to the graph");
    assert!((h.get_pan_x(), h.get_pan_y(), h.get_zoom(), h.get_selected()) == was, "the graph moved, or a node was selected");
}

#[test]
fn the_rows_of_the_list_have_the_menus_of_what_they_are() {
    use slint::platform::PointerEventButton as Button;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "harness", "tree")));
    (0..4).for_each(|_| i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20)));
    let asked = || -> Vec<Target> { rx.try_iter().filter_map(|m| if let Cmd::Menu { target, .. } = m.cmd { Some(target) } else { None }).collect() };
    let click = |name: &str, button| {
        let e = ElementHandle::find_by_element_type_name(&ui, "FileLine").find(|e| e.accessible_label().is_some_and(|l| l.starts_with(&unbroken(name)))).unwrap();
        let position = slint::LogicalPosition::new(e.absolute_position().x + 60.0, middle(&e));
        ui.window().dispatch_event(WindowEvent::PointerMoved { position });
        ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    asked();
    click("load-testing/SKILL.md, skill", Button::Right);
    assert_eq!(asked(), [Target::Node("skill:load-testing".into())]);
    // The keyboard is on the row the menu was of; at the top is a folder, which is a path.
    press(&ui, Key::Menu);
    assert_eq!(asked(), [Target::Node("skill:load-testing".into())]);
    press(&ui, Key::Home);
    press(&ui, Key::Menu);
    assert_eq!(asked(), [Target::File(".claude/".into())]);
    // A right click opens a menu and nothing else.
    rx.try_iter().count();
    press(&ui, Key::End);
    press(&ui, Key::Home);
    click(".claude/: ", Button::Right);
    assert!(harness_msgs(&rx).is_empty(), "a right click opened or closed the folder");
}

#[test]
fn a_skill_copy_and_the_node_in_the_pane_have_their_menu_without_a_mouse() {
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 2400.0));
    let menus = |page: &str, state: &str| {
        crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, page, state)));
        wait();
        rx.try_iter().count();
        let all: Vec<_> = ElementHandle::find_by_element_type_name(&ui, "MenuArea").collect();
        for e in &all {
            assert!(e.accessible_label().unwrap().len() > "Menu of ".len());
            e.invoke_accessible_default_action();
        }
        asked(&rx).into_iter().map(|(t, _)| t).collect::<Vec<_>>()
    };
    let copies = menus("skills", "normal");
    assert!(copies.len() > 1 && copies.iter().all(|t| matches!(t, Target::Copy(k) if !k.is_empty())), "{copies:?}");
    assert!(matches!(&menus("detail", "normal")[..], [Target::Node(id)] if !id.is_empty()));
}

/// The file a finding or a task is about, and each rule to fix first, have their menu too, by the
/// name on disk and without the line number.
#[test]
fn the_files_in_the_details_and_the_rules_to_fix_first_have_their_menu() {
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 1600.0));
    let menus = |page: &str, state: &str| {
        show_preset(&ui, page, state);
        rx.try_iter().count();
        for e in ElementHandle::find_by_element_type_name(&ui, "MenuArea").collect::<Vec<_>>() {
            e.invoke_accessible_default_action();
        }
        asked(&rx).into_iter().map(|(t, _)| t).collect::<Vec<_>>()
    };
    let rules: Vec<Target> = assess_preset("normal").fix_first.iter().map(|f| Target::Rule(f.rubric.clone())).collect();
    assert!(!rules.is_empty());
    assert_eq!(menus("assess", "normal"), rules);
    let place = assess_preset("selected").detail.unwrap().finding.evidence;
    assert_eq!(place, ".claude/settings.json:23");
    assert_eq!(menus("assess", "selected"), [Target::File(".claude/settings.json".into())]);
    assert_eq!(menus("plan", "task"), [Target::File("docs/tasks/active/TASK-01.md".into())]);
}

/// The widths of the columns of the table on screen, by the cells of its first line.
fn column_widths(ui: &AppWindow) -> Vec<f32> {
    let mut cells: Vec<_> = ElementHandle::find_by_element_id(ui, "DataTable::cell")
        .map(|e| (e.absolute_position(), e.size().width))
        .filter(|(_, w)| *w > 0.0)
        .collect();
    let top = cells.iter().map(|(p, _)| p.y).fold(f32::MAX, f32::min);
    cells.retain(|(p, _)| p.y < top + 1.0);
    cells.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    cells.into_iter().map(|(_, w)| w).collect()
}

/// Text is cut only when the space has run out: whatever a table has more than its short values need
/// goes to its main column. Every table of the app is asked.
#[test]
fn the_main_column_of_every_table_takes_all_the_room_that_is_left() {
    let (_sb, ui, _rx) = window();
    for (page, state, columns, main) in [
        ("plan", "board", 4, 1),
        ("assess", "findings", 5, 1),
        ("assess", "compare", 3, 1),
        ("activity", "normal", 6, 2),
        ("activity", "verdicts", 4, 0),
        ("skills", "plan", 2, 0),
        ("compare", "normal", 5, 0),
        ("operations", "normal", 4, 1),
        ("operations", "runs", 4, 0),
        ("tools", "normal", 5, 2),
    ] {
        let at = |width: f32| {
            ui.window().set_size(slint::LogicalSize::new(width, 900.0));
            show_preset(&ui, page, state);
            column_widths(&ui)
        };
        // The operations have two columns of sentences, which are whole side by side from about 2200 px.
        let from = if (page, state) == ("operations", "normal") { 2600.0 } else { 1700.0 };
        let (small, large) = (at(from), at(from + 300.0));
        assert_eq!((small.len(), large.len()), (columns, columns), "{page}:{state}");
        for (i, (a, b)) in small.iter().zip(&large).enumerate() {
            if i == main {
                assert!(b > &(a + 50.0), "{page}:{state}: the main column got {} px of the new room", b - a);
            } else {
                assert!((a - b).abs() < 1.0, "{page}:{state}: column {i} went from {a} to {b} px, the main one was to get that");
            }
        }
    }
}

/// A column of short values is as wide as the longest one on this page, not on another.
#[test]
fn a_long_value_on_another_page_takes_nothing_from_the_titles_here() {
    use hv_core::table::{view, Query, Row};
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "assess", "findings");
    let table = crate::table::Table::default();
    let widths = |status_here: &str, status_later: &str| {
        let row = |i: usize| Row {
            key: format!("T-{i}"),
            cells: [format!("T-{i:02}"), "a title that is a paragraph ".repeat(20), if i == 55 { status_later } else { status_here }.into(), "dev".into(), "here".into()].into(),
            rank: i as i64,
            ..Row::default()
        };
        let v = view(&(0..60).map(row).collect::<Vec<_>>(), &Query::default(), 50);
        ui.global::<crate::AssessState>().set_findings(table.data(&v, &[], 1));
        pass(20);
        column_widths(&ui)
    };
    let short = widths("Active", "Active");
    assert_eq!(short.len(), 5);
    assert_eq!(widths("Active", "Done, and the task file says it is Active"), short);
    // On this page it is shown whole, and the title gives the room.
    let long = widths("Done, and the task file says it is Active", "Active");
    assert!(long[2] > short[2] + 50.0 && long[1] < short[1] - 50.0, "{short:?} {long:?}");
}

/// Where the main column and another one do not fit side by side in a narrow window, the main one has
/// the whole first line of its row and the short values stand under it, inside the table.
#[test]
fn a_narrow_table_gives_the_main_column_a_line_of_its_own() {
    let (_sb, ui, _rx) = window();
    let place = |e: &ElementHandle| (e.absolute_position().x, e.absolute_position().y, e.size().width);
    for (page, state, main, under) in [("assess", "findings", 1, 1), ("compare", "normal", 0, 2), ("operations", "normal", 0, 1), ("tools", "normal", 0, 3)] {
        let at = |width: f32| {
            ui.window().set_size(slint::LogicalSize::new(width, 2400.0));
            show_preset(&ui, page, state);
            let table = place(&ElementHandle::find_by_element_type_name(&ui, "DataTable").next().unwrap_or_else(|| panic!("no table on {page}")));
            let cells: Vec<_> = ElementHandle::find_by_element_id(&ui, "DataTable::cell").map(|e| place(&e)).filter(|c| c.2 > 0.0).collect();
            (table, cells)
        };
        let (table, cells) = at(375.0);
        let row = &cells[..=under];
        let first = row[main];
        assert!(first.2 > table.2 - 100.0, "{page}: the main column has {} of {} px", first.2, table.2);
        for (i, c) in row.iter().enumerate().filter(|(i, _)| *i != main) {
            assert!(c.1 > first.1 + 10.0, "{page}: column {i} is beside the main one");
            assert!(c.0 + c.2 <= table.0 + table.2 + 0.5, "{page}: column {i} leaves the table");
        }
        // The next row starts under both lines.
        assert!(cells[under + 1].1.max(cells[under + 1 + main].1) > row.iter().map(|c| c.1).fold(0.0, f32::max) + 10.0, "{page}: rows overlap");
        // With room for all of them there is one line.
        let (_, cells) = at(1440.0);
        assert!((cells[0].1 - cells[1].1).abs() < 1.0, "{page}: two lines in a wide window");
    }
}

#[test]
fn a_clean_up_is_chosen_confirmed_and_undone_from_the_page() {
    use crate::jobs::skills::Job;
    use hv_core::view::skills::Msg as Skills;
    let (_sb, ui, rx) = window();
    let jobs = pages::skills::jobs_asked_for();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 2400.0));
    let show = |state: &str| {
        show_preset(&ui, "skills", state);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    };
    let asked = || {
        let sent = rx.try_iter().filter_map(|m| if let Cmd::Page(PageMsg::Skills(m)) = m.cmd { Some(m) } else { None });
        sent.filter(|m| matches!(m, Skills::Choose(..) | Skills::ReplaceLocal(..) | Skills::Confirmed)).collect::<Vec<_>>()
    };
    let press = |label: &str| labelled(&ui, AccessibleRole::Button, label).invoke_accessible_default_action();
    show("copies");
    press("Clean up...");
    assert!(matches!(jobs.try_iter().last(), Some(Job::LookToClean { .. })));
    // Only the proposed folder goes, and none before the button is pressed.
    show("clean");
    asked();
    let g = ui.global::<crate::SkillsState>();
    use slint::Model;
    let copies: Vec<_> = g.get_plan_copies().iter().collect();
    let changed = copies.iter().position(|c| c.path.contains("example")).unwrap();
    g.invoke_set_replace_local(changed as i32, true);
    assert!(asked().is_empty(), "a copy with the user's own changes was chosen");
    assert!(jobs.try_iter().next().is_none());
    press("Move 1 copy away");
    assert!(matches!(&asked()[..], [Skills::Confirmed]));
    let Some(Job::Clean(dirs)) = jobs.try_iter().last() else { panic!("nothing was confirmed") };
    assert_eq!(dirs, [std::path::PathBuf::from("/home/user/.codex/skills/harness-bootstrap")]);
    // Another choice is the clean-up's, not that of an update.
    show("clean");
    let other = copies.iter().position(|c| c.path.contains(".agents")).unwrap();
    g.invoke_set_replace_local(other as i32, true);
    assert!(matches!(&asked()[..], [Skills::Choose(d, true)] if d.to_string_lossy().contains(".agents")));
    // The command is copied with plain hyphens and drawn with ones that do not break.
    let c = copies.iter().find(|c| !c.command.is_empty()).unwrap();
    assert!(c.command.is_ascii() && c.command_text != c.command);
    // Back again, and for good only after its own question.
    show("copies");
    labelled(&ui, AccessibleRole::Button, "Put back").invoke_accessible_default_action();
    assert!(matches!(jobs.try_iter().last(), Some(Job::PutBack(id)) if id == "2"));
    press("Delete them for good...");
    let c = ui.global::<ConfirmDialogState>();
    assert_eq!((ui.global::<Dialogs>().get_open().as_str(), c.get_items().row_count()), ("confirm", 2));
    assert!(jobs.try_iter().next().is_none(), "deleted before the question was answered");
    c.invoke_cancelled();
    assert!(jobs.try_iter().next().is_none() && ui.global::<Dialogs>().get_open() == "");
    press("Delete them for good...");
    c.invoke_accepted();
    assert!(matches!(jobs.try_iter().last(), Some(Job::Empty(ids)) if ids == ["2", "1"]));
}

#[test]
fn a_path_the_maps_page_has_no_room_for_is_whole_in_its_tooltip() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(480.0, 900.0));
    crate::state::with(|st| assert!(crate::dev::apply_preset(&ui, st, "maps", "normal")));
    let m = ui.global::<crate::MapsState>();
    let hover = |path: &str| {
        let wait = |ms| i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
        // The pointer leaves before another path is selected, as it does for a click elsewhere.
        ui.window().dispatch_event(WindowEvent::PointerMoved { position: slint::LogicalPosition::new(1.0, 1.0) });
        wait(50);
        m.set_selected("file".into());
        m.set_selected_label(path.into());
        wait(50);
        let e = ElementHandle::find_by_element_id(&ui, "MapsPage::chosen").next().expect("the selected path");
        let position = slint::LogicalPosition::new(e.absolute_position().x + 5.0, middle(&e));
        ui.window().dispatch_event(WindowEvent::PointerMoved { position });
        (0..4).for_each(|_| wait(300));
        let t = ui.global::<crate::TipHost>();
        if t.get_shown() { t.get_text().to_string() } else { String::new() }
    };
    let long = format!("src/{}end.rs", "a-folder/".repeat(20));
    assert_eq!(hover(&long), long);
    assert_eq!(hover("src/a.rs"), "", "a path in full needs no tooltip");
}

fn plan_msgs(rx: &Receiver<Mail>) -> Vec<hv_core::view::plan::Msg> {
    rx.try_iter().filter_map(|m| if let Cmd::Page(PageMsg::Plan(m)) = m.cmd { Some(m) } else { None }).collect()
}

/// Of a plan of thousands of rows only those on screen are built, and one far down comes into view.
#[test]
fn the_tree_of_the_plan_builds_only_the_rows_in_view() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "plan", "open");
    let Some(Built::Plan(mut v)) = hv_core::view::preset("plan", "open").unwrap().into_iter().find(|v| matches!(v, Built::Plan(_))) else { panic!() };
    v.tree.rows = v.tree.rows.iter().cycle().take(3000).cloned().enumerate().map(|(i, r)| hv_core::view::plan::tree::Row { name: format!("row {i}"), ..r }).collect();
    let show = |at| {
        let v = hv_core::view::plan::View { at, ..v.clone() };
        crate::state::with(|st| pages::plan::apply(&ui, st, v));
        (0..4).for_each(|_| pass(20));
        ElementHandle::find_by_element_type_name(&ui, "PlanLine").filter_map(|e| e.accessible_label()).collect::<Vec<_>>()
    };
    let rows = show(None);
    assert!(rows.len() > 5 && rows.len() < 60, "{} rows are built", rows.len());
    assert!(show(Some(2500)).iter().any(|l| l.contains("row 2500")), "the chosen row is not in view");
}

/// A long title takes more lines and is never cut, and the row grows with it.
#[test]
fn a_long_title_of_the_plan_takes_the_lines_it_needs() {
    let (_sb, ui, _rx) = window();
    show_preset(&ui, "plan", "open");
    let Some(Built::Plan(mut v)) = hv_core::view::preset("plan", "open").unwrap().into_iter().find(|v| matches!(v, Built::Plan(_))) else { panic!() };
    v.tree.rows.iter_mut().for_each(|r| r.title = "paging to exhaustion, retry with a fallback ".repeat(8));
    crate::state::with(|st| pages::plan::apply(&ui, st, v.clone()));
    for width in [1440.0, 1024.0, 375.0] {
        ui.window().set_size(slint::LogicalSize::new(width, 900.0));
        (0..4).for_each(|_| pass(20));
        let rows = ElementHandle::find_by_element_type_name(&ui, "PlanLine").collect::<Vec<_>>();
        // One line is 40 at most; two lines are 48 in the narrower letters of macOS.
        assert!(rows.iter().all(|r| r.size().height > 44.0), "at {width}: {:?}", rows.iter().map(|r| r.size().height).collect::<Vec<_>>());
        let mut ends = rows.iter().map(|r| (r.absolute_position().y, r.size().height)).collect::<Vec<_>>();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(ends.windows(2).all(|w| (w[0].0 + w[0].1 - w[1].0).abs() < 1.0), "at {width} the rows stand on each other");
    }
    // The chosen row stays in view when the rows grow with less width.
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    v.tree.rows = v.tree.rows.iter().cycle().take(60).cloned().enumerate().map(|(i, r)| hv_core::view::plan::tree::Row { name: format!("row {i}."), ..r }).collect();
    v.at = Some(40);
    crate::state::with(|st| pages::plan::apply(&ui, st, v));
    for width in [1440.0, 1000.0, 700.0] {
        ui.window().set_size(slint::LogicalSize::new(width, 900.0));
        (0..4).for_each(|_| pass(20));
        let row = ElementHandle::find_by_element_type_name(&ui, "PlanLine").find(|e| e.accessible_label().is_some_and(|l| l.contains("row 40.")));
        let (y, h) = row.map(|e| (e.absolute_position().y, e.size().height)).unwrap_or((-1.0, 0.0));
        assert!(y > 100.0 && y + h <= 900.0, "at {width} the chosen row is at {y}, {h} high");
    }
}

/// The title has the room; with less of it the phase, the priority and the owner go, and in a narrow
/// window a row has two lines. The id and the status are there at every width.
#[test]
fn a_row_of_the_plan_gives_up_its_lesser_columns_first() {
    let (_sb, ui, _rx) = window();
    let headings = |width: f32| {
        ui.window().set_size(slint::LogicalSize::new(width, 900.0));
        show_preset(&ui, "plan", "no-phases");
        pass(20);
        ElementHandle::find_by_element_type_name(&ui, "ColumnHeader").filter(|e| e.size().width > 1.0 && e.size().height > 1.0).filter_map(|e| e.accessible_label()).map(|l| l.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(headings(1440.0), ["Task", "Title", "Status", "Owner", "Priority", "Phase"]);
    let row = |ui: &AppWindow| ElementHandle::find_by_element_type_name(ui, "PlanLine").next().unwrap().size().height;
    let wide = row(&ui);
    let few = headings(840.0);
    assert_eq!(few[..3], ["Task", "Title", "Status"]);
    assert!(headings(375.0).is_empty() && row(&ui) > wide + 10.0);
}

#[test]
fn the_tree_of_the_plan_works_from_the_keyboard() {
    use hv_core::view::plan::{tree::Col, Msg as Plan};
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "plan", "normal");
    labelled(&ui, AccessibleRole::Button, "Title").invoke_accessible_default_action();
    labelled(&ui, AccessibleRole::Button, "Expand all").invoke_accessible_default_action();
    assert!(matches!(&plan_msgs(&rx)[..], [Plan::Sort(Col::Title), Plan::FoldAll(true)]));
    let first = ElementHandle::find_by_element_type_name(&ui, "PlanLine").next().unwrap();
    let at = slint::LogicalPosition::new(first.absolute_position().x + 200.0, middle(&first));
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: at });
    for e in [WindowEvent::PointerPressed { position: at, button: slint::platform::PointerEventButton::Left }, WindowEvent::PointerReleased { position: at, button: slint::platform::PointerEventButton::Left }] {
        ui.window().dispatch_event(e);
    }
    // A click on a group closes it; the keyboard is there then.
    assert!(matches!(&plan_msgs(&rx)[..], [Plan::Fold(k, false)] if k == "phase:1"));
    press(&ui, Key::LeftArrow);
    assert!(matches!(&plan_msgs(&rx)[..], [Plan::Fold(k, false)] if k == "phase:1"));
    press(&ui, Key::DownArrow);
    press(&ui, Key::RightArrow);
    assert!(matches!(&plan_msgs(&rx)[..], [Plan::Fold(k, true)] if k == "task:TASK-01"));
    key(&ui, "\n");
    assert!(matches!(&plan_msgs(&rx)[..], [Plan::In(_), Plan::OpenLink(to)] if to.starts_with("hv:task/")));
    press(&ui, Key::Menu);
    pass(20);
    assert_eq!(asked(&rx).into_iter().map(|a| a.0).collect::<Vec<_>>(), [Target::Task("task:TASK-01".into())]);
}

/// What a fact names is a chip: a click goes there, a right click has the menu of it, and one that is
/// not in the harness is no button. In the head of a file as in the facts of a node.
#[test]
fn a_chip_of_the_facts_leads_to_what_it_names() {
    for head in [false, true] {
        a_chip_leads(head);
    }
}

fn a_chip_leads(head: bool) {
    use hv_core::view::facts::{Chip, Fact, Said};
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "detail", "normal");
    let gone = Chip { missing: "not here".into(), ..Chip::text("gone") };
    let facts = [Fact::new("skills", Said::Chips(vec![Chip::node("pdf", "skill:pdf", "skill"), gone]))];
    let rows = slint::ModelRc::new(slint::VecModel::from(pages::detail::fact_rows(&facts)));
    let d = ui.global::<crate::DetailState>();
    let (facts, rows) = if head { (Default::default(), rows) } else { (rows, Default::default()) };
    d.set_facts(facts);
    d.set_head(rows);
    pass(20);
    assert_eq!(shown(&ui, AccessibleRole::Groupbox, "Front matter"), head);
    assert!(shown(&ui, AccessibleRole::Button, "pdf") && !shown(&ui, AccessibleRole::Button, "gone") && shown(&ui, AccessibleRole::Text, "gone"));
    let chip = labelled(&ui, AccessibleRole::Button, "pdf");
    rx.try_iter().count();
    chip.invoke_accessible_default_action();
    assert_eq!(ui.global::<crate::Selection>().get_node(), "skill:pdf");
    let position = slint::LogicalPosition::new(chip.absolute_position().x + 10.0, middle(&chip));
    let button = slint::platform::PointerEventButton::Right;
    ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(asked(&rx).into_iter().map(|a| a.0).collect::<Vec<_>>(), [Target::Node("skill:pdf".into())]);
}

/// The links of the app in the plan as written and in the preview are clicked as text, and tell the
/// page where they lead.
#[test]
fn a_link_in_a_text_of_the_plan_goes_where_it_says() {
    use hv_core::view::plan::Msg;
    let (_sb, ui, rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 1600.0));
    show_preset(&ui, "plan", "written");
    let g = ui.global::<crate::PlanState>();
    let written: Vec<crate::MdBlock> = slint::Model::iter(&g.get_blocks()).collect();
    let clicked = |place: &str| {
        let body = ElementHandle::find_by_element_type_name(&ui, "FileBody").next().expect("no text");
        let (p, s) = (body.absolute_position(), body.size());
        rx.try_iter().count();
        for y in (0..(s.height as i32).min(1500 - p.y as i32)).step_by(10) {
            for x in (4..s.width as i32).step_by(12) {
                let position = slint::LogicalPosition::new(p.x + x as f32, p.y + y as f32);
                let button = slint::platform::PointerEventButton::Left;
                ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
                ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
                if plan_msgs(&rx).iter().any(|m| matches!(m, Msg::OpenLink(l) if l.starts_with("hv:"))) {
                    return;
                }
            }
        }
        panic!("no link in {place}");
    };
    clicked("the plan as written");
    show_preset(&ui, "plan", "task");
    // The file of the task in the fixture names nothing.
    g.set_detail_blocks(slint::ModelRc::new(slint::VecModel::from(written)));
    pass(20);
    clicked("the preview");
}

/// The parts of a table on the page: its own box, and each cell from left to right, row by row.
fn table_parts(ui: &AppWindow) -> (ElementHandle, Vec<ElementHandle>) {
    let table = ElementHandle::find_by_element_type_name(ui, "Table").next().expect("no table");
    let mut cells: Vec<_> = ElementHandle::find_by_element_type_name(ui, "TableCell").collect();
    cells.sort_by(|a, b| {
        let (a, b) = (a.absolute_position(), b.absolute_position());
        a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
    });
    (table, cells)
}

/// The widths of the columns in sight: a cell that is scrolled away is not among the elements.
fn columns(ui: &AppWindow) -> Vec<f32> {
    let cells = table_parts(ui).1;
    let top = cells[0].absolute_position().y;
    cells.iter().filter(|c| c.absolute_position().y == top).map(|c| c.size().width).collect()
}

/// Turn the wheel over the table with Shift held. macOS itself makes a sideways wheel of that, so
/// Slint turns the axes on the other systems only.
fn sideways(ui: &AppWindow, by: f32) {
    let at = table_parts(ui).0.absolute_position();
    let position = slint::LogicalPosition::new(at.x + 60.0, at.y + 20.0);
    let text: slint::SharedString = slint::platform::Key::Shift.into();
    let (delta_x, delta_y) = if cfg!(target_os = "macos") { (by, 0.0) } else { (0.0, by) };
    ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window().dispatch_event(WindowEvent::PointerScrolled { position, delta_x, delta_y });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text });
    pass(400);
}

/// Show `md` as the plan as written, in a pane of exactly this width.
fn table_in(ui: &AppWindow, md: &str, pane: f32) {
    let blocks = pages::detail::md_blocks(&hv_core::markdown::parse(md));
    ui.global::<crate::PlanState>().set_blocks(slint::ModelRc::new(slint::VecModel::from(blocks)));
    let mut size = 1000.0;
    // The navigation goes at some widths, so look again.
    for _ in 0..6 {
        ui.window().set_size(slint::LogicalSize::new(size, 900.0));
        pass(20);
        let off = pane - table_parts(ui).0.size().width;
        if off.abs() < 0.01 {
            return;
        }
        size += off;
    }
    panic!("no window gives a pane of {pane}");
}

/// A table is never wider than its pane while its longest words fit side by side, no word is broken,
/// and it is as wide as it likes where there is room (the owner lost the last column of one).
#[test]
fn a_table_shares_its_pane_and_moves_sideways_only_when_its_words_do_not_fit() {
    let (_sb, ui, _rx) = window();
    show_preset(&ui, "plan", "written");
    // Each table, the longest words of its columns, and the panes too narrow for those in every font.
    let tables: [(&str, &[&str], &[f32]); 4] = [
        (
            "| Source | How to retrieve | Use for |\n|--|--|--|\n| Cloudflare docs | `cloudflare-docs` search tool or `https://developers.cloudflare.com/` | Limits, pricing, API reference, compatibility dates/flags |\n| Product changelogs | `https://developers.cloudflare.com/changelog/` | Recent changes to limits, features, deprecations |\n",
            &["changelogs", "`cloudflare.com/`", "compatibility"],
            &[],
        ),
        ("| 項目 | 説明 |\n|--|--|\n| スコアカード | ハーネスの構成を確認し、見つかった問題を重要度の順に一覧で表示します。 |\n| 計画 | タスクの状態と担当のエージェントを表示します。 |\n", &["スコアカード", "エージェントを"], &[]),
        (
            "| One | Two | Three | Four |\n|--|--|--|--|\n| internationalization | misunderstandings here | characteristically | incomprehensibilities |\n",
            &["internationalization", "misunderstandings", "characteristically", "incomprehensibilities"],
            &[340.0, 420.0],
        ),
        ("| Key | Value |\n|--|--|\n| one | two |\n", &["one", "two"], &[]),
    ];
    for (md, words, narrow) in tables {
        // What a column needs for its longest word: a table of that word alone.
        let needs: Vec<f32> = words
            .iter()
            .map(|w| {
                table_in(&ui, &format!("| x |\n|--|\n| {w} |\n"), 900.0);
                table_parts(&ui).1[1].size().width
            })
            .collect();
        table_in(&ui, md, 1500.0);
        let likes = columns(&ui);
        for pane in [340.0, 420.0, 900.0] {
            table_in(&ui, md, pane);
            let (table, cells) = table_parts(&ui);
            let mut now = columns(&ui);
            if now.len() < words.len() {
                // The columns at the other end.
                sideways(&ui, -5000.0);
                let end = columns(&ui);
                now.extend(&end[end.len() - (words.len() - now.len())..]);
            }
            let sum: f32 = now.iter().sum();
            for (i, need) in needs.iter().enumerate() {
                assert!(now[i] >= need - 0.5, "{} is broken at {pane}: {} of {need}", words[i], now[i]);
            }
            // The letters of each system decide: the first table fits a pane of 340 on Windows, not on Linux.
            let least = needs.iter().sum::<f32>() + 2.0;
            let scrolls = least > pane;
            assert!(scrolls || !narrow.contains(&pane), "{words:?} fit {pane} with {least}");
            let bars = |ui: &AppWindow| ElementHandle::find_by_element_type_name(ui, "ScrollBar").filter(|b| b.size().height == 14.0 && b.absolute_position().y > table.absolute_position().y && b.absolute_position().y < table.absolute_position().y + table.size().height).count();
            assert_eq!(sum > pane, scrolls, "{words:?}: {sum} in {pane}");
            assert_eq!(bars(&ui), usize::from(scrolls), "{words:?} at {pane}");
            let low = cells.iter().map(|c| c.absolute_position().y + c.size().height).fold(0.0, f32::max);
            let bar = if scrolls { 14.0 } else { 0.0 };
            assert!(low <= table.absolute_position().y + table.size().height - bar + 0.5, "the last row is covered at {pane}");
            if likes.iter().sum::<f32>() + 2.0 <= pane {
                assert!(now.iter().zip(&likes).all(|(a, b)| (a - b).abs() < 0.5), "there is room for {likes:?} in {pane}, and it is {now:?}");
            } else if !scrolls {
                assert!(sum >= pane - 3.0, "{sum} of {pane} is used: {now:?}");
            }
        }
    }
    // A short column stays on its line while a long one can give way.
    let long = "word ".repeat(60);
    let md = |text: &str| format!("| Name | Text |\n|--|--|\n| two words | {text} |\n");
    table_in(&ui, &md("word"), 900.0);
    let first = table_parts(&ui).1[0].size().width;
    table_in(&ui, &md(&long), 420.0);
    assert!((table_parts(&ui).1[0].size().width - first).abs() < 0.5);
}

/// The wheel with Shift moves a table that is too wide sideways, to its last column and no further;
/// without Shift the page goes on scrolling over it.
#[test]
fn a_table_too_wide_for_its_pane_moves_by_the_wheel_with_shift() {
    let (_sb, ui, _rx) = window();
    show_preset(&ui, "plan", "written");
    let row = "| internationalization | misunderstandings | characteristically | incomprehensibilities |\n";
    table_in(&ui, &format!("| One | Two | Three | Four |\n|--|--|--|--|\n{}", row.repeat(60)), 420.0);
    let place = || {
        let (table, cells) = table_parts(&ui);
        let right = cells.iter().map(|c| c.absolute_position().x + c.size().width).fold(0.0, f32::max);
        (table.absolute_position(), table.size().width, cells[0].absolute_position(), right)
    };
    let (table, width, cell, _) = place();
    let position = slint::LogicalPosition::new(table.x + 100.0, table.y + 200.0);
    sideways(&ui, -40.0);
    let moved = place();
    assert!((moved.2.x - (cell.x - 40.0)).abs() < 0.5 && moved.0.y == table.y, "{} to {}", cell.x, moved.2.x);
    sideways(&ui, -5000.0);
    let end = place();
    assert!((end.3 - (table.x + width)).abs() < 3.0, "the last column ends at {} in {}", end.3, table.x + width);
    ui.window().dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: -60.0 });
    pass(400);
    assert!((place().0.y - (table.y - 60.0)).abs() < 0.5, "the page does not scroll over a table");
}

/// The head of a file loses nothing on the way to the window: an empty value says so, and a comment
/// and a nested block are there.
#[test]
fn the_head_of_a_file_is_shown_whole() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 1600.0));
    show_preset(&ui, "detail", "normal");
    let g = hv_core::model::Graph::default();
    let facts: Vec<_> = hv_core::frontmatter::fields("model: opus # the large one\nnone: []\nblank:\n# a remark\nhooks:\n  Stop: x\n").iter().map(|f| hv_core::view::facts::of_field(&g, "", f)).collect();
    ui.global::<crate::DetailState>().set_head(slint::ModelRc::new(slint::VecModel::from(pages::detail::fact_rows(&facts))));
    pass(20);
    for text in ["opus", "the large one", "empty list", "empty", "a remark"] {
        assert!(shown(&ui, AccessibleRole::Text, text), "{text}");
    }
    let blocks: Vec<_> = ElementHandle::find_by_element_type_name(&ui, "CodeView").filter_map(|e| e.accessible_label()).collect();
    assert!(blocks.iter().any(|l| l == "Hooks"), "{blocks:?}");
}

/// The window with the real worker behind it, as app.rs starts it, on the Harness page of the
/// fixture. The worker's answers come through the returned channel when nothing waits for them.
fn window_with_worker() -> (hv_core::testkit::Sandbox, AppWindow, crate::worker::Worker, Receiver<Out>) {
    window_with_worker_on(|_| {})
}

/// The same, on a fixture that `grow` has added to first.
fn window_with_worker_on(grow: impl Fn(&std::path::Path)) -> (hv_core::testkit::Sandbox, AppWindow, crate::worker::Worker, Receiver<Out>) {
    let sb = hv_core::testkit::Sandbox::new();
    let root = sb.repo("fixture");
    grow(&root);
    // Windows reports the first read of new directories as a change of them.
    hv_core::snapshot::SnapshotService::open(&root).unwrap();
    backend();
    let ui = AppWindow::new().unwrap();
    let answers = std::sync::Arc::new(crate::viewport::Answers::default());
    crate::viewport::answers(Some(answers.clone()));
    // The counts below must not depend on how fast this machine is.
    crate::viewport::patience(std::time::Duration::from_secs(20));
    let (otx, orx) = channel();
    let worker = crate::worker::Worker::spawn(hv_core::config::Config::default(), true, move |out| {
        if let Some(out) = answers.offer(out) {
            let _ = otx.send(out);
        }
    });
    let ctx = Ctx { tx: worker.tx.clone() };
    pages::wire(&ui, &ctx);
    crate::app::wire_shell(&ui, &ctx, true);
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.show().unwrap();
    ui.global::<crate::Nav>().set_page(PageId::Harness.index());
    ctx.send(Cmd::SetPage(PageId::Harness));
    ctx.send(Cmd::Open(root));
    (sb, ui, worker, orx)
}

/// Where every node of the graph is drawn, and how large.
fn picture(ui: &AppWindow) -> Vec<(String, [i32; 4])> {
    let mut nodes: Vec<_> = ElementHandle::find_by_element_type_name(ui, "GraphNode")
        .map(|e| {
            let (p, s) = (e.absolute_position(), e.size());
            (e.accessible_label().unwrap_or_default().to_string(), [p.x, p.y, s.width, s.height].map(|v| (v * 10.0).round() as i32))
        })
        .collect();
    nodes.sort();
    nodes
}

/// Maximising and restoring (ADR 0016): the worker is asked once, its one answer is on screen
/// before the first frame at the new size, and nothing moves after that. A second
/// question means a second picture, which is the jump a person sees.
#[test]
fn a_change_of_size_asks_the_worker_once_and_draws_one_picture() {
    let (_sb, ui, _worker, orx) = window_with_worker();
    let g = ui.global::<crate::HarnessState>();
    // What the worker sends when nothing waits for it, and time for the window to take it in.
    let settle = |ms: u64| {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        while std::time::Instant::now() < end {
            for out in orx.try_iter() {
                crate::app::handle(&ui, out);
            }
            pass(20);
            let _ = picture(&ui);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let start = std::time::Instant::now();
    while !(g.get_status() == 2 && !picture(&ui).is_empty()) {
        assert!(start.elapsed().as_secs() < 30, "the fixture's graph never came");
        settle(50);
    }
    settle(400);
    assert!(!g.get_quiet(), "every line is drawn until the user chooses otherwise");
    let mut seen = Vec::new();
    for (w, h) in [(2048.0, 1113.0), (1280.0, 800.0), (2048.0, 1113.0), (1280.0, 800.0)] {
        let before = picture(&ui);
        crate::dev::VIEWPORTS.set(0);
        crate::dev::APPLIED.set(0);
        ui.window().set_size(slint::LogicalSize::new(w, h));
        // What runs before the first frame at the new size, and nothing else.
        pass(1);
        let first = picture(&ui);
        assert_ne!(first, before, "{w}x{h}: the graph did not follow the window");
        assert_eq!((crate::dev::VIEWPORTS.get(), crate::dev::APPLIED.get()), (1, 1), "{w}x{h}: questions to the worker and answers shown before the first frame");
        settle(300);
        assert_eq!(picture(&ui), first, "{w}x{h}: the picture moved after its first frame");
        assert_eq!((crate::dev::VIEWPORTS.get(), crate::dev::APPLIED.get()), (1, 1), "{w}x{h}: questions to the worker and answers shown in all");
        seen.push(first);
    }
    assert_eq!((&seen[0], &seen[1]), (&seen[2], &seen[3]), "the same size gives the same picture");
    crate::viewport::answers(None);
}

/// The lines of the graph have no animation of their own (ADR 0016): one on every line starts with
/// every new set of lines from the worker, and the GPU renderer then draws the whole window for
/// each of its steps, with nothing moving. The pulse of a trace is one property of the canvas.
#[test]
fn the_lines_of_the_graph_carry_no_animation_of_their_own() {
    let canvas = include_str!("../ui/graph/canvas.slint");
    let lines = canvas.split_once("for e in root.edges: Path {").expect("the lines of the canvas").1;
    let lines = &lines[..lines.find("\n            }").expect("the end of a line")];
    assert!(!lines.contains("animate"), "a line of the graph animates:\n{lines}");
    assert!(canvas.contains("animate lit {"), "the pulse of a trace has no animation left");
}

/// No scroll bar animates (ADR 0016). The thumb of the std-widgets bar animates its length, and
/// the GPU renderer draws the whole window for every step: seven or eight frames after each change
/// of the window's size, with nothing moving. So the bar is ours (`common/scroll.slint`), it has no
/// animation, no page takes the std-widgets `ScrollView`, and a std-widgets `ListView` hides its
/// own bar. The testing backend does not say that an animation runs, so the source is what is held.
#[test]
fn no_scroll_bar_animates() {
    fn walk(dir: &std::path::Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("the ui folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "slint") {
                found.push((path.display().to_string(), std::fs::read_to_string(&path).expect("a slint file")));
            }
        }
    }
    let mut files = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui"), &mut files);
    assert!(files.len() > 40, "the ui folder was not read: {} files", files.len());
    let mut bars = 0;
    for (name, text) in &files {
        let std_names: Vec<&str> = text.lines().filter(|l| l.contains("\"std-widgets.slint\"")).flat_map(|l| l.split(|c: char| !c.is_alphanumeric())).collect();
        assert!(!std_names.contains(&"ScrollView"), "{name} takes the std-widgets ScrollView, whose thumb animates");
        if std_names.contains(&"ListView") {
            assert!(text.contains("vertical-scrollbar-policy: always-off;"), "{name} shows the bar of a std-widgets ListView, whose thumb animates");
        }
        if name.replace('\\', "/").ends_with("common/scroll.slint") {
            bars += 1;
            assert!(text.contains("export component ScrollBar") && text.contains("export component ScrollView"), "the scroll bar moved out of {name}");
            let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            assert!(!code.contains("animate"), "{name} animates");
        }
    }
    assert_eq!(bars, 1, "common/scroll.slint was not found");
}

/// The scroll bar of `common/scroll.slint` does what the std-widgets one did: the wheel scrolls
/// the page, a drag on the bar scrolls it by the share of the track, and neither goes past an end.
#[test]
fn a_page_scrolls_by_the_wheel_and_by_a_drag_on_its_bar() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 420.0));
    show_preset(&ui, "settings", "normal");
    let top = |ui: &AppWindow| labelled(ui, AccessibleRole::Groupbox, "Language").absolute_position().y;
    let start = top(&ui);
    let over_page = slint::LogicalPosition::new(700.0, 300.0);
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: over_page });
    ui.window().dispatch_event(WindowEvent::PointerScrolled { position: over_page, delta_x: 0.0, delta_y: -40.0 });
    let wheeled = top(&ui);
    assert!((start - wheeled - 40.0).abs() < 0.5, "the wheel moved the page from {start} to {wheeled}");
    // The bar is the last 14px of the page; a drag begins anywhere on it.
    let button = slint::platform::PointerEventButton::Left;
    let on_bar = |y: f32| slint::LogicalPosition::new(1440.0 - 7.0, y);
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: on_bar(200.0) });
    ui.window().dispatch_event(WindowEvent::PointerPressed { position: on_bar(200.0), button });
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: on_bar(230.0) });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position: on_bar(230.0), button });
    let dragged = top(&ui);
    assert!(dragged < wheeled - 30.0, "a drag of 30px on the bar moved the page from {wheeled} to {dragged}");
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: over_page });
    ui.window().dispatch_event(WindowEvent::PointerScrolled { position: over_page, delta_x: 0.0, delta_y: 100_000.0 });
    assert!((top(&ui) - start).abs() < 0.5, "the page went past its top: {} and not {start}", top(&ui));
    // To the end and back: an element that is scrolled out of view is not found, so the end is
    // told by the way back, which is as long as the way there.
    ui.window().dispatch_event(WindowEvent::PointerScrolled { position: over_page, delta_x: 0.0, delta_y: -100_000.0 });
    ui.window().dispatch_event(WindowEvent::PointerScrolled { position: over_page, delta_x: 0.0, delta_y: 20.0 });
    ui.window().dispatch_event(WindowEvent::PointerScrolled { position: over_page, delta_x: 0.0, delta_y: 100_000.0 });
    assert!((top(&ui) - start).abs() < 0.5, "the page did not come back from its end: {} and not {start}", top(&ui));
}

/// Seats, commands, rules and skills enough that the graph is wider and taller than a window.
fn many_files(root: &std::path::Path) {
    let claude = root.join(".claude");
    for i in 0..40 {
        let write = |rel: String, text: String| {
            let path = claude.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(format!("agents/seat-{i:02}.md"), format!("---\nname: seat-{i:02}\ndescription: Seat {i}.\nskills: far-{i:02}\n---\n\nUses the skill far-{i:02}.\n"));
        write(format!("commands/do-{i:02}.md"), format!("---\ndescription: Command {i}.\n---\n\nAsk seat-{i:02}.\n"));
        write(format!("rules/rule-{i:02}.md"), format!("# Rule {i}\n\nFor seat-{i:02}.\n"));
        write(format!("skills/far-{i:02}/SKILL.md"), format!("---\nname: far-{i:02}\ndescription: Skill {i}.\n---\n\n# Far {i}\n"));
    }
}

/// The picture on screen is the one of the part of the graph on screen, whatever came before and
/// in whatever order: a selection, a change of the window's size, a move, a zoom, the detail panel
/// opening and closing (ADR 0016). The worker makes a picture that will be fitted for its fitted
/// view and not for the one asked; while the canvas took its question for answered by that, a node
/// selected at the far end of a wide graph stood in a column without nodes.
#[test]
fn the_graph_on_screen_is_that_of_the_view_on_screen_after_any_order_of_changes() {
    use hv_core::layout::Viewport;
    let (sb, ui, worker, orx) = window_with_worker_on(many_files);
    let g = ui.global::<crate::HarnessState>();
    let canvas = |ui: &AppWindow| {
        let c = ElementHandle::find_by_element_type_name(ui, "GraphCanvas").next()?;
        Some((c.absolute_position(), c.size()))
    };
    let drain = |ui: &AppWindow| {
        let mut n = 0;
        for out in orx.try_iter() {
            crate::app::handle(ui, out);
            n += 1;
        }
        pass(20);
        // What a frame does: the canvas is laid out, so it sees its new size.
        let _ = canvas(ui);
        n
    };
    // Everything the worker says until it has done all it was sent before this call. The worker
    // takes its mail in order and answers in order, so the answer to a question sent last, one that
    // changes nothing (the menu of the canvas at a place no pointer has), comes after every answer
    // to what was sent before. No time is waited for: a slow machine only makes this take longer.
    let marks = Cell::new(0.0f32);
    let said = |what: &str| -> Vec<Out> {
        marks.set(marks.get() + 1.0);
        let mark = (-9000.0, marks.get());
        worker.tx.send(Mail { tab: crate::state::shown(), cmd: Cmd::Menu { target: Target::Canvas, at: mark } }).unwrap();
        let mut all = Vec::new();
        loop {
            let out = orx.recv_timeout(std::time::Duration::from_secs(60)).unwrap_or_else(|_| panic!("{what}: the worker did not get through its mail"));
            if matches!(&out, Out::Menu { at, .. } if *at == mark) {
                return all;
            }
            all.push(out);
        }
    };
    // Hand them to the window, and let it do what it does before a frame.
    let take = |ui: &AppWindow, outs: Vec<Out>| -> usize {
        let built = outs.iter().filter(|o| matches!(o, Out::Built { .. })).count();
        for out in outs {
            crate::app::handle(ui, out);
        }
        pass(20);
        let _ = canvas(ui);
        pass(20);
        built
    };
    // Until the worker has answered everything the window sent, the window has taken that in, and
    // it had nothing more to ask: a round in which no picture came and no question is open.
    let rest = |ui: &AppWindow, what: &str| -> (Viewport, Viewport) {
        for _ in 0..50 {
            let built = take(ui, said(what));
            if let (0, Ok(at)) = (built, crate::viewport::at_rest()) {
                return at;
            }
        }
        panic!("{what}: the window never came to rest: {:?}", crate::viewport::at_rest());
    };
    let start = std::time::Instant::now();
    while !(g.get_status() == 2 && !picture(&ui).is_empty()) {
        assert!(start.elapsed().as_secs() < 30, "the graph never came");
        drain(&ui);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    rest(&ui, "start");
    // The nodes of the picture on screen, and where each stands in its arrangement.
    let ids = |ui: &AppWindow, maps: bool| -> std::collections::BTreeMap<String, (f32, f32)> {
        let nodes = if maps { ui.global::<crate::MapsState>().get_nodes() } else { ui.global::<crate::HarnessState>().get_nodes() };
        nodes.iter().map(|n| (n.id.to_string(), (n.x, n.y))).collect()
    };
    // What the worker draws for exactly this viewport, asked beside the window: every node of it
    // that reaches into the canvas is on screen.
    let check = |ui: &AppWindow, what: &str, maps: bool| {
        let (want, _) = rest(ui, what);
        // The worker has nothing left to say, so what it says now is the answer to this.
        worker.tx.send(Mail { tab: crate::state::shown(), cmd: Cmd::Viewport(want) }).unwrap();
        let mut answer = None;
        for out in said(what) {
            let scene = match &out {
                Out::Built { views, .. } => views.iter().find_map(|v| match v {
                    Built::Harness(h) if !maps && h.asked == want => Some((h.scene.nodes.clone(), h.viewport)),
                    Built::Maps(m) if maps && m.asked == want => Some((m.scene.nodes.clone(), m.viewport)),
                    _ => None,
                }),
                _ => None,
            };
            match scene {
                Some(s) if answer.is_none() => answer = Some(s),
                _ => crate::app::handle(ui, out),
            }
        }
        let (nodes, made_for) = answer.unwrap_or_else(|| panic!("{what}: the worker did not answer for {want:?}"));
        assert_eq!(made_for, want, "{what}: the worker made the picture for another view than the one on screen");
        let on_screen = ids(ui, maps);
        let (right, under) = (want.x + want.width / want.zoom, want.y + want.height / want.zoom);
        let in_view = || nodes.iter().filter(|n| n.x < right && n.x + n.w > want.x && n.y < under && n.y + n.h > want.y);
        let missing: Vec<&str> = in_view().filter(|n| !on_screen.contains_key(&n.id)).map(|n| n.id.as_str()).collect();
        assert!(missing.is_empty(), "{what}: in view at {want:?} and not drawn: {missing:?}");
        // Drawn where this arrangement has them, not where the one before had.
        let astray: Vec<&str> = in_view().filter(|n| on_screen.get(&n.id).is_some_and(|at| (at.0 - n.x).abs() > 0.5 || (at.1 - n.y).abs() > 0.5)).map(|n| n.id.as_str()).collect();
        assert!(astray.is_empty(), "{what}: drawn at the place of another picture: {astray:?}");
        assert!(!nodes.is_empty(), "{what}: the view at {want:?} is empty");
        // And the canvas is where it said it is.
        if !maps {
            let g = ui.global::<crate::HarnessState>();
            let at = (-g.get_pan_x() / g.get_zoom(), g.get_zoom());
            assert!((at.0 - want.x).abs() < 1.0 && (at.1 - want.zoom).abs() < 1e-3, "{what}: the canvas is at {at:?} and said {want:?}");
            // A node just selected, or one of a picture just fitted, is brought into view; later
            // the user may move away from it.
            let selected = g.get_selected().to_string();
            let brought = what.ends_with("\"select\"]") || what.ends_with("\"arrange\"]");
            assert!(!brought || selected.is_empty() || on_screen.contains_key(&selected), "{what}: {selected} is selected and not drawn");
        }
    };
    let ops: [(&str, &dyn Fn(&AppWindow)); 6] = [
        ("select", &|ui| {
            let g = ui.global::<crate::HarnessState>();
            g.invoke_select(if g.get_selected() == "skill:far-39" { "agent:seat-00" } else { "skill:far-39" }.into());
        }),
        ("panel", &|ui| {
            let g = ui.global::<crate::HarnessState>();
            g.set_pane_open(!g.get_pane_open());
        }),
        ("size", &|ui| {
            let wide = ui.window().size().to_logical(1.0).width > 1100.0;
            ui.window().set_size(if wide { slint::LogicalSize::new(900.0, 620.0) } else { slint::LogicalSize::new(1500.0, 900.0) });
        }),
        ("move", &|ui| {
            let g = ui.global::<crate::HarnessState>();
            g.set_touched(true);
            g.set_pan_x(g.get_pan_x() - 260.0);
            g.set_pan_y(g.get_pan_y() - 140.0);
        }),
        ("zoom", &|ui| {
            let Some((p, s)) = canvas(ui) else { return };
            let position = slint::LogicalPosition::new(p.x + s.width / 2.0, p.y + s.height / 2.0);
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            ui.window().dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: 120.0 });
            let g = ui.global::<crate::HarnessState>();
            g.set_touched(true);
            g.set_zoom(g.get_zoom() * if g.get_zoom() > 1.2 { 0.6 } else { 1.3 });
        }),
        // Another arrangement is another picture, which the canvas fits again.
        ("arrange", &|ui| {
            let g = ui.global::<crate::HarnessState>();
            g.invoke_set_arrangement(if g.get_arrangement() == "organized" { "hierarchical" } else { "organized" }.into());
        }),
    ];
    // Every order of every three of the six, with the worker at three speeds. One order in three,
    // the window is at rest after each change. In the next the worker is slow: its answers come
    // when all three changes are made, to a window that has moved on, and a change of size is not
    // waited for. In the third those late pictures come the newest first, which the window must
    // sort out by itself (`pages::apply` drops a picture older than the one it shows).
    let mut order = Vec::new();
    fn orders(left: &mut Vec<usize>, taken: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if taken.len() == 3 {
            out.push(taken.clone());
            return;
        }
        for i in 0..left.len() {
            let x = left.remove(i);
            taken.push(x);
            orders(left, taken, out);
            taken.pop();
            left.insert(i, x);
        }
    }
    orders(&mut (0..ops.len()).collect(), &mut Vec::new(), &mut order);
    assert_eq!(order.len(), 120);
    let mut moved = 0;
    for (n, seq) in order.iter().enumerate() {
        let names: Vec<&str> = seq.iter().map(|&i| ops[i].0).collect();
        crate::viewport::patience(if n % 3 == 0 { std::time::Duration::from_secs(20) } else { std::time::Duration::ZERO });
        for &i in seq {
            ops[i].1(&ui);
            if n % 3 == 0 {
                rest(&ui, &format!("{names:?} after {}", ops[i].0));
            } else {
                // The window goes on without the worker.
                pass(20);
                let _ = canvas(&ui);
                pass(20);
            }
        }
        if n % 3 != 0 {
            let mut late = said(&format!("{names:?}, late"));
            if n % 3 == 2 {
                let mut built: Vec<Out> = Vec::new();
                let mut at = Vec::new();
                for (i, o) in std::mem::take(&mut late).into_iter().enumerate() {
                    if matches!(o, Out::Built { .. }) {
                        at.push(i);
                        built.push(o);
                    } else {
                        late.push(o);
                    }
                }
                for i in at {
                    late.insert(i, built.pop().unwrap());
                }
            }
            take(&ui, late);
        }
        crate::viewport::patience(std::time::Duration::from_secs(20));
        check(&ui, &format!("order {n} {names:?}"), false);
        moved += (crate::viewport::at_rest().unwrap().0.x > 50.0) as usize;
    }
    assert!(moved > 20, "the view was away from the left end after {moved} orders only: the graph fits the window");
    // Maps has the same canvas and its own picture.
    ui.global::<crate::Nav>().invoke_navigate(PageId::Maps.index());
    for step in 0..6 {
        ui.window().set_size(if step % 2 == 0 { slint::LogicalSize::new(900.0, 620.0) } else { slint::LogicalSize::new(1500.0, 900.0) });
        if step >= 3 {
            let m = ui.global::<crate::MapsState>();
            m.set_pan_x(m.get_pan_x() - 120.0);
        }
        if ui.global::<crate::MapsState>().get_nodes().row_count() > 0 {
            check(&ui, &format!("maps, step {step}"), true);
        } else {
            drain(&ui);
        }
    }
    ui.global::<crate::Nav>().invoke_navigate(PageId::Harness.index());
    check(&ui, "back on the Harness page", false);
    // A second folder in a second tab, and back: each has its own picture and its own view.
    let other = sb.dir.join("repos").join("second");
    hv_core::testkit::copy_as_committed(&sb.dir.join("repos").join("fixture"), &other);
    worker.tx.send(Mail { tab: None, cmd: Cmd::Open(other) }).unwrap();
    let start = std::time::Instant::now();
    while ui.global::<crate::TabsState>().get_tabs().row_count() < 2 {
        assert!(start.elapsed().as_secs() < 30, "the second folder never came");
        drain(&ui);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for round in 0..4 {
        let tabs = ui.global::<crate::TabsState>().get_tabs();
        let id = tabs.row_data(round % 2).unwrap().id;
        ui.global::<crate::TabsState>().invoke_activate(id);
        let start = std::time::Instant::now();
        let on = |ui: &AppWindow| ui.global::<crate::TabsState>().get_tabs().row_data(round % 2).is_some_and(|t| t.active);
        while !on(&ui) {
            assert!(start.elapsed().as_secs() < 30, "tab {round} never came");
            drain(&ui);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // A folder opens on the page it had; the graph is on this one.
        ui.global::<crate::Nav>().invoke_navigate(PageId::Harness.index());
        while crate::viewport::at_rest().is_err() || ui.global::<crate::HarnessState>().get_status() != 2 || picture(&ui).is_empty() {
            assert!(start.elapsed().as_secs() < 30, "the graph of tab {round} never came: {:?}", crate::viewport::at_rest());
            drain(&ui);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        ops[round % ops.len()].1(&ui);
        check(&ui, &format!("tab {} of two, round {round}", round % 2), false);
    }
    crate::viewport::answers(None);
}

/// A Markdown table has round corners without a rounded clip (ADR 0016): the GPU renderer draws
/// what a rounded clip holds into a picture of its own, the rows out of view with the others, on
/// every frame after a change of size. The plan as written, 127 rows, took 29 to 54 ms a frame
/// that way and its table came out black. The testing backend draws nothing, so the source is held.
#[test]
fn a_markdown_table_is_not_drawn_through_a_rounded_clip() {
    let source = include_str!("../ui/parts/markdown.slint");
    let table = source.split_once("\ncomponent Table ").expect("the table of markdown.slint").1;
    let table = &table[..table.find("\nexport component ").expect("the end of the table")];
    let code: String = table.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    assert!(!code.contains("clip:"), "the table clips by itself:\n{code}");
    assert!(code.contains("Flickable {"), "nothing clips the rows of a table");
    assert!(source.contains("border-top-left-radius") && source.contains("border-top-right-radius"), "the heading of a table does not follow its frame's corners");
}
