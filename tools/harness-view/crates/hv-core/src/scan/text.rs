//! Text helpers the collectors share: the frontmatter reader (a YAML subset), the declaration
//! and slug tokenisers. Pure functions of the text, so their results can be cached per file.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Minimal line-based YAML-subset frontmatter parser: `key: value` pairs and
/// block lists. Good enough for the harness's own agent/rule files; anything
/// it cannot read is simply absent from the node meta.
pub(crate) fn frontmatter(text: &str) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    // A file saved by a Windows editor can start with a UTF-8 BOM, and then the
    // first line is "\u{feff}---": every key in it used to vanish.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    match lines.next() {
        Some(l) if l.trim() == "---" => {}
        _ => return out,
    }
    let mut cur_key: Option<String> = None;
    let mut cur_list: Vec<String> = Vec::new();
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        let trimmed = line.trim_start();
        if let Some(item) = trimmed.strip_prefix("- ") {
            if cur_key.is_some() {
                cur_list.push(item.trim().to_string());
                continue;
            }
        }
        if let Some(k) = cur_key.take() {
            if !cur_list.is_empty() {
                out.insert(
                    k,
                    Value::Array(cur_list.drain(..).map(Value::String).collect()),
                );
            }
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        if let Some(idx) = line.find(':') {
            let key = line[..idx].trim().to_string();
            let val = line[idx + 1..].trim().to_string();
            if key.is_empty() {
                continue;
            }
            if val.is_empty() {
                cur_key = Some(key);
            } else {
                out.insert(key, Value::String(val));
            }
        }
    }
    if let Some(k) = cur_key.take() {
        if !cur_list.is_empty() {
            out.insert(k, Value::Array(cur_list.into_iter().map(Value::String).collect()));
        }
    }
    out
}

/// Frontmatter `description:`, trimmed and capped. The sidebar shows it, so a
/// runaway value must not push the rest of the panel off screen; the full text
/// is one Preview click away.
pub(crate) fn description(fm: &BTreeMap<String, Value>) -> Option<String> {
    let raw = match fm.get("description") {
        Some(Value::String(s)) => unquote(s),
        _ => return None,
    };
    let d = raw.trim().to_string();
    if d.is_empty() {
        return None;
    }
    Some(if d.chars().count() > 300 {
        d.chars().take(300).collect::<String>() + "..."
    } else {
        d
    })
}

/// Drop a trailing YAML comment from a scalar: `Done # Active | Blocked` -> `Done`.
/// A `#` only opens a comment when whitespace precedes it, so `P0#1` survives.
/// Real task files keep the template's enum comment on the line, and without
/// this the status reads as "Done # Active | Blocked | Pending | Done".
pub(crate) fn strip_comment(s: &str) -> String {
    if s.starts_with('"') || s.starts_with('\'') {
        return s.to_string();
    }
    let b = s.as_bytes();
    for i in 0..b.len() {
        if b[i] == b'#' && (i == 0 || b[i - 1].is_ascii_whitespace()) {
            return s[..i].trim_end().to_string();
        }
    }
    s.to_string()
}

/// Strip one layer of surrounding single or double quotes.
pub(crate) fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

