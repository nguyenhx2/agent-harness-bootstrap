//! A file's text with its syntax marked, for every place that shows code (ADR 0017).
//!
//! A `Class` says what a stretch of text is, never which colour it has: `crate::themes` gives the
//! colours. So a `Code` is made once, on the worker, and another theme needs nothing from here.
//!
//! `rows` breaks the lines for a view that is so many columns wide. It lives here and not in the
//! window because it is plain arithmetic over the text, and the tests can hold it to its rules.

mod lang;
mod scan;

pub use lang::Lang;

use crate::view::editors::{DiffKind, DiffLine};
use std::ops::Range;
use unicode_width::UnicodeWidthChar;

/// What a stretch of text is. The order is the order of the colours in `themes::Theme::colors`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    Plain,
    Comment,
    String,
    Escape,
    Number,
    /// `true`, `null` and the like.
    Constant,
    /// Control flow.
    Keyword,
    /// A word that declares something: `fn`, `let`, `class`.
    Storage,
    Function,
    Type,
    Variable,
    /// A key of JSON or of an object.
    Property,
    /// A key of YAML or TOML.
    Key,
    Tag,
    Attribute,
    Operator,
    // Markdown.
    Heading,
    Bold,
    Italic,
    Raw,
    Quote,
    /// The sign of a list.
    Mark,
}

impl Class {
    pub const ALL: [Class; 22] = [
        Class::Plain,
        Class::Comment,
        Class::String,
        Class::Escape,
        Class::Number,
        Class::Constant,
        Class::Keyword,
        Class::Storage,
        Class::Function,
        Class::Type,
        Class::Variable,
        Class::Property,
        Class::Key,
        Class::Tag,
        Class::Attribute,
        Class::Operator,
        Class::Heading,
        Class::Bold,
        Class::Italic,
        Class::Raw,
        Class::Quote,
        Class::Mark,
    ];
}

/// A stretch of one line, in bytes of the whole text. What no span covers is `Class::Plain`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub class: Class,
}

/// What a line of a diff is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    Same,
    Added,
    Removed,
    /// A remark of the app in place of lines left out.
    Note,
}

/// A text, its lines and what they hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Code {
    text: String,
    lang: Lang,
    /// The byte range of every line, without its line end.
    lines: Vec<(u32, u32)>,
    spans: Vec<Span>,
    /// The first span of every line, and the number of spans at the end.
    first: Vec<u32>,
    /// One for each line of a diff; empty for a file.
    marks: Vec<Mark>,
}

/// Where the lines of `text` are. A line end at the very end starts no further line.
fn line_ranges(text: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut at = 0;
    for l in text.split_inclusive('\n') {
        let body = l.strip_suffix('\n').map(|b| b.strip_suffix('\r').unwrap_or(b)).unwrap_or(l);
        out.push((at as u32, (at + body.len()) as u32));
        at += l.len();
    }
    if out.is_empty() {
        out.push((0, 0));
    }
    out
}

fn first_spans(lines: &[(u32, u32)], spans: &[Span]) -> Vec<u32> {
    let mut out = Vec::with_capacity(lines.len() + 1);
    let mut n = 0;
    for (start, _) in lines {
        while spans.get(n).is_some_and(|s| s.start < *start) {
            n += 1;
        }
        out.push(n as u32);
    }
    out.push(spans.len() as u32);
    out
}

impl Code {
    pub fn new(lang: Lang, text: impl Into<String>) -> Code {
        let text = text.into();
        // Offsets are 32 bits. No caller comes near (the preview reads 256 KB).
        let spans = if text.len() < u32::MAX as usize { scan::scan(lang, &text) } else { Vec::new() };
        let lines = line_ranges(&text);
        let first = first_spans(&lines, &spans);
        Code { text, lang, lines, spans, first, marks: Vec::new() }
    }

    /// The text of the file at `path`, in the language its name says, or its first line.
    pub fn of_file(path: &str, text: impl Into<String>) -> Code {
        let text = text.into();
        Code::new(Lang::of_file(path, &text), text)
    }

