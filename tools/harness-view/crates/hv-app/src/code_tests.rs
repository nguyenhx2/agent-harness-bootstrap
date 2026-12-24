use super::*;
use crate::ui_tests::{chord, click, press, show_preset, window};
use crate::worker::Mail;
use crate::{GalleryWindow, Nav, StatusItem, StatusState};
use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementRoot};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{LogicalPosition, LogicalSize};
use std::sync::mpsc::Receiver;

const HARD: &str = "日本語の文章は長いので、この行は三百七十五ピクセルの窓では必ず何度か折り返されます。カタカナ、ひらがな、漢字、ﾊﾝｶｸ。\n\tone\ttwo\t\tthree\tfour\tfive\tsix\tseven\teight\tnine\tten\televen\ttwelve\n🚀 ship 🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉 👩‍👩‍👧‍👦 family ❤️ ⚠️ ✅ done 🇯🇵 flag\n**not bold** <font color=\"#ff0000\">not red</font> [no link](https://example.com) \\* `no code` &amp; \u{e541}\nWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW\nle café naïve — “quotes” … ×÷ → ★ ½ é e\u{301} \u{7}bell\u{0}nul";

/// The bytes a view has shown by now: each row, joined by lines.
fn text_of(doc: &ModelRc<SharedString>, cols: i32) -> Vec<String> {
    let g = with(doc, |d| d.rows(cols).len());
    let mut out: Vec<String> = Vec::new();
    for i in 0..g as i32 {
        let r = row(doc, cols, i);
        if r.starts {
            out.push(String::new());
        }
        out.last_mut().unwrap().push_str(&r.spoken);
    }
    out
}

/// A folder's page with a long file of real lines in the detail pane.
fn with_file(ui: &AppWindow, text: &str, lang: Lang) -> ModelRc<SharedString> {
    show_preset(ui, "detail", "json");
    let d = ui.global::<crate::DetailState>();
    let code = Arc::new(Code::new(lang, text));
    let handle = doc(&code);
    // The handle holds the text; what the page shows is replaced as another file would.
    d.set_status(3);
    d.set_shown(3);
    d.set_code(handle.clone());
    crate::ui_tests::pass(20);
    handle
}

fn view(ui: &AppWindow) -> ElementHandle {
    ElementHandle::find_by_element_type_name(ui, "CodeView").find(|e| e.accessible_label().as_deref() == Some("Text of the file")).expect("no file on the page")
}

fn long() -> String {
    (0..5000).map(|n| format!("let line_{n} = \"{n}\"; // the line of number {n}\n")).collect()
}

fn pointer(ui: &AppWindow, x: f32, y: f32) -> LogicalPosition {
    let position = LogicalPosition::new(x, y);
    ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    position
}

fn copied() -> String {
    crate::actions::HANDED.with(|h| h.borrow().last().map_or(String::new(), |h| h.1.clone()))
}

fn settings(rx: &Receiver<Mail>) -> Vec<String> {
    rx.try_iter()
        .filter_map(|m| match m.cmd {
            Cmd::Page(PageMsg::Settings(Msg::SetPreview { dark, id })) => Some(format!("{id} dark: {dark}")),
            Cmd::Page(PageMsg::Settings(Msg::SetPreviewNumbers(on))) => Some(format!("SetPreviewNumbers({on})")),
            _ => None,
        })
        .collect()
}

/// The text of a file reaches the screen whole and as text, whatever markup it holds, and every row
/// Rust cut is one line for the window too: Japanese, tabs, emoji and joined emoji, narrow and wide.
#[test]
fn a_row_is_one_line_and_says_what_the_file_says() {
    let (_sb, ui, _rx) = window();
    let grid = GRID.get();
    assert!(grid.wide > 1.0 && ui.global::<crate::Code>().get_advance() > 4.0, "nothing was measured: {grid:?}");
    let proof = GalleryWindow::new().unwrap();
    proof.window().set_size(LogicalSize::new(1600.0, 9000.0));
    proof.set_only("code".into());
    proof.show().unwrap();
    for lang in [Lang::Plain, Lang::Markdown, Lang::Rust, Lang::Html] {
        let code = Arc::new(Code::new(lang, HARD));
        let handle = doc(&code);
        for cols in [12, 38, 90, 1000] {
            assert_eq!(text_of(&handle, cols), HARD.split('\n').collect::<Vec<_>>(), "{lang:?} at {cols}");
            let rows = with(&handle, |d| d.rows(cols));
            let shown: Vec<CodeRow> = (0..rows.len() as i32).map(|i| row(&handle, cols, i)).collect();
            for r in &shown {
                let text = core::drawn(&r.spoken, &mut r.indent.clone(), GRID.get());
                assert!(format!("{:?}", r.text).contains(&format!("text: {text:?}")), "{text:?} became {:?}", r.text);
            }
            proof.set_code_columns(cols);
            proof.set_code(ModelRc::new(VecModel::from(shown)));
            crate::ui_tests::pass(20);
            let of = |kind: &str| -> Vec<LogicalSize> { proof.root_element().query_descendants().match_type_name(kind).find_all().iter().map(|e| e.size()).collect() };
            let advance = ui.global::<crate::Code>().get_advance();
            let (high, wide) = (of("CodeText"), of("CodeWide"));
            assert_eq!(wide.len(), rows.len());
            let one = high.iter().map(|s| s.height).fold(f32::MAX, f32::min);
            for s in &high {
                assert!(s.height < 1.9 * one, "a row of {lang:?} at {cols} columns wraps by itself: {} px, one line is {one}", s.height);
            }
            for (i, (s, r)) in wide.iter().zip(rows.iter()).enumerate() {
                // A blank at the end hangs over.
                let hangs = if row(&handle, cols, i as i32).spoken.ends_with(' ') { 1.0 } else { 0.0 };
                let room = (r.width.max(cols as f32) + hangs) * advance;
                assert!(s.width + r.indent * advance <= room + 1.0, "row {i} of {lang:?} at {cols} columns is {} px and has {room}: {:?}", s.width, row(&handle, cols, i as i32).spoken);
            }
        }
    }
}

