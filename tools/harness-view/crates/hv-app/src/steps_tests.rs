//! The step editor on Slint's headless backend: the real dialog, and hv-core's editor answering what
//! the dialog sends, the way the worker does. `Bench::pump` is the worker's turn, so a test can also
//! press keys before the answer is there.

use crate::ui_tests::{apply, chord, click, focused, press, wait, window};
use crate::worker::{Cmd, Mail};
use crate::{AppWindow, Dialogs, EditorState};
use hv_core::snapshot::{Snapshot, SnapshotService};
use hv_core::view::actions::{Act, Entry, Facts, menu};
use hv_core::view::editors::{Msg, Page};
use hv_core::view::{Env, Msg as PageMsg, PageId, PageView, States};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

struct Bench {
    ui: AppWindow,
    rx: Receiver<Mail>,
    states: States,
    snap: Arc<Snapshot>,
    env: Env,
    file: std::path::PathBuf,
    raw: String,
    // Last: the folder is deleted when it goes.
    _sb: hv_core::testkit::Sandbox,
}

impl Bench {
    /// The editor on `text`, in the place of the fixture's deploy command.
    fn new(text: &str, w: f32, h: f32) -> Bench {
        let (sb, ui, rx) = window();
        let root = sb.repo("fixture");
        let file = root.join(".claude/commands/deploy.md");
        if !text.is_empty() {
            std::fs::write(&file, text).unwrap();
        }
        let raw = std::fs::read_to_string(&file).unwrap();
        let snap = SnapshotService::open(&root).unwrap().current();
        let env = Env::new(Arc::new(hv_core::config::Config::default()));
        ui.window().set_size(LogicalSize::new(w, h));
        ui.window().dispatch_event(WindowEvent::Resized { size: LogicalSize::new(w, h) });
        let mut b = Bench { ui, rx, states: States::default(), snap, env, file, raw, _sb: sb };
        b.tell(Msg::OpenSteps("cmd:deploy".into()));
        assert_eq!(b.ui.global::<Dialogs>().get_open(), "steps");
        b
    }

    fn tell(&mut self, m: Msg) {
        Page::update(&mut self.states.editors, m, &self.snap, &self.env);
        self.show();
    }

    fn show(&mut self) {
        apply(&self.ui, Page::build(&self.snap, &self.states.editors, &self.env));
        wait();
    }

    /// The worker answers everything sent, one view for each message. An answer that makes the window
    /// send again without an end would freeze the app, so it fails here and does not hang.
    fn pump(&mut self) {
        wait();
        let mut last = Vec::new();
        while let Ok(m) = self.rx.try_recv() {
            if let Cmd::Page(PageMsg::Editors(m)) = &m.cmd {
                last.push(format!("{m:?}"));
            }
            assert!(last.len() < 200, "the window answers every answer: {:?}", &last[last.len() - 6..]);
            match m.cmd {
                Cmd::Page(PageMsg::Editors(m)) => self.tell(m),
                Cmd::Menu { target, at } => crate::actions::show(&self.ui, menu(&target, &self.facts()), at),
                _ => {}
            }
            wait();
        }
    }

    fn facts(&self) -> Facts<'_> {
        thread_local!(static SKILLS: &'static hv_core::view::skills::State = Box::leak(Box::default()));
        Facts { tabs: &[], active: None, can_reopen: false, page: PageId::Harness, snap: &self.snap, states: &self.states, skills: SKILLS.with(|s| *s), env: &self.env }
    }

    fn key(&mut self, k: Key) {
        press(&self.ui, k);
        self.pump();
    }

    /// The caret to the end of its line: End, and on macOS Command and the right arrow.
    fn line_end(&mut self) {
        if cfg!(target_os = "macos") {
            self.chord(&slint::SharedString::from(Key::RightArrow), false);
        } else {
            self.key(Key::End);
        }
    }

    /// Type without letting the worker answer.
    fn letters(&self, text: &str) {
        for c in text.chars() {
            self.ui.window().dispatch_event(WindowEvent::KeyPressed { text: c.into() });
            self.ui.window().dispatch_event(WindowEvent::KeyReleased { text: c.into() });
        }
    }