    /// The lines of a diff of `old` against `new` (`view::editors::diff`), each coloured as in the
    /// text it comes from: a line in the middle of a long string is a string.
    pub fn of_diff(lines: &[DiffLine], old: &str, new: &str, lang: Lang) -> Code {
        let (old, new) = (Code::new(lang, old), Code::new(lang, new));
        let mut out = Code { lang, ..Code::default() };
        for (i, l) in lines.iter().enumerate() {
            if i > 0 {
                out.text.push('\n');
            }
            let at = out.text.len() as u32;
            let (from, mark) = match l.kind {
                DiffKind::Same => (Some(&new), Mark::Same),
                DiffKind::Added => (Some(&new), Mark::Added),
                DiffKind::Removed => (Some(&old), Mark::Removed),
                DiffKind::Skipped => (None, Mark::Note),
            };
            out.first.push(out.spans.len() as u32);
            out.text.push_str(&l.text);
            out.lines.push((at, out.text.len() as u32));
            out.marks.push(mark);
            // The line it was taken from still holds the same text.
            if let Some(c) = from.filter(|c| l.at < c.lines.len() && c.line(l.at) == l.text) {
                let base = c.lines[l.at].0;
                out.spans.extend(c.spans_of(l.at).iter().map(|s| Span { start: s.start - base + at, end: s.end - base + at, ..*s }));
            }
        }
        if out.lines.is_empty() {
            out.lines.push((0, 0));
            out.first.push(0);
        }
        out.first.push(out.spans.len() as u32);
        out
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn is_diff(&self) -> bool {
        !self.marks.is_empty()
    }

    /// How many lines there are; never 0.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.marks.is_empty()
    }

    pub fn mark(&self, line: usize) -> Mark {
        self.marks.get(line).copied().unwrap_or_default()
    }

    pub fn range(&self, line: usize) -> Range<usize> {
        self.lines.get(line).map_or(0..0, |(a, b)| *a as usize..*b as usize)
    }

    /// Line `line` without its line end, "" when there is none.
    pub fn line(&self, line: usize) -> &str {
        self.text.get(self.range(line)).unwrap_or("")
    }

    pub fn spans_of(&self, line: usize) -> &[Span] {
        let at = |i: usize| self.first.get(i).map_or(0, |n| *n as usize);
        self.spans.get(at(line)..at(line + 1)).unwrap_or(&[])
    }

    /// The part of line `line` in `range` (bytes of the text), cut where the class changes.
    pub fn pieces(&self, line: usize, range: Range<usize>) -> Vec<(Class, &str)> {
        let mut out = Vec::new();
        let mut at = range.start;
        let mut put = |class, a: usize, b: usize| {
            if let Some(t) = self.text.get(a..b).filter(|t| !t.is_empty()) {
                out.push((class, t));
            }
        };
        let spans = self.spans_of(line);
        let from = spans.partition_point(|s| s.end as usize <= range.start);
        for s in &spans[from..] {
            let (a, b) = ((s.start as usize).max(at), (s.end as usize).min(range.end));
            if a >= b {
                break;
            }
            put(Class::Plain, at, a);
            put(s.class, a, b);
            at = b;
        }
        put(Class::Plain, at, range.end);
        out
    }

    /// The source between two places, whichever comes first: what a copy takes. In a diff the
    /// app's own remarks are left out.
    pub fn copy(&self, a: usize, b: usize) -> String {
        let (a, b) = (a.min(b), a.max(b).min(self.text.len()));
        if !self.is_diff() {
            return self.text.get(a..b).unwrap_or("").to_string();
        }
        let mut out = Vec::new();
        for (i, (from, to)) in self.lines.iter().enumerate() {
            let (from, to) = ((*from as usize).max(a), (*to as usize).min(b));
            if from <= to && self.mark(i) != Mark::Note {
                out.push(self.text.get(from..to).unwrap_or(""));
            }
        }
        out.join("\n")
    }
}

