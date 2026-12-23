//! Previewed text in the colours of the chosen theme (ADR 0017; ui/parts/code.slint). hv-core has
//! marked the text off this thread; here a row becomes a styled text when the window asks for it,
//! so another theme costs the rows on screen and nothing more.
//!
//! A text goes to Slint as a handle: a model whose only use there is to be handed back. Slint has
//! no type for "something of Rust", and a model compares by identity, which is what is wanted.

use crate::convert::{s, txt};
use crate::pages::Ctx;
use crate::worker::Cmd;
use crate::{AppWindow, CodeRow, CodeSize, CodeSpan, PreviewTheme};
use hv_core::code::{self as core, Class, Code, Grid, Lang, Mark, Row};
use hv_core::config::Config;
use hv_core::i18n::tr;
use hv_core::themes::{self, Theme};
use hv_core::view::Msg as PageMsg;
use hv_core::view::settings::Msg;
use slint::{ComponentHandle, Model, ModelRc, ModelTracker, SharedString, StyledText, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

struct Doc {
    code: Arc<Code>,
    /// Broken to the last two widths asked for: a text may stand in two views at once.
    rows: RefCell<Vec<(Grid, Rc<Vec<Row>>)>>,
}

impl Model for Doc {
    type Data = SharedString;
    fn row_count(&self) -> usize {
        if self.code.is_empty() { 0 } else { self.code.len() }
    }
    fn row_data(&self, i: usize) -> Option<SharedString> {
        (i < self.row_count()).then(|| self.code.line(i).into())
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        // It never changes; another text is another handle.
        &()
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl Doc {
    fn rows(&self, cols: i32) -> Rc<Vec<Row>> {
        let grid = Grid { cols: cols.max(1) as u32, ..GRID.get() };
        let mut kept = self.rows.borrow_mut();
        if let Some(i) = kept.iter().position(|(g, _)| *g == grid) {
            return kept[i].1.clone();
        }
        let rows = Rc::new(if self.code.is_empty() { Vec::new() } else { core::rows(&self.code, grid) });
        if kept.len() > 1 {
            kept.remove(0);
        }
        kept.push((grid, rows.clone()));
        rows
    }
}

/// The two choices, and the one tried out in the picker.
#[derive(Default)]
struct Look {
    light: String,
    dark: String,
    is_dark: bool,
    trying: Option<&'static Theme>,
    /// The theme on screen.
    now: Option<&'static Theme>,
    /// The list of the picker, in its order.
    listed: Vec<&'static Theme>,
}

impl Look {
    fn kept(&self, dark: bool) -> &'static Theme {
        themes::named(if dark { &self.dark } else { &self.light }, dark)
    }
    fn shown(&self) -> &'static Theme {
        self.now.unwrap_or_else(|| self.trying.unwrap_or_else(|| self.kept(self.is_dark)))
    }
}

thread_local! {
    static DOCS: RefCell<Vec<Weak<Doc>>> = const { RefCell::new(Vec::new()) };
    /// How wide things are drawn; `cols` is set for each use.
    static GRID: Cell<Grid> = const { Cell::new(Grid { cols: 80, wide: 2.0, emoji: 3.0 }) };
    static LOOK: RefCell<Look> = RefCell::default();
}

/// The handle of a text, the same one while the text is shown anywhere: what is selected in a view
/// stays when its page is built again.
pub fn doc(code: &Arc<Code>) -> ModelRc<SharedString> {
    DOCS.with(|d| {
        let mut d = d.borrow_mut();
        d.retain(|w| w.strong_count() > 0);
        if let Some(old) = d.iter().filter_map(Weak::upgrade).find(|o| Arc::ptr_eq(&o.code, code)) {
            return ModelRc::from(old);
        }
        let new = Rc::new(Doc { code: code.clone(), rows: RefCell::default() });
        d.push(Rc::downgrade(&new));
        ModelRc::from(new)
    })
}

/// A format of ours with styled texts in its places. The one way besides
/// `StyledText::from_markdown` that text of a repository reaches styled text (invariant 5): a
/// `PLACE` in the format is filled with an argument as it is, and an argument is never read as
/// markup. The format is made of numbers and signs of this file; no caller hands one in.
mod compose {
    use hv_core::code::Class;
    use hv_core::themes::Theme;
    use slint::StyledText;
    use slint::private_unstable_api::re_exports::parse_markdown;
    use std::fmt::Write;

    const PLACE: char = '\u{e541}';

    /// The pieces of one line, each in the colour and weight of its class.
    pub fn line(theme: &Theme, pieces: &[(Class, String)]) -> StyledText {
        let (mut format, mut args) = (String::new(), Vec::new());
        for (class, text) in pieces.iter().filter(|p| !p.1.is_empty()) {
            let sign = if theme.is_bold(*class) { "**" } else if theme.is_italic(*class) { "*" } else { "" };
            let _ = write!(format, "<font color=\"#{:06x}\">{sign}{PLACE}{sign}</font>", theme.color(*class) & 0xff_ffff);
            args.push(StyledText::from_plain_text(text));
        }
        parse_markdown(&format, &args)
    }

    pub fn bold(text: &StyledText) -> StyledText {
        parse_markdown(&format!("**{PLACE}**"), std::slice::from_ref(text))
    }
}
pub use compose::bold;

fn with<R: Default>(doc: &ModelRc<SharedString>, f: impl FnOnce(&Doc) -> R) -> R {
    doc.as_any().downcast_ref::<Doc>().map(f).unwrap_or_default()
}

fn with_row<R: Default>(doc: &ModelRc<SharedString>, cols: i32, i: i32, f: impl FnOnce(&Doc, &Row, bool) -> R) -> R {
    with(doc, |d| {
        let rows = d.rows(cols);
        let Some(row) = usize::try_from(i).ok().and_then(|i| rows.get(i)) else { return R::default() };
        // The last row of its line: behind it stands the line end.
        let last = rows.get(i as usize + 1).is_none_or(|n| n.line != row.line);
        f(d, row, last)
    })
}

#[cfg(test)]
thread_local!(static MADE: Cell<usize> = const { Cell::new(0) });

fn row(doc: &ModelRc<SharedString>, cols: i32, i: i32) -> CodeRow {
    #[cfg(test)]
    MADE.set(MADE.get() + 1);
    with_row(doc, cols, i, |d, r, _| {
        let theme = LOOK.with(|l| l.borrow().shown());
        let line = r.line as usize;
        let range = r.start as usize..r.end as usize;
        let mark = d.code.mark(line);
        let starts = r.start as usize == d.code.range(line).start;
        let mut at = r.indent;
        let pieces: Vec<(Class, String)> =
            d.code.pieces(line, range.clone()).into_iter().map(|(c, t)| (c, core::drawn(t, &mut at, GRID.get()))).collect();
        CodeRow {
            text: if mark == Mark::Note { StyledText::from_plain_text(&pieces.iter().map(|p| p.1.as_str()).collect::<String>()) } else { compose::line(theme, &pieces) },
            spoken: d.code.text().get(range).unwrap_or("").into(),
            number: if starts { s((line + 1).to_string()) } else { s("") },
            sign: match mark {
                Mark::Same => 0,
                Mark::Added => 1,
                Mark::Removed => 2,
                Mark::Note => 3,
            },
            starts,
            indent: r.indent,
        }
    })
}

fn selected(doc: &ModelRc<SharedString>, cols: i32, i: i32, a: i32, b: i32) -> CodeSpan {
    with_row(doc, cols, i, |d, r, last| {
        let (a, b) = (a.max(0) as u32, b.max(0) as u32);
        if a == b || b < r.start || a > r.end || (a == r.end && !last) {
            return CodeSpan::default();
        }
        let x = |at: u32| core::x_of(&d.code, r, at as usize, GRID.get());
        // A line end that is taken along shows as half a letter.
        CodeSpan { from: x(a.max(r.start)), to: x(b.min(r.end)) + if last && b > r.end { 0.5 } else { 0.0 } }
    })
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<crate::Code>();
    g.set_sample(sample());
    g.on_size(|doc, cols, _| {
        with(&doc, |d| {
            let rows = d.rows(cols);
            CodeSize { rows: rows.len() as i32, columns: rows.iter().fold(0.0, |w, r| r.width.max(w)) }
        })
    });
    g.on_digits(|doc| with(&doc, |d| if d.code.is_diff() { -1 } else { d.code.len().to_string().len() as i32 }));
    g.on_row(|doc, cols, i, _| row(&doc, cols, i));
    g.on_selected(|doc, cols, i, a, b, _| selected(&doc, cols, i, a, b));
    g.on_place(|doc, cols, i, x, _| with_row(&doc, cols, i, |d, r, _| core::at_x(&d.code, r, x, GRID.get()) as i32));
    g.on_word(|doc, at, end| {
        with(&doc, |d| {
            let w = core::word_at(&d.code, at.max(0) as usize);
            (if end { w.end } else { w.start }) as i32
        })
    });
    g.on_length_of(|doc| with(&doc, |d| d.code.text().len() as i32));
    let w = ui.as_weak();
    g.on_copy(move |doc, a, b| {
        let text = with(&doc, |d| d.code.copy(a.max(0) as usize, b.max(0) as usize));
        if let Some(ui) = w.upgrade().filter(|_| !text.is_empty()) {
            crate::actions::copy(&ui, &text);
        }
    });
    let w = ui.as_weak();
    g.on_measured(move |letter, full, emoji| {
        if letter < 1.0 {
            return;
        }
        // Rounded up: a row may end early and never late.
        let of = |x: f32| ((x / letter) * 100.0).ceil() / 100.0;
        let grid = Grid { cols: 80, wide: of(full).max(1.0), emoji: of(emoji).max(1.0) };
        if GRID.replace(grid) != grid
            && let Some(ui) = w.upgrade()
        {
            redraw(&ui);
        }
    });
    let w = ui.as_weak();
    g.on_dark(move |on| {
        let Some(ui) = w.upgrade() else { return };
        let other = LOOK.with(|l| std::mem::replace(&mut l.borrow_mut().is_dark, on) != on);
        // The list was for a look that is gone: the old choice stays.
        if other && ui.global::<crate::Code>().get_picking() {
            close(&ui);
        }
        show(&ui);
    });
    let w = ui.as_weak();
    g.on_pick(move |dark| {
        if let Some(ui) = w.upgrade() {
            open(&ui, dark);
        }
    });
    let w = ui.as_weak();
    g.on_try(move |i| {
        let Some(ui) = w.upgrade() else { return };
        LOOK.with(|l| {
            let mut l = l.borrow_mut();
            l.trying = usize::try_from(i).ok().and_then(|i| l.listed.get(i).copied()).or(l.trying);
        });
        ui.global::<crate::Code>().set_hot(i);
        show(&ui);
    });
    let (w, c) = (ui.as_weak(), ctx.clone());
    g.on_keep(move || {
        let Some(ui) = w.upgrade() else { return };
        let dark = ui.global::<crate::Code>().get_for_dark();
        let chosen = LOOK.with(|l| {
            let mut l = l.borrow_mut();
            let id = l.trying.map_or(String::new(), |t| t.id.to_string());
            let kept = if dark { &mut l.dark } else { &mut l.light };
            (!id.is_empty() && *kept != id).then(|| {
                *kept = id.clone();
                id
            })
        });
        if let Some(id) = chosen {
            c.send(Cmd::Page(PageMsg::Settings(Msg::SetPreview { dark, id })));
        }
        close(&ui);
    });
    let w = ui.as_weak();
    g.on_cancel(move || {
        if let Some(ui) = w.upgrade() {
            close(&ui);
        }
    });
    let (w, c) = (ui.as_weak(), ctx.clone());
    g.on_set_numbers(move |on| {
        if let Some(ui) = w.upgrade() {
            ui.global::<crate::Code>().set_numbers(on);
            c.send(Cmd::Page(PageMsg::Settings(Msg::SetPreviewNumbers(on))));
        }
    });
    let (w, c) = (ui.as_weak(), ctx.clone());
    g.on_set_wrap(move |on| {
        if let Some(ui) = w.upgrade() {
            ui.global::<crate::Code>().set_wrap(on);
            c.send(Cmd::Page(PageMsg::Settings(Msg::SetPreviewWrap(on))));
        }
    });
    show(ui);
}

/// The choices as they were kept.
pub fn start(ui: &AppWindow, config: &Config) {
    LOOK.with(|l| {
        let mut l = l.borrow_mut();
        l.light = config.preview_light.clone();
        l.dark = config.preview_dark.clone();
    });
    let g = ui.global::<crate::Code>();
    g.set_numbers(config.preview_numbers);
    g.set_wrap(config.preview_wrap);
    show(ui);
}

fn open(ui: &AppWindow, dark: bool) {
    let g = ui.global::<crate::Code>();
    let (list, at) = LOOK.with(|l| {
        let mut l = l.borrow_mut();
        l.listed = themes::listed(dark);
        l.trying = Some(l.kept(dark));
        let at = l.listed.iter().position(|t| t.id == l.kept(dark).id).unwrap_or(0);
        (l.listed.clone(), at as i32)
    });
    let row = |t: &&'static Theme| PreviewTheme {
        id: s(t.id),
        name: txt(t.name),
        note: if t.readable() { s("") } else { txt(tr("some faint colours")) },
        ground: color(t.ground),
        text: color(t.text()),
        accent: color(t.color(Class::Keyword)),
    };
    g.set_themes(ModelRc::new(VecModel::from(list.iter().map(row).collect::<Vec<_>>())));
    g.set_for_dark(dark);
    g.set_kept(at);
    g.set_hot(at);
    g.set_picking(true);
    show(ui);
}

