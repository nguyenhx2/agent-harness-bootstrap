//! The app's own links (ADR 0018): where a chip or an id in a text leads. They are written as
//! `hv:<kind>/<value>` and only ever added here, after `markdown` read a file: a link of a repository
//! to such an address has lost its target by then, so no file can write one.

use crate::markdown::{Block, Inline};
use crate::preview;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Go {
    /// A task of the plan by its key.
    Task(String),
    /// A phase of the plan by its key.
    Phase(String),
    /// A node of the harness.
    Node(String),
    /// A requirement or a decision by its id.
    Id(String),
    /// A file of the folder.
    File(String),
}

impl Go {
    pub fn href(&self) -> String {
        let (kind, value) = match self {
            Go::Task(v) => ("task", v),
            Go::Phase(v) => ("phase", v),
            Go::Node(v) => ("node", v),
            Go::Id(v) => ("id", v),
            Go::File(v) => ("file", v),
        };
        let mut out = format!("hv:{kind}/");
        for b in value.bytes() {
            if b.is_ascii_alphanumeric() || b == b'.' {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }

    pub fn parse(href: &str) -> Option<Go> {
        let (kind, value) = href.strip_prefix("hv:")?.split_once('/')?;
        let mut bytes = Vec::with_capacity(value.len());
        let mut it = value.bytes();
        while let Some(b) = it.next() {
            bytes.push(if b != b'%' { b } else { (char::from(it.next()?).to_digit(16)? * 16 + char::from(it.next()?).to_digit(16)?) as u8 });
        }
        let value = String::from_utf8(bytes).ok()?;
        Some(match kind {
            "task" => Go::Task(value),
            "phase" => Go::Phase(value),
            "node" => Go::Node(value),
            "id" => Go::Id(value),
            "file" => Go::File(value),
            _ => return None,
        })
    }
}

/// `i` with every word that `find` knows as a link. Code and links that are there stay as they are.
pub fn linked(i: &Inline, find: &dyn Fn(&str) -> Option<Go>) -> Inline {
    let c: Vec<char> = i.md.chars().collect();
    let (mut out, mut run) = (String::with_capacity(i.md.len() + 32), Vec::<(char, &[char])>::new());
    let mut at = 0;
    while at < c.len() {
        match c[at] {
            '\\' if at + 1 < c.len() => {
                run.push((c[at + 1], &c[at..at + 2]));
                at += 2;
            }
            // A bare bracket opens a link (`markdown` escapes those of the text): as it is, to its end.
            '[' => {
                flush(&mut out, &mut run, find);
                let mut end = at + 1;
                while end < c.len() && !(c[end] == ']' && c.get(end + 1) == Some(&'(')) {
                    end += if c[end] == '\\' { 2 } else { 1 };
                }
                while end < c.len() && c[end] != ')' {
                    end += 1;
                }
                let end = (end + 1).min(c.len());
                out.extend(&c[at..end]);
                at = end;
            }
            '`' => {
                flush(&mut out, &mut run, find);
                let fence = c[at..].iter().take_while(|x| **x == '`').count();
                let mut end = at + fence;
                while end < c.len() {
                    let n = c[end..].iter().take_while(|x| **x == '`').count();
                    end += n.max(1);
                    if n == fence {
                        break;
                    }
                }
                out.extend(&c[at..end.min(c.len())]);
                at = end.min(c.len());
            }
            x if x.is_ascii_punctuation() => {
                flush(&mut out, &mut run, find);
                out.push(x);
                at += 1;
            }
            x => {
                run.push((x, &c[at..at + 1]));
                at += 1;
            }
        }
    }
    flush(&mut out, &mut run, find);
    Inline { md: out, plain: i.plain.clone() }
}

fn flush(out: &mut String, run: &mut Vec<(char, &[char])>, find: &dyn Fn(&str) -> Option<Go>) {
    let part = |x: char| x.is_alphanumeric() || matches!(x, '-' | '_' | '.');
    let mut at = 0;
    while at < run.len() {
        let len = run[at..].iter().take_while(|x| part(x.0)).count();
        if len == 0 {
            out.extend(run[at].1);
            at += 1;
            continue;
        }
        let word = &run[at..at + len];
        // The full stop of a sentence is not of the word.
        let own = len - word.iter().rev().take_while(|x| x.0 == '.').count();
        let text: String = word[..own].iter().map(|x| x.0).collect();
        let write = |out: &mut String, w: &[(char, &[char])]| w.iter().for_each(|x| out.extend(x.1));
        match find(&text).filter(|_| own > 0) {
            Some(go) => {
                out.push('[');
                write(out, &word[..own]);
                out.push_str(&format!("]({})", go.href()));
                write(out, &word[own..]);
            }
            None => write(out, word),
        }
        at += len;
    }
    run.clear();
}

/// Every text of `blocks` through `f`, but code.
pub fn each(blocks: &mut [Block], f: &dyn Fn(&Inline) -> Inline) {
    for b in blocks {
        match b {
            Block::Heading { text, .. } | Block::ListItem { text, .. } | Block::TaskItem { text, .. } | Block::Quote { text, .. } | Block::Paragraph(text) => *text = f(text),
            Block::Table { header, rows, .. } => header.iter_mut().chain(rows.iter_mut().flatten()).for_each(|c| *c = f(c)),
            Block::Code { .. } | Block::Html(_) | Block::Comment(_) | Block::Rule => {}
        }
    }
}

/// `FR-06`, `ADR-012`: capitals, a hyphen, a number.
pub fn is_id(word: &str) -> bool {
    word.split_once('-').is_some_and(|(a, n)| a.len() >= 2 && a.chars().all(|c| c.is_ascii_uppercase()) && !n.is_empty() && n.len() <= 6 && n.chars().all(|c| c.is_ascii_digit()))
}

/// The ids in `text`, in order.
pub fn ids(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).filter(|w| is_id(w)).collect()
}

/// Every id from `a` to `b`: `FR-01` to `FR-10`. At most 100.
pub fn range(a: &str, b: &str) -> Option<Vec<String>> {
    let ((x, from), (y, to)) = (a.split_once('-')?, b.split_once('-')?);
    let (first, last): (u32, u32) = (from.parse().ok()?, to.parse().ok()?);
    (x == y && first <= last && last - first < 100).then(|| (first..=last).map(|n| format!("{x}-{n:0w$}", w = from.len())).collect())
}

/// The part of `blocks` under the first heading that holds `id`; empty when there is none.
pub fn section(blocks: &[Block], id: &str) -> Vec<Block> {
    let level = |b: &Block| if let Block::Heading { level, text } = b { Some((*level, ids(&text.plain).contains(&id))) } else { None };
    let Some(from) = blocks.iter().position(|b| level(b).is_some_and(|l| l.1)) else { return Vec::new() };
    let top = level(&blocks[from]).map_or(1, |l| l.0);
    let len = blocks[from + 1..].iter().position(|b| level(b).is_some_and(|l| l.0 <= top)).unwrap_or(blocks.len() - from - 1);
    blocks[from..=from + len].to_vec()
}

/// The most documents looked through for ids.
const DOCUMENTS: usize = 2000;

/// Where each id has its heading: the first file that has one, the specs before the other documents.
/// Task files are left out, their titles name the requirement and do not state it.
pub fn homes(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut files = Vec::new();
    walk(&root.join("docs/specs"), "docs/specs", &mut files);
    walk(&root.join("docs"), "docs", &mut files);
    for rel in files {
        let Ok(path) = preview::resolve(root, &rel) else { continue };
        if std::fs::metadata(&path).map_or(true, |m| m.len() > preview::CAP) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let mut code = false;
        for line in text.lines() {
            code ^= line.trim_start().starts_with("```");
            if !code && line.starts_with('#') {
                for id in ids(line.trim_start_matches('#')) {
                    out.entry(id.to_string()).or_insert_with(|| rel.clone());
                }
            }
        }
    }
    out
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    let mut list: Vec<_> = list.flatten().filter_map(|e| Some((e.file_name().into_string().ok()?, e.file_type().ok()?))).collect();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, kind) in list {
        let rel = format!("{rel}/{name}");
        if out.len() >= DOCUMENTS || rel == "docs/tasks" || rel == "docs/templates" {
            continue;
        }
        // A link is neither here, so a walk stays in the folder and ends.
        if kind.is_dir() {
            walk(&dir.join(&name), &rel, out);
        } else if kind.is_file() && name.to_lowercase().ends_with(".md") && !out.contains(&rel) {
            out.push(rel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse_at;

    fn find(w: &str) -> Option<Go> {
        w.starts_with("TASK-").then(|| Go::Task(w.into()))
    }

    #[test]
    fn an_address_comes_back_as_it_went() {
        for v in ["TASK-01", "agent:x y", "docs/a (b).md", "\u{30bf}\u{30b9}\u{30af}#2", "%"] {
            for go in [Go::Task(v.into()), Go::Phase(v.into()), Go::Node(v.into()), Go::Id(v.into()), Go::File(v.into())] {
                assert_eq!(Go::parse(&go.href()), Some(go));
            }
        }
        for bad in ["hv:task", "hv:run/x", "https://x", "hv:task/%", "hv:task/%zz", "hv:task/%\u{e9}"] {
            assert_eq!(Go::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn ids_become_links_and_code_links_and_the_words_stay() {
        let md = |s: &str| {
            let mut b = parse_at("docs/x.md", s);
            each(&mut b, &|i| linked(i, &find));
            if let Some(Block::Paragraph(t)) = b.first() { t.md.clone() } else { panic!("{b:?}") }
        };
        assert_eq!(md("see TASK-7."), r"see [TASK\-7](hv:task/TASK%2D7)\.");
        assert_eq!(md("**TASK-7** (TASK-8)"), r"**[TASK\-7](hv:task/TASK%2D7)** \([TASK\-8](hv:task/TASK%2D8)\)");
        for same in ["`TASK-7`", "[TASK-7](https://example.com/a)", "no id", "[a \\] TASK-7](b.md) x"] {
            let b = parse_at("docs/x.md", same);
            let Some(Block::Paragraph(t)) = b.first() else { panic!() };
            assert_eq!(md(same), t.md);
        }
        // The renderer takes what is written: a file cannot write such a link itself.
        assert!(!md("[x](hv:task/TASK%2D7) y").contains("hv:"));
    }

    #[test]
    fn a_section_ends_at_the_next_heading_of_its_level() {
        let b = parse_at("a.md", "# All\n## FR-01: a\none\n### more\ntwo\n## FR-02\nthree");
        assert_eq!(section(&b, "FR-01").len(), 4);
        assert_eq!(section(&b, "FR-02").len(), 2);
        assert!(section(&b, "FR-0").is_empty());
        assert_eq!(ids("## [FR-06](x): and ADR-1, not A-1, FR-, pre-1"), ["FR-06", "ADR-1"]);
    }
}