/// "Read, Write, Bash(git commit:*)" or a YAML list -> list of strings.
pub(crate) fn as_list(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str())
            .map(unquote)
            .collect(),
        Value::String(s) => {
            let inner = s.trim().trim_start_matches('[').trim_end_matches(']');
            split_top(inner)
                .into_iter()
                .map(|p| unquote(&p))
                .filter(|p| !p.is_empty())
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Split on commas that sit outside parentheses, brackets and quotes, so
/// `Agent(researcher, writer), Read` is two tools and not three fragments.
pub(crate) fn split_top(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for c in s.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            cur.push(c);
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth <= 0 => {
                out.push(std::mem::take(&mut cur).trim().to_string());
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// The frontmatter as a tree: nested maps and lists by indentation, which the
/// flat reader above cannot see. Claude Code's subagent format nests three
/// fields - `hooks:`, `mcpServers:` and `experimental:` - and a seat's own hook
/// registrations live in the first of them. Scalars stay strings; a `[a, b]`
/// flow list becomes an array. Anything it cannot read is left out.
pub fn frontmatter_tree(text: &str) -> Map<String, Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut it = text.lines();
    if it.next().map(|l| l.trim()) != Some("---") {
        return Map::new();
    }
    let mut lines: Vec<(usize, String)> = Vec::new();
    for l in it {
        if l.trim() == "---" {
            break;
        }
        let t = l.trim_end();
        let body = t.trim_start();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        lines.push((t.len() - body.len(), body.to_string()));
    }
    let mut i = 0;
    match yaml_block(&lines, &mut i, 0) {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn yaml_scalar(s: &str) -> Value {
    let t = strip_comment(s.trim());
    if t.starts_with('[') && t.ends_with(']') {
        return Value::Array(
            split_top(&t[1..t.len() - 1])
                .into_iter()
                .map(|x| unquote(&x))
                .filter(|x| !x.is_empty())
                .map(Value::String)
                .collect(),
        );
    }
    let single = t.starts_with('\'');
    let u = unquote(&t);
    Value::String(if single { u.replace("''", "'") } else { u })
}

/// `key: rest` when the line opens a mapping entry. A quoted or flow scalar,
/// or a colon not followed by a space (`Bash(git commit:*)`), is not one.
fn yaml_kv(s: &str) -> Option<(String, String)> {
    if s.starts_with(['"', '\'', '[', '{']) {
        return None;
    }
    let idx = s.find(": ").or(if s.ends_with(':') { Some(s.len() - 1) } else { None })?;
    let key = s[..idx].trim();
    if key.is_empty() || key.contains(' ') {
        return None;
    }
    Some((unquote(key), s[idx + 1..].trim().to_string()))
}

fn is_item(body: &str) -> bool {
    body == "-" || body.starts_with("- ")
}

fn yaml_block(lines: &[(usize, String)], i: &mut usize, indent: usize) -> Value {
    let Some((ind0, first)) = lines.get(*i) else {
        return Value::Null;
    };
    let indent = (*ind0).max(indent);
    if is_item(first) {
        let mut arr = Vec::new();
        while let Some((ind, body)) = lines.get(*i) {
            if *ind != indent || !is_item(body) {
                break;
            }
            let rest = body[1..].trim_start().to_string();
            let col = indent + body.len() - rest.len();
            *i += 1;
            if rest.is_empty() {
                match lines.get(*i) {
                    Some((n, _)) if *n > indent => {
                        let n = *n;
                        arr.push(yaml_block(lines, i, n));
                    }
                    _ => arr.push(Value::Null),
                }
            } else if let Some((k, v)) = yaml_kv(&rest) {
                // `- key: value` opens a map whose later keys sit at `col`
                let mut m = Map::new();
                let first_val = yaml_value(lines, i, col, &v);
                m.insert(k, first_val);
                if lines.get(*i).map(|l| l.0) == Some(col) {
                    if let Value::Object(more) = yaml_block(lines, i, col) {
                        m.extend(more);
                    }
                }
                arr.push(Value::Object(m));
            } else {
                arr.push(yaml_scalar(&rest));
            }
        }
        return Value::Array(arr);
    }
    let mut m = Map::new();
    while let Some((ind, body)) = lines.get(*i) {
        if *ind != indent || is_item(body) {
            break;
        }
        *i += 1;
        if let Some((k, v)) = yaml_kv(body) {
            let val = yaml_value(lines, i, indent, &v);
            m.insert(k, val);
        }
    }
    Value::Object(m)
}

/// The value after `key:` - inline, a block scalar, or a nested block.
fn yaml_value(lines: &[(usize, String)], i: &mut usize, indent: usize, inline: &str) -> Value {
    if matches!(inline, "|" | ">" | "|-" | ">-" | "|+" | ">+") {
        let mut parts = Vec::new();
        while let Some((ind, body)) = lines.get(*i) {
            if *ind <= indent {
                break;
            }
            parts.push(body.clone());
            *i += 1;
        }
        let sep = if inline.starts_with('|') { "\n" } else { " " };
        return Value::String(parts.join(sep));
    }
    if !inline.is_empty() {
        return yaml_scalar(inline);
    }
    match lines.get(*i) {
        Some((n, _)) if *n > indent => {
            let n = *n;
            yaml_block(lines, i, n)
        }
        // YAML lets a list sit at its key's own indent
        Some((n, b)) if *n == indent && is_item(b) => yaml_block(lines, i, indent),
        _ => Value::Null,
    }
}

/// True when a line declares skills for a seat, e.g. "Skills to load when
/// relevant: webapp-testing." /skill-wire records a wire as an entry under the
/// seat's "Skills available" section, so a declaration line is the only
/// trustworthy signal. Matching a bare skill name anywhere in an agent file
/// invents wiring: five of ost's agents contain the word "performance" while the
/// skill of that name is wired to no seat.
///
/// The line is split at its first `:` BEFORE anything is case-folded, and every
/// index used afterwards comes from the string it slices. Lower-casing changes
/// the UTF-8 length of some characters (`Ⱥ` grows from 2 bytes to 3, `ẞ` shrinks
/// from 3 to 2), so an index found in the original and applied to the folded
/// copy used to land inside a character and panic on repository text.
pub fn skill_decl_value(line: &str) -> Option<&str> {
    let (label, value) = line.split_once(':')?;
    let lower = label.to_lowercase();
    let kw = lower.find("skill")?;
    let between = &lower[kw..];
    let marks = ["available", "to load", "in use", "when relevant"];
    if !marks.iter().any(|m| between.contains(m)) {
        return None;
    }
    Some(value)
}

/// Slug-shaped tokens, trailing punctuation dropped: " webapp-testing." yields
/// "webapp-testing", not "webapp-testing.".
pub fn slug_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.into_iter()
        .map(|t| t.trim_matches(|c: char| !c.is_ascii_alphanumeric()).to_string())
        .filter(|t| !t.is_empty())
        .collect()
}
