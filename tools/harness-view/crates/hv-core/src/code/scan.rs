//! The scanners: one forward pass over a text, which marks what it knows and leaves the rest plain.
//!
//! Every scanner is linear. None looks back further than a character or a remembered word, and one
//! that looks ahead for an end either takes everything up to it or remembers that there is none.
//! Only ASCII bytes are compared, so every cut is at a character boundary.

use super::{Class, Lang, Span};
use std::cell::Cell;
use Class::*;

/// A longer line of Markdown gets no inline marks: nobody reads it, and it could be made to be slow.
const LONG_LINE: usize = 20_000;

pub fn scan(lang: Lang, text: &str) -> Vec<Span> {
    let mut s = Scan { b: text.as_bytes(), i: 0, end: text.len(), eol: Cell::default(), out: Vec::new() };
    s.run(lang, text.len());
    s.out
}

struct Scan<'a> {
    b: &'a [u8],
    i: usize,
    /// Where the part being scanned ends: a fenced block ends before the file does.
    end: usize,
    /// The last answer of `line_end` and where it was asked from: many ask on one long line.
    eol: Cell<(usize, usize)>,
    out: Vec<Span>,
}

fn word_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

fn word(c: u8) -> bool {
    word_start(c) || c.is_ascii_digit()
}

impl<'a> Scan<'a> {
    fn run(&mut self, lang: Lang, end: usize) {
        let before = std::mem::replace(&mut self.end, end);
        match lang {
            Lang::Plain => {}
            Lang::Markdown => self.markdown(),
            Lang::Json => self.json(),
            Lang::Yaml => self.yaml(),
            Lang::Toml => self.toml(),
            Lang::Shell => self.shell(),
            Lang::PowerShell => self.powershell(),
            Lang::Python => self.python(),
            Lang::Script => self.script(),
            Lang::Rust => self.rust(),
            Lang::Html => self.html(),
            Lang::Css => self.css(),
        }
        self.i = end;
        self.end = before;
    }

    fn at(&self, i: usize) -> u8 {
        if i < self.end { self.b[i] } else { 0 }
    }
    fn cur(&self) -> u8 {
        self.at(self.i)
    }
    fn next(&self) -> u8 {
        self.at(self.i + 1)
    }
    fn more(&self) -> bool {
        self.i < self.end
    }
    fn starts(&self, s: &[u8]) -> bool {
        self.b[self.i.min(self.end)..self.end].starts_with(s)
    }

    /// Mark `from..to`. A span never crosses a line end, and touches its like as one.
    fn put(&mut self, from: usize, to: usize, class: Class) {
        let mut a = from;
        while a < to {
            let b = self.b[a..to].iter().position(|c| *c == b'\n').map_or(to, |n| a + n);
            let e = if b > a && b < to && self.b[b - 1] == b'\r' { b - 1 } else { b };
            if e > a && class != Plain {
                match self.out.last_mut() {
                    Some(l) if l.end as usize == a && l.class == class => l.end = e as u32,
                    _ => self.out.push(Span { start: a as u32, end: e as u32, class }),
                }
            }
            a = b + 1;
        }
    }

    /// Mark from `from` to here.
    fn since(&mut self, from: usize, class: Class) {
        self.put(from, self.i, class);
    }

    fn line_end(&self, from: usize) -> usize {
        let (asked, was) = self.eol.get();
        if asked <= from && from <= was && was <= self.end && (was == self.end || self.b[was] == b'\n') {
            return was;
        }
        let at = self.b[from.min(self.end)..self.end].iter().position(|c| *c == b'\n').map_or(self.end, |n| from + n);
        self.eol.set((from, at));
        at
    }

    /// The rest of the line is one thing.
    fn rest(&mut self, class: Class) {
        let from = self.i;
        self.i = self.line_end(from);
        self.since(from, class);
    }

    /// Everything up to and with `close`, or to the end when it never comes.
    fn block(&mut self, open: usize, close: &[u8], class: Class) {
        let from = self.i;
        self.i = (self.i + open).min(self.end);
        while self.more() && !self.starts(close) {
            self.i += 1;
        }
        self.i = (self.i + close.len()).min(self.end);
        self.since(from, class);
    }