    fn alt(&mut self, k: Key) {
        self.ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Alt.into() });
        press(&self.ui, k);
        self.ui.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Alt.into() });
        self.pump();
    }

    fn chord(&mut self, k: &str, shift: bool) {
        chord(&self.ui, k, shift);
        self.pump();
    }

    fn state(&self) -> EditorState<'_> {
        self.ui.global::<EditorState>()
    }

    /// The steps on screen, `*` before the chosen one.
    fn steps(&self) -> Vec<String> {
        let chosen = self.state().get_step_chosen();
        let mark = |k| if k == chosen { "*" } else { "" };
        self.state().get_steps().iter().filter(|s| !s.add).map(|s| format!("{}{} {}", mark(s.key), s.num, s.spoken)).collect()
    }

    /// What a save would write.
    fn text(&self) -> String {
        self.states.editors.steps().unwrap().text().unwrap()
    }

    /// The row of a step, in the window.
    fn row(&self, starts: &str) -> ElementHandle {
        let is = |e: &ElementHandle| e.accessible_role() == Some(AccessibleRole::ListItem) && e.accessible_label().is_some_and(|l| l.starts_with(starts));
        let all: Vec<_> = ElementHandle::find_by_element_type_name(&self.ui, "Rectangle").filter(is).collect();
        assert_eq!(all.len(), 1, "{starts}: {:?}", all.iter().map(|e| e.accessible_label()).collect::<Vec<_>>());
        all[0].clone()
    }

    fn at(&self, starts: &str, part: f32) -> LogicalPosition {
        let r = self.row(starts);
        let (p, s) = (r.absolute_position(), r.size());
        LogicalPosition::new(p.x + 10.0, p.y + s.height * part)
    }

    fn pointer(&self, e: WindowEvent) {
        self.ui.window().dispatch_event(e);
        wait();
    }

    fn grab(&self, starts: &str) -> LogicalPosition {
        let r = self.row(starts);
        let p = r.absolute_position();
        let position = LogicalPosition::new(p.x + 10.0, p.y + 14.0);
        self.pointer(WindowEvent::PointerMoved { position });
        self.pointer(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
        position
    }

    fn go(&self, position: LogicalPosition) {
        self.pointer(WindowEvent::PointerMoved { position });
    }

    fn drop_at(&mut self, position: LogicalPosition) {
        self.pointer(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        self.pump();
    }

    fn undo_all(&mut self) {
        for _ in 0..200 {
            if !self.state().get_step_can_undo() {
                return;
            }
            self.chord("z", false);
        }
        panic!("undo does not come to an end: the keys are not in the editor");
    }
}

const TWO: &str = "# /deploy\n\n## Before\n\n1. alpha\n2. beta\n\n## Steps\n\n1. gamma\n2. delta\n";

#[test]
fn steps_are_written_one_after_the_other_from_the_keyboard() {
    let mut b = Bench::new(TWO, 1280.0, 800.0);
    b.key(Key::DownArrow);
    assert_eq!(b.steps(), ["1 alpha", "*2 beta", "1 gamma", "2 delta"]);
    b.key(Key::Return);
    assert!(b.state().get_step_typing() > 0, "Enter does not edit the chosen step");
    b.letters("!");
    b.pump();
    // Enter, and typing goes on before the worker has said anything.
    press(&b.ui, Key::Return);
    b.letters("new");
    b.pump();
    assert_eq!(b.state().get_step_text(), "new", "a letter was lost, or went to the step before");
    b.letters("er");
    b.pump();
    assert_eq!(b.steps()[1..3], ["2 beta!", "*3 newer"]);
    // In the middle: it splits, and the caret is at the start of the second half.
    b.key(Key::LeftArrow);
    b.key(Key::LeftArrow);
    b.key(Key::Return);
    b.letters("X");
    b.pump();
    assert_eq!(b.steps()[2..4], ["3 new", "*4 Xer"]);
    // Shift+Enter is a line of the step.
    b.ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Shift.into() });
    b.key(Key::Return);
    b.ui.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Shift.into() });
    assert_eq!(b.state().get_step_text(), "X\ner");
    // Backspace in an empty step goes to the end of the one above.
    b.line_end();
    b.key(Key::Return);
    assert_eq!(b.state().get_step_text(), "");
    b.key(Key::Backspace);
    b.letters("s");
    b.pump();
    assert_eq!(b.state().get_step_text(), "X\ners");
    // Esc leaves the field, keeps the text and not the dialog's end; the list has the keys.
    b.key(Key::Escape);
    assert_eq!((b.state().get_step_typing(), b.ui.global::<Dialogs>().get_open().as_str()), (0, "steps"));
    b.key(Key::UpArrow);
    assert_eq!(b.steps()[2], "*3 new");
    assert!(b.text().contains("2. beta!\n3. new\n4. X\n   ers\n\n## Steps"), "{}", b.text());
    assert!(b.state().get_changed());
    b.undo_all();
    assert_eq!(b.text(), b.raw);
    assert!(!b.state().get_changed(), "nothing is changed, and Save is on");
    b.chord("Z", true);
    assert!(b.state().get_changed(), "redo does nothing");
}

