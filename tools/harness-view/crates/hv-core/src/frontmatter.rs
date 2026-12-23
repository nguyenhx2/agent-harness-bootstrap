//! The head of a Markdown file, read for showing it (ADR 0017): each key with its value as a text,
//! a list or a nested block.
//!
//! This is no YAML parser, and nothing is decided from it. What it does not know it gives back as it
//! is written, so no line of the head is lost.

use crate::code::{Code, Lang};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    /// Drawn as chips.
    List(Vec<String>),
    /// A map or a list of maps, as YAML.
    Block(Arc<Code>),
    /// A comment on a line of its own.
    Note(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// "" for a line that has none.
    pub key: String,
    pub value: Value,
    /// A comment after the value.
    pub note: String,
}

/// The fields of `head`, the text between the two `---`, in order.
pub fn fields(head: &str) -> Vec<Field> {
    let lines: Vec<&str> = head.lines().map(str::trim_end).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if line.trim().is_empty() {
            continue;
        }
        let plain = |value| Field { key: String::new(), value, note: String::new() };
        if line.starts_with('#') {
            out.push(plain(Value::Note(line.trim_start_matches('#').trim().to_string())));
            continue;
        }
        let Some((key, rest)) = split_key(line).filter(|_| !line.starts_with([' ', '\t', '-'])) else {
            out.push(plain(Value::Text(line.trim().to_string())));
            continue;
        };
        // What belongs to the key: indented lines, and a list at the same depth.
        let from = i;
        while i < lines.len() && (lines[i].is_empty() || lines[i].starts_with([' ', '\t']) || lines[i] == "-" || lines[i].starts_with("- ")) {
            i += 1;
        }
        let mut body = &lines[from..i];
        while body.last().is_some_and(|l| l.is_empty()) {
            body = &body[..body.len() - 1];
        }
        let (rest, note) = split_comment(rest);
        out.push(Field { key: unquote(key), value: value(rest, body), note: note.to_string() });
    }
    out
}

fn value(rest: &str, body: &[&str]) -> Value {
    let block = || {
        let depth = body.iter().filter(|l| !l.is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
        let mut text: Vec<&str> = body.iter().map(|l| l.get(depth..).unwrap_or("")).collect();
        if !rest.is_empty() {
            text.insert(0, rest);
        }
        Value::Block(Arc::new(Code::new(Lang::Yaml, text.join("\n"))))
    };
    if rest.is_empty() {
        if body.is_empty() {
            return Value::Text(String::new());
        }
        let items: Option<Vec<String>> = body.iter().map(|l| l.trim_start().strip_prefix("- ").and_then(item)).collect();
        return items.map_or_else(block, Value::List);
    }
    // A block of text, kept (`|`) or folded (`>`).
    if rest.starts_with(['|', '>']) && rest[1..].bytes().all(|c| b"+-0123456789".contains(&c)) {
        let depth = body.iter().filter(|l| !l.is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
        let text: Vec<&str> = body.iter().map(|l| l.get(depth..).unwrap_or("")).collect();
        return Value::Text(if rest.starts_with('|') { text.join("\n") } else { fold(&text) });
    }
    if rest.starts_with(['[', '{']) {
        let whole = std::iter::once(rest).chain(body.iter().map(|l| l.trim())).collect::<Vec<_>>().join(" ");
        return match flow(whole.trim()) {
            Some(items) => Value::List(items),
            None if body.is_empty() => Value::Text(rest.to_string()),
            None => block(),
        };
    }
    if body.iter().any(|l| split_key(l.trim()).is_some() || l.trim_start().starts_with(['#', '-'])) {
        return block();
    }
    // A value that goes on over several lines.
    let mut all = vec![rest];
    all.extend(body.iter().map(|l| l.trim()));
    Value::Text(unquote(&fold(&all)))
}

/// Lines as one text: an empty line is a line break, any other end of a line a space.
fn fold(lines: &[&str]) -> String {
    let mut out = String::new();
    for l in lines {
        if l.is_empty() {
            out.push('\n');
        } else {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push(' ');
            }
            out.push_str(l);
        }
    }
    out
}

/// An entry of a list, when it is a plain value.
fn item(text: &str) -> Option<String> {
    let (v, note) = split_comment(text.trim());
    let plain = !v.is_empty() && note.is_empty() && split_key(v).is_none() && !v.starts_with(['[', '{', '|', '>', '&', '*', '!']) && !v.starts_with("- ");
    plain.then(|| unquote(v))
}

/// The entries of `[a, "b, c"]`; `None` when it is not a list of plain values.
fn flow(text: &str) -> Option<Vec<String>> {
    let inner = text.strip_prefix('[')?.strip_suffix(']')?;
    let mut out = Vec::new();
    let (mut from, mut quote) = (0, None);
    for (i, c) in inner.char_indices() {
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => {}
            // `don't` holds a sign, not a quote.
            (None, '"' | '\'') if inner[from..i].trim().is_empty() => quote = Some(c),
            (None, '[' | ']' | '{' | '}' | '#') => return None,
            (None, ',') => {
                out.push(item(&inner[from..i])?);
                from = i + 1;
            }
            _ => {}
        }
    }
    if !inner[from..].trim().is_empty() {
        out.push(item(&inner[from..])?);
    }
    quote.is_none().then_some(out)
}

