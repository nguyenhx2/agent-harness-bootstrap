//! Command Steps: the parser, the serializer, and the pure editor logic built on them. A port of
//! `ui-steps.js` layers 1 and 2 (IMPLEMENTATION.md section 3.2, slice B2); the JS is the reference
//! and the semantics are kept byte-exact, regexes included (they are hand-matched here, with
//! JavaScript's own `\s` and `.` sets, because this crate carries no regex engine).
//!
//! Layer 1 is what a step is and how it goes back to the file. Layer 2 is insertion, completion,
//! the small markdown reader a step is displayed with, and the prose/table split the editor uses.
//! Nothing here touches the disk or a window.
//!
//! EDITING rests on two rules, which is what makes it safe on a file a human wrote:
//!
//!   1. SURGICAL, NOT REGENERATED. Serialization never rebuilds the document from the parse
//!      tree. Every step records the line span it occupies, and only those spans are rewritten;
//!      frontmatter, headings, intros, trailing prose and every byte between groups survive
//!      unread. A parser that round-trips a file it does not fully model will eventually eat
//!      someone's nested list, so this one is not asked to.
//!   2. A DISABLED STEP IS COMMENTED, NOT DELETED. It stays in place wrapped in
//!      `<!-- harness-view:disabled-step ... -->`, so re-enabling puts it back exactly where it
//!      was. That removes a step from the RENDERED procedure and marks intent; it does not stop a
//!      model that reads the raw file from seeing the text. A reversible edit, not an enforcement
//!      boundary - that is still the whole-file toggle.
//!
//! Three shapes in the shipped command set break a naive parser, and each is why a rule exists:
//! deploy.md carries TWO numbered lists under separate headings (merged, precondition 1 becomes
//! step 1); some commands have no numbered list at all (an empty panel would read as "this
//! command does nothing"); and steps wrap, indented, often followed by an unindented block that
//! still belongs to them. Nothing is ever dropped: a line that fits no rule comes back as text.
//!
//! Positions: line indices are into the whole file, frontmatter included. Completion carets and
//! token spans are CHAR indices (`char` counts); the JS counted UTF-16 units, which agree for
//! every character outside the astral planes.

use std::cmp::Ordering;
use std::collections::HashSet;

// ---------------------------------------------------------------------------------------------
// JavaScript's character classes, which the reference regexes are written in.
// ---------------------------------------------------------------------------------------------

/// JavaScript's `\s` and `String.prototype.trim` set. Not `char::is_whitespace`: that includes
/// U+0085 and leaves out U+FEFF, and either difference would move a byte on a round trip.
fn js_ws(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{0B}'
            | '\u{0C}'
            | '\r'
            | ' '
            | '\u{A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// What JavaScript's `.` refuses to match.
fn js_lt(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(js_ws)
}

fn js_trim_start(s: &str) -> &str {
    s.trim_start_matches(js_ws)
}

fn js_trim_end(s: &str) -> &str {
    s.trim_end_matches(js_ws)
}

fn is_blank(s: &str) -> bool {
    js_trim(s).is_empty()
}

/// `\s+(.*)$` applied to `s`: the `(.*)` capture, or None.
fn ws_then_line(s: &str) -> Option<&str> {
    let body = js_trim_start(s);
    if body.len() == s.len() || body.contains(js_lt) {
        return None;
    }
    Some(body)
}

/// `/\r?\n/` split: a lone `\r` stays in the line, as it does in JS.
fn split_lines(md: &str) -> Vec<String> {
    let mut out: Vec<String> = md.split('\n').map(String::from).collect();
    let n = out.len().saturating_sub(1);
    for l in out.iter_mut().take(n) {
        if l.ends_with('\r') {
            l.pop();
        }
    }
    out
}

/// `lines.slice(a, b)` with JS's clamping.
fn slice_lines(lines: &[String], a: usize, b: usize) -> Vec<String> {
    let a = a.min(lines.len());
    let b = b.min(lines.len()).max(a);
    lines.get(a..b).map(<[String]>::to_vec).unwrap_or_default()
}

fn line_at(lines: &[String], i: usize) -> &str {
    lines.get(i).map_or("", String::as_str)
}

/// Leading spaces and tabs. ASCII, so bytes and chars agree.
fn lead_indent(l: &str) -> usize {
    l.len() - l.trim_start_matches([' ', '\t']).len()
}

/// `s.slice(n)` in chars.
fn skip_chars(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((b, _)) => s.get(b..).unwrap_or(""),
        None => "",
    }
}

// ---------------------------------------------------------------------------------------------
// LAYER 1: the parser and serializer.
// ---------------------------------------------------------------------------------------------

/// The quarantine wrapper for a switched-off step. Written at column zero so the open marker can
/// never be mistaken for a step's continuation line.
const OFF_OPEN: &str = "<!-- harness-view:disabled-step";
const OFF_CLOSE: &str = "-->";

/// `^(\d+)\.\s+(.*)$` -> (number, text). Column zero only: an indented "1." is a nested list
/// inside a step, and promoting it would invent steps the command does not have.
fn match_step(line: &str) -> Option<(&str, &str)> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let num = line.get(..digits)?;
    let rest = line.get(digits..)?.strip_prefix('.')?;
    Some((num, ws_then_line(rest)?))
}

/// `^#{1,6}\s+(.*)$` -> the heading text.
fn match_heading(line: &str) -> Option<&str> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    ws_then_line(line.get(hashes..)?)
}

/// `^<!--\s*harness-view:disabled-step\s*$`
fn is_off_open(line: &str) -> bool {
    line.strip_prefix("<!--")
        .map(js_trim_start)
        .and_then(|s| s.strip_prefix("harness-view:disabled-step"))
        .is_some_and(is_blank)
}

/// `^-->\s*$`. A string test in the JS too: a pattern containing `-->` reads to a scanner as an
/// HTML comment filter, and no HTML filtering happens anywhere here.
fn is_off_close(line: &str) -> bool {
    line.strip_prefix(OFF_CLOSE).is_some_and(is_blank)
}

/// One numbered step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    /// The number the source wrote, as written (`test.md` numbers 1, 2, 3, 5 on purpose).
    pub num: String,
    /// The step as the panel shows it: dedented, closing prose of its section included.
    pub text: String,
    /// `text` minus the section's closing prose; what the editor offers and what an edited step
    /// is rendered from. Equal to `text` for every step but a section's last.
    pub text_body: String,
    /// INCLUSIVE line indices into `Parsed::lines`, the wrapper lines included when disabled.
    pub start: usize,
    pub end: usize,
    pub disabled: bool,
    /// The indent this step's continuation lines use in the file, if it has any.
    pub indent: Option<usize>,
    /// Rendered from `text_body` on save instead of written back from `raw`.
    pub edited: bool,
    /// The step's own source lines, wrapper excluded. An unedited step is written back from
    /// THESE, never re-rendered from `text`: `text` is dedented for display, and several shipped
    /// commands end a step with an unindented paragraph that re-rendering would wrongly indent.
    pub raw: Vec<String>,
    /// The section's closing prose, held by the group's last step (see `parse`).
    pub tail: Vec<String>,
    /// Added by `insert_step`: it owns no source lines.
    pub inserted: bool,
    /// What `stepedit` knows the step by: from 1 in the order of the file; 0 for one that was not
    /// given any.
    pub id: i32,
    /// `text_body` as it was read, line for line beside `raw`: a line of an edited step that still
    /// reads the same is written back from there.
    pub source: String,
}

/// A heading's worth of the command: the prose before its list, and the list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Group {
    /// The heading's text; None for what precedes the first heading.
    pub heading: Option<String>,
    pub intro: String,
    pub steps: Vec<Step>,
    /// The separator lines between step i-1 and step i, per SLOT not per step. A group is not
    /// reliably all-tight or all-loose (board-audit.md runs 1-6 tight and puts a blank before 7),
    /// so one boolean cannot round-trip it; held against the position, an untouched group is
    /// rewritten byte for byte and a reordered one keeps the shape of the list.
    pub gaps: Vec<Vec<String>>,
    /// Set by a reorder, a toggle or an insert. Only a dirty group is renumbered: a save that
    /// never touched a list numbered 1, 2, 3, 5 must not "fix" it any more than it fixes prose.
    pub dirty: bool,
    /// The lines of the file its list was read from, both ends included; None for a section
    /// without one. Kept, not worked out from the steps: they can be deleted or go elsewhere.
    pub span: Option<(usize, usize)>,
    /// The section's closing prose (see `Step::tail`): it stays when the last step goes.
    pub tail: Vec<String>,
}

