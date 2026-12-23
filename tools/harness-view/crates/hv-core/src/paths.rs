// Adapted from ccsk (MIT), src/paths.rs.
//! Where the app keeps its own files, and where Claude Code keeps its. Every path the app writes
//! or the activity reader opens comes from here, so one place decides what a sandbox replaces
//! (ADR 0009):
//!
//! | Variable | Replaces |
//! |---|---|
//! | `HV_HOME` | the app's data folder |
//! | `CLAUDE_CONFIG_DIR` | Claude Code's folder (`~/.claude`) |
//!
//! A copy is portable when the file `harness-view.portable` sits beside its executables (beside
//! the `.app`, not inside it, for a macOS bundle). Its data folder is then `harness-view-data` in
//! the same place, and the per-user folder is never touched, not even when the portable one cannot
//! be written: `data_problem` says so instead (ADR 0010 point 11).
//!
//! Under `cfg(test)` and the `testkit` feature both functions panic when their variable is unset:
//! a test that would otherwise read or write the developer's real folders stops instead.
//! `testkit::Sandbox` is the way a test gets both.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const APP_DIR: &str = "harness-view";

/// True in a test build: the real folders are off limits.
const SANDBOXED: bool = cfg!(any(test, feature = "testkit"));

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn home() -> PathBuf {
    let h = if cfg!(windows) { var("USERPROFILE") } else { var("HOME") };
    h.unwrap_or_else(|| PathBuf::from("."))
}

/// The file that makes a copy portable. Only its presence counts; the text in it is for people.
/// The updater never installs, replaces or removes it, and the Windows installer never lays it
/// down, so an update keeps the mode it finds.
pub const PORTABLE_MARKER: &str = "harness-view.portable";
/// The data folder of a portable copy, beside the marker.
pub const PORTABLE_DATA: &str = "harness-view-data";

/// Where the data folder is and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataMode {
    /// The per-user application data folder of the system.
    PerUser,
    /// `harness-view-data` beside a portable copy.
    Portable,
    /// `HV_HOME` names it, whatever the copy is.
    HvHome,
}

/// The app's data folder: `HV_HOME`, else `harness-view-data` beside a portable copy, else the
/// per-user application data folder of the system (`%LOCALAPPDATA%\harness-view`,
/// `~/Library/Application Support/harness-view`, `$XDG_DATA_HOME/harness-view` or
/// `~/.local/share/harness-view`).
pub fn data_dir() -> PathBuf {
    match try_data_dir() {
        Some(p) => p,
        None => panic!("HV_HOME is not set: a test must run inside hv_core::testkit::Sandbox"),
    }
}

/// `data_dir`, or `None` in a test build outside a sandbox. For the log, which must never be the
/// reason a test panics.
pub(crate) fn try_data_dir() -> Option<PathBuf> {
    let per_user = || (!SANDBOXED).then(per_user_dir);
    resolve(var("HV_HOME"), portable_dir(), per_user).map(|(p, _)| p)
}

/// How `data_dir` was chosen.
pub fn data_mode() -> DataMode {
    resolve(var("HV_HOME"), portable_dir(), || Some(PathBuf::new())).map_or(DataMode::PerUser, |(_, m)| m)
}

/// The data folder is the per-user one of the person at the machine, not one a caller chose: by
/// `HV_HOME`, by the portable marker, or by moving the system's folder into the temp folder.
pub fn is_the_users_own() -> bool {
    data_mode() == DataMode::PerUser && !per_user_dir().starts_with(std::env::temp_dir())
}

/// This copy carries the portable marker (true also when `HV_HOME` overrides where its data is).
pub fn is_portable() -> bool {
    portable_dir().is_some()
}

fn resolve(hv_home: Option<PathBuf>, portable: Option<PathBuf>, per_user: impl FnOnce() -> Option<PathBuf>) -> Option<(PathBuf, DataMode)> {
    if let Some(p) = hv_home {
        return Some((p, DataMode::HvHome));
    }
    if let Some(p) = portable {
        return Some((p, DataMode::Portable));
    }
    per_user().map(|p| (p, DataMode::PerUser))
}

fn per_user_dir() -> PathBuf {
    let base = if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData").join("Local"))
    } else if cfg!(target_os = "macos") {
        home().join("Library").join("Application Support")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local").join("share"))
    };
    base.join(APP_DIR)
}

