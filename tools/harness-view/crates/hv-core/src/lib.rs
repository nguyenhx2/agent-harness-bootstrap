//! hv-core: everything harness-view does that needs no window (ADR 0001). The CLI and the app
//! are thin layers over this crate, and every test that does not need a display runs here.

// No `unwrap()` outside tests: repository text reaches almost every function
// here, and a panic on it takes the whole viewer down. A remaining `expect` has
// a comment saying which invariant makes it unreachable. Tests may unwrap.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
// Edition 2024 turns clippy's collapsible_if into "use a let chain", which would rewrite forty
// `if let` blocks across the scanner and the write paths. That is a style change with no
// behaviour, kept out of the edition commit so pending fixes to those files merge cleanly.
#![allow(clippy::collapsible_if)]

/// The build version, taken from the workspace manifest, which scripts/validate_release.py
/// keeps equal to the repo release version. Shown by `--version` and stamped into the Windows
/// VERSIONINFO resource by build.rs.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The version this program reports and updates from: `VERSION`. In a test build only, a `VERSION`
/// file beside the executable replaces it, so that copies of the one test binary can stand for an
/// old and a new release in the update tests.
pub fn version() -> String {
    #[cfg(any(test, feature = "testkit"))]
    if let Some(v) = paths::exe_dir().and_then(|d| std::fs::read_to_string(d.join("VERSION")).ok()) {
        return v.trim().to_string();
    }
    VERSION.to_string()
}

// Moved from 1.x unchanged.
pub mod agentedit;
pub mod assess;
pub mod contain;
pub mod instruction;
pub mod journal;
pub mod refs;
pub mod rubric;
pub mod scan;
pub mod toggle;
pub mod watch;

// The 2.0 foundations (slice S1).
pub mod compare;
pub mod config;
pub mod console;
pub mod i18n;
pub mod log;
pub mod model;
pub mod paths;
pub mod snapshot;
pub mod store;
pub mod view;

// Stubs, one per later slice (IMPLEMENTATION.md section 3.2).
pub mod activity;
pub mod code;
pub mod costs;
pub mod frontmatter;
pub mod graphs;
pub mod layout;
pub mod markdown;
pub mod ops;
pub mod preview;
pub mod prompt;
pub mod providers;
pub mod skills;
pub mod stepedit;
pub mod steps;
pub mod table;
pub mod themes;
pub mod timeline;
pub mod tools;
pub mod update;
pub mod usage;

#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