/// A parsed command file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Parsed {
    pub groups: Vec<Group>,
    pub has_steps: bool,
    /// The file minus its frontmatter, trimmed - what the panel shows when there are no steps.
    pub body: String,
    /// The whole file split on `\r?\n`; serialization addresses it by index.
    pub lines: Vec<String>,
    /// How many leading lines the frontmatter occupies.
    pub offset: usize,
    /// The file's own line terminator, `"\r\n"` or `"\n"`.
    pub eol: String,
}

/// Remove the indentation continuation lines carry only because they sit under a "1. " marker.
/// Only the COMMON indent goes: a genuinely nested list keeps its relative depth.
pub(crate) fn dedent(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() < 2 {
        return text.to_string();
    }
    let min = lines
        .iter()
        .skip(1)
        .filter(|l| !is_blank(l)) // a blank line indents nothing
        .map(|l| lead_indent(l))
        .min();
    let Some(min) = min.filter(|m| *m > 0) else {
        return text.to_string();
    };
    let mut out = vec![lines.first().copied().unwrap_or("")];
    out.extend(lines.iter().skip(1).map(|l| skip_chars(l, min)));
    out.join("\n")
}

/// How many leading lines the frontmatter occupies. Serialization addresses the FULL file by line
/// index, so the body's offset has to be a number, not "whatever got sliced off".
fn frontmatter_lines(md: &str) -> usize {
    // /^---\s*\n/
    let Some(after) = md.strip_prefix("---") else {
        return 0;
    };
    let ws = after.len() - js_trim_start(after).len();
    if !after.get(..ws).is_some_and(|w| w.contains('\n')) {
        return 0;
    }
    let Some(end) = md.get(3..).and_then(|t| t.find("\n---")).map(|k| k + 3) else {
        return 0;
    };
    match md.get(end + 1..).and_then(|t| t.find('\n')) {
        None => split_lines(md).len(),
        Some(k) => md.get(..=end + 1 + k).map_or(0, |s| s.matches('\n').count()),
    }
}

/// The trailing block of `lines` that reads as the section's closing prose: a run of column-zero
/// lines preceded by a blank line, with at least the step's own first line left in front of it.
/// The blank separator travels with the prose; left behind, it is trailing whitespace on a step
/// that then butts straight up against the paragraph on the next save.
fn trailing_block(lines: &[String]) -> Vec<String> {
    let n = lines.len();
    let mut i = n;
    let col0 = |l: &str| !is_blank(l) && !l.starts_with([' ', '\t']);
    while i > 1 && col0(line_at(lines, i - 1)) {
        i -= 1;
    }
    if i == n || i <= 1 {
        return Vec::new(); // no column-zero run at the end, or it would swallow the whole step
    }
    if !is_blank(line_at(lines, i - 1)) {
        return Vec::new(); // not separated by a blank line
    }
    while i > 1 && is_blank(line_at(lines, i - 1)) {
        i -= 1;
    }
    slice_lines(lines, i, n)
}

/// The indent a step's continuation lines use in this file, so a rewritten step keeps the
/// document's own convention instead of imposing one.
fn cont_indent(text: &str) -> Option<usize> {
    text.split('\n').skip(1).find(|l| !is_blank(l)).map(lead_indent)
}

struct Building {
    heading: Option<String>,
    intro: Vec<String>,
    steps: Vec<Step>,
}

impl Building {
    fn new(heading: Option<String>) -> Self {
        Building { heading, intro: Vec::new(), steps: Vec::new() }
    }
}

/// Parse a command file into groups of steps. Never fails: what fits no rule is kept as text.
pub fn parse(md: &str) -> Parsed {
    let lines = split_lines(md);
    let eol = if md.contains("\r\n") { "\r\n" } else { "\n" };
    let offset = frontmatter_lines(md);
    // joined with the file's OWN terminator: `body` is the file minus its frontmatter, byte for
    // byte, and joining with "\n" silently converted a CRLF checkout into LF
    let body = lines.get(offset..).map(|l| l.join(eol)).unwrap_or_default();

    let mut done: Vec<Building> = Vec::new();
    let mut group = Building::new(None);
    // whether the last step of `group` still adopts continuation lines
    let mut open = false;
    let close = |done: &mut Vec<Building>, g: Building| {
        // a section that is a heading and a blank line is not a group
        if !g.steps.is_empty() || !is_blank(&g.intro.join("\n")) {
            done.push(g);
        }
    };

    let mut i = offset;
    while let Some(line) = lines.get(i) {
        // A quarantined step: consume the whole comment block here so its inner lines never
        // reach the heading and step rules below.
        if is_off_open(line) {
            let mut j = i + 1;
            while j < lines.len() && !is_off_close(line_at(&lines, j)) {
                j += 1;
            }
            if j < lines.len() {
                let inner = lines.get(i + 1..j).unwrap_or(&[]);
                if let Some((num, first)) = match_step(line_at(inner, 0)) {
                    let mut text = first.to_string();
                    for l in inner.iter().skip(1) {
                        text.push('\n');
                        text.push_str(l);
                    }
                    group.steps.push(Step {
                        num: num.to_string(),
                        text,
                        start: i,
                        end: j,
                        disabled: true,
                        ..Step::default()
                    });
                    open = false; // a disabled block never adopts what follows
                    i = j + 1;
                    continue;
                }
            }
            // Not one of ours (or unterminated): fall through and treat it as prose.
        }

        if let Some(h) = match_heading(line) {
            let next = Building::new(Some(js_trim(h).to_string()));
            close(&mut done, std::mem::replace(&mut group, next));
            open = false;
        } else if let Some((num, text)) = match_step(line) {
            group.steps.push(Step {
                num: num.to_string(),
                text: text.to_string(),
                start: i,
                end: i,
                ..Step::default()
            });
            open = true;
        } else if let Some(st) = group.steps.last_mut().filter(|_| open) {
            // Continuation: an indented wrap, a blank line, or a following unnumbered block. All
            // of it belongs to the step above until the next numbered line or heading.
            st.text.push('\n');
            st.text.push_str(line);
            st.end = i;
        } else {
            // Prose before the first numbered line in this section. Kept: it is usually the
            // sentence that says what the list is for.
            group.intro.push(line.clone());
        }
        i += 1;
    }
    close(&mut done, group);

    let mut groups: Vec<Group> = done.into_iter().map(|b| finish_group(b, &lines)).collect();
    for (st, id) in groups.iter_mut().flat_map(|g| &mut g.steps).zip(1..) {
        st.id = id;
    }
    let has_steps = groups.iter().any(|g| !g.steps.is_empty());
    Parsed {
        groups,
        has_steps,
        body: js_trim(&body).to_string(),
        lines,
        offset,
        eol: eol.to_string(),
    }
}

fn finish_group(b: Building, lines: &[String]) -> Group {
    let mut steps = b.steps;
    for st in &mut steps {
        st.indent = cont_indent(&st.text);
        // Trailing blank lines belong to the gap between steps, not to the step, and a reorder
        // that carries them along drifts the spacing every save.
        let trimmed = js_trim_end(&st.text);
        let dropped = st.text.get(trimmed.len()..).map_or(0, |s| s.matches('\n').count());
        st.end = st.end.saturating_sub(dropped);
        st.text = dedent(trimmed);
        st.raw = if st.disabled {
            slice_lines(lines, st.start + 1, st.end)
        } else {
            slice_lines(lines, st.start, st.end + 1)
        };
        st.text_body = st.text.clone();
    }
    // A section's closing prose - "On failure: roll back..." after deploy.md's last step - is
    // adopted by the step above it: right for reading, wrong for reordering, where dragging the
    // section's conclusion up the page behind step 3 is never what was meant. So it is identified
    // here and re-attached to the GROUP by the serializer, while `text` keeps it for display.
    if let Some(last) = steps.last_mut().filter(|s| !s.disabled) {
        last.tail = trailing_block(&last.raw);
        if !last.tail.is_empty() {
            let parts: Vec<&str> = last.text.split('\n').collect();
            let keep = parts.len().saturating_sub(last.tail.len());
            let head = parts.get(..keep).unwrap_or(&[]).join("\n");
            // The prose stands at column zero and hid the indent the step's own lines have.
            last.text_body = dedent(js_trim_end(&head));
        }
    }
    for st in &mut steps {
        st.source = st.text_body.clone();
    }
    let gaps = (0..steps.len())
        .map(|i| match (i.checked_sub(1).and_then(|p| steps.get(p)), steps.get(i)) {
            (Some(prev), Some(st)) => slice_lines(lines, prev.end + 1, st.start),
            _ => Vec::new(),
        })
        .collect();
    Group {
        heading: b.heading,
        intro: js_trim(&b.intro.join("\n")).to_string(),
        span: steps.first().zip(steps.last()).map(|(a, z)| (a.start, z.end)),
        tail: steps.last().map(|s| s.tail.clone()).unwrap_or_default(),
        steps,
        gaps,
        dirty: false,
    }
}