    fn take(&mut self, f: impl Fn(u8) -> bool) -> &'a [u8] {
        let from = self.i;
        while self.more() && f(self.b[self.i]) {
            self.i += 1;
        }
        &self.b[from..self.i]
    }

    fn blanks(&mut self) {
        self.take(|c| c == b' ' || c == b'\t');
    }

    /// The next byte that is no blank, from `i` on, on the same line.
    fn peek(&self, mut i: usize) -> u8 {
        while matches!(self.at(i), b' ' | b'\t') {
            i += 1;
        }
        self.at(i)
    }

    /// A string from the quote here to its like. `escape` hides the next byte; `lines`: it may go
    /// over line ends. `vars`: `$name` and `${...}` in it are variables.
    fn quoted(&mut self, escape: u8, lines: bool, vars: bool, class: Class) {
        let q = self.cur();
        let mut from = self.i;
        self.i += 1;
        while self.more() {
            let c = self.b[self.i];
            if c == q {
                self.i += 1;
                break;
            }
            if c == b'\n' && !lines {
                break;
            }
            if escape != 0 && c == escape && self.i + 1 < self.end && self.next() != b'\n' {
                self.since(from, class);
                from = self.i;
                self.i += 1;
                let hex = match self.cur() {
                    b'u' => 4,
                    b'x' => 2,
                    _ => 0,
                };
                self.i += 1;
                // The rest of a character of several bytes.
                self.take(|c| (0x80..0xC0).contains(&c));
                for _ in 0..hex {
                    if self.cur().is_ascii_hexdigit() {
                        self.i += 1;
                    }
                }
                self.since(from, Escape);
                from = self.i;
                continue;
            }
            if vars && c == b'$' && (word_start(self.next()) || self.next() == b'{') {
                self.since(from, class);
                self.variable();
                from = self.i;
                continue;
            }
            self.i += 1;
        }
        self.since(from, class);
    }

    /// `$name`, `${...}`, `$1`, `$?`.
    fn variable(&mut self) {
        let from = self.i;
        self.i += 1;
        if self.cur() == b'{' {
            let mut deep = 0;
            while self.more() && self.cur() != b'\n' {
                match self.cur() {
                    b'{' => deep += 1,
                    b'}' => deep -= 1,
                    _ => {}
                }
                self.i += 1;
                if deep == 0 {
                    break;
                }
            }
        } else if word_start(self.cur()) {
            self.take(word);
        } else if self.cur().is_ascii_digit() || b"?!#@*$-".contains(&self.cur()) {
            self.i += 1;
        }
        self.since(from, Variable);
    }

    fn number(&mut self) {
        let from = self.i;
        while self.more() {
            let c = self.b[self.i];
            // `1..2` is a range, `1.max()` a call.
            let dot = c == b'.' && self.next().is_ascii_digit();
            let sign = matches!(c, b'+' | b'-') && matches!(self.b[self.i - 1], b'e' | b'E') && self.i > from && !self.b[from..self.i].starts_with(b"0x");
            if !(c.is_ascii_alphanumeric() || c == b'_' || dot || (sign && self.next().is_ascii_digit())) {
                break;
            }
            self.i += 1;
        }
        self.since(from, Number);
    }

    fn operator(&mut self) -> bool {
        let from = self.i;
        self.take(|c| b"+-*/%=<>!&|^~?".contains(&c));
        self.since(from, Operator);
        self.i > from
    }

    /// A word that is no keyword: a call, a type by its capital, or nothing special.
    fn name(&mut self, from: usize, after: &[u8]) {
        let capital = self.b[from].is_ascii_uppercase();
        let class = match after {
            b"fn" | b"def" | b"function" => Function,
            b"struct" | b"enum" | b"trait" | b"class" | b"interface" | b"type" | b"impl" | b"extends" | b"new" => Type,
            _ if capital => {
                // SCREAMING_CASE is a constant.
                if self.i - from > 1 && !self.b[from..self.i].iter().any(u8::is_ascii_lowercase) { Constant } else { Type }
            }
            _ if self.cur() == b'(' => Function,
            _ => Variable,
        };
        self.since(from, class);
    }

    // JSON, with comments.

    fn json(&mut self) {
        while self.more() {
            match self.cur() {
                b'"' => {
                    // A key is a string before a colon: find its end, then mark it.
                    let from = self.out.len();
                    self.quoted(b'\\', false, false, String);
                    if self.peek(self.i) == b':' {
                        for s in &mut self.out[from..] {
                            if s.class == String {
                                s.class = Property;
                            }
                        }
                    }
                }
                b'/' if self.next() == b'/' => self.rest(Comment),
                b'/' if self.next() == b'*' => self.block(2, b"*/", Comment),
                b'-' | b'0'..=b'9' => {
                    let from = self.i;
                    self.i += 1;
                    self.number_from(from);
                }
                c if word_start(c) => {
                    let from = self.i;
                    let w = self.take(word);
                    if matches!(w, b"true" | b"false" | b"null") {
                        self.since(from, Constant);
                    }
                }
                _ => self.i += 1,
            }
        }
    }

    /// A number whose first byte is behind us.
    fn number_from(&mut self, from: usize) {
        while self.cur().is_ascii_alphanumeric() || (matches!(self.cur(), b'.' | b'+' | b'-') && (self.next().is_ascii_digit())) {
            self.i += 1;
        }
        self.since(from, Number);
    }

    // YAML and TOML.

    fn yaml(&mut self) {
        // The indentation of the key whose value is a block of text (`|`, `>`).
        let mut text: Option<usize> = None;
        while self.more() {
            let start = self.i;
            let line = self.line_end(start);
            self.blanks();
            let indent = self.i - start;
            let blank = self.i >= line || self.cur() == b'\r';
            if let Some(n) = text {
                if blank || indent > n {
                    self.put(self.i, line, String);
                    self.i = line + 1;
                    continue;
                }
                text = None;
            }
            if !blank {
                if self.starts(b"---") || self.starts(b"...") {
                    self.i += 3;
                    self.put(start, start + 3, Mark);
                }
                // `- ` may stand several times, and before a key.
                let mut key_at = indent;
                while self.cur() == b'-' && matches!(self.next(), b' ' | b'\n' | b'\r' | 0) {
                    self.put(self.i, self.i + 1, Mark);
                    self.i += 1;
                    self.blanks();
                    key_at = self.i - start;
                }
                if let Some(colon) = self.yaml_key(line) {
                    self.put(self.i, colon, Key);
                    self.i = colon + 1;
                    self.blanks();
                } else {
                    key_at = indent;
                }
                if matches!(self.cur(), b'|' | b'>') && self.b[self.i + 1..line].iter().all(|c| b"+-0123456789 \t\r".contains(c)) {
                    self.put(self.i, self.i + 1, Keyword);
                    text = Some(key_at);
                } else {
                    self.yaml_value(line);
                }
            }
            self.i = line + 1;
        }
        self.i = self.end;
    }

    /// The colon that ends a key starting here, when there is one on the line.
    fn yaml_key(&self, line: usize) -> Option<usize> {
        let mut i = self.i;
        if matches!(self.cur(), b'#' | b'[' | b'{' | b'&' | b'*' | b'!' | b'|' | b'>') {
            return None;
        }
        if let q @ (b'"' | b'\'') = self.cur() {
            i += 1;
            while i < line && self.b[i] != q {
                i += 1;
            }
        }
        while i < line {
            match self.b[i] {
                b':' if i + 1 >= line || matches!(self.b[i + 1], b' ' | b'\t' | b'\r') => return Some(i),
                b'#' if self.b[i - 1] == b' ' => return None,
                _ => i += 1,
            }
        }
        None
    }

    /// Scalars, flow lists and maps, anchors and a comment, up to `line`.
    fn yaml_value(&mut self, line: usize) {
        while self.i < line {
            let from = self.i;
            match self.cur() {
                b'#' if from == 0 || matches!(self.b[from - 1], b' ' | b'\t' | b'\n') => return self.rest(Comment),
                b'"' => self.quoted(b'\\', false, false, String),
                b'\'' => self.quoted(0, false, false, String),
                b'&' | b'*' | b'!' => {
                    self.i += 1;
                    self.take(|c| !c.is_ascii_whitespace() && !b",]}".contains(&c));
                    self.since(from, Variable);
                }
                b' ' | b'\t' | b'\r' | b'[' | b']' | b'{' | b'}' | b',' | b':' => self.i += 1,
                _ => {
                    // A plain scalar: up to a comma or a bracket, or to a comment.
                    while self.i < line {
                        let c = self.b[self.i];
                        let comment = c == b'#' && self.i > from && self.b[self.i - 1] == b' ';
                        let key = c == b':' && matches!(self.next(), b' ' | b'\n' | b'\r' | 0);
                        if b",[]{}\r".contains(&c) || comment || key {
                            break;
                        }
                        self.i += 1;
                    }
                    if self.i == from {
                        self.i += 1;
                        continue;
                    }
                    let class = if self.cur() == b':' { Key } else { scalar(self.b[from..self.i].trim_ascii()) };
                    self.since(from, class);
                }
            }
        }
    }

    fn toml(&mut self) {
        let mut key = true;
        while self.more() {
            match self.cur() {
                b'\n' => {
                    key = true;
                    self.i += 1;
                }
                b'#' => self.rest(Comment),
                b'[' if key => {
                    let from = self.i;
                    self.i = self.b[from..self.line_end(from)].iter().rposition(|c| *c == b']').map_or(self.line_end(from), |n| from + n + 1);
                    self.since(from, Heading);
                    key = false;
                }
                b'=' => {
                    key = false;
                    self.put(self.i, self.i + 1, Operator);
                    self.i += 1;
                }
                _ if self.starts(b"\"\"\"") => self.block(3, b"\"\"\"", String),
                _ if self.starts(b"'''") => self.block(3, b"'''", String),
                b'"' => self.quoted(b'\\', false, false, if key { Key } else { String }),
                b'\'' => self.quoted(0, false, false, if key { Key } else { String }),
                // In an inline table a key follows; in a list a value.
                b'{' => {
                    key = true;
                    self.i += 1;
                }
                b',' | b'}' => {
                    let from = self.i;
                    self.i += 1;
                    self.blanks();
                    let at = self.i;
                    self.take(|c| word(c) || c == b'-' || c == b'.');
                    key = self.b[from] == b',' && self.i > at && self.peek(self.i) == b'=';
                    self.i = at;
                }
                c if word(c) || c == b'-' || c == b'+' => {
                    let from = self.i;
                    let w = self.take(|c| word(c) || b"-+.".contains(&c) || (!key && c == b':'));
                    self.since(from, if key { Key } else { scalar(w) });
                }
                _ => self.i += 1,
            }
        }
    }

    // Shells.

    fn shell(&mut self) {
        // The next word is a command.
        let mut command = true;
        // The word a here-document ends with, once its line is over.
        let mut here: Option<&'a [u8]> = None;
        while self.more() {
            let from = self.i;
            match self.cur() {
                b'\n' => {
                    self.i += 1;
                    command = true;
                    if let Some(end) = here.take() {
                        let from = self.i;
                        while self.more() {
                            let line = self.line_end(self.i);
                            let last = self.b[self.i..line].trim_ascii() == end;
                            if last {
                                break;
                            }
                            self.i = (line + 1).min(self.end);
                        }
                        self.since(from, String);
                        let from = self.i;
                        self.i = self.line_end(from);
                        self.since(from, Operator);
                    }
                }
                b'#' if from == 0 || matches!(self.b[from - 1], b' ' | b'\t' | b'\n' | b';' | b'(') => self.rest(Comment),
                b'"' => {
                    self.quoted(b'\\', true, true, String);
                    command = false;
                }
                b'\'' => {
                    self.quoted(0, true, false, String);
                    command = false;
                }
                b'\\' => {
                    self.i = (self.i + 2).min(self.end);
                    self.take(|c| (0x80..0xC0).contains(&c));
                }
                b'$' if self.next() == b'(' => {
                    self.i += 2;
                    self.since(from, Operator);
                    command = true;
                }
                b'$' => {
                    self.variable();
                    command = false;
                }
                b'<' if self.starts(b"<<") && self.at(self.i + 2) != b'<' => {
                    self.i += 2;
                    if self.cur() == b'-' {
                        self.i += 1;
                    }
                    self.since(from, Operator);
                    self.blanks();
                    let from = self.i;
                    let w = self.take(|c| word(c) || b"'\"-\\".contains(&c));
                    self.since(from, Operator);
                    let w = w.iter().position(|c| !b"'\"\\".contains(c)).map_or(&w[..0], |a| &w[a..]);
                    let w = w.iter().rposition(|c| !b"'\"\\".contains(c)).map_or(&w[..0], |z| &w[..=z]);
                    here = (!w.is_empty()).then_some(w);
                }
                b'|' | b'&' | b';' | b'<' | b'>' | b'!' => {
                    command = !matches!(self.cur(), b'<' | b'>');
                    self.take(|c| b"|&;<>!".contains(&c));
                    self.since(from, Operator);
                }
                b'(' | b'{' | b')' | b'`' => {
                    command = self.cur() != b')';
                    self.i += 1;
                }
                b' ' | b'\t' | b'\r' | b'}' | b'[' | b']' | b'=' => self.i += 1,
                b'-' if !command && matches!(self.b[from - 1], b' ' | b'\t') => {
                    self.take(|c| word(c) || c == b'-');
                    self.since(from, Attribute);
                }
                _ => {
                    let w = self.take(|c| !c.is_ascii_whitespace() && !b"\"'$`|&;<>()=\\".contains(&c));
                    if self.i == from {
                        self.i += 1;
                        continue;
                    }
                    let keyword = matches!(
                        w,
                        b"if" | b"then" | b"else" | b"elif" | b"fi" | b"for" | b"while" | b"until" | b"do" | b"done" | b"case" | b"esac" | b"in" | b"select" | b"return" | b"exit" | b"break" | b"continue"
                    );
                    let declares = matches!(w, b"function" | b"local" | b"export" | b"readonly" | b"declare" | b"typeset" | b"set" | b"unset" | b"shift" | b"trap" | b"source" | b"alias" | b"eval" | b"exec");
                    if keyword && (command || w == b"in" || w == b"do") {
                        self.since(from, Keyword);
                        command = !matches!(w, b"for" | b"case" | b"select" | b"in" | b"return" | b"exit");
                    } else if self.cur() == b'=' && w.iter().all(|c| word(*c)) {
                        self.since(from, Variable);
                        // `NAME=value command`: the value is not one.
                        self.i += 1;
                        self.put(self.i - 1, self.i, Operator);
                        command = false;
                    } else if command {
                        self.since(from, if declares { Storage } else { Function });
                        command = false;
                    } else if w.iter().all(u8::is_ascii_digit) {
                        self.since(from, Number);
                    }
                }
            }
        }
    }

    fn powershell(&mut self) {
        while self.more() {
            let from = self.i;
            match self.cur() {
                b'<' if self.next() == b'#' => self.block(2, b"#>", Comment),
                b'#' => self.rest(Comment),
                b'@' if self.next() == b'"' => self.block(2, b"\n\"@", String),
                b'@' if self.next() == b'\'' => self.block(2, b"\n'@", String),
                b'"' => self.quoted(b'`', true, true, String),
                b'\'' => self.quoted(0, true, false, String),
                b'$' if self.next() == b'(' => self.i += 2,
                b'$' => {
                    let scope = self.i + 1;
                    self.variable();
                    // `$env:PATH`, `$script:x`
                    if self.i > scope && self.cur() == b':' && word_start(self.next()) {
                        self.i += 1;
                        self.take(word);
                        self.since(scope, Variable);
                    }
                    if matches!(&self.b[scope..self.i], b"true" | b"false" | b"null") {
                        self.out.pop();
                        self.since(from, Constant);
                    }
                }
                b'[' if self.next().is_ascii_alphabetic() => {
                    self.i += 1;
                    let at = self.i;
                    self.take(|c| word(c) || c == b'.');
                    if matches!(self.cur(), b']' | b'(' | b'[') {
                        self.since(at, Type);
                    }
                }
                b'-' if self.next().is_ascii_alphabetic() => {
                    self.i += 1;
                    let w = self.take(word).to_ascii_lowercase();
                    let operator = matches!(
                        w.as_slice(),
                        b"eq" | b"ne" | b"gt" | b"ge" | b"lt" | b"le" | b"like" | b"notlike" | b"match" | b"notmatch" | b"contains" | b"notcontains" | b"in" | b"notin" | b"and" | b"or" | b"not" | b"is" | b"isnot" | b"as" | b"replace" | b"split" | b"join" | b"f"
                    );
                    self.since(from, if operator { Operator } else { Attribute });
                }
                c if c.is_ascii_digit() => self.number(),
                c if word_start(c) => {
                    let w = self.take(|c| word(c) || c == b'-').to_ascii_lowercase();
                    let class = match w.as_slice() {
                        b"if" | b"else" | b"elseif" | b"switch" | b"for" | b"foreach" | b"while" | b"do" | b"until" | b"break" | b"continue" | b"return" | b"exit" | b"throw" | b"try" | b"catch" | b"finally" | b"in" | b"begin" | b"process" | b"end" => Keyword,
                        b"function" | b"param" | b"filter" | b"class" | b"enum" | b"using" => Storage,
                        w if w.contains(&b'-') => Function,
                        _ => Plain,
                    };
                    self.since(from, class);
                }
                _ => {
                    if !self.operator() {
                        self.i += 1;
                    }
                }
            }
        }
    }

    // Programs.

    fn python(&mut self) {
        let mut after: &[u8] = b"";
        while self.more() {
            let from = self.i;
            let c = self.cur();
            let quote = |s: &Self, at: usize| matches!(s.at(at), b'"' | b'\'');
            match c {
                b'#' => self.rest(Comment),
                _ if self.starts(b"\"\"\"") => self.block(3, b"\"\"\"", String),
                _ if self.starts(b"'''") => self.block(3, b"'''", String),
                b'"' | b'\'' => self.quoted(b'\\', false, false, String),
                b'@' if from == 0 || matches!(self.b[from - 1], b'\n' | b' ' | b'\t') && word_start(self.next()) => {
                    self.i += 1;
                    self.take(|c| word(c) || c == b'.');
                    self.since(from, Function);
                }
                c if c.is_ascii_digit() => self.number(),
                c if word_start(c) => {
                    let w = self.take(word);
                    if w.len() <= 2 && quote(self, self.i) && w.iter().all(|c| b"rRbBfFuU".contains(c)) {
                        // The prefix belongs to the string that follows.
                        self.since(from, Storage);
                        if w.iter().any(|c| matches!(c, b'r' | b'R')) && !self.starts(b"\"\"\"") && !self.starts(b"'''") {
                            self.quoted(0, false, false, String);
                        }
                        continue;
                    }
                    match w {
                        b"True" | b"False" | b"None" | b"self" | b"cls" => self.since(from, Constant),
                        b"def" | b"class" | b"lambda" | b"global" | b"nonlocal" => self.since(from, Storage),
                        b"and" | b"as" | b"assert" | b"async" | b"await" | b"break" | b"continue" | b"del" | b"elif" | b"else" | b"except" | b"finally" | b"for" | b"from" | b"if" | b"import" | b"in" | b"is" | b"not" | b"or"
                        | b"pass" | b"raise" | b"return" | b"try" | b"while" | b"with" | b"yield" => self.since(from, Keyword),
                        _ => self.name(from, after),
                    }
                    after = w;
                }
                _ => {
                    if !self.operator() {
                        self.i += 1;
                    }
                }
            }
        }
    }

    fn script(&mut self) {
        let mut after: &[u8] = b"";
        // Open braces inside each `${` of a template.
        let mut templates: Vec<u32> = Vec::new();
        // A `/` here starts a regular expression, not a division.
        let mut value = true;
        // The line on which a search for the end of one found none.
        let mut no_regex = 0;
        while self.more() {
            let from = self.i;
            match self.cur() {
                b'/' if self.next() == b'/' => self.rest(Comment),
                b'/' if self.next() == b'*' => self.block(2, b"*/", Comment),
                b'/' if value && from >= no_regex => {
                    let line = self.line_end(from);
                    let (mut i, mut set) = (from + 1, false);
                    while i < line {
                        match self.b[i] {
                            b'\\' => i += 1,
                            b'[' => set = true,
                            b']' => set = false,
                            b'/' if !set => break,
                            _ => {}
                        }
                        i += 1;
                    }
                    if i < line {
                        self.i = i + 1;
                        self.take(|c| c.is_ascii_alphabetic());
                        self.since(from, Escape);
                        value = false;
                    } else {
                        no_regex = line;
                    }
                }
                b'"' | b'\'' => {
                    self.quoted(b'\\', false, false, String);
                    value = false;
                }
                b'`' => {
                    self.i += 1;
                    self.template(from, &mut templates);
                    value = true;
                }
                b'{' => {
                    if let Some(n) = templates.last_mut() {
                        *n += 1;
                    }
                    self.i += 1;
                    value = true;
                }
                b'}' => {
                    self.i += 1;
                    match templates.last_mut() {
                        Some(0) => {
                            templates.pop();
                            self.template(from, &mut templates);
                        }
                        Some(n) => *n -= 1,
                        None => {}
                    }
                    value = true;
                }
                c if c.is_ascii_digit() => {
                    self.number();
                    value = false;
                }
                c if word_start(c) || c == b'$' || c == b'@' => {
                    self.i += 1;
                    self.take(|c| word(c) || c == b'$');
                    let w = &self.b[from..self.i];
                    value = false;
                    let member = from > 0 && self.b[from - 1] == b'.';
                    match w {
                        _ if member => self.since(from, if self.cur() == b'(' { Function } else { Variable }),
                        b"true" | b"false" | b"null" | b"undefined" | b"NaN" | b"this" | b"super" => self.since(from, Constant),
                        b"var" | b"let" | b"const" | b"function" | b"class" | b"interface" | b"type" | b"enum" | b"extends" | b"implements" | b"namespace" | b"declare" | b"public" | b"private" | b"protected" | b"readonly"
                        | b"static" | b"abstract" | b"async" | b"get" | b"set"
                            if self.peek(self.i) != b':' && self.peek(self.i) != b',' && self.peek(self.i) != b')' =>
                        {
                            self.since(from, Storage)
                        }
                        b"if" | b"else" | b"for" | b"while" | b"do" | b"switch" | b"case" | b"default" | b"break" | b"continue" | b"return" | b"throw" | b"try" | b"catch" | b"finally" | b"import" | b"export" | b"from" | b"as"
                        | b"await" | b"yield" | b"new" | b"delete" | b"typeof" | b"instanceof" | b"in" | b"of" | b"void" => {
                            self.since(from, Keyword);
                            value = true;
                        }
                        b"string" | b"number" | b"boolean" | b"any" | b"unknown" | b"never" | b"object" => self.since(from, Type),
                        _ if self.cur() == b':' && matches!(self.next(), b' ' | b'\n') => self.since(from, Property),
                        _ => self.name(from, after),
                    }
                    after = w;
                }
                c => {
                    if !c.is_ascii_whitespace() {
                        value = !matches!(c, b')' | b']');
                    }
                    if !self.operator() {
                        self.i += 1;
                    }
                }
            }
        }
    }

    /// The text of a template from here on, up to its end or to a `${`.
    fn template(&mut self, mut from: usize, open: &mut Vec<u32>) {
        while self.more() {
            match self.cur() {
                b'`' => {
                    self.i += 1;
                    break;
                }
                b'\\' if self.i + 1 < self.end => {
                    self.since(from, String);
                    from = self.i;
                    self.i += 2;
                    self.take(|c| (0x80..0xC0).contains(&c));
                    self.since(from, Escape);
                    from = self.i;
                }
                b'$' if self.next() == b'{' => {
                    self.since(from, String);
                    self.i += 2;
                    self.put(self.i - 2, self.i, Operator);
                    open.push(0);
                    return;
                }
                _ => self.i += 1,
            }
        }
        self.since(from, String);
    }

    fn rust(&mut self) {
        let mut after: &[u8] = b"";
        while self.more() {
            let from = self.i;
            match self.cur() {
                b'/' if self.next() == b'/' => self.rest(Comment),
                b'/' if self.next() == b'*' => {
                    let mut deep = 0;
                    while self.more() {
                        if self.starts(b"/*") {
                            deep += 1;
                            self.i += 2;
                        } else if self.starts(b"*/") {
                            deep -= 1;
                            self.i += 2;
                            if deep == 0 {
                                break;
                            }
                        } else {
                            self.i += 1;
                        }
                    }
                    self.since(from, Comment);
                }
                b'"' => self.quoted(b'\\', true, false, String),
                b'\'' => {
                    // `'a'` is a character, `'a` a lifetime.
                    let two = self.at(from + 1) == b'\\' || self.at(from + 2) == b'\'' || self.at(from + 1) >= 0x80;
                    if two {
                        self.quoted(b'\\', false, false, String);
                    } else {
                        self.i += 1;
                        self.take(word);
                        self.since(from, Storage);
                    }
                }
                b'#' if matches!(self.next(), b'[' | b'!') => {
                    let mut deep = 0;
                    while self.more() {
                        match self.cur() {
                            b'[' => deep += 1,
                            b']' => deep -= 1,
                            b'\n' if deep == 0 => break,
                            b'"' => {
                                self.quoted(b'\\', true, false, String);
                                continue;
                            }
                            _ => {}
                        }
                        let at = self.i;
                        self.i += 1;
                        self.since(at, Attribute);
                        if deep == 0 && self.b[at] == b']' {
                            break;
                        }
                    }
                }
                c if c.is_ascii_digit() => self.number(),
                c if word_start(c) => {
                    let w = self.take(word);
                    // `r"..."`, `br#"..."#`, `b"..."`
                    if matches!(w, b"r" | b"br" | b"b" | b"c" | b"cr") && matches!(self.cur(), b'"' | b'#') {
                        let hashes = self.take(|c| c == b'#').len();
                        if self.cur() == b'"' && w.contains(&b'r') {
                            self.i += 1;
                            let close = [b"\"".as_slice(), &vec![b'#'; hashes]].concat();
                            self.block(0, &close, String);
                            self.put(from, from + 1, Plain);
                            continue;
                        } else if self.cur() == b'"' {
                            continue;
                        }
                    }
                    match w {
                        b"true" | b"false" | b"self" | b"Self" => self.since(from, Constant),
                        b"fn" | b"let" | b"mut" | b"const" | b"static" | b"struct" | b"enum" | b"trait" | b"impl" | b"type" | b"mod" | b"use" | b"pub" | b"crate" | b"super" | b"ref" | b"move" | b"dyn" | b"unsafe" | b"extern"
                        | b"where" | b"async" | b"macro_rules" => self.since(from, Storage),
                        b"if" | b"else" | b"match" | b"for" | b"while" | b"loop" | b"in" | b"return" | b"break" | b"continue" | b"as" | b"await" => self.since(from, Keyword),
                        b"u8" | b"u16" | b"u32" | b"u64" | b"u128" | b"usize" | b"i8" | b"i16" | b"i32" | b"i64" | b"i128" | b"isize" | b"f32" | b"f64" | b"bool" | b"char" | b"str" => self.since(from, Type),
                        _ if self.cur() == b'!' && self.next() != b'=' => {
                            self.i += 1;
                            self.since(from, Function);
                        }
                        _ => self.name(from, after),
                    }
                    after = w;
                }
                _ => {
                    if !self.operator() {
                        self.i += 1;
                    }
                }
            }
        }
    }

    // The web.

    fn css(&mut self) {
        // Inside braces, before a colon stands a property, after it a value.
        let (mut deep, mut value) = (0u32, false);
        while self.more() {
            let from = self.i;
            match self.cur() {
                b'/' if self.next() == b'*' => self.block(2, b"*/", Comment),
                b'/' if self.next() == b'/' => self.rest(Comment),
                b'"' | b'\'' => self.quoted(b'\\', false, false, String),
                b'{' | b'}' => {
                    deep = if self.cur() == b'{' { deep + 1 } else { deep.saturating_sub(1) };
                    value = false;
                    self.i += 1;
                }
                b';' => {
                    value = false;
                    self.i += 1;
                }
                b':' => {
                    value = deep > 0;
                    self.i += 1;
                }
                b'@' => {
                    self.i += 1;
                    self.take(|c| word(c) || c == b'-');
                    self.since(from, Keyword);
                    value = false;
                }
                b'#' if value => {
                    self.i += 1;
                    self.take(|c| c.is_ascii_hexdigit());
                    self.since(from, Constant);
                }
                c if c.is_ascii_digit() || (c == b'.' && self.next().is_ascii_digit()) => {
                    self.take(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'%');
                    self.since(from, Number);
                }
                c if word_start(c) || b"-.#&*".contains(&c) => {
                    self.i += 1;
                    self.take(|c| word(c) || c == b'-');
                    let class = if self.b[from..self.i].starts_with(b"--") {
                        Variable
                    } else if self.cur() == b'(' {
                        Function
                    } else if value {
                        Constant
                    } else if deep > 0 && self.peek(self.i) == b':' {
                        Property
                    } else {
                        Tag
                    };
                    self.since(from, class);
                }
                _ => self.i += 1,
            }
        }
    }

    fn html(&mut self) {
        while self.more() {
            let from = self.i;
            match self.cur() {
                b'<' if self.starts(b"<!--") => self.block(4, b"-->", Comment),
                b'<' if self.next().is_ascii_alphabetic() || matches!(self.next(), b'/' | b'!' | b'?') => {
                    self.i += 2;
                    self.take(|c| word(c) || b":-.".contains(&c));
                    self.since(from, Tag);
                    let name = self.b[from + 1..self.i].to_ascii_lowercase();
                    self.attributes();
                    let inner = match name.as_slice() {
                        b"script" => Lang::Script,
                        b"style" => Lang::Css,
                        _ => continue,
                    };
                    let close = [b"</".as_slice(), &name].concat();
                    let mut to = self.i;
                    while to < self.end && !(self.b[to] == b'<' && self.b[to..self.end].get(..close.len()).is_some_and(|b| b.eq_ignore_ascii_case(&close))) {
                        to += 1;
                    }
                    self.run(inner, to);
                }
                b'&' => {
                    self.i += 1;
                    self.take(|c| c.is_ascii_alphanumeric() || c == b'#');
                    if self.cur() == b';' {
                        self.i += 1;
                        self.since(from, Escape);
                    }
                }
                _ => self.i += 1,
            }
        }
    }

    /// The attributes of a tag, with the bracket that ends it.
    fn attributes(&mut self) {
        let mut value = false;
        while self.more() {
            let from = self.i;
            match self.cur() {
                b'>' => {
                    self.i += 1;
                    return self.since(from, Tag);
                }
                // The tag was never closed.
                b'<' => return,
                b'"' | b'\'' => {
                    self.quoted(0, true, false, String);
                    value = false;
                }
                b'=' => {
                    value = true;
                    self.i += 1;
                }
                c if c.is_ascii_whitespace() || c == b'/' || c == b'?' => self.i += 1,
                _ => {
                    self.take(|c| !c.is_ascii_whitespace() && !b"=>\"'<".contains(&c));
                    self.since(from, if value { String } else { Attribute });
                    value = false;
                }
            }
        }
    }

    // Markdown.

    fn markdown(&mut self) {
        if self.i == 0 {
            if let (Some(front), _) = crate::markdown::split_frontmatter(std::str::from_utf8(&self.b[..self.end]).unwrap_or("")) {
                let start = self.line_end(0) + 1;
                self.put(0, start, Mark);
                self.i = start;
                self.run(Lang::Yaml, start + front.len());
                self.rest(Mark);
            }
        }
        while self.more() {
            let start = self.i;
            let line = self.line_end(start);
            self.blanks();
            let indent = self.i - start;
            match self.cur() {
                b'#' => {
                    let n = self.b[self.i..line].iter().take_while(|c| **c == b'#').count();
                    if n <= 6 && matches!(self.at(self.i + n), b' ' | b'\n' | b'\r' | 0) {
                        self.put(start, line, Heading);
                    } else {
                        self.inline(line);
                    }
                }
                c @ (b'`' | b'~') if self.b[self.i..line].iter().take_while(|x| **x == c).count() >= 3 => {
                    self.fence(c, line);
                    continue;
                }
                b'>' => {
                    self.put(self.i, line, Quote);
                }
                b'<' if self.starts(b"<!--") => {
                    self.block(4, b"-->", Comment);
                    continue;
                }
                // Four blanks after an empty line are code; inside a list they are not. Left plain.
                c @ (b'-' | b'*' | b'+') if self.next() == b' ' => {
                    let rest = self.b[self.i..line].iter().all(|x| *x == c || x.is_ascii_whitespace());
                    self.put(self.i, if rest { line } else { self.i + 1 }, Mark);
                    self.i += 1;
                    if !rest {
                        self.inline(line);
                    }
                }
                c if c.is_ascii_digit() && indent < 40 => {
                    let from = self.i;
                    self.take(|c| c.is_ascii_digit());
                    if matches!(self.cur(), b'.' | b')') && self.next() == b' ' {
                        self.i += 1;
                        self.since(from, Mark);
                    }
                    self.inline(line);
                }
                b'|' => {
                    while self.i < line {
                        // The signs of a table, then the text of a cell.
                        let from = self.i;
                        while self.i < line && b"|:- ".contains(&self.b[self.i]) {
                            self.i += 1;
                        }
                        self.since(from, Mark);
                        let cell = self.b[self.i..line].iter().position(|c| *c == b'|').map_or(line, |n| self.i + n);
                        self.inline(cell);
                        self.i = cell;
                    }
                }
                _ if self.starts(b"---") && self.b[self.i..line].iter().all(|c| *c == b'-' || c.is_ascii_whitespace()) => self.put(self.i, line, Mark),
                _ => self.inline(line),
            }
            self.i = line + 1;
        }
        self.i = self.end;
    }

    /// A fenced block, its text in its own language.
    fn fence(&mut self, sign: u8, line: usize) {
        let from = self.i;
        let n = self.take(|c| c == sign).len();
        let info = std::str::from_utf8(&self.b[self.i..line]).unwrap_or("");
        let lang = Lang::named(info.split_whitespace().next().unwrap_or(""));
        self.put(from, line, Raw);
        let start = (line + 1).min(self.end);
        // The closing fence is at least as long, alone on its line.
        let mut at = start;
        let mut close = (self.end, self.end);
        while at < self.end {
            let e = self.line_end(at);
            let l = self.b[at..e].trim_ascii();
            if l.len() >= n && l.iter().all(|c| *c == sign) {
                close = (at, e);
                break;
            }
            at = e + 1;
        }
        self.i = start;
        // A block of Markdown in Markdown would nest without end.
        self.run(if lang == Lang::Markdown { Lang::Plain } else { lang }, close.0);
        self.put(close.0, close.1, Raw);
        self.i = (close.1 + 1).min(self.end);
    }

    /// Code spans, emphasis and links in the text up to `line`.
    fn inline(&mut self, line: usize) {
        if line - self.i > LONG_LINE {
            return;
        }
        // Signs for which no closing one is left on this line.
        let (mut no_code, mut no_strong, mut no_em) = (Vec::new(), false, false);
        while self.i < line {
            let from = self.i;
            match self.b[from] {
                b'\\' => {
                    self.i = (from + 2).min(line);
                    self.take(|c| (0x80..0xC0).contains(&c));
                    self.since(from, Escape);
                }
                b'`' => {
                    let n = self.take(|c| c == b'`').len();
                    if no_code.contains(&n) {
                        continue;
                    }
                    let mut i = self.i;
                    let mut found = false;
                    while i < line && !found {
                        let run = self.b[i..line].iter().take_while(|c| **c == b'`').count();
                        found = run == n;
                        i += run.max(1);
                    }
                    if found {
                        self.i = i;
                        self.since(from, Raw);
                    } else {
                        no_code.push(n);
                    }
                }
                c @ (b'*' | b'_') => {
                    let double = self.at(from + 1) == c;
                    let n = if double { 2 } else { 1 };
                    // `snake_case` is no emphasis, nor is a sign before a blank.
                    let inside = from > 0 && word(self.b[from - 1]) && c == b'_';
                    let gone = if double { no_strong } else { no_em };
                    if inside || gone || self.at(from + n).is_ascii_whitespace() || from + n >= line {
                        self.i += n;
                        continue;
                    }
                    let mut i = from + n;
                    while i < line && !(self.b[i] == c && !self.b[i - 1].is_ascii_whitespace() && (!double || self.at(i + 1) == c)) {
                        i += 1;
                    }
                    if i < line {
                        self.i = i + n;
                        self.since(from, if double { Bold } else { Italic });
                    } else {
                        // The other sign may still close; then this costs one more look.
                        if double {
                            no_strong = true;
                        } else {
                            no_em = true;
                        }
                        self.i += n;
                    }
                }
                b']' if self.at(from + 1) == b'(' => {
                    let to = self.b[from..line].iter().position(|c| *c == b')').map_or(line, |n| from + n);
                    self.put(from + 2, to, String);
                    self.i = (to + 1).min(line);
                }
                b'<' if self.at(from + 1).is_ascii_alphabetic() || self.at(from + 1) == b'/' => {
                    let to = self.b[from..line].iter().position(|c| *c == b'>').map_or(line, |n| from + n + 1);
                    self.i = to;
                    self.since(from, Tag);
                }
                _ => self.i += 1,
            }
        }
    }
}

