//! `harness-view tools [path] [--json] [--lang en|ja]`: which AI tools a harness works with.
//! Reads the folder and writes nothing.

use hv_core::{scan, tools};
use std::path::PathBuf;

/// The exit code: 0 when a report was printed, whatever it says; 1 when the folder has no
/// harness. None: the arguments are wrong.
pub fn run(args: &[String]) -> Option<i32> {
    let (mut path, mut json, mut ja) = (None, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--lang" => {
                ja = match it.next()?.as_str() {
                    "ja" => true,
                    "en" => false,
                    _ => return None,
                }
            }
            a if a.starts_with('-') || path.is_some() => return None,
            a => path = Some(PathBuf::from(a)),
        }
    }
    let path = path.unwrap_or_else(|| ".".into());
    let path = path.canonicalize().unwrap_or(path);
    if !path.join(".claude").is_dir() {
        eprintln!(
            "harness-view: {} has no .claude/ directory - point it at a repo that ran harness-bootstrap",
            hv_core::paths::shown(&path)
        );
        return Some(1);
    }
    let report = tools::detect(&scan::Files::new(&path));
    if json {
        print!("{}", scan::to_canonical_json(&tools::to_json(&report)));
    } else {
        print!("{}", tools::to_text(&report, ja));
    }
    Some(0)
}
