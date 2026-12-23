//! View-model values to Slint values. Plain mapping, no decisions: scanned text goes in as a
//! plain `SharedString`, never as a format string or Slint source (invariant 5, ADR 0008).

use slint::SharedString;

/// A value as it is: ids, keys, values sent back to hv-core, and the text of editable fields.
pub fn s(text: impl AsRef<str>) -> SharedString {
    SharedString::from(text.as_ref())
}

/// Text to be drawn in a `Text`: a hyphen inside a token (`code-reviewer`, `claude-opus-5-6`,
/// a date, a path) does not break the line (`hv_core::view::text::unbroken`). Never for an id or
/// anything that travels back to Rust: that keeps its ASCII hyphens through `s`.
pub fn txt(text: impl AsRef<str>) -> SharedString {
    SharedString::from(hv_core::view::text::unbroken(text.as_ref()))
}

/// A text with a path in it, for a `Text` that wraps: it breaks after a `\\` as it does after a
/// `/`, and not between a drive and its first folder. The break is a zero-width space.
pub fn path(text: impl AsRef<str>) -> SharedString {
    SharedString::from(txt(text).replace('\\', "\\\u{200b}").replace(":\\\u{200b}", ":\u{2060}\\\u{200b}"))
}

/// Several texts to be drawn, as `txt` does each.
pub fn texts(list: &[String]) -> Vec<SharedString> {
    list.iter().map(txt).collect()
}

/// An i64 count or score as Slint's `int`, clamped rather than wrapped.
pub fn int(v: i64) -> i32 {
    v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_path_breaks_after_its_folders_and_not_after_the_drive() {
        let p = super::path("C:\\work\\my-repo has no .claude/ folder");
        assert_eq!(p.as_str(), "C:\u{2060}\\\u{200b}work\\\u{200b}my\u{2011}repo has no .claude/ folder");
        assert_eq!(super::path("/home/user/work"), "/home/user/work");
    }
}