/// What a scalar of YAML or TOML is.
fn scalar(v: &[u8]) -> Class {
    let v = v.trim_ascii();
    let digits = v.strip_prefix(b"-").or(v.strip_prefix(b"+")).unwrap_or(v);
    if matches!(v, b"true" | b"false" | b"yes" | b"no" | b"on" | b"off" | b"null" | b"~" | b"True" | b"False" | b"inf" | b"nan") {
        Constant
    } else if digits.first().is_some_and(u8::is_ascii_digit) && digits.iter().all(|c| c.is_ascii_hexdigit() || b"._-+:xobTZ".contains(c)) {
        Number
    } else {
        String
    }
}

#[cfg(test)]
mod tests {
    use super::super::Code;
    use super::*;

    /// The class of the first `what` in `text`.
    fn class(lang: Lang, text: &str, what: &str) -> Class {
        let c = Code::new(lang, text);
        let at = text.find(what).unwrap_or_else(|| panic!("no {what} in {text}"));
        let i = (0..c.len()).find(|i| c.range(*i).end > at).unwrap();
        c.pieces(i, at..c.range(i).end).first().map_or(Plain, |p| p.0)
    }

    fn all(lang: Lang, text: &str, want: &[(&str, Class)]) {
        for (what, w) in want {
            assert_eq!(class(lang, text, what), *w, "{what} in {lang:?}");
        }
    }