/// `key: value` or `key:`, outside quotes.
fn split_key(line: &str) -> Option<(&str, &str)> {
    let mut quote = None;
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if i == 0 => quote = Some(c),
            (None, ':') if line[i + 1..].is_empty() || line[i + 1..].starts_with([' ', '\t']) => return Some((line[..i].trim(), line[i + 1..].trim())),
            _ => {}
        }
    }
    None
}

/// A value and the comment behind it.
fn split_comment(v: &str) -> (&str, &str) {
    let mut quote = None;
    let mut before = ' ';
    for (i, c) in v.char_indices() {
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if i == 0 || matches!(before, '[' | ',' | ' ') => quote = Some(c),
            (None, '#') if before == ' ' => return (v[..i].trim_end(), v[i + 1..].trim()),
            _ => {}
        }
        before = c;
    }
    (v, "")
}

fn unquote(v: &str) -> String {
    if let Some(s) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(s.len());
        let mut it = s.chars();
        while let Some(c) = it.next() {
            match (c, it.as_str().chars().next()) {
                ('\\', Some(n @ ('"' | '\\' | '/'))) => (out.push(n), it.next()).1,
                ('\\', Some('n')) => (out.push('\n'), it.next()).1,
                _ => {
                    out.push(c);
                    None
                }
            };
        }
        return out;
    }
    match v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        Some(s) => s.replace("''", "'"),
        None => v.to_string(),
    }
}

/// The fields as names and one-line texts, for a list of facts.
pub fn pairs(fields: &[Field]) -> Vec<(String, String)> {
    let text = |v: &Value| match v {
        Value::Text(t) => t.clone(),
        Value::List(l) => l.join(", "),
        Value::Block(c) => c.text().lines().map(str::trim).collect::<Vec<_>>().join(" "),
        Value::Note(_) => String::new(),
    };
    fields.iter().filter(|f| !matches!(f.value, Value::Note(_))).map(|f| (f.key.clone(), text(&f.value))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "name: app-dev\ndescription: \"Writes: \\\"code\\\"\" # who\ntools: [Read, \"Bash(git push, x)\", 'it''s']\npaths:\n  - src/**\n  - docs\nempty:\n# a remark\nhooks:\n  PreToolUse:\n    - matcher: Edit # why\ntext: |\n  one\n  two\nlong: goes on\n  here\nnested: [a, [b]]\nstray\nitems:\n- a\n- b: c\ndon't: x\n";

    #[test]
    fn values_come_as_what_they_are() {
        let f = fields(HEAD);
        let get = |k: &str| f.iter().find(|f| f.key == k).unwrap_or_else(|| panic!("no {k}: {f:?}"));
        let text = |t: &str| Value::Text(t.into());
        let list = |l: &[&str]| Value::List(l.iter().map(|s| s.to_string()).collect());
        assert_eq!(get("name").value, text("app-dev"));
        assert_eq!((&get("description").value, get("description").note.as_str()), (&text("Writes: \"code\""), "who"));
        assert_eq!(get("tools").value, list(&["Read", "Bash(git push, x)", "it's"]));
        assert_eq!(get("paths").value, list(&["src/**", "docs"]));
        assert_eq!(get("empty").value, text(""));
        assert_eq!(get("text").value, text("one\ntwo"));
        assert_eq!(get("long").value, text("goes on here"));
        assert_eq!(get("nested").value, text("[a, [b]]"));
        assert_eq!(get("don't").value, text("x"));
        assert_eq!(get("").value, Value::Note("a remark".into()));
        let Value::Block(c) = &get("hooks").value else { panic!() };
        assert_eq!(c.text(), "PreToolUse:\n  - matcher: Edit # why");
        assert_eq!(pairs(&f)[2], ("tools".into(), "Read, Bash(git push, x), it's".into()));
    }

    /// Every word of the head is in what is shown.
    #[test]
    fn nothing_of_the_head_is_lost() {
        let more = ["a: [x, # c\n  y]\nb: >-\n  f\n\n  g\nc: &id v\nd:\n  # only\n  - z\n", "- top\n- list\n", "  indented: 1\n", ": x\n\u{e9}: \"open\n", "k: 'a' # b # c\n", "漢字: [一, 二]\n"];
        for head in [HEAD].iter().chain(&more) {
            let mut shown = String::new();
            for f in fields(head) {
                shown += &f.key;
                shown += &f.note;
                match f.value {
                    Value::Text(t) | Value::Note(t) => shown += &t,
                    Value::List(l) => shown += &l.concat(),
                    Value::Block(c) => shown += c.text(),
                }
                shown.push(' ');
            }
            for w in head.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
                assert!(shown.contains(w), "{w} of {head:?} is not in {shown:?}");
            }
        }
    }
}
