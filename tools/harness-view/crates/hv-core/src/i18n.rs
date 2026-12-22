// Adapted from ccsk (MIT), src/i18n.rs.
//! Display language (ADR 0003). The window's own text is translated by Slint (`@tr`, the
//! catalogue bundled at build time); text built in Rust uses `tr`, `trf` and `n_` here, with the
//! same catalogue: `tools/harness-view/i18n/ja/LC_MESSAGES/harness-view-app.po`. English is the
//! source language, so the msgid is the English text. The log and CLI output stay English.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Languages the app speaks: code (folder under `i18n/`) and name in that language.
pub const LANGUAGES: &[(&str, &str)] = &[("en", "English"), ("ja", "\u{65e5}\u{672c}\u{8a9e}")];

const CATALOGS: &[(&str, &str)] =
    &[("ja", include_str!("../../../i18n/ja/LC_MESSAGES/harness-view-app.po"))];

static CURRENT: RwLock<&'static str> = RwLock::new("en");
static PARSED: [OnceLock<HashMap<String, String>>; CATALOGS.len()] =
    [const { OnceLock::new() }; CATALOGS.len()];

/// The parsed catalogue of `lang`, or `None` for English and unknown codes.
fn catalog(lang: &str) -> Option<&'static HashMap<String, String>> {
    let k = CATALOGS.iter().position(|(l, _)| *l == lang)?;
    let (_, text) = CATALOGS.get(k)?;
    Some(PARSED.get(k)?.get_or_init(|| parse_po(text)))
}

/// Marks a string for translation without translating it. Pass the result to `tr` where it is
/// shown.
pub const fn n_(s: &'static str) -> &'static str {
    s
}

/// The font for the window's text in `lang`, or "" for the system default. Japanese gets a
/// Japanese font on Windows, so kanji take Japanese shapes whatever the system locale; every
/// other case keeps the default.
pub fn ui_font(lang: &str) -> &'static str {
    match lang {
        "ja" if cfg!(windows) => "Yu Gothic UI",
        _ => "",
    }
}

/// The language in use: a code from `LANGUAGES`.
pub fn current() -> &'static str {
    match CURRENT.read() {
        Ok(g) => *g,
        Err(p) => *p.into_inner(),
    }
}

/// Use `code` ("system" or empty: the system's language). Returns the code in use.
pub fn set_language(code: &str) -> &'static str {
    let want = if code.is_empty() || code == "system" { system_language() } else { code.to_string() };
    let found = LANGUAGES.iter().map(|(c, _)| *c).find(|c| *c == want).unwrap_or("en");
    match CURRENT.write() {
        Ok(mut g) => *g = found,
        Err(p) => *p.into_inner() = found,
    }
    found
}

/// `msgid` in the current language (itself when there is no translation).
pub fn tr(msgid: &str) -> String {
    catalog(current())
        .and_then(|m| m.get(msgid))
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| msgid.to_string())
}

/// `tr`, then the placeholders filled: `{}` takes the next argument in order, `{0}`, `{1}` take
/// that argument, so a translation can reorder them. A placeholder with no argument stays as
/// written. The arguments are inserted as text, never interpreted.
pub fn trf(msgid: &str, args: &[&dyn std::fmt::Display]) -> String {
    fill(&tr(msgid), args)
}

