//! `harness-view compare <folder A> <folder B> [--json]`: what differs between two harnesses.
//! Reads both folders and writes to neither.

use hv_core::compare::{diff, to_json, to_text, Side};
use std::path::Path;

/// The exit code: 0 when both folders were compared, whatever differs; 1 when one of them could
/// not be scanned. None: the arguments are wrong.
pub fn run(args: &[String]) -> Option<i32> {
    let (flags, folders): (Vec<&String>, Vec<&String>) = args.iter().partition(|a| a.starts_with('-'));
    let (&[a, b], true) = (folders.as_slice(), flags.iter().all(|f| *f == "--json")) else { return None };
    // One after the other: the first scan is dropped, down to its digest, before the second.
    let (a, b) = (Side::scan(Path::new(a)), Side::scan(Path::new(b)));
    let mut code = 0;
    for side in [&a, &b] {
        if let Side::Failed(why) = side {
            eprintln!("harness-view: {why}");
            code = 1;
        }
    }
    // Half a comparison would look like a result.
    if code == 0 {
        let c = diff(&a, &b);
        if flags.is_empty() {
            print!("{}", to_text(&a, &b, &c));
        } else {
            println!("{}", serde_json::to_string_pretty(&to_json(&a, &b, &c)).unwrap_or_default());
        }
    }
    Some(code)
}