    #[test]
    fn every_language_marks_what_a_reader_looks_for() {
        all(Lang::Json, "{ \"key\": \"va\\nl\", \"n\": -1.5e3, \"t\": true } // note", &[("\"key", Property), ("\"va", String), ("\\n", Escape), ("-1", Number), ("true", Constant), ("// n", Comment)]);
        all(
            Lang::Yaml,
            "---\nname: some text # why\nlist: [a, 'b', 3]\n- on: yes\ntext: |\n  key: no key\nnext: &a 2026-12-23\n\"q: x\": 1\n",
            &[("---", Mark), ("name", Key), ("some", String), ("# why", Comment), ("a, ", String), ("3]", Number), ("- on", Mark), ("on:", Key), ("yes", Constant), ("|", Keyword), ("key: no", String), ("next", Key), ("&a", Variable), ("2026", Number), ("\"q", Key)],
        );
        all(Lang::Toml, "[a.b]\nkey = \"v\" # c\nn = 1.5\nt = { x = true, y = 'z' }\nl = [\"p\", 2]\n", &[("[a", Heading), ("key", Key), ("\"v", String), ("# c", Comment), ("1.5", Number), ("x =", Key), ("true", Constant), ("y =", Key), ("'z", String), ("\"p", String), ("2]", Number)]);
        all(
            Lang::Shell,
            "#!/bin/sh\nset -e\nif [ -f \"$HOME/x\" ]; then echo 'no'; fi\nX=1 run --all | sort\ncat <<'EOF'\nif this\nEOF\ndone_it $(date)\n",
            &[("#!", Comment), ("set", Storage), ("-e", Attribute), ("if [", Keyword), ("\"$", String), ("$HOME", Variable), ("then", Keyword), ("echo", Function), ("'no", String), ("X=", Variable), ("--all", Attribute), ("sort", Function), ("if this", String), ("done_it", Function), ("date", Function)],
        );
        all(
            Lang::PowerShell,
            "<# doc #>\nparam([string]$Path)\nif ($env:X -eq $null) { Get-Item -Path \"a$b`n\" } # c\n@'\nraw $x\n'@\n",
            &[("<#", Comment), ("param", Storage), ("string", Type), ("$Path", Variable), ("if (", Keyword), ("$env:X", Variable), ("-eq", Operator), ("$null", Constant), ("Get-Item", Function), ("-Path", Attribute), ("\"a", String), ("`n", Escape), ("# c", Comment), ("raw $x", String)],
        );
        all(
            Lang::Python,
            "@dec\ndef run(x):\n    '''doc\n    if'''\n    return f\"{x}\" if x is None else MAX + 0x1F  # c\nclass Box: pass\n",
            &[("@dec", Function), ("def", Storage), ("run", Function), ("'''", String), ("if'''", String), ("return", Keyword), ("\"{x", String), ("None", Constant), ("MAX", Constant), ("0x1F", Number), ("# c", Comment), ("Box", Type)],
        );
        all(
            Lang::Script,
            "import x from 'y';\nconst re = /a[/]b/g, half = w / 2 / h;\nlet s = `a ${ {b: c}.b } z`; // c\nfoo.bar(1); type A = string;\n",
            &[("import", Keyword), ("'y", String), ("const", Storage), ("/a[", Escape), ("/ 2", Operator), ("`a", String), ("${", Operator), ("b: c", Property), (" z`", String), ("// c", Comment), ("bar", Function), ("A =", Type), ("string", Type)],
        );
        all(
            Lang::Rust,
            "#[test]\npub fn go<'a>(x: &'a str) -> Vec<u8> { /* a /* b */ c */ println!(\"{x}\\n\"); let c = 'x'; r#\"raw \" x\"# }\n",
            &[("#[test", Attribute), ("pub", Storage), ("go", Function), ("'a>", Storage), ("str", Type), ("Vec", Type), ("c */", Comment), ("println", Function), ("\"{x", String), ("\\n", Escape), ("'x'", String), ("raw", String), ("x\"#", String)],
        );
        all(
            Lang::Html,
            "<!-- c --><a href=\"u\" x=1>t &amp; u</a><style>p { color: #fff; }</style><script>let a = 1;</script>",
            &[("<!--", Comment), ("<a", Tag), ("href", Attribute), ("\"u", String), ("&amp;", Escape), ("p {", Tag), ("color", Property), ("#fff", Constant), ("let", Storage), ("</script", Tag)],
        );
        all(Lang::Css, "@media x { a.b:hover { --v: 1px; width: calc(2% + var(--v)); } } /* c */", &[("@media", Keyword), ("a.b", Tag), ("--v", Variable), ("1px", Number), ("width", Property), ("calc", Function), ("/* c", Comment)]);
        all(
            Lang::Markdown,
            "---\nname: x\n---\n# Title\nSome **bold**, *slanted* and `code` in snake_case_word [t](u.md).\n- item\n1. one\n> quote\n| a | b |\n```sh\nif true; then\n```\n<!-- note\nmore -->\nafter\n",
            &[("name", Key), ("# Title", Heading), ("**bold", Bold), ("*slanted", Italic), ("`code`", Raw), ("_case", Plain), ("u.md", String), ("- item", Mark), ("1. one", Mark), ("> quote", Quote), ("| a", Mark), ("```sh", Raw), ("if true", Keyword), ("<!--", Comment), ("more", Comment), ("after", Plain)],
        );
    }