/// A reference a step makes. `id` is None when there is no graph node to select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touch {
    pub label: String,
    pub id: Option<String>,
}

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')
}

/// The largest k >= 1 with `run[k..]` starting with `ext`: what `[A-Za-z0-9._-]+\.ext` settles on
/// after backtracking, since `ext`'s own characters are in the name class.
fn longest_name_before(run: &str, ext: &str) -> Option<usize> {
    (1..run.len()).rev().find(|k| run.get(*k..).is_some_and(|r| r.starts_with(ext)))
}

/// Each `prefix` occurrence -> (at, end, name) when a name followed by `ext` follows it; None in
/// the third slot when it does not. Matches are non-overlapping, as a /g regex's are.
fn prefixed_refs<'a>(text: &'a str, prefix: &str, ext: &str) -> Vec<(usize, usize, Option<&'a str>)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(at) = text.get(pos..).and_then(|t| t.find(prefix)).map(|k| k + pos) {
        let ns = at + prefix.len();
        let after = text.get(ns..).unwrap_or("");
        let run = after.bytes().take_while(|b| name_byte(*b)).count();
        let found = after.get(..run).and_then(|r| longest_name_before(r, ext));
        match found {
            Some(k) => {
                out.push((at, ns + k + ext.len(), after.get(..k)));
                pos = ns + k + ext.len();
            }
            None => {
                out.push((at, ns, None));
                pos = at + 1;
            }
        }
    }
    out
}

/// What a step touches. `ids` holds the loaded graph's node ids; passing it in is what makes this
/// testable without a graph.
///
/// `requireNode` is the difference between a reference and a coincidence: a backticked word is
/// only an agent name if an agent node by that name exists, or every `git diff` would sprout a
/// dead chip. Paths are the other way round - a command pointing at a script that is not there is
/// worth seeing - so those stay and simply do not link. First mention wins, in reading order.
pub fn touches(text: &str, ids: &HashSet<String>) -> Vec<Touch> {
    let mut found: Vec<(usize, String, Option<String>)> = Vec::new();
    let known = |id: String| ids.contains(&id).then_some(id);

    // .claude/scripts/NAME.py and .claude/rules/NAME.md
    for (prefix, ext, kind) in [(".claude/scripts/", ".py", "script:"), (".claude/rules/", ".md", "rule:")] {
        for (at, end, name) in prefixed_refs(text, prefix, ext) {
            if let Some(name) = name {
                let label = text.get(at..end).unwrap_or("").to_string();
                found.push((at, label, known(format!("{kind}{name}"))));
            }
        }
    }
    // A bare `.claude/rules/` cites the rule set: a directory, nothing to jump to. The negative
    // lookahead keeps it from also firing on the file form and showing one reference twice.
    for (at, _, name) in prefixed_refs(text, ".claude/rules/", ".md") {
        if name.is_none() {
            found.push((at, ".claude/rules/".to_string(), None));
        }
    }
    // /command at a word boundary. No dot in the name class, deliberately: a dot ate the
    // sentence-ending period of "then run /review-changes." and dropped the chip.
    for (at, name) in command_refs(text) {
        if let Some(id) = known(format!("cmd:{name}")) {
            found.push((at, format!("/{name}"), Some(id)));
        }
    }
    // `agent`
    for (at, name) in tick_refs(text) {
        if let Some(id) = known(format!("agent:{name}")) {
            found.push((at, name.to_string(), Some(id)));
        }
    }

    found.sort_by_key(|f| f.0); // stable, as Array.prototype.sort is
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, label, id) in found {
        if seen.insert(label.clone()) {
            out.push(Touch { label, id });
        }
    }
    out
}

/// `/(?:^|[\s`(\[])\/([a-z0-9][a-z0-9_-]*)/g` -> (match index, name).
fn command_refs(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut p = 0;
    while let Some(c) = text.get(p..).and_then(|t| t.chars().next()) {
        let slash = if p == 0 && c == '/' {
            Some(1)
        } else if (js_ws(c) || matches!(c, '`' | '(' | '[')) && text.get(p + c.len_utf8()..).is_some_and(|t| t.starts_with('/')) {
            Some(p + c.len_utf8() + 1)
        } else {
            None
        };
        if let Some(ns) = slash {
            let after = text.get(ns..).unwrap_or("");
            let first_ok = after.bytes().next().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
            if first_ok {
                let len = after
                    .bytes()
                    .take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
                    .count();
                out.push((p, after.get(..len).unwrap_or("")));
                p = ns + len;
                continue;
            }
        }
        p += c.len_utf8();
    }
    out
}

/// `` /`([A-Za-z0-9][A-Za-z0-9_-]*)`/g `` -> (match index, name).
fn tick_refs(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(at) = text.get(pos..).and_then(|t| t.find('`')).map(|k| k + pos) {
        let after = text.get(at + 1..).unwrap_or("");
        let len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            .count();
        let first_ok = after.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric());
        if first_ok && after.get(len..).is_some_and(|t| t.starts_with('`')) {
            out.push((at, after.get(..len).unwrap_or("")));
            pos = at + len + 2;
        } else {
            pos = at + 1;
        }
    }
    out
}

/// Render one step back to source lines.
///
/// An unedited step is emitted as the bytes it arrived as; only an edited one is rebuilt from
/// `text_body`, and of that one only the lines that changed (`edited_lines`). `n` is its position
/// among the ENABLED steps of its group, applied only when `renumber` is set. A disabled step
/// keeps the number it had: it has no position in the procedure, and for a switched-off first
/// step `n` is zero - renumbering it wrote `0.` into the file.
pub fn render_step(st: &Step, n: usize, renumber: bool) -> Vec<String> {
    let mut out: Vec<String> = if st.edited {
        edited_lines(st)
    } else {
        // minus the section's closing prose: the serializer re-attaches it to the group so a
        // reorder cannot carry it up the page
        let keep = st.raw.len().saturating_sub(st.tail.len());
        st.raw.get(..keep).map(<[String]>::to_vec).unwrap_or_default()
    };
    if renumber && !st.disabled {
        if let Some(first) = out.first_mut() {
            if let Some(line) = match_step(first).map(|(_, rest)| format!("{n}. {rest}")) {
                *first = line;
            }
        }
    }
    if !st.disabled {
        return out;
    }
    let mut wrapped = vec![OFF_OPEN.to_string()];
    wrapped.append(&mut out);
    wrapped.push(OFF_CLOSE.to_string());
    wrapped
}

