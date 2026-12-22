//! Where a line of Japanese may break. Slint breaks CJK text between any two characters, so
//! `ファイル` could end a line as `ファイ` and `3件` as `3`. This pass puts a WORD JOINER
//! (U+2060, a zero-width, default-ignorable character the shaper never draws) between the
//! characters of a phrase, so a line breaks only between phrases.
//!
//! The rule, a simple approximation of Japanese phrase (bunsetsu) boundaries:
//!
//! - A particle or an inflection belongs to the word before it: a hiragana character is joined
//!   to any kana, kanji, digit or letter before it (`設定を`, `開きます`, `JSONの`).
//! - A compound, a katakana word and a number with its counter stay whole: kanji or katakana is
//!   joined to kanji, katakana or a digit before it (`安全性`, `ファイル`, `3件`). A placeholder's
//!   `}` counts as a digit, so a catalogue template's `{}件` stays whole once the number is in.
//! - After hiragana, a new word starts a new phrase only when that hiragana is a particle or a
//!   common ending (`BREAK_AFTER`: を, は, が, の, に, で, と, ...): `設定を|開く`, but `読み込み`
//!   and `引き継ぎ` keep their okurigana and stay whole.
//! - Everything else stays breakable: at a space, and around punctuation, where the usual
//!   line-break rules apply (a break after `、` and `。`, never before them).
//!
//! Text with no kana or kanji comes back unchanged, so ASCII is never touched. The pass is
//! idempotent: a joiner already present separates the two characters it sits between.
//!
//! Standalone on purpose (no `crate::` path): `hv-app`'s build script includes this file to
//! apply the same pass to the Japanese catalogue it bundles for the window's `@tr` text.

/// The word joiner this pass inserts.
pub const JOINER: char = '\u{2060}';

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Hiragana,
    Katakana,
    Kanji,
    Digit,
    Letter,
    Other,
}

fn class(c: char) -> Class {
    match c {
        '\u{3041}'..='\u{309f}' => Class::Hiragana,
        // Katakana, its phonetic extensions, and the halfwidth forms; the prolonged sound mark
        // (U+30FC) is in the block, so `ー` never starts a line.
        '\u{30a1}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}' => Class::Katakana,
        // CJK ideographs (unified, extension A, compatibility) and the iteration marks 々 〆 〇.
        '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '\u{f900}'..='\u{faff}' | '\u{3005}'..='\u{3007}' => Class::Kanji,
        // A placeholder's closing brace counts as a digit: in a catalogue template `{}件` and
        // `{0}を` the value it stands for is usually a number or a name.
        '0'..='9' | '\u{ff10}'..='\u{ff19}' | '}' => Class::Digit,
        'a'..='z' | 'A'..='Z' | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}' => Class::Letter,
        _ => Class::Other,
    }
}

/// Hiragana after which a new word may start a new line: the particles and the endings that
/// close a phrase. Any other hiragana before kanji or katakana is okurigana inside a compound
/// (`読み込み`, `切り替え`), and stays joined.
const BREAK_AFTER: &str = "をはがのにでともへやかてたるだばずくらど";

fn joins(a: char, b: char) -> bool {
    use Class::*;
    match (class(a), class(b)) {
        (Hiragana | Katakana | Kanji | Digit | Letter, Hiragana) => true,
        (Katakana | Kanji | Digit, Katakana | Kanji) => true,
        (Hiragana, Katakana | Kanji) => !BREAK_AFTER.contains(a),
        _ => false,
    }
}

/// `text` with a word joiner between the characters of every Japanese phrase (see the module
/// documentation for the rule).
pub fn join(text: &str) -> String {
    if !text.chars().any(|c| matches!(class(c), Class::Hiragana | Class::Katakana | Class::Kanji)) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + text.len() / 2);
    let mut prev = ' ';
    for c in text.chars() {
        if joins(prev, c) {
            out.push(JOINER);
        }
        out.push(c);
        prev = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{join, JOINER};

    /// The text with every place a line may break between two characters marked `|`: two
    /// characters not separated by a joiner, neither of them a space.
    fn breaks(s: &str) -> String {
        let mut out = String::new();
        let mut prev: Option<char> = None;
        for c in s.chars() {
            if c == JOINER {
                prev = None;
                continue;
            }
            if let Some(p) = prev {
                if !p.is_whitespace() && !c.is_whitespace() && (p as u32 > 0x2fff || c as u32 > 0x2fff) {
                    out.push('|');
                }
            }
            out.push(c);
            prev = Some(c);
        }
        out
    }

    #[test]
    fn katakana_words_compounds_and_counters_stay_whole() {
        assert_eq!(breaks(&join("ファイル")), "ファイル");
        assert_eq!(breaks(&join("エディター")), "エディター");
        assert_eq!(breaks(&join("安全性")), "安全性");
        assert_eq!(breaks(&join("指摘 3件")), "指摘 3件");
        assert_eq!(breaks(&join("ガードレール一覧")), "ガードレール一覧");
        assert_eq!(breaks(&join("読み込みと引き継ぎ")), "読み込みと|引き継ぎ");
    }

    #[test]
    fn a_line_breaks_between_phrases_and_after_punctuation() {
        assert_eq!(breaks(&join("設定を開きます")), "設定を|開きます");
        assert_eq!(breaks(&join("フックと設定を守る")), "フックと|設定を|守る");
        assert_eq!(breaks(&join("読み込み、再試行。完了")), "読み込み|、|再試行|。|完了");
        assert_eq!(breaks(&join("（指示ファイル）")), "（|指示ファイル|）");
    }

    #[test]
    fn ascii_is_untouched_and_the_pass_is_idempotent() {
        for s in ["", "code-reviewer runs claude-opus-5-6", "3 files, 1.4 s", "{0} of {1}"] {
            assert_eq!(join(s), s);
        }
        let once = join("deny リストが force push を含む。2件");
        assert_eq!(join(&once), once);
        // Placeholders and ASCII next to Japanese keep their characters; a particle joins the
        // word before it, whatever its script.
        assert_eq!(once.replace(JOINER, ""), "deny リストが force push を含む。2件");
        assert_eq!(breaks(&join("JSONの{}件、{0}を開く")), "JSONの|{}件|、|{0}を|開く");
    }
}