    const LANGS: [Lang; 12] =
        [Lang::Plain, Lang::Markdown, Lang::Json, Lang::Yaml, Lang::Toml, Lang::Shell, Lang::PowerShell, Lang::Python, Lang::Script, Lang::Rust, Lang::Html, Lang::Css];

    /// Whatever the bytes: no panic, spans in order, inside their line, on character boundaries.
    #[test]
    fn hostile_text_gives_spans_that_hold() {
        let signs = ["\"", "'", "`", "/", "*", "\\", "#", "$", "{", "}", "[", "]", "(", ")", "<", ">", "!", "-", "|", ":", "=", "@", "&", "é", "漢", "\n", "\r\n", " ", "a", "1", "_", "~", "\u{0}", "EOF", "r#", "<<", "```", "---\n", "<script", "'''"];
        // A fixed sequence: a failure is the same tomorrow.
        let mut seed = 7u64;
        for _ in 0..4000 {
            let mut text = std::string::String::new();
            for _ in 0..(seed % 40) {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push_str(signs[(seed >> 33) as usize % signs.len()]);
            }
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 1;
            for lang in LANGS {
                let c = Code::new(lang, text.clone());
                let mut end = 0;
                for s in scan(lang, &text) {
                    assert!(s.start >= end && s.end > s.start && s.end as usize <= text.len(), "{lang:?} {text:?} {s:?}");
                    assert!(text.is_char_boundary(s.start as usize) && text.is_char_boundary(s.end as usize), "{lang:?} {text:?} {s:?}");
                    end = s.end;
                }
                for i in 0..c.len() {
                    let all: std::string::String = c.pieces(i, c.range(i)).iter().map(|p| p.1).collect();
                    assert_eq!(all, c.line(i), "{lang:?} {text:?}");
                }
            }
        }
    }

    /// The time grows with the text and not with what is in it: every language, on what would make
    /// a careless scanner look ahead again and again, at the size limit of the preview.
    #[test]
    fn the_worst_text_at_the_limit_is_marked_in_time() {
        let cap = crate::preview::CAP as usize;
        for unit in ["(/", "`", "``a`", "*a ", "**a _b ", "\"", "${", "`${", "/*", "<a ", "<script>", "[](", "r#\"", "'", "<<E\n", "a: ", "```\n", "```md\n", "- - ", "{", "| ", "#[", "a", "\n", "<!--", "x = {a, "] {
            let text = unit.repeat(cap / unit.len());
            for lang in LANGS {
                let t = std::time::Instant::now();
                let c = Code::new(lang, text.clone());
                let r = super::super::rows(&c, super::super::Grid { cols: 80, wide: 1.7, emoji: 2.3 });
                let took = t.elapsed();
                assert!(!r.is_empty() && took.as_millis() < 1500, "{lang:?} on {unit:?} took {took:?}");
            }
        }
    }
}