fn fill(t: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(t.len() + 16);
    let mut next = 0usize;
    let mut rest = t;
    while let Some(k) = rest.find('{') {
        out.push_str(rest.get(..k).unwrap_or_default());
        let after = rest.get(k + 1..).unwrap_or_default();
        let close = after.find('}');
        let index = match close {
            Some(0) => {
                next += 1;
                Some(next - 1)
            }
            Some(c) => after.get(..c).and_then(|d| d.parse::<usize>().ok()),
            None => None,
        };
        match (index, close) {
            (Some(i), Some(c)) => {
                match args.get(i) {
                    Some(a) => out.push_str(&a.to_string()),
                    None => out.push_str(rest.get(k..k + c + 2).unwrap_or_default()),
                }
                rest = after.get(c + 1..).unwrap_or_default();
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The system's display language as one of `LANGUAGES` ("en" when it is none of them).
pub fn system_language() -> String {
    map_locale(&system_locale())
}

fn map_locale(loc: &str) -> String {
    let l = loc.replace('_', "-").to_lowercase();
    let code = l.split(['-', '.']).next().unwrap_or("en");
    LANGUAGES.iter().map(|(c, _)| *c).find(|c| *c == code).unwrap_or("en").to_string()
}

#[cfg(windows)]
fn system_locale() -> String {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH wide; the call writes at most that.
    let n = unsafe {
        LCIDToLocaleName(GetUserDefaultUILanguage() as u32, buf.as_mut_ptr(), buf.len() as i32, 0)
    };
    match buf.get(..(n.max(1) as usize - 1)) {
        Some(s) if n > 1 => String::from_utf16_lossy(s),
        _ => "en".into(),
    }
}

#[cfg(not(windows))]
fn system_locale() -> String {
    for v in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(s) = std::env::var(v) {
            if !s.is_empty() && s != "C" && s != "POSIX" {
                return s;
            }
        }
    }
    "en".into()
}

/// msgid -> msgstr of a .po file (singular entries; fuzzy and empty ones are left out). Each
/// translation gets the Japanese phrase pass (`view::cjk::join`), the same one `hv-app`'s build
/// script applies to the catalogue it bundles, so text from `tr` and from `@tr` wraps alike.
fn parse_po(po: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let (mut id, mut text) = (String::new(), String::new());
    // 0 none, 1 msgid, 2 msgstr, 3 something else (context, plural)
    let mut part = 0;
    let mut fuzzy = false;
    let mut flush = |id: &mut String, text: &mut String, fuzzy: &mut bool| {
        if !id.is_empty() && !text.is_empty() && !*fuzzy {
            map.insert(std::mem::take(id), crate::view::cjk::join(text));
        }
        id.clear();
        text.clear();
        *fuzzy = false;
    };
    for line in po.lines() {
        let line = line.trim();
        if line.is_empty() {
            flush(&mut id, &mut text, &mut fuzzy);
            part = 0;
        } else if let Some(c) = line.strip_prefix("#,") {
            fuzzy = c.contains("fuzzy");
        } else if line.starts_with('#') {
        } else if let Some(r) = line.strip_prefix("msgid ") {
            if part == 2 {
                flush(&mut id, &mut text, &mut fuzzy);
            }
            id = unquote(r);
            part = 1;
        } else if let Some(r) = line.strip_prefix("msgstr ") {
            text = unquote(r);
            part = 2;
        } else if line.starts_with('"') {
            match part {
                1 => id.push_str(&unquote(line)),
                2 => text.push_str(&unquote(line)),
                _ => {}
            }
        } else {
            part = 3;
        }
    }
    flush(&mut id, &mut text, &mut fuzzy);
    map
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_po_entries() {
        let po = "msgid \"\"\nmsgstr \"Content-Type: text/plain\\n\"\n\n#: x\nmsgid \"Open\"\nmsgstr \"\u{958b}\u{304f}\"\n\nmsgid \"Two \"\n\"lines\"\nmsgstr \"\"\n\"\u{4e8c}\u{884c}\"\n\n#, fuzzy\nmsgid \"Old\"\nmsgstr \"\u{53e4}\"\n";
        let m: HashMap<String, String> = parse_po(po).into_iter().map(|(k, v)| (k, v.replace('\u{2060}', ""))).collect();
        assert_eq!(m.get("Open").map(String::as_str), Some("\u{958b}\u{304f}"));
        assert_eq!(m.get("Two lines").map(String::as_str), Some("\u{4e8c}\u{884c}"));
        assert!(!m.contains_key("Old"));
        assert!(!m.contains_key(""));
    }

    #[test]
    fn a_translation_wraps_between_phrases_only() {
        let po = "msgid \"Open the file\"\nmsgstr \"\u{30d5}\u{30a1}\u{30a4}\u{30eb}\u{3092}\u{958b}\u{304f}\"\n";
        let j = '\u{2060}';
        assert_eq!(
            parse_po(po).get("Open the file").map(String::as_str),
            Some(format!("\u{30d5}{j}\u{30a1}{j}\u{30a4}{j}\u{30eb}{j}\u{3092}\u{958b}{j}\u{304f}").as_str())
        );
    }

    #[test]
    fn maps_locales() {
        assert_eq!(map_locale("ja-JP"), "ja");
        assert_eq!(map_locale("ja_JP.UTF-8"), "ja");
        assert_eq!(map_locale("en-US"), "en");
        assert_eq!(map_locale("vi-VN"), "en");
    }

    #[test]
    fn fills_in_order_and_by_number() {
        assert_eq!(fill("{} of {}", &[&3, &7]), "3 of 7");
        assert_eq!(fill("{1} / {0}", &[&"a", &"b"]), "b / a");
        assert_eq!(fill("{} and {5}", &[&1]), "1 and {5}");
        assert_eq!(fill("a {b} {", &[&1]), "a {b} {");
        assert_eq!(fill("{}", &[&"{0}"]), "{0}", "an argument is text, not a template");
    }

    #[test]
    fn japanese_font_only_on_windows() {
        assert_eq!(ui_font("en"), "");
        assert_eq!(ui_font("ja"), if cfg!(windows) { "Yu Gothic UI" } else { "" });
    }
}
