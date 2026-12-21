//! Compiles the window (`ui/app.slint`) with the Japanese catalogue bundled, and on Windows
//! stamps the executable with its icon and version resource.
//!
//! Translations: `tools/harness-view/i18n/<lang>/LC_MESSAGES/harness-view-app.po`, bundled, with no
//! per-component context, so Rust (`hv_core::i18n`) looks up the same msgids (ADR 0003).

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("../../i18n")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        // Element names for the UI behaviour tests (src/ui_tests.rs, Slint's ElementHandle):
        // debug and test builds only, so a release binary carries none of it.
        .with_debug_info(std::env::var("PROFILE").is_ok_and(|p| p == "debug"));
    println!("cargo:rerun-if-changed=../../i18n");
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
