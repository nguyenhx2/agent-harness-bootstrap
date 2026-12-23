//! Text on its way to the screen. Slint wraps at a hyphen as readily as at a space, so a name
//! like `code-reviewer`, a model id like `claude-opus-5-6`, a date or a path could split in the
//! middle. The maintainer's rule is to wrap between tokens, never inside one. Japanese has no
//! spaces to wrap at, and Slint breaks it between any two characters, so a Japanese phrase is
//! held together with word joiners (`super::cjk`).

/// The text as it should be drawn: every hyphen that joins a token to what follows it becomes a
/// non-breaking hyphen (U+2011, present in Segoe UI, Yu Gothic UI, Meiryo and Cascadia Mono),
/// so the line breaks at the spaces around a token and never inside it. A hyphen before a space
/// or at the end is left alone (a prose dash or a list bullet), and so is every other character:
/// a long path can still break after a `/`.
///
/// The three product names hold together the same way, with a no-break space.
///
/// Japanese in the text gets the phrase rule of `super::cjk::join`: a katakana word, a kanji
/// compound or a number with its counter never splits, and a line breaks between phrases.
///
/// For display only. An id, a key, a value sent back to hv-core or the text of an editable field
/// keeps its ASCII hyphens.
pub fn unbroken(text: &str) -> String {
    super::cjk::join(&hyphens_held(text))
}

fn hyphens_held(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '-' && it.peek().is_some_and(|n| !n.is_whitespace()) {
            out.push('\u{2011}');
        } else {
            out.push(c);
        }
    }
    for name in ["Harness View", "Harness Bootstrap", "Spec Builder"] {
        if out.contains(name) {
            out = out.replace(name, &name.replace(' ', "\u{a0}"));
        }
    }
    out
}

/// `unbroken` for the inline Markdown `crate::markdown` writes (`Inline::md`): there every
/// punctuation character of the text is backslash-escaped, so a text hyphen is `\-`, and only a
/// code span or a link destination holds a bare one. A text hyphen and a code span's hyphen
/// become non-breaking under the same rule as `unbroken`; a link destination is left exactly as
/// it was, so the link still opens what it named.
pub fn unbroken_md(md: &str) -> String {
    let c: Vec<char> = md.chars().collect();
    let joins = |k: usize| c.get(k).is_some_and(|n| !n.is_whitespace());
    let mut out = String::with_capacity(md.len() + 4);
    // Text waiting for the Japanese phrase pass. Every boundary it is flushed at (a backtick, a
    // link's `](`) is ASCII punctuation, where the pass would join nothing anyway.
    let mut text = String::new();
    let flush = |out: &mut String, text: &mut String| {
        out.push_str(&super::cjk::join(text));
        text.clear();
    };
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' if i + 1 < c.len() => {
                if c[i + 1] == '-' && joins(i + 2) {
                    text.push('\u{2011}');
                } else {
                    text.push(c[i]);
                    text.push(c[i + 1]);
                }
                i += 2;
            }
            // A bare `](` closes a link's text (a text bracket is escaped): its destination is
            // copied exactly, up to the `)` that ends it (`markdown` percent-encodes any other).
            ']' if c.get(i + 1) == Some(&'(') => {
                flush(&mut out, &mut text);
                let end = c[i..].iter().position(|&x| x == ')').map_or(c.len(), |k| i + k + 1);
                out.extend(&c[i..end]);
                i = end;
            }
            '`' => {
                flush(&mut out, &mut text);
                // A code span: a fence of n backticks, its text, the same fence.
                let n = c[i..].iter().take_while(|&&x| x == '`').count();
                let body = i + n;
                let mut end = body;
                let close = loop {
                    if end >= c.len() {
                        break None;
                    }
                    if c[end] == '`' {
                        let run = c[end..].iter().take_while(|&&x| x == '`').count();
                        if run == n {
                            break Some(end);
                        }
                        end += run;
                    } else {
                        end += 1;
                    }
                };
                match close {
                    Some(e) => {
                        out.extend(&c[i..body]);
                        // The face of inline code may have no U+2011, and one from another face breaks the
                        // frame round the code in two. A joiner behind the hyphen holds the line as well.
                        out.push_str(&unbroken(&c[body..e].iter().collect::<String>()).replace('\u{2011}', "-\u{2060}"));
                        out.extend(&c[e..e + n]);
                        i = e + n;
                    }
                    None => {
                        out.extend(&c[i..body]);
                        i = body;
                    }
                }
            }
            ch => {
                text.push(ch);
                i += 1;
            }
        }
    }
    flush(&mut out, &mut text);
    out
}