/// The lines of an edited step. One that still reads as it did is written as the bytes it was, its
/// indent and trailing spaces included; a new one gets the indent the others have.
fn edited_lines(st: &Step) -> Vec<String> {
    let new: Vec<&str> = st.text_body.split('\n').collect();
    let keep = st.raw.len().saturating_sub(st.tail.len());
    let raw = st.raw.get(..keep).unwrap_or(&[]);
    // One raw line for each line as shown; an inserted step has none.
    let old: Vec<&str> = if raw.is_empty() { Vec::new() } else { st.source.split('\n').take(raw.len()).collect() };
    let same_start = new.iter().zip(&old).take_while(|(a, b)| a == b).count();
    let most = new.len().min(old.len()) - same_start;
    let same_end = new.iter().rev().zip(old.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    let was = |i: usize| -> Option<usize> {
        if i < same_start {
            Some(i)
        } else if i + same_end >= new.len() {
            Some(old.len() - (new.len() - i))
        } else {
            // The first line has the number in front of it.
            old.iter().skip(1).position(|o| Some(o) == new.get(i)).map(|k| k + 1)
        }
        .filter(|k| (*k == 0) == (i == 0))
    };
    // What `dedent` took off every line. Nothing: some line of the step stands at column zero, and
    // the others show their own indent.
    let taken = old.iter().zip(raw).skip(1).find(|(o, _)| !is_blank(o)).map(|(o, r)| lead_indent(r).saturating_sub(lead_indent(o)));
    let pad = match taken {
        Some(0) => 0,
        Some(n) => n,
        None => st.indent.filter(|n| *n > 0).unwrap_or(3),
    };
    let ends_a_step = |l: &str| match_step(l).is_some() || match_heading(l).is_some() || is_off_open(l) || is_off_close(l);
    let mut out = Vec::with_capacity(new.len());
    for (i, l) in new.iter().enumerate() {
        out.push(match was(i).and_then(|k| raw.get(k)) {
            Some(r) => r.clone(),
            None if i == 0 => format!("{}. {l}", st.num),
            None if is_blank(l) => l.to_string(),
            None if pad == 0 && ends_a_step(l) => format!("   {l}"),
            None => format!("{}{l}", " ".repeat(pad)),
        });
    }
    out
}

/// The one sanctioned way to change a step's wording. `text` includes the section's closing prose
/// for the step that owns it and `text_body` does not; assigning `text` by hand would edit the
/// half serialization ignores.
pub fn set_step_text(st: &mut Step, text: &str) {
    st.text_body = text.to_string();
    st.text = if st.tail.is_empty() { text.to_string() } else { format!("{text}\n{}", st.tail.join("\n")) };
    st.edited = true;
}

/// A step whose text already contains the comment terminator cannot be wrapped in one: the block
/// would close early and the rest would land in the document as live prose. Checked BEFORE the
/// control is offered, so the refusal is a disabled button rather than a failed save.
pub fn can_disable_step(st: &Step) -> bool {
    !st.text.contains(OFF_CLOSE)
}

/// Write an edited parse back to the file it came from. Only the line spans the steps occupy are
/// rewritten; everything else is passed through as the original bytes, so a construct this
/// parser does not model cannot be damaged by a save that never touched it.
pub fn serialize(parsed: &Parsed) -> String {
    serialize_groups(parsed, &parsed.groups)
}

/// `serialize`, with `groups` in place of the parse's own.
pub fn serialize_groups(parsed: &Parsed, groups: &[Group]) -> String {
    let mut lines = parsed.lines.clone();
    // Back-to-front, so an earlier group's edit cannot shift the indices a later group uses.
    for g in groups.iter().rev() {
        let Some((start, end)) = g.span else { continue };
        let mut out = Vec::new();
        let mut n = 0;
        for (i, st) in g.steps.iter().enumerate() {
            if !st.disabled {
                n += 1;
            }
            // The separator that sat in this slot in the source, whatever it was.
            out.extend(g.gaps.get(i).into_iter().flatten().cloned());
            out.extend(render_step(st, n, g.dirty));
        }
        out.extend(g.tail.iter().cloned());
        let s = start.min(lines.len());
        let e = (end + 1).min(lines.len()).max(s);
        lines.splice(s..e, out);
    }
    lines.join(&parsed.eol)
}

// ---------------------------------------------------------------------------------------------
// LAYER 2: pure editor logic.
// ---------------------------------------------------------------------------------------------

/// Splice a new step into a group that already has one, at `index` (clamped). -> its position.
///
/// Insertion is the operation most able to break "what it writes parses back to what it meant",
/// so it is constrained three ways:
///   1. IT NEVER OWNS SOURCE LINES. `start`/`end` are copied from the neighbour it lands next to,
///      so a new step cannot move a byte outside its group.
///   2. ITS CONTINUATION LINES ARE ALWAYS INDENTED. Every rule that ENDS a step is anchored at
///      column zero, so an indent of at least one space proves the step comes back as one step
///      whatever was typed into it. The group's own indent when it has one, else three spaces.
///   3. THE SEPARATOR IS THE GROUP'S (`insert_gap`), so a tight list stays tight.
///
/// The group is marked dirty, which renumbers it: two steps numbered 4 is worse than no insert.
pub fn insert_step(group: &mut Group, index: usize, text: &str) -> Result<usize, String> {
    if group.span.is_none() {
        return Err("a step can only be added to a list that already has one".to_string());
    }
    let body = js_trim_end(&text.replace("\r\n", "\n")).to_string();
    if let Some(issue) = step_text_issue(&body) {
        return Err(issue.to_string());
    }
    let at = index.min(group.steps.len());
    let anchor = group.steps.get(at.min(group.steps.len().saturating_sub(1))).map_or(0, |s| s.start);
    let indent = list_indent(group);
    let st = Step {
        num: (at + 1).to_string(),
        text: body.clone(),
        text_body: body,
        start: anchor,
        end: anchor,
        disabled: false,
        indent: Some(indent),
        edited: true, // there are no original bytes; render it from `text_body`
        raw: Vec::new(),
        tail: Vec::new(), // the section's closing prose is never a new step's
        inserted: true,
        ..Step::default()
    };
    group.steps.insert(at, st);
    insert_gap(group, at);
    group.dirty = true;
    Ok(at)
}

/// The indent the continuation lines of this list have.
pub fn list_indent(group: &Group) -> usize {
    group.steps.iter().filter_map(|s| s.indent).find(|x| *x > 0).unwrap_or(3)
}

fn all_blank(lines: &[String]) -> bool {
    lines.iter().all(|l| is_blank(l))
}

/// Take a step out of its list, without the section's closing prose, which stays. Of the two
/// separators around it one goes; prose that stands in one (after a step that is off) is kept.
pub fn take_step(group: &mut Group, at: usize) -> Option<Step> {
    if at >= group.steps.len() {
        return None;
    }
    let mut st = group.steps.remove(at);
    let mut before = if at < group.gaps.len() { group.gaps.remove(at) } else { Vec::new() };
    match group.gaps.get_mut(at) {
        Some(after) if all_blank(after) => *after = before,
        Some(after) if !all_blank(&before) => {
            before.append(after);
            *after = before;
        }
        Some(_) => {}
        None if all_blank(&before) => {}
        None => {
            before.append(&mut group.tail);
            group.tail = before;
        }
    }
    if !st.tail.is_empty() {
        st.raw.truncate(st.raw.len().saturating_sub(st.tail.len()));
        st.tail.clear();
        st.text = st.text_body.clone();
    }
    group.dirty = true;
    Some(st)
}

/// Put a step into a list at `at` (clamped), with the separator the list uses. The list must have
/// lines in the file (`Group::span`), or `serialize` has no place for it.
pub fn put_step(group: &mut Group, at: usize, st: Step) {
    let at = at.min(group.steps.len());
    group.steps.insert(at, st);
    insert_gap(group, at);
    group.dirty = true;
}

/// Why a step's text cannot be written as typed, or None when it can. Checked BEFORE the step
/// exists, so the refusal is a message under the box and not a file that came back wrong.
pub fn step_text_issue(text: &str) -> Option<&'static str> {
    let t = text.replace("\r\n", "\n");
    if is_blank(&t) {
        return Some("a step needs some text");
    }
    if is_blank(t.split('\n').next().unwrap_or("")) {
        return Some("a step cannot begin with a blank line");
    }
    None
}

/// Give the new slot at `index` the separator this list already uses most between steps.
///
/// `gaps` is indexed by SLOT, so an insertion has to splice one in or every later step adopts its
/// neighbour's spacing. Slot 0 is never written: it is the space BEFORE the first step, which
/// belongs to whatever precedes the list, so inserting at the front hands the gap to the step
/// being pushed down. A one-step group has no convention to copy; a multi-line step next to a
/// tight neighbour reads as one run-on step, so that case gets a blank line.
pub fn insert_gap(group: &mut Group, index: usize) {
    let mut tally: Vec<(&Vec<String>, usize)> = Vec::new();
    let mut best: Option<Vec<String>> = None;
    let mut best_n = 0;
    for g in group.gaps.iter().skip(1).filter(|g| all_blank(g)) {
        let n = match tally.iter_mut().find(|(k, _)| *k == g) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                tally.push((g, 1));
                1
            }
        };
        if n > best_n {
            best_n = n;
            best = Some(g.clone());
        }
    }
    let gap = best.unwrap_or_else(|| {
        if group.steps.iter().any(|s| s.text.contains('\n')) { vec![String::new()] } else { Vec::new() }
    });
    let at = index.max(1).min(group.gaps.len());
    group.gaps.insert(at, gap.clone());
    while group.gaps.len() < group.steps.len() {
        group.gaps.push(gap.clone());
    }
    group.gaps.truncate(group.steps.len());
    match group.gaps.first_mut() {
        // Prose that came to stand there (`take_step`) is no separator.
        Some(first) if all_blank(first) => first.clear(),
        Some(_) => {}
        None => group.gaps.push(Vec::new()), // `gaps[0] = []` on an empty array
    }
}

