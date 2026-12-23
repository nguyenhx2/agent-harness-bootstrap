//! Compiles the window (`../hv-app/ui/app.slint`, and in a debug build the gallery of the shared
//! controls with it: `dev.slint`) with the Japanese catalogue bundled.
//!
//! Translations: `tools/harness-view/i18n/<lang>/LC_MESSAGES/harness-view-app.po`, bundled, with no
//! per-component context, so Rust (`hv_core::i18n`) looks up the same msgids (ADR 0003). What is
//! bundled is a copy in `OUT_DIR` with every translation through the Japanese phrase pass
//! (`hv_core::view::cjk`, included here as a file: a build script cannot depend on the crate
//! without building all of it for the host), so `@tr` text wraps between phrases the way text
//! from `hv_core::i18n::tr` does.

#[path = "../hv-core/src/view/cjk.rs"]
#[allow(dead_code)]
mod cjk;

/// Copy `src` (an `i18n` folder) to `dst`, each `.po` with its translations joined.
fn joined_catalogues(src: &std::path::Path, dst: &std::path::Path) {
    for lang in std::fs::read_dir(src).unwrap_or_else(|e| panic!("read {}: {e}", src.display())).flatten() {
        let messages = lang.path().join("LC_MESSAGES");
        let Ok(files) = std::fs::read_dir(&messages) else { continue };
        for f in files.flatten() {
            let path = f.path();
            if path.extension().and_then(|x| x.to_str()) != Some("po") {
                continue;
            }
            let po = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            let out_dir = dst.join(lang.file_name()).join("LC_MESSAGES");
            std::fs::create_dir_all(&out_dir).unwrap_or_else(|e| panic!("create {}: {e}", out_dir.display()));
            let out = out_dir.join(f.file_name());
            std::fs::write(&out, join_po(&po)).unwrap_or_else(|e| panic!("write {}: {e}", out.display()));
        }
    }
}

/// The `.po` text with the phrase pass applied to every `msgstr` line and its continuations; a
/// msgid, a comment and the header keep every byte.
fn join_po(po: &str) -> String {
    let mut out = String::with_capacity(po.len() * 2);
    let mut in_msgstr = false;
    for line in po.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("msgstr") {
            in_msgstr = true;
        } else if !t.starts_with('"') {
            in_msgstr = false;
        }
        if in_msgstr {
            out.push_str(&cjk::join(line));
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Date `dir` and everything in it before this run. Slint makes Cargo watch the folder of the
/// catalogues, which this script writes: with their real dates every build finds them newer than
/// the last one and compiles the window again. Their sources are watched in `main`.
fn backdate(dir: &std::path::Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)?.flatten() {
        if e.path().is_dir() {
            backdate(&e.path())?;
        } else {
            set_old(&e.path())?;
        }
    }
    set_old(dir)
}

fn set_old(path: &std::path::Path) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS, which opening a folder needs.
        o.access_mode(0x100).custom_flags(0x0200_0000);
    }
    #[cfg(not(windows))]
    o.read(true);
    o.open(path)?.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(86_400))
}

fn main() {
    // Slint looks a bundled catalogue up as `<package name>.po`. The catalogue carries the app's
    // name; under this crate's own name there is none, and a Slint that does not refuse that would
    // show English in the Japanese window.
    // SAFETY: a build script's main thread, before anything else runs.
    unsafe { std::env::set_var("CARGO_PKG_NAME", "harness-view-app") };
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let bundled = out_dir.join("i18n");
    joined_catalogues(std::path::Path::new("../../i18n"), &bundled);
    if let Err(e) = backdate(&bundled) {
        // Only slower: the next build compiles the window once more.
        println!("cargo:warning=the bundled catalogues keep today's date: {e}");
    }
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations(&bundled)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        // Element names for the UI behaviour tests (hv-app's src/ui_tests.rs, Slint's ElementHandle):
        // debug and test builds only, so a release binary carries none of it.
        .with_debug_info(std::env::var("PROFILE").is_ok_and(|p| p == "debug"));
    println!("cargo:rerun-if-changed=../../i18n");
    println!("cargo:rerun-if-changed=../hv-core/src/view/cjk.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PROFILE");
    // A debug build has the gallery of the shared controls beside the app's window; a release build
    // has no trace of it.
    let ui = if std::env::var("PROFILE").is_ok_and(|p| p == "debug") { "dev.slint" } else { "app.slint" };
    if let Err(e) = slint_build::compile_with_config(format!("../hv-app/ui/{ui}"), config) {
        panic!("compile ui/{ui}: {e}");
    }
}
