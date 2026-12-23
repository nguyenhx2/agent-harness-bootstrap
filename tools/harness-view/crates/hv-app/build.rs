//! On Windows, stamps the executable with its icon and version resource. The window itself is
//! compiled in `hv-ui`.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        res.set("ProductName", "Harness View");
        res.set("FileDescription", "Harness View");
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