#[test]
fn a_long_file_makes_the_rows_of_the_window_only_and_keeps_its_numbers() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(LogicalSize::new(1440.0, 900.0));
    MADE.set(0);
    let _doc = with_file(&ui, &long(), Lang::Rust);
    let v = view(&ui);
    assert!((10..=200).contains(&MADE.get()), "{} rows were made for 5000 lines", MADE.get());
    // Another theme makes those rows again, and no more.
    MADE.set(0);
    let g = ui.global::<crate::Code>();
    g.invoke_pick(false);
    g.invoke_try(3);
    crate::ui_tests::pass(20);
    let again = MADE.get();
    g.invoke_cancel();
    assert!((10..=300).contains(&again), "{again} rows were made for another theme");
    assert!(v.size().height > 5000.0 * 19.0);
    let first = v.query_descendants().match_accessible_role(AccessibleRole::Text).find_first().and_then(|e| e.accessible_label());
    assert!(first.as_ref().is_some_and(|l| l.starts_with("let line_0 = ")), "{first:?}");
}

#[test]
fn a_selection_goes_over_rows_beyond_the_screen_and_copies_the_file() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(LogicalSize::new(1440.0, 900.0));
    let text = long();
    // One row a line, so the test can say which line is where.
    ui.global::<crate::Code>().set_wrap(false);
    let handle = with_file(&ui, &text, Lang::Rust);
    let at = view(&ui).absolute_position();
    let row_h = 20.0;
    let left = PointerEventButton::Left;
    // Into the first line, held, and far below the window: the page goes on by itself.
    let position = pointer(&ui, at.x + 8.0 + 60.0, at.y + 8.0 + row_h * 0.5);
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: left });
    let position = pointer(&ui, at.x + 200.0, 899.0);
    for _ in 0..100 {
        crate::ui_tests::pass(41);
    }
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: left });
    assert!(view(&ui).absolute_position().y < at.y - 400.0, "the page did not follow the drag");
    chord(&ui, "c", false);
    let part = copied();
    assert!(part.lines().count() > 60, "only {} lines were taken", part.lines().count());
    assert!(text.contains(&part) && part.contains("\nlet line_40 = "), "what was copied is not a part of the file");
    // All of it, from the keyboard.
    chord(&ui, "a", false);
    chord(&ui, "c", false);
    assert_eq!(copied(), text);
    // From a click to a click with Shift.
    let y = view(&ui).absolute_position().y;
    let line = ((300.0 - y - 8.0) / row_h) as usize;
    let to = |ui: &AppWindow, dy: f32| {
        let position = pointer(ui, at.x + 9.0, 300.0 + dy);
        ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: left });
        ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: left });
    };
    to(&ui, 0.0);
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Shift.into() });
    to(&ui, 3.0 * row_h);
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Shift.into() });
    chord(&ui, "c", false);
    let want: String = text.split_inclusive('\n').skip(line).take(3).collect();
    assert_eq!(copied(), want);
    drop(handle);
}

#[test]
fn a_wrapped_line_is_copied_without_the_breaks_of_the_window() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(LogicalSize::new(375.0, 800.0));
    let handle = with_file(&ui, HARD, Lang::Plain);
    assert!(with(&handle, |d| d.rows(30).len()) > 12);
    assert_eq!(with(&handle, |d| d.code.copy(0, HARD.len())), HARD);
    // Every place of a row and its column agree, in the font of this machine.
    let rows = with(&handle, |d| d.rows(30));
    for (i, r) in rows.iter().enumerate() {
        let span = selected(&handle, 30, i as i32, 0, HARD.len() as i32);
        assert!(span.to >= span.from && span.to <= r.width.max(30.0) + 1.0, "row {i}: {} to {}", span.from, span.to);
    }
}