/// How wide things are, in columns: the advance of a letter is 1. The window measures the others in
/// the face it draws them in, which is not the monospaced one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// Columns of a row.
    pub cols: u32,
    /// A full-width character.
    pub wide: f32,
    /// An emoji.
    pub emoji: f32,
}

/// A tab goes to the next multiple of this.
const TAB: u32 = 4;
/// No row is longer, also when lines are not wrapped: one line of 256 KB would be one layout.
pub const LONGEST: u32 = 1000;

impl Grid {
    /// The width of `c` at column `at`, in columns. For a character that the monospaced face may not
    /// have, the width of the widest it could be drawn with: a row may end early, never late.
    fn width(&self, c: char, at: f32) -> f32 {
        match c {
            '\t' => TAB as f32 - at % TAB as f32,
            // Letters of Europe, punctuation, boxes: every monospaced face has them.
            ' '..='~' | '\u{a0}'..='\u{2ff}' | '\u{370}'..='\u{482}' | '\u{48a}'..='\u{52f}' | '\u{2010}'..='\u{2027}' | '\u{2500}'..='\u{259f}' => 1.0,
            // The signs that are drawn as emoji, some of them only when U+FE0F follows.
            '\u{1f000}'..='\u{1faff}' | '\u{2300}'..='\u{23ff}' | '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}' => self.emoji.max(self.wide),
            c if c.is_control() => self.wide,
            c if c.width() == Some(0) => 0.0,
            _ => self.wide.max(1.0),
        }
    }

    /// The width of `text` from column `at` on.
    fn after(&self, text: &str, at: f32) -> f32 {
        text.chars().fold(at, |x, c| x + self.width(c, x))
    }
}

/// One line on screen: a line of the text, or a part of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub line: u32,
    /// Bytes of the text.
    pub start: u32,
    pub end: u32,
    /// Columns before the text: a line goes on under its own indentation.
    pub indent: f32,
    /// Its width with the indentation.
    pub width: f32,
}

/// The lines of `code` as rows of a grid.
pub fn rows(code: &Code, grid: Grid) -> Vec<Row> {
    let cols = grid.cols.clamp(8, LONGEST);
    let mut out = Vec::with_capacity(code.len());
    for (i, (start, end)) in code.lines.iter().enumerate() {
        let text = code.line(i);
        if text.len() <= cols as usize && text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
            out.push(Row { line: i as u32, start: *start, end: *end, indent: 0.0, width: text.len() as f32 });
        } else {
            wrap(text, i as u32, *start, Grid { cols, ..grid }, &mut out);
        }
    }
    out
}

/// Break one line. After a space where there is one, else after one of the signs a path, a list or
/// a name is made of, else where the row ends.
fn wrap(text: &str, line: u32, base: u32, grid: Grid, out: &mut Vec<Row>) {
    let cols = grid.cols as f32;
    let hang = grid.after(&text[..text.len() - text.trim_start_matches([' ', '\t']).len()], 0.0);
    // Deep indentation leaves no room to go on under.
    let hang = if hang > cols / 2.0 { 0.0 } else { hang };
    let mut indent = 0.0;
    let (mut start, mut at) = (0, indent);
    // The best places to break after, and the width up to there.
    let mut space: Option<(usize, f32)> = None;
    let mut sign: Option<(usize, f32)> = None;
    let mut i = 0;
    let mut inked = false;
    while let Some(c) = text.get(i..).and_then(|t| t.chars().next()) {
        let w = grid.width(c, at);
        if at + w > cols && i > start {
            // A space may hang over the edge: nobody sees it.
            if c == ' ' {
                space = Some((i + 1, at));
                i += 1;
            }
            let (cut, wid) = space.or(sign).unwrap_or((i, at));
            out.push(Row { line, start: base + start as u32, end: base + cut as u32, indent, width: wid });
            (start, i, indent, at) = (cut, cut, hang, hang);
            (space, sign) = (None, None);
            continue;
        }
        at += w;
        i += c.len_utf8();
        match c {
            // The indentation is no place to break.
            ' ' | '\t' if inked => space = Some((i, at)),
            ' ' | '\t' => {}
            '/' | '\\' | ',' | ';' | '{' | '(' | '[' | '.' | '|' | '&' | '=' => (sign, inked) = (Some((i, at)), true),
            // A full-width character stands for itself.
            c if !c.is_ascii() && c.width() == Some(2) => (space, inked) = (Some((i, at)), true),
            _ => inked = true,
        }
    }
    if start < text.len() || start == 0 {
        out.push(Row { line, start: base + start as u32, end: base + text.len() as u32, indent, width: at });
    }
}