/// Move a step within one group, the way the panel's drop does: take it out at `from`, put it in
/// at `to`, mark the group dirty so `serialize` renumbers it. Gaps stay with their slots. Between
/// groups a step goes with `take_step` and `put_step`.
/// `from == to` changes nothing and leaves the group clean, as the drop handler does.
pub fn reorder(parsed: &mut Parsed, group: usize, from: usize, to: usize) -> Result<(), String> {
    let g = parsed.groups.get_mut(group).ok_or_else(|| format!("no step group {group}"))?;
    let len = g.steps.len();
    if from >= len || to >= len {
        return Err(format!("no step {} in a group of {len}", from.max(to) + 1));
    }
    if from == to {
        return Ok(());
    }
    let moved = g.steps.remove(from);
    g.steps.insert(to, moved);
    g.dirty = true;
    Ok(())
}

/// Switch a step off (commented out in place) or back on, marking the group dirty. Switching off
/// a step that contains `-->` is refused - see `can_disable_step`. Asking for the state the step
/// is already in is a no-op and leaves the group clean.
pub fn set_enabled(parsed: &mut Parsed, group: usize, index: usize, enabled: bool) -> Result<(), String> {
    let g = parsed.groups.get_mut(group).ok_or_else(|| format!("no step group {group}"))?;
    let st = g.steps.get_mut(index).ok_or_else(|| format!("no step {}", index + 1))?;
    if st.disabled != enabled {
        return Ok(());
    }
    if !enabled && !can_disable_step(st) {
        return Err("cannot switch off: this step's text contains `-->`, which would end the comment early".to_string());
    }
    st.disabled = !enabled;
    g.dirty = true;
    Ok(())
}

/// Change a step's wording, as the panel's Apply does: CRLF normalised to LF (a textarea's own
/// value), trailing whitespace dropped, refused with `step_text_issue`'s reason when the text
/// cannot be written as a step, then `set_step_text`. A retitle does not renumber the group.
pub fn retitle(parsed: &mut Parsed, group: usize, index: usize, text: &str) -> Result<(), String> {
    let g = parsed.groups.get_mut(group).ok_or_else(|| format!("no step group {group}"))?;
    let st = g.steps.get_mut(index).ok_or_else(|| format!("no step {}", index + 1))?;
    let body = js_trim_end(&text.replace("\r\n", "\n")).to_string();
    if let Some(issue) = step_text_issue(&body) {
        return Err(issue.to_string());
    }
    set_step_text(st, &body);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Completion. What is offered comes from what the viewed harness actually HAS - a list of
// plausible-looking names is a list of new typos. Five classes come off the graph (agents, rules,
// hooks, commands, scripts, skills are all nodes with an id and a repo-relative file); paths that
// are not nodes (`docs/specs/...`) come from the path list.
// ---------------------------------------------------------------------------------------------

/// The graph node fields completion reads. An empty string stands for an absent field, exactly as
/// the JS treated a missing one (`!n.id`, `n.type ? ... : ""`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodeRef {
    /// `kind:name`, e.g. `agent:code-reviewer`.
    pub id: String,
    /// The node's `type`: agent, command, rule, hook, script, skill, ...
    pub kind: String,
    /// Repo-relative file, or empty.
    pub file: String,
}

/// The context a suggestion may be offered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SuggestCtx {
    /// inside backticks
    Name,
    /// after a word-boundary slash
    Cmd,
    /// a path
    Path,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub ctx: SuggestCtx,
    /// The exact text inserted.
    pub value: String,
    pub kind: String,
    pub detail: String,
}

/// Node types whose NAME is worth offering inside backticks.
const NAME_KINDS: [&str; 5] = ["agent", "hook", "skill", "script", "rule"];

/// Suggestions from graph nodes. A command is offered as `/name` (the slash is part of the
/// trigger token); a name-kind node as its bare name; any node with a file also as that path.
pub fn suggestions_from_graph(nodes: &[NodeRef]) -> Vec<Suggestion> {
    let mut out = Vec::new();
    for n in nodes {
        if n.id.is_empty() {
            continue;
        }
        let name = n.id.split_once(':').map_or(n.id.as_str(), |(_, rest)| rest);
        if n.kind == "command" && !name.is_empty() {
            out.push(Suggestion {
                ctx: SuggestCtx::Cmd,
                value: format!("/{name}"),
                kind: "command".to_string(),
                detail: n.file.clone(),
            });
        } else if NAME_KINDS.contains(&n.kind.as_str()) && !name.is_empty() {
            out.push(Suggestion {
                ctx: SuggestCtx::Name,
                value: name.to_string(),
                kind: n.kind.clone(),
                detail: n.file.clone(),
            });
        }
        if !n.file.is_empty() {
            out.push(Suggestion {
                ctx: SuggestCtx::Path,
                value: n.file.clone(),
                kind: n.kind.clone(),
                detail: String::new(),
            });
        }
    }
    out
}

/// Suggestions from the path list. Directories keep their trailing slash: half the citations in a
/// command name a directory, and the slash lets the user keep typing into the next level.
pub fn suggestions_from_paths(paths: &[String]) -> Vec<Suggestion> {
    paths
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| Suggestion {
            ctx: SuggestCtx::Path,
            value: p.clone(),
            kind: if p.ends_with('/') { "dir" } else { "file" }.to_string(),
            detail: String::new(),
        })
        .collect()
}

/// First list wins a duplicate (same ctx and value). Graph items go first: "agent" tells a reader
/// more than "file".
pub fn merge_suggestions(a: &[Suggestion], b: &[Suggestion]) -> Vec<Suggestion> {
    let mut seen = HashSet::new();
    a.iter().chain(b).filter(|it| seen.insert((it.ctx, it.value.clone()))).cloned().collect()
}

/// What the caret sits in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtxKind {
    /// `@` - opens on everything at once
    Mention,
    Name,
    Cmd,
    Path,
}

/// A completion context. `start..end` is the CHAR range to replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionCtx {
    pub kind: CtxKind,
    pub start: usize,
    pub end: usize,
    pub word: String,
    pub tick: bool,
}

/// `[A-Za-z0-9._/-]`: `/` is in it so a path is one token.
fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-')
}

/// What the caret (a CHAR index into `text`) is in the middle of, or None in ordinary prose.
///
/// Offering something on every word is how an editor becomes a nuisance, so there are exactly
/// four openings, each a mark the author already uses to mean "this is a reference": `@` (a
/// mention, opening on everything with no word typed - a new author does not yet know which kind
/// of thing they are citing), a backtick (a name), a word-boundary slash (a command), and
/// `.claude/` or `docs/` (a path).
pub fn completion_context(text: &str, caret: usize) -> Option<CompletionCtx> {
    let s: Vec<char> = text.chars().collect();
    let at = caret;
    if at > s.len() {
        return None;
    }
    let ch = |k: usize| s.get(k).copied();
    let mut i = at;
    while i > 0 && ch(i - 1).is_some_and(token_char) {
        i -= 1;
    }
    let word: String = s.get(i..at).unwrap_or(&[]).iter().collect();

    let at_start = if i > 0 && ch(i - 1) == Some('@') {
        Some(i - 1)
    } else if at > 0 && ch(at - 1) == Some('@') {
        Some(at - 1)
    } else {
        None
    };
    if let Some(a) = at_start {
        // Not inside an email address or a decorator: `@` opens only at a word boundary.
        let pre = a.checked_sub(1).and_then(ch);
        if pre.is_none_or(|p| js_ws(p) || matches!(p, '(' | '[' | '`' | '>' | '|')) {
            return Some(CompletionCtx {
                kind: CtxKind::Mention,
                start: a,
                end: at,
                word: s.get(a + 1..at).unwrap_or(&[]).iter().collect(),
                tick: false,
            });
        }
    }

    if word.is_empty() {
        return None;
    }
    let before = i.checked_sub(1).and_then(ch);
    let tick = before == Some('`');
    let make = |kind| Some(CompletionCtx { kind, start: i, end: at, word: word.clone(), tick });
    if word.starts_with('/')
        && !word.get(1..).is_some_and(|w| w.contains('/'))
        && before.is_none_or(|b| js_ws(b) || matches!(b, '`' | '(' | '['))
    {
        return make(CtxKind::Cmd);
    }
    if word.contains('/') || word.starts_with('.') {
        return make(CtxKind::Path);
    }
    if tick {
        return make(CtxKind::Name);
    }
    // `docs` with no slash yet is unambiguous enough to open on; three characters, so not "do".
    if word.len() >= 3 && "docs".starts_with(word.as_str()) {
        return make(CtxKind::Path);
    }
    None
}