#[test]
fn an_answer_to_an_older_key_never_undoes_a_newer_one() {
    let mut b = Bench::new(TWO, 1280.0, 800.0);
    b.key(Key::Return);
    press(&b.ui, Key::Return);
    b.letters("new");
    // The worker has done the Enter and not yet seen a letter.
    let Ok(Mail { cmd: Cmd::Page(PageMsg::Editors(m)), .. }) = b.rx.try_recv() else { panic!("Enter was not sent") };
    b.tell(m);
    assert_eq!(b.state().get_step_text(), "new");
    b.letters("er");
    b.pump();
    assert_eq!(b.state().get_step_text(), "newer");
    assert_eq!(b.steps()[..3], ["1 alpha", "*2 newer", "3 beta"]);
}

#[test]
fn carets_are_counted_in_characters() {
    let mut b = Bench::new("1. \u{65e5}\u{672c}\u{8a9e}\u{306e}\u{624b}\u{9806}\n", 1280.0, 800.0);
    b.key(Key::Return);
    for _ in 0..3 {
        b.key(Key::LeftArrow);
    }
    b.key(Key::Return);
    b.key(Key::Escape);
    assert_eq!(b.text(), "1. \u{65e5}\u{672c}\u{8a9e}\n2. \u{306e}\u{624b}\u{9806}\n");
    // Four bytes, and what is typed after a split goes on at the right place.
    b.key(Key::Return);
    b.letters("\u{1f600}x");
    b.pump();
    b.key(Key::LeftArrow);
    b.key(Key::Return);
    b.letters("\u{65e5}");
    b.pump();
    assert!(b.text().ends_with("\u{1f600}\n3. \u{65e5}x\n"), "{}", b.text());
}

#[test]
fn a_step_is_dragged_by_its_dots_to_any_list() {
    let mut b = Bench::new(TWO, 1280.0, 800.0);
    b.grab("Step 1: alpha");
    // Over the lower half of a step of the other list.
    let to = b.at("Step 1: gamma", 0.8);
    b.go(to);
    b.go(to);
    b.drop_at(to);
    assert_eq!(b.steps(), ["1 beta", "1 gamma", "*2 alpha", "3 delta"]);
    // Over the line that adds one: the end of that list.
    b.grab("Step 1: beta");
    let to = b.at("Add a step to Steps", 0.5);
    b.go(to);
    b.go(to);
    b.drop_at(to);
    assert_eq!(b.steps(), ["1 gamma", "2 alpha", "3 delta", "*4 beta"]);
    assert!(b.text().contains("## Before\n\n\n## Steps"), "{}", b.text());
    // Esc while it is held: it stays, and so does the dialog.
    let from = b.grab("Step 3: delta");
    b.go(LogicalPosition::new(from.x, from.y - 60.0));
    b.key(Key::Escape);
    b.drop_at(LogicalPosition::new(from.x, from.y - 60.0));
    assert_eq!(b.steps(), ["1 gamma", "2 alpha", "3 delta", "*4 beta"]);
    assert_eq!(b.ui.global::<Dialogs>().get_open(), "steps");
    // The list still has the keys.
    b.key(Key::UpArrow);
    assert_eq!(b.steps()[2], "*3 delta");
    b.undo_all();
    assert_eq!(b.text(), b.raw);
}