/// The text of a row.
fn row_text<'a>(code: &'a Code, row: &Row) -> &'a str {
    code.text.get(row.start as usize..row.end as usize).unwrap_or("")
}

/// How far into `row`, in columns, the byte `at` of the text is.
pub fn x_of(code: &Code, row: &Row, at: usize, grid: Grid) -> f32 {
    let at = at.clamp(row.start as usize, row.end as usize) - row.start as usize;
    grid.after(row_text(code, row).get(..at).unwrap_or(""), row.indent)
}

/// The byte of the text nearest to column `x` of `row`: the place between two characters.
pub fn at_x(code: &Code, row: &Row, x: f32, grid: Grid) -> usize {
    let mut at = row.indent;
    for (i, c) in row_text(code, row).char_indices() {
        let w = grid.width(c, at);
        // A mark that sits on the character before it is no place of its own.
        if w > 0.0 && x < at + w / 2.0 {
            return row.start as usize + i;
        }
        at += w;
    }
    row.end as usize
}

/// The word at byte `at`, or the run of signs or blanks there.
pub fn word_at(code: &Code, at: usize) -> Range<usize> {
    let line = code.lines.partition_point(|l| l.0 as usize <= at).saturating_sub(1);
    let r = code.range(line);
    let text = code.line(line);
    let kind = |c: char| if c.is_alphanumeric() || c == '_' { 0 } else if c.is_whitespace() { 1 } else { 2 };
    let at = at.clamp(r.start, r.end) - r.start;
    let Some(here) = text.get(at..).and_then(|t| t.chars().next()).or_else(|| text.chars().next_back()).map(kind) else { return r };
    let start = text.get(..at).unwrap_or("").trim_end_matches(|c| kind(c) == here).len();
    let end = at + text.get(at..).map_or(0, |t| t.len() - t.trim_start_matches(|c| kind(c) == here).len());
    r.start + start..r.start + end
}