/// The default `limit` the JS applied.
pub const RANK_LIMIT: usize = 8;

/// JS string order: by UTF-16 code unit.
fn utf16_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Prefix matches first, then substrings; shorter before longer, then alphabetical, so the list
/// is stable and the best guess is row one. An item already typed in full is dropped - there is
/// nothing to complete, and leaving it means Enter looks like it did nothing. A mention draws from
/// every context, names first, then commands, then paths.
pub fn rank_suggestions(items: &[Suggestion], ctx: &CompletionCtx, limit: usize) -> Vec<Suggestion> {
    let w = ctx.word.to_lowercase();
    let any_ctx = ctx.kind == CtxKind::Mention;
    let mut scored: Vec<(usize, usize, &Suggestion)> = Vec::new();
    for it in items {
        let same_ctx = matches!(
            (it.ctx, ctx.kind),
            (SuggestCtx::Name, CtxKind::Name) | (SuggestCtx::Cmd, CtxKind::Cmd) | (SuggestCtx::Path, CtxKind::Path)
        );
        if !any_ctx && !same_ctx {
            continue;
        }
        let v = it.value.to_lowercase();
        if v == w {
            continue;
        }
        let mut rank = if w.is_empty() {
            0 // `@` alone offers everything
        } else {
            match v.find(&w) {
                Some(0) => 0,
                Some(_) => 1,
                None => continue,
            }
        };
        if any_ctx {
            rank = rank * 4
                + match it.ctx {
                    SuggestCtx::Name => 0,
                    SuggestCtx::Cmd => 1,
                    SuggestCtx::Path => 2,
                };
        }
        scored.push((rank, it.value.encode_utf16().count(), it));
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then_with(|| utf16_cmp(&a.2.value, &b.2.value)));
    scored.into_iter().take(limit).map(|x| x.2.clone()).collect()
}

/// The text after a completion, and the caret (a CHAR index) just past what was inserted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completed {
    pub text: String,
    pub caret: usize,
}

/// Put the chosen item in at the caret, replacing only the token it completes. Nothing else is
/// touched. The one addition is the closing backtick, and only when the author opened one and the
/// text has not already closed it (and not over a directory, which stays open for the next level).
/// A mention is replaced by the markup the file uses for that kind of thing: a command bare,
/// everything else in backticks - which is also what `touches` reads back as a reference.
pub fn apply_completion(text: &str, ctx: Option<&CompletionCtx>, item: Option<&Suggestion>) -> Completed {
    let s: Vec<char> = text.chars().collect();
    let (Some(ctx), Some(item)) = (ctx, item) else {
        return Completed { text: text.to_string(), caret: ctx.map_or(s.len(), |c| c.end) };
    };
    let head: String = s.get(..ctx.start.min(s.len())).unwrap_or(&[]).iter().collect();
    let after: String = s.get(ctx.end.min(s.len())..).unwrap_or(&[]).iter().collect();
    let mut ins = item.value.clone();
    if ctx.kind == CtxKind::Mention {
        if item.ctx != SuggestCtx::Cmd {
            let closed = after.starts_with('`');
            ins = format!("`{ins}{}", if closed { "" } else { "`" });
        }
    } else if ctx.tick && !after.starts_with('`') && !ins.ends_with('/') {
        ins.push('`');
    }
    let caret = ctx.start + ins.chars().count();
    Completed { text: format!("{head}{ins}{after}"), caret }
}

// ---------------------------------------------------------------------------------------------
// The small markdown reader a step's body is displayed with. Exactly what turns up in these files
// is supported - tables, code spans, bold, italic, links, bullet or numbered sub-lists.
//
// RENDERING IS DISPLAY ONLY: nothing below is reachable from the write path. And FALL BACK RATHER
// THAN MANGLE: a table whose delimiter row does not match its header, or whose rows are ragged,
// comes back as a text block. A half-parsed table is worse than an unparsed one because it looks
// authoritative. `_underscores_` are deliberately not italic: these files are full of snake_case.
// ---------------------------------------------------------------------------------------------

/// A column's alignment, from its delimiter cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// `---`, written as `""` by the JS
    #[default]
    Unset,
    Left,
    Right,
    Center,
}

impl Align {
    pub fn as_str(self) -> &'static str {
        match self {
            Align::Unset => "",
            Align::Left => "left",
            Align::Right => "right",
            Align::Center => "center",
        }
    }

    fn delim(self) -> &'static str {
        match self {
            Align::Unset => "---",
            Align::Left => ":---",
            Align::Right => "---:",
            Align::Center => ":---:",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub depth: usize,
    pub marker: String,
    pub text: String,
}

/// One displayed block of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Text { text: String },
    Table { head: Vec<String>, align: Vec<Align>, rows: Vec<Vec<String>> },
    List { ordered: bool, items: Vec<ListItem> },
}

impl MdBlock {
    /// "text", "table" or "list", as the JS `kind`.
    pub fn kind(&self) -> &'static str {
        match self {
            MdBlock::Text { .. } => "text",
            MdBlock::Table { .. } => "table",
            MdBlock::List { .. } => "list",
        }
    }
}

/// `^\s*\|.*\|\s*$`
fn is_md_row(line: &str) -> bool {
    js_trim_start(line)
        .strip_prefix('|')
        .and_then(|rest| js_trim_end(rest).strip_suffix('|'))
        .is_some_and(|mid| !mid.contains(js_lt))
}

/// `^\s*\|(?:\s*:?-+:?\s*\|)+\s*$`
fn is_md_delim(line: &str) -> bool {
    let Some(mut rest) = js_trim_start(line).strip_prefix('|') else {
        return false;
    };
    let cell = |s: &str| -> Option<usize> {
        let t = js_trim_start(s);
        let t = t.strip_prefix(':').unwrap_or(t);
        let d = t.trim_start_matches('-');
        if d.len() == t.len() {
            return None;
        }
        let d = d.strip_prefix(':').unwrap_or(d);
        let d = js_trim_start(d).strip_prefix('|')?;
        Some(s.len() - d.len())
    };
    let mut groups = 0;
    while let Some(used) = cell(rest) {
        rest = rest.get(used..).unwrap_or("");
        groups += 1;
    }
    groups > 0 && is_blank(rest)
}

/// `^:-+:$` center, `^-+:$` right, `^:-+$` left.
fn align_of(cell: &str) -> Align {
    let (lead, s) = match cell.strip_prefix(':') {
        Some(s) => (true, s),
        None => (false, cell),
    };
    let (trail, s) = match s.strip_suffix(':') {
        Some(s) => (true, s),
        None => (false, s),
    };
    if s.is_empty() || !s.bytes().all(|b| b == b'-') {
        return Align::Unset;
    }
    match (lead, trail) {
        (true, true) => Align::Center,
        (false, true) => Align::Right,
        (true, false) => Align::Left,
        (false, false) => Align::Unset,
    }
}

/// Is the byte at `at` escaped? An ODD number of backslashes before it escapes it; an even number
/// is that many escaped backslashes. Counting is the only way to tell `\\|` from `\|`.
fn escaped_at(s: &str, at: usize) -> bool {
    let n = s.as_bytes().get(..at).map_or(0, |b| b.iter().rev().take_while(|c| **c == b'\\').count());
    n % 2 == 1
}