#[test]
fn a_drag_scrolls_at_the_edge() {
    let many: String = (1..=40).map(|n| format!("{n}. step number {n}\n")).collect();
    let mut b = Bench::new(&many, 1280.0, 700.0);
    let from = b.grab("Step 1: step number 1");
    let low = LogicalPosition::new(from.x, 640.0);
    b.go(low);
    b.go(low);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    for _ in 0..400 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    }
    wait();
    b.drop_at(low);
    let at = b.steps().iter().position(|s| s.starts_with('*')).unwrap();
    assert!(at > 30, "it landed at {at}: the list did not scroll");
    // And it is in sight.
    let row = b.at("Step 40: ", 0.5).y;
    assert!(row > 0.0 && row < 700.0, "the end of the list is at {row}");
}

#[test]
fn a_step_is_moved_and_deleted_from_the_keyboard_and_the_list_keeps_the_keys() {
    let mut b = Bench::new(TWO, 1280.0, 800.0);
    b.alt(Key::DownArrow);
    assert_eq!(b.steps(), ["1 beta", "*2 alpha", "1 gamma", "2 delta"]);
    // Not into the next list, and it says so.
    b.alt(Key::DownArrow);
    assert_eq!(b.steps()[1], "*2 alpha");
    assert_eq!(b.state().get_step_said(), "It is the last step of its list.");
    b.key(Key::Delete);
    assert_eq!(b.steps(), ["*1 beta", "1 gamma", "2 delta"]);
    b.key(Key::DownArrow);
    b.key(Key::DownArrow);
    assert_eq!(b.steps()[1], "*1 gamma");
    b.chord("z", false);
    assert_eq!(b.steps().len(), 4);
    // The arrow was no change, so nothing is there to do again but the delete.
    b.chord("Z", true);
    assert_eq!(b.steps().len(), 3);
    // While it is edited, the field goes with the step and keeps its caret.
    b.key(Key::Home);
    b.key(Key::DownArrow);
    b.key(Key::DownArrow);
    b.key(Key::Return);
    b.key(Key::LeftArrow);
    b.alt(Key::DownArrow);
    b.letters("_");
    b.pump();
    assert_eq!(b.steps()[1..], ["1 delta", "*2 gamm_a"]);
}

#[test]
fn the_menu_of_a_step_moves_switches_and_deletes_it() {
    let mut b = Bench::new(TWO, 1280.0, 800.0);
    click(&b.ui, &ElementHandle::find_by_accessible_label(&b.ui, "Menu of step 2").next().unwrap(), PointerEventButton::Left);
    b.pump();
    let line = |b: &Bench, l: &str| ElementHandle::find_by_accessible_label(&b.ui, l).find(|e| e.accessible_role() == Some(AccessibleRole::ListItem));
    let keys = Act::StepUp.spec().keys.unwrap().shown();
    assert!(line(&b, &format!("Move up, {keys}")).is_some(), "the menu did not open over the dialog");
    line(&b, "Move to \u{201c}Steps\u{201d}").unwrap().invoke_accessible_default_action();
    b.pump();
    assert_eq!(b.steps(), ["1 alpha", "*1 beta", "2 gamma", "3 delta"]);
    // The keys are back in the list after the menu.
    b.key(Key::DownArrow);
    assert_eq!(b.steps()[2], "*2 gamma");
    let id = b.state().get_step_chosen();
    let act = |b: &mut Bench, a: Act| {
        crate::actions::run(&b.ui, &Entry::new(a, id.to_string()));
        b.pump();
    };
    act(&mut b, Act::StepOff);
    assert_eq!(b.steps()[2..], ["* gamma", "2 delta"]);
    assert!(b.row("Step that is off: gamma").accessible_item_selected() == Some(true));
    act(&mut b, Act::StepDuplicate);
    assert_eq!(b.steps()[2..], [" gamma", "* gamma", "2 delta"]);
    act(&mut b, Act::StepBelow);
    b.letters("between");
    b.pump();
    b.key(Key::Escape);
    assert_eq!(b.steps()[2..], [" gamma", "*2 between", " gamma", "3 delta"]);
    b.undo_all();
    assert_eq!(b.text(), b.raw);
}