#[test]
fn the_picker_shows_a_theme_at_once_keeps_it_on_enter_and_puts_it_back_on_esc() {
    let (_sb, ui, rx) = window();
    ui.window().set_size(LogicalSize::new(1024.0, 768.0));
    ui.set_theme("light".into());
    let _doc = with_file(&ui, "let a = 1;\n", Lang::Rust);
    let g = ui.global::<crate::Code>();
    let (ground, look) = (g.get_ground(), g.get_look());
    settings(&rx);
    click(&ui, &crate::ui_tests::element(&ui, AccessibleRole::Button, "Light+"), PointerEventButton::Left);
    crate::ui_tests::pass(20);
    assert!(g.get_picking());
    assert!(crate::ui_tests::shown(&ui, AccessibleRole::Groupbox, "Sample"));
    press(&ui, Key::DownArrow);
    press(&ui, Key::DownArrow);
    crate::ui_tests::pass(20);
    assert_eq!(g.get_hot(), 2);
    assert!(g.get_ground() != ground || g.get_look() > look, "the preview did not change");
    let tried = LOOK.with(|l| l.borrow().shown().id);
    assert!(settings(&rx).is_empty(), "a theme was kept before it was chosen");
    press(&ui, Key::Escape);
    crate::ui_tests::pass(20);
    assert!(!g.get_picking());
    assert_eq!((g.get_ground(), LOOK.with(|l| l.borrow().shown().id)), (ground, themes::LIGHT));
    assert!(settings(&rx).is_empty());
    // Again, and keep it.
    g.invoke_pick(false);
    crate::ui_tests::pass(20);
    press(&ui, Key::DownArrow);
    press(&ui, Key::DownArrow);
    press(&ui, Key::Return);
    crate::ui_tests::pass(20);
    let sent = settings(&rx);
    assert!(!g.get_picking() && sent.len() == 1 && sent[0].contains(tried) && sent[0].contains("dark: false"), "{sent:?}");
    // The choice of the other look is its own, and a list goes when the look does.
    g.invoke_pick(false);
    g.invoke_try(0);
    ui.set_theme("dark".into());
    crate::ui_tests::pass(20);
    assert!(!g.get_picking());
    assert_eq!(LOOK.with(|l| l.borrow().shown().id), themes::DARK);
    ui.set_theme("light".into());
    crate::ui_tests::pass(20);
    assert_eq!(LOOK.with(|l| l.borrow().shown().id), tried);
    // The switches are in the list and are reached with Tab.
    g.invoke_pick(false);
    crate::ui_tests::pass(20);
    press(&ui, Key::Tab);
    press(&ui, Key::Space);
    crate::ui_tests::pass(20);
    assert!(!g.get_numbers() && g.get_picking());
    assert!(settings(&rx).iter().any(|m| m.contains("SetPreviewNumbers(false)")));
}

fn bar(ui: &AppWindow) -> Vec<(String, f32, f32)> {
    let mut items: Vec<_> = ElementHandle::find_by_element_type_name(ui, "BarButton")
        .filter(|e| e.size().width > 0.0)
        .map(|e| (e.accessible_label().unwrap_or_default().to_string(), e.absolute_position().x, e.size().width))
        .collect();
    items.sort_by(|a, b| a.1.total_cmp(&b.1));
    items
}

#[test]
fn the_bar_drops_whole_items_by_rank_and_never_cuts_or_covers_one() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "plan", "normal");
    let all = bar(&ui);
    assert!(all.len() >= 8, "{all:?}");
    let mut before = all.len();
    for w in [1440.0, 1024.0, 800.0, 640.0, 480.0, 375.0, 320.0] {
        ui.window().set_size(LogicalSize::new(w, 700.0));
        crate::ui_tests::pass(20);
        let now = bar(&ui);
        assert!(now.len() <= before && !now.is_empty(), "at {w}: {now:?}");
        before = now.len();
        for (label, x, width) in &now {
            let full = all.iter().find(|a| a.0 == *label).unwrap_or_else(|| panic!("{label} is new at {w}"));
            assert!((full.2 - width).abs() < 0.5, "{label} is cut at {w}");
            assert!(*x >= 0.0 && x + width <= w + 0.5);
        }
        assert!(now.windows(2).all(|p| p[0].1 + p[0].2 <= p[1].1 + 0.5), "items over each other at {w}: {now:?}");
        assert!(now.iter().any(|i| i.0 == "Light+" || i.0 == "Dark+"), "the preview theme went first at {w}: {now:?}");
    }
}

