// No `unwrap()` outside tests: repository text reaches almost every function
// here, and a panic on it takes the whole viewer down. A remaining `expect` has
// a comment saying which invariant makes it unreachable. Tests may unwrap.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

/// The build version, taken from Cargo.toml, which scripts/validate_release.py
/// keeps equal to the repo release version. Shown by `--version`, in the served
/// page footer, and stamped into the Windows VERSIONINFO resource by build.rs.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod agentedit;
pub mod assess;
pub mod contain;
pub mod instruction;
pub mod journal;
pub mod refs;
pub mod rubric;
pub mod scan;
pub mod serve;
pub mod toggle;
pub mod watch;