/// `text` with each inline code span (`` `x` ``, as the rubric writes them) shown as quoted
/// text: `「x」` in Japanese, `“x”` otherwise. A page that draws plain text would show the
/// backticks themselves. An unclosed backtick is left as it is.
pub fn code_quoted(text: &str, ja: bool) -> String {
    let (open, close) = if ja { ('\u{300c}', '\u{300d}') } else { ('\u{201c}', '\u{201d}') };
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while let Some(k) = rest.find('`') {
        let n = rest[k..].chars().take_while(|&c| c == '`').count();
        let fence = &rest[k..k + n];
        let body = &rest[k + n..];
        // The closing fence: the same run of backticks, not part of a longer one.
        let mut at = 0;
        let end = loop {
            match body[at..].find(fence) {
                Some(f) => {
                    let start = at + f;
                    let run = body[start..].chars().take_while(|&c| c == '`').count();
                    if run == n {
                        break Some(start);
                    }
                    at = start + run;
                }
                None => break None,
            }
        };
        out.push_str(&rest[..k]);
        match end {
            Some(e) => {
                out.push(open);
                out.push_str(body[..e].trim_matches(' '));
                out.push(close);
                rest = &body[e + n..];
            }
            None => {
                out.push_str(fence);
                rest = body;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{code_quoted, unbroken, unbroken_md};
    use crate::markdown::escape;

    /// The ASCII hyphens left: each is a place a line may break.
    fn hyphens(s: &str) -> usize {
        s.matches('-').count()
    }

    #[test]
    fn tokens_stay_whole_and_spaces_stay_breakable() {
        let s = "seat code-reviewer runs claude-opus-5-6 on 2026-12-22 with --target .claude/hooks/guard-agent-spawn.sh";
        let u = unbroken(s);
        assert_eq!(hyphens(&u), 0, "a hyphen inside a token is still breakable: {u}");
        // Every space is still there, so prose wraps between words as before.
        assert_eq!(u.matches(' ').count(), s.matches(' ').count());
        assert_eq!(u.replace('\u{2011}', "-"), s, "nothing but the hyphens changed");
        // Slashes are untouched: a long path may still break after one.
        assert_eq!(u.matches('/').count(), s.matches('/').count());
    }

    #[test]
    fn a_prose_dash_and_a_bullet_keep_their_hyphen() {
        assert_eq!(unbroken("a - b"), "a - b");
        assert_eq!(unbroken("- item"), "- item");
        assert_eq!(unbroken("ends with x-"), "ends with x-");
        assert_eq!(unbroken("`code-reviewer` - x-"), "`code\u{2011}reviewer` - x-");
        assert_eq!(unbroken("日本語-テスト").replace('\u{2060}', ""), "日本語\u{2011}テスト");
        assert_eq!(unbroken(""), "");
        assert_eq!(unbroken("open Harness View again"), "open Harness\u{a0}View again");
    }

    #[test]
    fn markdown_keeps_text_and_code_tokens_whole_and_links_exact() {
        let md = format!("{} `code-reviewer` [{}](https://example.com/a-b){}", escape("run guard-agent-spawn"), escape("the x-y page"), escape(" - end"));
        let u = unbroken_md(&md);
        assert!(u.contains("guard\u{2011}agent\u{2011}spawn"), "{u}");
        assert!(u.contains("`code-\u{2060}reviewer`"), "{u}");
        assert!(u.contains("x\u{2011}y"), "{u}");
        assert!(u.contains("(https://example.com/a-b)"), "the link destination changed: {u}");
        // The prose dash before a space keeps its escape and stays breakable.
        assert!(u.contains("\\- end"), "{u}");
        // A literal backslash before a hyphen is still a backslash.
        assert_eq!(unbroken_md(&escape("a\\-b")), "a\\\\\u{2011}b");
    }

    #[test]
    fn japanese_phrases_are_held_in_text_and_markdown_but_never_in_a_link_destination() {
        let j = '\u{2060}';
        assert_eq!(unbroken("ファイル"), format!("フ{j}ァ{j}イ{j}ル"));
        assert_eq!(unbroken("code-reviewer"), "code\u{2011}reviewer", "ASCII gets no joiner");
        let md = format!("{} [{}](docs/設定.md) `エディター`", escape("設定を開く"), escape("設定"));
        let u = unbroken_md(&md);
        assert!(u.starts_with(&format!("設{j}定{j}を開{j}く")), "{u}");
        assert!(u.contains(&format!("[設{j}定]")), "{u}");
        assert!(u.contains("](docs/設定.md)"), "the link destination changed: {u}");
        assert!(u.contains(&format!("`エ{j}デ{j}ィ{j}タ{j}ー`")), "{u}");
    }

    #[test]
    fn code_spans_show_as_quotes_in_the_page_language() {
        assert_eq!(code_quoted("Add `status: Pending` to `x.md`.", false), "Add \u{201c}status: Pending\u{201d} to \u{201c}x.md\u{201d}.");
        assert_eq!(code_quoted("`protect-harness` を導入", true), "\u{300c}protect-harness\u{300d} を導入");
        assert_eq!(code_quoted("a `` b`c `` d", false), "a \u{201c}b`c\u{201d} d");
        assert_eq!(code_quoted("no code here", true), "no code here");
        assert_eq!(code_quoted("open ` only", false), "open ` only");
    }
}