/// A new value in the bar moves no other element of the window.
#[test]
fn a_value_of_the_bar_lays_nothing_else_out() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(LogicalSize::new(1024.0, 700.0));
    show_preset(&ui, "plan", "normal");
    let places = |ui: &AppWindow| -> Vec<(f32, f32, f32, f32)> {
        ["PageHeader", "PlanTree", "NavList", "StatusBar", "Facts"]
            .iter()
            .flat_map(|k| ElementHandle::find_by_element_type_name(ui, k))
            .map(|e| (e.absolute_position().x, e.absolute_position().y, e.size().width, e.size().height))
            .collect()
    };
    let before = places(&ui);
    let g = ui.global::<StatusState>();
    g.set_running(StatusItem { text: "Installing the skills into the folder and all of its copies".into(), tip: "".into() });
    g.set_score(StatusItem::default());
    crate::ui_tests::pass(20);
    assert_eq!(places(&ui), before);
    assert!(before.len() > 3);
    // It cannot: the bar stands beside the layout of the window and has a size of its own.
    let bar = ElementHandle::find_by_element_type_name(&ui, "StatusBar").next().unwrap();
    assert_eq!((bar.absolute_position().y, bar.size().height, bar.size().width), (674.0, 26.0, 1024.0));
}

#[test]
fn the_bar_is_worked_with_the_keyboard_last_and_not_from_under_a_dialog() {
    let (_sb, ui, rx) = window();
    ui.window().set_size(LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "plan", "normal");
    let nav = ui.global::<Nav>();
    let score = bar(&ui).into_iter().find(|i| i.0.contains("84")).expect("no score").0;
    click(&ui, &crate::ui_tests::element(&ui, AccessibleRole::Button, &score), PointerEventButton::Left);
    assert_eq!(nav.get_page(), 1);
    // Backwards from the shell, the bar comes first: it is the last stop.
    show_preset(&ui, "plan", "normal");
    nav.invoke_navigate(2);
    crate::ui_tests::pass(20);
    press(&ui, Key::Backtab);
    press(&ui, Key::Return);
    assert_eq!(nav.get_page(), 8, "the last stop of Tab is not the version");
    // Under a dialog a click does not come there, and going round with Tab stays in the dialog.
    nav.invoke_navigate(2);
    ui.global::<crate::Dialogs>().set_open("repo".into());
    crate::ui_tests::pass(20);
    rx.try_iter().count();
    let about = crate::ui_tests::element(&ui, AccessibleRole::Button, hv_core::VERSION);
    click(&ui, &about, PointerEventButton::Left);
    assert_eq!(nav.get_page(), 2, "a click went through the dialog");
    for _ in 0..12 {
        press(&ui, Key::Backtab);
    }
    assert_eq!(nav.get_page(), 2);
}

#[test]
fn a_toast_stands_above_the_bar() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(LogicalSize::new(1024.0, 700.0));
    crate::actions::copy(&ui, "x");
    crate::ui_tests::pass(100);
    let echo = ElementHandle::find_by_element_type_name(&ui, "EchoLayer").next().unwrap();
    let low = echo.query_descendants().find_all().iter().filter(|e| e.size().height > 0.0 && e.size().height < 100.0).map(|e| e.absolute_position().y + e.size().height).fold(0.0, f32::max);
    assert!(low > 0.0 && low <= 674.0, "the note ends at {low}");
}

/// The preview of the Plan page shows a file that is not Markdown as the details do: in colour, only
/// the lines in view, and the pane goes along with a selection.
#[test]
fn a_file_on_the_plan_page_is_code_and_its_pane_follows_a_selection() {
    let (_sb, ui, _rx) = window();
    ui.window().set_size(LogicalSize::new(1440.0, 900.0));
    show_preset(&ui, "plan", "task");
    let text = long();
    ui.global::<crate::Code>().set_wrap(false);
    let g = ui.global::<crate::PlanState>();
    g.set_detail_blocks(Default::default());
    MADE.set(0);
    let handle = doc(&Arc::new(Code::new(Lang::Rust, text.as_str())));
    g.set_detail_code(handle.clone());
    crate::ui_tests::pass(20);
    let at = view(&ui).absolute_position();
    assert!((5..=200).contains(&MADE.get()), "{} rows were made for 5000 lines", MADE.get());
    let left = PointerEventButton::Left;
    let position = pointer(&ui, at.x + 68.0, at.y + 18.0);
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: left });
    let position = pointer(&ui, at.x + 200.0, 899.0);
    for _ in 0..60 {
        crate::ui_tests::pass(41);
    }
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: left });
    assert!(view(&ui).absolute_position().y < at.y - 200.0, "the pane did not follow the drag");
}