/// A piece of a row as it is drawn: tabs as the spaces they stand for, and a control character as
/// a sign, so that no byte of a file is invisible. `at` is the column it starts at, moved on.
pub fn drawn(text: &str, at: &mut f32, grid: Grid) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let w = grid.width(c, *at);
        match c {
            '\t' => (0..w.ceil() as usize).for_each(|_| out.push(' ')),
            c if c.is_control() => out.push('\u{fffd}'),
            c => out.push(c),
        }
        *at += w;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: Grid = Grid { cols: 20, wide: 1.5, emoji: 2.5 };

    fn texts(code: &Code, grid: Grid) -> Vec<String> {
        rows(code, grid).iter().map(|r| code.text[r.start as usize..r.end as usize].to_string()).collect()
    }

    #[test]
    fn lines_are_counted_as_an_editor_counts_them() {
        for (text, n) in [("", 1), ("a", 1), ("a\n", 1), ("a\n\n", 2), ("a\r\nb", 2)] {
            assert_eq!(Code::new(Lang::Plain, text).len(), n, "{text:?}");
        }
        assert_eq!(Code::new(Lang::Plain, "a\r\nb").line(0), "a");
    }

    #[test]
    fn rows_break_between_tokens_and_hold_every_character() {
        let c = Code::new(Lang::Plain, "  one two three four five six\nshort\n.claude/agents/code-reviewer-of-everything.md\n");
        let t = texts(&c, GRID);
        assert_eq!(t, ["  one two three four ", "five six", "short", ".claude/agents/", "code-reviewer-of-eve", "rything.md"]);
        let r = rows(&c, GRID);
        assert_eq!((r[0].indent, r[1].indent), (0.0, 2.0), "a line goes on under its indentation");
        for text in ["漢字とかなの長い行をここで折り返します", "a\tb\tc\td\te\tf\tg", "x".repeat(99).as_str(), " ".repeat(50).as_str(), "é\u{301}a b", "ok ✅ 🚀🚀🚀 and more 🚀 to go"] {
            for cols in [8, 9, 13, 20, 2000] {
                let c = Code::new(Lang::Plain, text);
                let g = Grid { cols, wide: 1.7, emoji: 2.3 };
                assert_eq!(texts(&c, g).concat(), text, "{cols}");
                assert!(rows(&c, g).iter().all(|r| r.width <= cols.max(8) as f32 + 0.01), "{text} runs over {cols}");
            }
        }
    }

    #[test]
    fn a_place_in_a_row_and_its_column_agree() {
        let c = Code::new(Lang::Plain, "\tlet 漢字 = \"é\"; more words to wrap");
        for r in rows(&c, GRID) {
            for (i, _) in c.text[r.start as usize..r.end as usize].char_indices() {
                let at = r.start as usize + i;
                assert_eq!(at_x(&c, &r, x_of(&c, &r, at, GRID), GRID), at);
            }
            assert_eq!(at_x(&c, &r, 999.0, GRID), r.end as usize);
        }
        let mut at = 0.0;
        assert_eq!(drawn("\ta\u{1b}\tb", &mut at, GRID), "    a\u{fffd}  b");
    }

    #[test]
    fn a_word_is_taken_whole_and_never_past_its_line() {
        let c = Code::new(Lang::Plain, "let two_words = 漢字;\n\nx");
        let word = |at: usize| &c.text[word_at(&c, at)];
        assert_eq!([word(0), word(6), word(3), word(14), word(16)], ["let", "two_words", " ", "=", "漢字"]);
        assert_eq!([word(23), word(24), word(25)], [";", "", "x"]);
        assert_eq!(word(c.text.len()), "x");
    }

    #[test]
    fn pieces_give_the_text_back_and_copying_takes_the_source() {
        let c = Code::new(Lang::Json, "{\n  \"a\": [1, true]\n}\n");
        for i in 0..c.len() {
            let all: String = c.pieces(i, c.range(i)).iter().map(|(_, t)| *t).collect();
            assert_eq!(all, c.line(i));
        }
        let r = c.range(1);
        assert_eq!(c.pieces(1, r.start + 3..r.start + 7).iter().map(|p| p.1).collect::<Vec<_>>(), ["a\"", ": "]);
        assert_eq!(c.copy(r.end, 0), "{\n  \"a\": [1, true]");
    }

    #[test]
    fn a_line_of_a_diff_is_coloured_as_in_its_file() {
        let old = "fn a() {\n    let x = \"one\n        two\n    \";\n}\n";
        let new = "fn a() {\n    let x = \"one\n        2\n    \";\n}\n";
        let d = crate::view::editors::diff(old, new, 1);
        let c = Code::of_diff(&d, old, new, Lang::Rust);
        let find = |t: &str| (0..c.len()).find(|i| c.line(*i).trim() == t).unwrap();
        let (two, two2) = (find("two"), find("2"));
        assert_eq!((c.mark(two), c.mark(two2)), (Mark::Removed, Mark::Added));
        for i in [two, two2] {
            assert!(c.pieces(i, c.range(i)).iter().all(|p| p.0 == Class::String), "{:?}", c.pieces(i, c.range(i)));
        }
        assert_eq!(c.mark(0), Mark::Note);
        assert!(!c.copy(0, c.text.len()).contains("unchanged"), "a remark of the app was copied");
        assert_eq!(Code::of_diff(&[], "", "", Lang::Plain).len(), 1);
    }
}