#[test]
fn a_suggestion_stands_at_the_caret_and_is_taken_with_enter() {
    let mut b = Bench::new(TWO, 375.0, 800.0);
    b.key(Key::Return);
    b.letters(" `app-d");
    b.pump();
    let list = ElementHandle::find_by_accessible_label(&b.ui, "Suggestions").next().expect("no suggestions");
    let (p, s) = (list.absolute_position(), list.size());
    assert!(p.x >= 0.0 && p.x + s.width <= 375.0 && p.y > 0.0 && p.y + s.height <= 800.0, "{p:?} {s:?}");
    // Beside the line that is typed, and never on it. The field has one line here.
    let field = ElementHandle::find_by_accessible_label(&b.ui, "Text of step 1").next().unwrap();
    let (top, end) = (field.absolute_position().y, field.absolute_position().y + field.size().height);
    assert!(p.y >= end - 4.0 || p.y + s.height <= top + 4.0, "{p:?} {s:?} is on {top}..{end}");
    // Esc closes the list and not the field.
    b.key(Key::Escape);
    assert!(b.state().get_step_typing() > 0 && b.state().get_step_suggestions().row_count() == 0);
    b.key(Key::Backspace);
    b.letters(" @app-d");
    b.pump();
    b.key(Key::Return);
    assert_eq!(b.state().get_step_text(), "alpha `app- `app-dev`");
    b.letters(".");
    b.pump();
    assert_eq!(b.state().get_step_text(), "alpha `app- `app-dev`.", "the caret is not after the suggestion");
    // A command nobody chose is not taken: Enter is the next step.
    b.letters(" /dep");
    b.pump();
    assert!(b.state().get_step_suggestions().row_count() > 0);
    b.key(Key::Return);
    assert_eq!(b.state().get_step_text(), "");
}

#[test]
fn a_step_is_shown_whole_and_the_field_grows_with_its_text() {
    let long = "a long step that goes on and on so that it does not fit on one line of the list at any width a window has here ".repeat(4);
    let mut b = Bench::new(&format!("1. {long}\n2. two\n"), 375.0, 900.0);
    let two = b.at("Step 2: two", 0.0).y;
    let whole = b.row("Step 1: ").size().height;
    assert!(whole > 150.0, "the step is cut");
    click(&b.ui, &b.row("Step 1: "), PointerEventButton::Left);
    b.pump();
    assert!(b.state().get_step_typing() > 0, "a click does not edit");
    let field = || ElementHandle::find_by_accessible_label(&b.ui, "Text of step 1").next().unwrap();
    let before = field().size().height;
    assert!(before > 150.0, "the field shows {before} of its text");
    // The source and the drawn text break at other words, and that differs with the letters of the
    // system: a few lines, and never most of the step.
    let moved = (b.at("Step 2: two", 0.0).y - two).abs();
    assert!(moved < whole / 2.0, "the list jumps by {moved} when a step of {whole} is edited");
    for _ in 0..3 {
        b.ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Shift.into() });
        press(&b.ui, Key::Return);
        b.ui.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Shift.into() });
    }
    wait();
    let after = ElementHandle::find_by_accessible_label(&b.ui, "Text of step 1").next().unwrap().size().height;
    assert!(after > before + 40.0, "{before} and then {after}");
}