fn close(ui: &AppWindow) {
    LOOK.with(|l| l.borrow_mut().trying = None);
    ui.global::<crate::Code>().set_picking(false);
    show(ui);
}

fn color(argb: u32) -> slint::Color {
    slint::Color::from_argb_encoded(argb)
}

fn redraw(ui: &AppWindow) {
    let g = ui.global::<crate::Code>();
    g.set_look(g.get_look().wrapping_add(1));
}

/// Put the theme that is chosen, or tried, on every preview.
fn show(ui: &AppWindow) {
    let g = ui.global::<crate::Code>();
    let (theme, new) = LOOK.with(|l| {
        let mut l = l.borrow_mut();
        g.set_light_name(txt(l.kept(false).name));
        g.set_dark_name(txt(l.kept(true).name));
        g.set_name(txt(l.kept(l.is_dark).name));
        let theme = l.trying.unwrap_or_else(|| l.kept(l.is_dark));
        let new = !l.now.is_some_and(|n| std::ptr::eq(n, theme)) || g.get_look() == 0;
        l.now = Some(theme);
        (theme, new)
    });
    if !new {
        return;
    }
    g.set_ground(color(theme.ground));
    g.set_text(color(theme.text()));
    g.set_number(color(theme.number()));
    g.set_border(color(theme.border()));
    g.set_selection(color(theme.selection));
    let (added, removed) = if theme.dark { (0xff6ccb5f, 0xffff99a4) } else { (0xff0f7b0f, 0xffc42b1c) };
    g.set_added(color(added));
    g.set_removed(color(removed));
    redraw(ui);
}

/// A few lines with most of what a theme colours.
fn sample() -> ModelRc<SharedString> {
    thread_local!(static SAMPLE: Arc<Code> = Arc::new(Code::new(Lang::Python, "# Count the open tasks\nimport sys\n\ndef count(path, most=100):\n    text = open(path).read()\n    return text.count(\"[ ]\\n\")\n")));
    SAMPLE.with(doc)
}

#[cfg(test)]
#[path = "code_tests.rs"]
mod tests;
