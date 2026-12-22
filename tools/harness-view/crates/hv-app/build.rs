//! Compiles the window (`ui/app.slint`) with the Japanese catalogue bundled, and on Windows
//! stamps the executable with its icon and version resource.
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

fn main() {
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let bundled = out_dir.join("i18n");
    joined_catalogues(std::path::Path::new("../../i18n"), &bundled);
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations(&bundled)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        // Element names for the UI behaviour tests (src/ui_tests.rs, Slint's ElementHandle):
        // debug and test builds only, so a release binary carries none of it.
        .with_debug_info(std::env::var("PROFILE").is_ok_and(|p| p == "debug"));
    println!("cargo:rerun-if-changed=../../i18n");
    println!("cargo:rerun-if-changed=../hv-core/src/view/cjk.rs");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PROFILE");
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        panic!("compile ui/app.slint: {e}");
    }

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        res.set("ProductName", "harness-view");
        res.set("FileDescription", "harness-view desktop app");
        res.set("CompanyName", "nguyenhx2");
        let license = std::env::var("CARGO_PKG_LICENSE").unwrap_or_default();
        if license.is_empty() {
            panic!("Cargo.toml has no `license`; refusing to stamp an unlicensed exe");
        }
        res.set("LegalCopyright", &format!("Licensed under {license}"));
        res.set("OriginalFilename", "harness-view-app.exe");
        if let Err(e) = res.compile() {
            // Same rule as the CLI's build.rs: a developer build may lose its icon, a release
            // build (HARNESS_VIEW_REQUIRE_RESOURCE) may not.
            if std::env::var_os("HARNESS_VIEW_REQUIRE_RESOURCE").is_some() {
                panic!("windows resource embedding failed, refusing to ship an unstamped exe: {e}");
            }
            println!("cargo:warning=windows resource not embedded ({e})");
        }
    }
}
