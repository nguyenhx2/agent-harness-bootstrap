//! The scripts the app runs, embedded at build time from this repository's skill trees and
//! written to `<data dir>/scripts/<version>/` (ADR 0006, point 3). Every file is compared with the
//! embedded bytes before each run and rewritten on a mismatch; `verify` is the last look before
//! a process starts. The copy inside an inspected repository is never run.
//!
//! The scripts sit side by side as they do in a harness's `.claude/scripts/`, because some load a
//! sibling by path (task.py runs board-check.py and spec-check.py, verify-plan.py is imported).
//! harness-check.py prefers a repository's own spec-check.py by default, so its operation always
//! passes `--bundled-only`, which loads the checkers beside it and nothing from the repository.

use super::hex;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;

macro_rules! hb {
    ($name:literal) => {
        ($name, include_bytes!(concat!("../../../../../../harness-bootstrap/assets/scripts/", $name)) as &[u8])
    };
}

/// The bundled scripts, by file name.
pub const FILES: &[(&str, &[u8])] = &[
    hb!("board-check.py"),
    hb!("code-graph.py"),
    hb!("docs-graph.py"),
    hb!("harness-check.py"),
    hb!("skill-check.py"),
    hb!("task.py"),
    hb!("verify-plan.py"),
    ("spec-check.py", include_bytes!("../../../../../../spec-builder/assets/scripts/spec-check.py")),
];

/// The porter, which `tools::port` starts with arguments of its own. It is no operation, so the
/// Operations page does not offer it. Its version is this app's: both skills and the app carry one.
pub const PORTER: &[(&str, &[u8])] = &[
    ("port.py", include_bytes!("../../../../../../harness-bootstrap/scripts/port.py")),
    ("scaffold_engine.py", include_bytes!("../../../../../../harness-bootstrap/scripts/scaffold_engine.py")),
    ("VERSION", env!("CARGO_PKG_VERSION").as_bytes()),
];

fn all() -> impl Iterator<Item = &'static (&'static str, &'static [u8])> {
    FILES.iter().chain(PORTER)
}

/// The folder of this version's bundle.
pub fn dir() -> PathBuf {
    crate::paths::data_dir().join("scripts").join(env!("CARGO_PKG_VERSION"))
}

fn digest(b: &[u8]) -> String {
    hex(&Sha256::digest(b))
}

/// Write every bundled file whose copy on disk is missing or differs. Returns the folder.
pub fn ensure() -> Result<PathBuf, String> {
    let d = dir();
    fs::create_dir_all(&d).map_err(|e| format!("could not create {}: {e}", crate::paths::shown(&d)))?;
    for (name, bytes) in all() {
        let p = d.join(name);
        if fs::read(&p).ok().is_some_and(|on| digest(&on) == digest(bytes)) {
            continue;
        }
        let tmp = d.join(format!(".{name}.tmp"));
        fs::write(&tmp, bytes).map_err(|e| format!("could not write {}: {e}", crate::paths::shown(&tmp)))?;
        fs::rename(&tmp, &p).map_err(|e| format!("could not place {}: {e}", crate::paths::shown(&p)))?;
    }
    Ok(d)
}

/// Every bundled file on disk is byte for byte the embedded one.
pub fn verify(d: &std::path::Path) -> Result<(), String> {
    for (name, bytes) in all() {
        let on = fs::read(d.join(name)).unwrap_or_default();
        if digest(&on) != digest(bytes) {
            return Err(format!(
                "refused: the bundled {name} in {} is not the one this app shipped; nothing was run",
                crate::paths::shown(&d)
            ));
        }
    }
    Ok(())
}
