//! View-model values to Slint values. Plain mapping, no decisions: scanned text goes in as a
//! plain `SharedString`, never as a format string or Slint source (invariant 5, ADR 0008).

use slint::SharedString;

pub fn s(text: impl AsRef<str>) -> SharedString {
    SharedString::from(text.as_ref())
}

pub fn strings(list: &[String]) -> Vec<SharedString> {
    list.iter().map(s).collect()
}

/// An i64 count or score as Slint's `int`, clamped rather than wrapped.
pub fn int(v: i64) -> i32 {
    v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}