/// The portable data folder of this process, decided once: a marker that comes or goes while the
/// app runs must not split its data over two folders.
fn portable_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| portable_dir_of(&real_exe()?)).clone()
}

/// The running executable, through a link to it (`~/bin/harness-view -> .../harness-view`): the
/// marker sits beside the file itself.
fn real_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if !std::fs::symlink_metadata(&exe).is_ok_and(|m| m.file_type().is_symlink()) {
        return Some(exe);
    }
    let real = exe.canonicalize().ok()?;
    Some(if real.to_str().is_some() { PathBuf::from(shown(&real)) } else { real })
}

/// `p` as people read it: without the `\\?\` that Windows puts before a canonical path, so
/// `C:\repo`, and `\\server\share\repo` for `\\?\UNC\server\share\repo`. Every path in a message, a
/// page or the output goes through here.
pub fn shown(p: &Path) -> String {
    let s = p.to_string_lossy();
    let Some(rest) = s.strip_prefix(r"\\?\") else { return s.into_owned() };
    match rest.get(..4) {
        Some(unc) if unc.eq_ignore_ascii_case(r"UNC\") => format!(r"\\{}", &rest[4..]),
        _ => rest.to_string(),
    }
}

/// The folder a copy with this executable is unpacked in: the executable's own, or for a macOS
/// bundle (`X.app/Contents/MacOS/x`) the one holding the bundle.
fn app_folder(exe: &Path) -> Option<&Path> {
    let dir = exe.parent()?;
    if dir.ends_with("Contents/MacOS") {
        let bundle = dir.parent()?.parent()?;
        if bundle.extension().is_some_and(|e| e == "app") {
            return bundle.parent();
        }
    }
    Some(dir)
}

/// The data folder of the copy with this executable when it is portable. A marker that cannot be
/// looked at counts as present: guessing "not portable" would write to the per-user folder.
fn portable_dir_of(exe: &Path) -> Option<PathBuf> {
    let folder = app_folder(exe)?;
    match std::fs::symlink_metadata(folder.join(PORTABLE_MARKER)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        _ => Some(folder.join(PORTABLE_DATA)),
    }
}

/// Why nothing can be saved, in the UI language, when this is a portable copy whose data folder
/// cannot be written; checked once per run. There is no fallback to the per-user folder.
pub fn data_problem() -> Option<String> {
    static CANNOT: OnceLock<Option<(PathBuf, String)>> = OnceLock::new();
    let found = CANNOT.get_or_init(|| {
        if data_mode() != DataMode::Portable {
            return None;
        }
        let dir = portable_dir()?;
        write_check(&dir).err().map(|e| (dir, e.to_string()))
    });
    found.as_ref().map(|(dir, why)| describe_problem(dir, why))
}

pub(crate) fn describe_problem(dir: &Path, why: &str) -> String {
    crate::i18n::trf(
        "This portable copy cannot write its data folder {} ({}). Settings, logs and caches are not saved, and nothing is saved elsewhere. Move the whole folder to a place you can write to, or set HV_HOME.",
        &[&shown(dir), &why],
    )
}

/// Create `dir` when needed and write a file into it.
fn write_check(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".write-test-{}", std::process::id()));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&probe)?;
    std::fs::remove_file(&probe)
}

/// Claude Code's folder: `CLAUDE_CONFIG_DIR`, else `~/.claude`.
pub fn claude_dir() -> PathBuf {
    if let Some(p) = var("CLAUDE_CONFIG_DIR") {
        return p;
    }
    if SANDBOXED {
        panic!("CLAUDE_CONFIG_DIR is not set: a test must run inside hv_core::testkit::Sandbox");
    }
    home().join(".claude")
}

pub fn claude_sessions_dir() -> PathBuf {
    claude_dir().join("sessions")
}

pub fn claude_projects_dir() -> PathBuf {
    claude_dir().join("projects")
}