#[test]
fn a_file_that_changed_under_the_draft_leaves_the_choice() {
    let mut b = Bench::new(TWO, 1024.0, 768.0);
    b.key(Key::Delete);
    let theirs = |b: &mut Bench, text: &str| {
        std::fs::write(&b.file, text).unwrap();
        b.show();
        assert!(b.state().get_step_stale() && !b.state().get_changed());
    };
    let choose = |b: &mut Bench, label: &str| {
        let e = ElementHandle::find_by_accessible_label(&b.ui, label).next().unwrap_or_else(|| panic!("no {label}"));
        click(&b.ui, &e, PointerEventButton::Left);
        b.pump();
        assert!(!b.state().get_step_stale());
    };
    theirs(&mut b, "1. theirs\n");
    choose(&mut b, "Keep my steps");
    assert_eq!(b.steps(), ["*1 beta", "1 gamma", "2 delta"]);
    assert!(b.state().get_changed() && b.state().get_step_can_undo());
    theirs(&mut b, "1. theirs again\n");
    choose(&mut b, "Load the new file");
    assert_eq!(b.steps(), ["*1 theirs again"]);
    b.key(Key::Return);
    assert!(b.state().get_step_typing() > 0, "the keys went with the bar");
}

#[test]
fn the_question_gives_the_keys_back_to_where_they_were() {
    let mut b = Bench::new(TWO, 1280.0, 800.0);
    b.key(Key::Return);
    b.letters("x");
    b.pump();
    b.key(Key::Escape);
    b.key(Key::Escape);
    assert!(b.state().get_asking(), "Esc in the list does not close");
    b.key(Key::Return);
    assert!(!b.state().get_asking());
    b.key(Key::DownArrow);
    assert_eq!(b.steps()[1], "*2 beta");
}

#[test]
fn tab_stays_in_the_dialog_and_passes_a_code_block_by() {
    let mut b = Bench::new("1. Run:\n\n   ```sh\n   cargo test --workspace\n   ```\n2. two\n", 1440.0, 900.0);
    b.key(Key::Delete);
    let mut walk = Vec::new();
    for _ in 0..30 {
        press(&b.ui, Key::Tab);
        walk.push(focused(&b.ui));
    }
    // Round and round, the same stops each time, and nothing of the window behind.
    let ring = 1 + walk[1..].iter().position(|w| *w == walk[0]).unwrap_or_else(|| panic!("Tab never comes round:\n  {}", walk.join("\n  ")));
    let way = walk[..ring].join("\n  ");
    assert!(walk.iter().enumerate().all(|(i, w)| *w == walk[i % ring]), "each round is another:\n  {}", walk.join("\n  "));
    for part in ["MetaDialog::keys", "StepList::keys", "CodeView::keys", "Btn::focus"] {
        assert!(way.contains(part), "Tab misses {part}:\n  {way}");
    }
    let behind = |w: &String| w.contains("BarItem") || w.contains("Nav") || w == "nothing";
    assert!(!walk.iter().any(behind), "Tab left the dialog:\n  {way}");
    for _ in 0..30 {
        press(&b.ui, Key::Backtab);
        let at = focused(&b.ui);
        assert!(!behind(&at), "Shift+Tab left the dialog: {at}");
    }
    // The question over the dialog is a ring of its own.
    b.ui.global::<EditorState>().set_asking(true);
    b.pump();
    for key in [Key::Tab, Key::Backtab] {
        for _ in 0..8 {
            press(&b.ui, key);
            let at = focused(&b.ui);
            assert!(!behind(&at) && !at.contains("StepList") && !at.contains("CodeView"), "the focus left the question: {at}");
        }
    }
    b.ui.global::<EditorState>().set_asking(false);
    b.pump();
    b.ui.global::<EditorState>().invoke_step_undo();
    b.pump();
    assert_eq!(ElementHandle::find_by_accessible_label(&b.ui, "Code, sh").count(), 1);
    let mut walk = Vec::new();
    for _ in 0..30 {
        press(&b.ui, Key::Tab);
        walk.push(focused(&b.ui));
    }
    // The pane of the changes is the one code to stop at.
    assert!(walk.iter().any(|w| w.contains("StepList::keys")), "Tab misses the list:\n  {}", walk.join("\n  "));
    let code: std::collections::BTreeSet<_> = walk.iter().filter(|w| w.contains("CodeView::")).collect();
    assert_eq!(code.len(), 1, "a code block in a step is a stop:\n  {}", walk.join("\n  "));
}