/// Split on the pipes that separate cells. `\|` is a pipe in a cell and `\\` one backslash; a
/// backslash before anything else stays the two characters it is, so a table hand-written before
/// this escaping existed reads back exactly as typed.
fn split_cells(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.peek() {
                Some(&n) if n == '|' || n == '\\' => {
                    cur.push(n);
                    it.next();
                }
                _ => cur.push(c),
            }
        } else if c == '|' {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

/// A row's cells, trimmed and unescaped. An escaped trailing pipe is a pipe in the last cell, not
/// the end of the row: splitting on it sent the one table that wanted a pipe to the fallback.
fn row_cells(line: &str) -> Vec<String> {
    let s = js_trim(line);
    let s = s.strip_prefix('|').unwrap_or(s);
    let s = match s.strip_suffix('|') {
        Some(t) if !escaped_at(s, s.len() - 1) => t,
        _ => s,
    };
    split_cells(s).iter().map(|c| js_trim(c).to_string()).collect()
}

struct ReadTable {
    head: Vec<String>,
    align: Vec<Align>,
    rows: Vec<Vec<String>>,
    next: usize,
}

/// A GFM table at line `i`, or None - and None for anything that is only nearly one.
fn read_table(lines: &[String], i: usize) -> Option<ReadTable> {
    if !is_md_row(line_at(lines, i)) || !is_md_delim(line_at(lines, i + 1)) {
        return None;
    }
    let head = row_cells(line_at(lines, i));
    let align: Vec<Align> = row_cells(line_at(lines, i + 1)).iter().map(|c| align_of(c)).collect();
    if align.len() != head.len() {
        return None;
    }
    let mut rows = Vec::new();
    let mut j = i + 2;
    while let Some(l) = lines.get(j).filter(|l| is_md_row(l)) {
        let cells = row_cells(l);
        // Ragged: something in a cell is not what this reader thinks it is. Show the run as
        // written rather than draw a table with a column silently shifted.
        if cells.len() != head.len() {
            return None;
        }
        rows.push(cells);
        j += 1;
    }
    if rows.is_empty() {
        return None;
    }
    Some(ReadTable { head, align, rows, next: j })
}

/// `^(\s*)([-*+]|\d+[.)])\s+(.*)$` -> (indent in chars, marker, text).
fn match_list(line: &str) -> Option<(usize, &str, &str)> {
    let rest = js_trim_start(line);
    let indent = line.get(..line.len() - rest.len()).map_or(0, |w| w.chars().count());
    let mlen = if rest.starts_with(['-', '*', '+']) {
        1
    } else {
        let d = rest.bytes().take_while(u8::is_ascii_digit).count();
        if d == 0 || !rest.get(d..).is_some_and(|t| t.starts_with(['.', ')'])) {
            return None;
        }
        d + 1
    };
    Some((indent, rest.get(..mlen)?, ws_then_line(rest.get(mlen..)?)?))
}

/// A run of bullets or a run of numbers, never a mix: a step that goes from bullets to numbers is
/// two lists, and merging them renumbers something the author wrote on purpose.
fn read_list(lines: &[String], i: usize) -> Option<(MdBlock, usize)> {
    let (base, m2, _) = match_list(line_at(lines, i))?;
    let ordered = m2.bytes().any(|b| b.is_ascii_digit());
    let mut items: Vec<ListItem> = Vec::new();
    let mut j = i;
    while let Some(l) = lines.get(j) {
        if let Some((ind, marker, text)) = match_list(l) {
            if marker.bytes().any(|b| b.is_ascii_digit()) == ordered {
                // Math.max(0, Math.round((ind - base) / 2)), halves rounding up
                let diff = ind as i64 - base as i64;
                let depth = usize::try_from((diff + 1).div_euclid(2)).unwrap_or(0);
                items.push(ListItem { depth, marker: marker.to_string(), text: text.to_string() });
                j += 1;
                continue;
            }
        }
        // An indented line under an item is that item's wrapped tail.
        let ws = l.chars().take_while(|c| js_ws(*c)).count();
        if let Some(last) = items.last_mut().filter(|_| !is_blank(l) && ws >= 2) {
            last.text.push(' ');
            last.text.push_str(js_trim(l));
            j += 1;
            continue;
        }
        break;
    }
    if items.is_empty() {
        return None;
    }
    Some((MdBlock::List { ordered, items }, j))
}

/// A step's text as display blocks, covering every line of the input.
pub fn parse_step_markdown(text: &str) -> Vec<MdBlock> {
    let lines: Vec<String> = text.replace("\r\n", "\n").split('\n').map(String::from).collect();
    let mut blocks = Vec::new();
    let mut buf: Vec<String> = Vec::new();
    let flush = |buf: &mut Vec<String>, blocks: &mut Vec<MdBlock>| {
        let end = buf.iter().rposition(|l| !is_blank(l)).map_or(0, |k| k + 1);
        let start = buf.iter().position(|l| !is_blank(l)).unwrap_or(end);
        if start < end {
            blocks.push(MdBlock::Text { text: buf.get(start..end).unwrap_or(&[]).join("\n") });
        }
        buf.clear();
    };
    let mut i = 0;
    while i < lines.len() {
        if let Some(t) = read_table(&lines, i) {
            flush(&mut buf, &mut blocks);
            blocks.push(MdBlock::Table { head: t.head, align: t.align, rows: t.rows });
            i = t.next;
        } else if let Some((block, next)) = read_list(&lines, i) {
            flush(&mut buf, &mut blocks);
            blocks.push(block);
            i = next;
        } else {
            buf.push(line_at(&lines, i).to_string());
            i += 1;
        }
    }
    flush(&mut buf, &mut blocks);
    blocks
}

/// Does `s` contain any inline construct:
/// `` `code` ``, `[text](href)`, `**bold**` or `*italic*` (an opening `*` followed by a
/// non-space, non-`*`, closed before the line ends).
fn has_inline(s: &str) -> bool {
    fn not(stop: &[char]) -> impl Fn(&char) -> bool + '_ {
        move |c| !stop.contains(c)
    }
    for (p, c) in s.char_indices() {
        let rest = s.get(p + c.len_utf8()..).unwrap_or("");
        let hit = match c {
            '`' => {
                let n = rest.chars().take_while(not(&['`', '\n'])).count();
                n > 0 && rest.chars().nth(n) == Some('`')
            }
            '[' => {
                let n = rest.chars().take_while(not(&[']', '\n'])).count();
                let tail: String = rest.chars().skip(n).collect();
                n > 0
                    && tail.strip_prefix("](").is_some_and(|h| {
                        let m = h.chars().take_while(|c| *c != ')' && !js_ws(*c)).count();
                        m > 0 && h.chars().nth(m) == Some(')')
                    })
            }
            '*' => {
                let bold = rest.strip_prefix('*').is_some_and(|b| {
                    let n = b.chars().take_while(not(&['*', '\n'])).count();
                    n > 0 && b.chars().skip(n).take(2).eq("**".chars())
                });
                let mut it = rest.chars();
                let em = it.next().is_some_and(|c1| !js_ws(c1) && c1 != '*')
                    && it.find(|c| *c == '*' || *c == '\n') == Some('*');
                bold || em
            }
            _ => false,
        };
        if hit {
            return true;
        }
    }
    false
}

/// Whether rendering would show anything a pre-wrap block does not. A step that is one plain
/// paragraph is left exactly as the panel drew it before.
pub fn step_markdown_is_rich(blocks: &[MdBlock]) -> bool {
    blocks.iter().any(|b| match b {
        MdBlock::Text { text } => has_inline(text),
        _ => true,
    })
}

/// The only value on this path a browser would ACT on rather than display: http(s) opens, every
/// other shape (`javascript:`, `data:`, a bare relative path) renders as the literal markdown.
pub fn safe_href(raw: &str) -> Option<String> {
    let u = js_trim(raw);
    let scheme = u.get(..4).is_some_and(|h| h.eq_ignore_ascii_case("http"));
    let rest = u.get(4..).unwrap_or("");
    let rest = rest.strip_prefix(['s', 'S']).unwrap_or(rest);
    let ok = scheme && rest.strip_prefix("://").is_some_and(|r| !r.is_empty() && !r.contains(js_ws));
    ok.then(|| u.to_string())
}

// ---------------------------------------------------------------------------------------------
// EDITABLE PARTS: the same source cut into the pieces a person edits with different hands - prose
// in a text box, a table in a grid.
//
// THE SPLIT IS A PARTITION, NOT A PARSE: every line lands in exactly one part, in order, as the
// bytes it arrived as, so `join_step_parts` is the exact inverse of `split_step_parts` and a step
// nobody edited does not come back reformatted. A TABLE IS REWRITTEN ONLY WHEN IT IS TOUCHED, and
// then only the rows that changed. `read_table` is strict, so a nearly-table stays prose.
// ---------------------------------------------------------------------------------------------

/// The file's own spelling of each table line, held beside the grid so a row nobody edited is
/// written back as the bytes it arrived as. None means "render it".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableSrc {
    pub head: Option<String>,
    pub delim: Option<String>,
    pub rows: Vec<Option<String>>,
}

/// A table run of a step: its source `lines`, and the grid they describe.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TablePart {
    pub lines: Vec<String>,
    pub head: Vec<String>,
    pub align: Vec<Align>,
    pub rows: Vec<Vec<String>>,
    pub src: TableSrc,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepPart {
    Prose { lines: Vec<String> },
    Table(TablePart),
}