/// Claude Code's folder name for a project: every character that is not ASCII alphanumeric
/// becomes `-` (`C:\Users\me` -> `C--Users-me`).
pub fn encode_project_dir(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// A stable id for a repository root, used to key its caches and preferences: the first 16 hex
/// characters of the SHA-256 of the canonical path. The same folder reached by two spellings gets
/// one id; a path that cannot be canonicalised is hashed as given.
pub fn root_id(root: &Path) -> String {
    let canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let text = canon.to_string_lossy().replace('\\', "/");
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The folder of the running executable (for the update and the bundled scripts).
pub fn exe_dir() -> Option<PathBuf> {
    // Through a link, like the data folder: macOS answers the link itself, and the updater would
    // then look for the program files beside it.
    real_exe()?.parent().map(Path::to_path_buf)
}

pub fn config_file() -> PathBuf {
    data_dir().join("config.json")
}

pub fn log_file() -> Option<PathBuf> {
    try_data_dir().map(|d| d.join("harness-view.log"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hv-paths-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn hv_home_wins_then_the_portable_folder_then_the_per_user_one() {
        let (h, p, u) = (PathBuf::from("h"), PathBuf::from("p"), PathBuf::from("u"));
        let at = |hv: Option<&PathBuf>, portable: Option<&PathBuf>| resolve(hv.cloned(), portable.cloned(), || Some(u.clone())).unwrap();
        assert_eq!(at(Some(&h), Some(&p)), (h.clone(), DataMode::HvHome));
        assert_eq!(at(Some(&h), None), (h.clone(), DataMode::HvHome));
        assert_eq!(at(None, Some(&p)), (p.clone(), DataMode::Portable));
        assert_eq!(at(None, None), (u.clone(), DataMode::PerUser));
        assert!(per_user_dir().ends_with(APP_DIR));
    }

    #[test]
    fn the_marker_beside_the_executable_makes_a_copy_portable() {
        let d = scratch("marker");
        let exe = d.join("harness-view-app");
        assert_eq!(portable_dir_of(&exe), None, "portable without a marker");
        std::fs::write(d.join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(portable_dir_of(&exe), Some(d.join(PORTABLE_DATA)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_macos_bundle_looks_beside_itself_not_inside() {
        let d = scratch("bundle");
        let inside = d.join("harness-view.app").join("Contents").join("MacOS");
        std::fs::create_dir_all(&inside).unwrap();
        let exe = inside.join("harness-view-app");
        std::fs::write(inside.join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(portable_dir_of(&exe), None, "a marker inside the bundle counted");
        std::fs::write(d.join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(portable_dir_of(&exe), Some(d.join(PORTABLE_DATA)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_named_in_the_problem() {
        let d = scratch("blocked");
        let data = d.join(PORTABLE_DATA);
        assert!(write_check(&data).is_ok() && data.read_dir().unwrap().next().is_none(), "the check left a file");
        std::fs::remove_dir(&data).unwrap();
        // A file where the folder should be: no system can create the folder.
        std::fs::write(&data, "").unwrap();
        let e = write_check(&data).unwrap_err();
        let said = describe_problem(&data, &e.to_string());
        assert!(said.contains(&data.display().to_string()) && said.contains("HV_HOME"), "{said}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_path_is_shown_without_the_verbatim_prefix() {
        for (path, want) in [
            (r"\\?\C:\Users\me\repo", r"C:\Users\me\repo"),
            (r"\\?\UNC\server\share\repo", r"\\server\share\repo"),
            (r"\\?\unc\server\share", r"\\server\share"),
            (r"\\server\share\repo", r"\\server\share\repo"),
            (r"C:\UNC\x", r"C:\UNC\x"),
            (r"\\?\C:", "C:"),
            ("/home/me/repo", "/home/me/repo"),
            ("", ""),
        ] {
            assert_eq!(shown(Path::new(path)), want);
        }
        assert_eq!(shown(Path::new("\\\\?\\\u{65e5}\u{672c}")), "\u{65e5}\u{672c}", "a cut inside a character");
        // What Windows really answers.
        let real = std::env::temp_dir().canonicalize().unwrap();
        assert!(!shown(&real).contains('?'), "{}", shown(&real));
    }

    #[test]
    fn encodes_like_claude_code() {
        assert_eq!(encode_project_dir("C:\\Users\\me"), "C--Users-me");
        assert_eq!(encode_project_dir("/home/a.b/x_y"), "-home-a-b-x-y");
    }

    #[test]
    fn root_id_is_sixteen_hex_and_stable() {
        let d = std::env::temp_dir();
        let a = root_id(&d);
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(a, root_id(&d.join(".")));
    }
}