impl StepPart {
    /// "prose" or "table", as the JS `kind`.
    pub fn kind(&self) -> &'static str {
        match self {
            StepPart::Prose { .. } => "prose",
            StepPart::Table(_) => "table",
        }
    }

    pub fn lines(&self) -> &[String] {
        match self {
            StepPart::Prose { lines } => lines,
            StepPart::Table(t) => &t.lines,
        }
    }
}

/// A step's text as prose and table parts, covering every line once.
pub fn split_step_parts(text: &str) -> Vec<StepPart> {
    let lines: Vec<String> = text.replace("\r\n", "\n").split('\n').map(String::from).collect();
    let mut parts = Vec::new();
    let mut buf: Vec<String> = Vec::new();
    // An empty prose run is not a part: it would draw an empty box between two tables.
    let flush = |buf: &mut Vec<String>, parts: &mut Vec<StepPart>| {
        if !buf.is_empty() {
            parts.push(StepPart::Prose { lines: std::mem::take(buf) });
        }
    };
    let mut i = 0;
    while i < lines.len() {
        if let Some(t) = read_table(&lines, i) {
            flush(&mut buf, &mut parts);
            parts.push(StepPart::Table(TablePart {
                lines: slice_lines(&lines, i, t.next),
                head: t.head,
                align: t.align,
                rows: t.rows,
                src: TableSrc {
                    head: Some(line_at(&lines, i).to_string()),
                    delim: Some(line_at(&lines, i + 1).to_string()),
                    rows: slice_lines(&lines, i + 2, t.next).into_iter().map(Some).collect(),
                },
            }));
            i = t.next;
        } else {
            buf.push(line_at(&lines, i).to_string());
            i += 1;
        }
    }
    flush(&mut buf, &mut parts);
    parts
}

/// The markdown the parts describe; byte-identical to the split's input when nothing changed.
pub fn join_step_parts(parts: &[StepPart]) -> String {
    parts.iter().flat_map(|p| p.lines().iter().map(String::as_str)).collect::<Vec<_>>().join("\n")
}

pub fn step_parts_have_table(parts: &[StepPart]) -> bool {
    parts.iter().any(|p| matches!(p, StepPart::Table(_)))
}

/// A cell as it READS: newlines flattened, trimmed, not escaped - the form `row_cells` gives back,
/// so the form two cells are compared in.
fn cell_text(s: &str) -> String {
    js_trim(&s.replace("\r\n", " ").replace('\n', " ")).to_string()
}

/// A cell as it must be WRITTEN. The backslash is escaped FIRST, and that is not optional: a cell
/// ending in `\` would otherwise write `a\|`, which reads back as an escaped pipe and merges two
/// cells. Then the pipe, which the reader unescapes, so the round trip is lossless.
pub fn cell_source(s: &str) -> String {
    cell_text(s).replace('\\', "\\\\").replace('|', "\\|")
}

fn same_cells(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| cell_text(x) == cell_text(y))
}

fn keep_delim(line: Option<&str>, align: &[Align]) -> String {
    if let Some(l) = line.filter(|l| is_md_delim(l)) {
        let had: Vec<Align> = row_cells(l).iter().map(|c| align_of(c)).collect();
        if had == align {
            return l.to_string();
        }
    }
    let cells: Vec<String> = align.iter().map(|a| format!(" {} ", a.delim())).collect();
    format!("|{}|", cells.join("|"))
}

/// A table part's grid, back as markdown rows. A ROW NOBODY CHANGED KEEPS ITS OWN BYTES: without
/// that, correcting one cell of a seventeen-row table rewrote all nineteen lines, and the diff of
/// a one-word fix was the whole table. Re-rendered rows are not padded to a common width either,
/// or a table whose widest cell is a sentence comes back with lines of trailing spaces.
pub fn render_table_part(part: &TablePart) -> Vec<String> {
    let cols = part.head.len();
    let render = |cells: &[String]| {
        format!("| {} |", cells.iter().map(|c| cell_source(c)).collect::<Vec<_>>().join(" | "))
    };
    let keep = |line: Option<&String>, cells: &[String]| match line {
        Some(l) if same_cells(&row_cells(l), cells) => l.clone(),
        _ => render(cells),
    };
    let mut out = vec![keep(part.src.head.as_ref(), &part.head)];
    out.push(keep_delim(part.src.delim.as_deref(), &part.align));
    for (i, r) in part.rows.iter().enumerate() {
        let mut cells: Vec<String> = r.iter().take(cols).cloned().collect();
        cells.resize(cols, String::new());
        out.push(keep(part.src.rows.get(i).and_then(Option::as_ref), &cells));
    }
    out
}

/// Re-render a table part's source lines from its grid. Every grid mutation ends here, so `lines`
/// can never disagree with the grid.
pub fn sync_table_part(part: &mut TablePart) {
    part.lines = render_table_part(part);
}

/// The held source rows, padded to the grid. A row that moved keeps its bytes.
fn src_rows(part: &mut TablePart) -> &mut Vec<Option<String>> {
    while part.src.rows.len() < part.rows.len() {
        part.src.rows.push(None);
    }
    &mut part.src.rows
}

/// Insert an empty body row at `at` (clamped).
pub fn table_add_row(part: &mut TablePart, at: usize) {
    let i = at.min(part.rows.len());
    src_rows(part).insert(i, None);
    part.rows.insert(i, vec![String::new(); part.head.len()]);
    sync_table_part(part);
}

/// Remove body row `at`. -> false, changing nothing, when it is the last row or out of range: a
/// header with no rows does not parse back as a table, so the grid would turn into pipes.
pub fn table_remove_row(part: &mut TablePart, at: usize) -> bool {
    if part.rows.len() <= 1 || at >= part.rows.len() {
        return false;
    }
    src_rows(part).remove(at);
    part.rows.remove(at);
    sync_table_part(part);
    true
}

/// Insert an empty column at `at` (clamped). A row whose SHAPE changed cannot keep its bytes, so
/// the whole table drops back to being re-rendered.
pub fn table_add_column(part: &mut TablePart, at: usize) {
    let i = at.min(part.head.len());
    part.head.insert(i, String::new());
    part.align.insert(i.min(part.align.len()), Align::Unset);
    for r in &mut part.rows {
        r.insert(i.min(r.len()), String::new());
    }
    part.src = TableSrc { head: None, delim: None, rows: vec![None; part.rows.len()] };
    sync_table_part(part);
}

/// Remove column `at`. -> false, changing nothing, when it is the last column or out of range.
pub fn table_remove_column(part: &mut TablePart, at: usize) -> bool {
    if part.head.len() <= 1 || at >= part.head.len() {
        return false;
    }
    part.head.remove(at);
    if at < part.align.len() {
        part.align.remove(at);
    }
    for r in &mut part.rows {
        if at < r.len() {
            r.remove(at);
        }
    }
    part.src = TableSrc { head: None, delim: None, rows: vec![None; part.rows.len()] };
    sync_table_part(part);
    true
}

/// A new two-by-two table, ready to be typed into; every row of it is rendered.
pub fn new_table_part() -> TablePart {
    let mut part = TablePart {
        lines: Vec::new(),
        head: vec!["Column".to_string(), "Column".to_string()],
        align: vec![Align::Unset, Align::Unset],
        rows: vec![vec![String::new(), String::new()]],
        src: TableSrc { head: None, delim: None, rows: vec![None] },
    };
    sync_table_part(&mut part);
    part
}

/// The grid a dialog works on without touching the one on the page, so Cancel is free.
pub fn copy_table_part(part: &TablePart) -> TablePart {
    part.clone()
}

/// Append a new table after the last prose part, with the blank line that makes it a block of its
/// own. -> the new part, or None when there is no prose for it to follow: a step whose FIRST line
/// is a table row would be written as `4. | Work |`, neither a step nor a table.
pub fn append_table_part(parts: &mut Vec<StepPart>) -> Option<&mut TablePart> {
    let Some(StepPart::Prose { lines }) = parts.last_mut() else {
        return None;
    };
    if is_blank(&lines.join("\n")) {
        return None;
    }
    if lines.last().is_some_and(|l| !l.is_empty()) {
        lines.push(String::new());
    }
    parts.push(StepPart::Table(new_table_part()));
    match parts.last_mut() {
        Some(StepPart::Table(t)) => Some(t),
        _ => None,
    }
}
