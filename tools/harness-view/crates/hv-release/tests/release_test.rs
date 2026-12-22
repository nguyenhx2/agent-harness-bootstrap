//! The acceptance check of slice C1 for the release tool: `hv-release verify` accepts what
//! `hv-release manifest` and `sign` wrote, with a key `hv-release keygen` made inside the test,
//! and refuses a missing target, a changed archive, a changed manifest and another key.

use std::path::Path;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_hv-release");
const V: &str = "2.0.0";
const INSTALLER: &str = "harness-view-2.0.0-x86_64-pc-windows-msvc-setup.exe";

fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(BIN);
    c.current_dir(dir).args(args).env_remove("MINISIGN_SECRET_KEY").env_remove("MINISIGN_PASSWORD");
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().expect("start hv-release")
}

fn ok(o: &Output) -> bool {
    if !o.status.success() {
        eprintln!("{}", String::from_utf8_lossy(&o.stderr));
    }
    o.status.success()
}

const TARGETS: [(&str, &str); 4] = [
    ("aarch64-apple-darwin", "tar.gz"),
    ("x86_64-apple-darwin", "tar.gz"),
    ("x86_64-pc-windows-msvc", "zip"),
    ("x86_64-unknown-linux-gnu", "tar.gz"),
];

/// An app archive the way the release job packs it: `harness-view-V-T/` holding both
/// executables, README.md and VERSION. `names` replaces the executables' names when given.
fn app_archive(t: &str, ext: &str, names: Option<&[&str]>) -> Vec<u8> {
    archive_in(&format!("harness-view-{V}-{t}"), t, ext, names)
}

fn archive_in(top: &str, t: &str, ext: &str, names: Option<&[&str]>) -> Vec<u8> {
    use std::io::Write;
    let x = if t.contains("windows") { ".exe" } else { "" };
    let exes = [format!("harness-view{x}"), format!("harness-view-app{x}")];
    let default: Vec<&str> = exes.iter().map(String::as_str).chain(["README.md", "VERSION"]).collect();
    let files: Vec<String> = names.unwrap_or(&default).iter().map(|n| format!("{top}/{n}")).collect();
    if ext == "zip" {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for f in &files {
            w.start_file(f.as_str(), opt).unwrap();
            w.write_all(f.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    } else {
        let mut b = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for f in &files {
            let mut h = tar::Header::new_gnu();
            h.set_size(f.len() as u64);
            h.set_mode(0o755);
            b.append_data(&mut h, f, f.as_bytes()).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap()
    }
}

fn asset(t: &str, ext: &str) -> String {
    format!("harness-view-{V}-{t}.{ext}")
}

fn portable_asset(t: &str, ext: &str) -> String {
    format!("harness-view-{V}-{t}-portable.{ext}")
}

/// The portable archive: the app's files and the marker, unless `marker` is false.
fn portable_archive(t: &str, ext: &str, marker: bool) -> Vec<u8> {
    let x = if t.contains("windows") { ".exe" } else { "" };
    let (cli, app) = (format!("harness-view{x}"), format!("harness-view-app{x}"));
    let mut names = vec![cli.as_str(), app.as_str(), "VERSION"];
    if marker {
        names.push("harness-view.portable");
    }
    archive_in(&format!("harness-view-{V}-{t}-portable"), t, ext, Some(&names))
}

/// A release folder with every download the release job publishes.
fn release(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    for (t, ext) in TARGETS {
        std::fs::write(dir.join(asset(t, ext)), app_archive(t, ext, None)).unwrap();
        std::fs::write(dir.join(portable_asset(t, ext)), portable_archive(t, ext, true)).unwrap();
    }
    std::fs::write(dir.join(INSTALLER), "setup").unwrap();
    for s in ["harness-bootstrap", "spec-builder", "agent-harness-bootstrap"] {
        std::fs::write(dir.join(format!("{s}-v{V}.zip")), format!("skill {s}")).unwrap();
        std::fs::write(dir.join(format!("{s}.zip")), format!("skill {s}")).unwrap();
    }
}

#[test]
fn verify_accepts_what_manifest_and_sign_wrote_and_nothing_else() {
    let root = std::env::temp_dir().join(format!("hv-release-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let rel = root.join("rel");
    release(&rel);
    std::fs::write(root.join("WITHDRAWN"), "# comment\n1.9.0\n").unwrap();

    // A throwaway key, password-protected like the real one.
    let pw = [("MINISIGN_PASSWORD", "test password")];
    assert!(ok(&run(&root, &["keygen", "--out", "key"], &pw)));
    let sk = std::fs::read_to_string(root.join("key")).unwrap();
    let pk = std::fs::read_to_string(root.join("key.pub")).unwrap();
    let pk = pk.lines().nth(1).unwrap().trim().to_string();
    assert!(!ok(&run(&root, &["keygen", "--out", "key"], &pw)), "keygen overwrote a key");

    let m = root.join("manifest.json");
    let ms = m.to_str().unwrap();
    assert!(ok(&run(&root, &["manifest", "--version", V, "--dir", rel.to_str().unwrap(), "--withdrawn", "WITHDRAWN", "-o", ms], &[])));
    let text = std::fs::read_to_string(&m).unwrap();
    assert!(text.contains("\"withdrawn\": [\n    \"1.9.0\"\n  ]"), "{text}");
    assert!(!text.contains("timestamp"), "the manifest carries a timestamp");
    let signing = [("MINISIGN_SECRET_KEY", sk.as_str()), ("MINISIGN_PASSWORD", "test password")];
    assert!(ok(&run(&root, &["sign", ms], &signing)));
    let sig = std::fs::read_to_string(root.join("manifest.json.minisig")).unwrap();
    assert!(!sig.contains("timestamp:"), "the signature carries a timestamp: {sig}");

    let verify = |extra: &[&str]| {
        let mut a = vec!["verify", ms, "--version", V, "--key", pk.as_str(), "--dir", rel.to_str().unwrap()];
        a.extend_from_slice(extra);
        ok(&run(&root, &a, &[]))
    };
    assert!(verify(&[]), "verify refused what sign wrote");

    // A wrong password does not sign.
    assert!(!ok(&run(&root, &["sign", ms], &[("MINISIGN_SECRET_KEY", sk.as_str()), ("MINISIGN_PASSWORD", "wrong")])));

    // An archive that changed after the manifest was written.
    let win = rel.join(format!("harness-view-{V}-x86_64-pc-windows-msvc.zip"));
    let good_win = std::fs::read(&win).unwrap();
    std::fs::write(&win, "changed").unwrap();
    assert!(!verify(&[]), "verify accepted a changed archive");
    std::fs::write(&win, &good_win).unwrap();
    assert!(verify(&[]));

    // A manifest changed after signing.
    std::fs::write(&m, text.replace("1.9.0", "1.9.1")).unwrap();
    assert!(!verify(&[]), "verify accepted a changed manifest");
    std::fs::write(&m, &text).unwrap();

    // Another tag, and a key that did not sign.
    let wrong_tag = run(&root, &["verify", ms, "--version", "2.0.1", "--key", pk.as_str()], &[]);
    assert!(!ok(&wrong_tag));
    let other = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
    assert!(!ok(&run(&root, &["verify", ms, "--key", other], &[])), "verify accepted another key");

    // A release with a target missing gets no manifest.
    std::fs::remove_file(rel.join(format!("harness-view-{V}-x86_64-apple-darwin.tar.gz"))).unwrap();
    assert!(!ok(&run(&root, &["manifest", "--version", V, "--dir", rel.to_str().unwrap(), "-o", "m2.json"], &[])));
    assert!(!root.join("m2.json").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// Review of #88, finding 2: an archive the client would refuse is never published, even when it
/// matches the manifest byte for byte. The client needs both executables, and macOS tar without
/// COPYFILE_DISABLE=1 adds `._` entries the client refuses.
#[test]
fn verify_runs_the_clients_entry_rules_on_every_app_archive() {
    let root = std::env::temp_dir().join(format!("hv-release-entries-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let pw = [("MINISIGN_PASSWORD", "test password")];
    std::fs::create_dir_all(&root).unwrap();
    assert!(ok(&run(&root, &["keygen", "--out", "key"], &pw)));
    let sk = std::fs::read_to_string(root.join("key")).unwrap();
    let pk = std::fs::read_to_string(root.join("key.pub")).unwrap().lines().nth(1).unwrap().trim().to_string();
    let signing = [("MINISIGN_SECRET_KEY", sk.as_str()), ("MINISIGN_PASSWORD", "test password")];
    let cases: [(&str, &str, &[&str]); 3] = [
        ("x86_64-pc-windows-msvc", "zip", &["harness-view.exe", "README.md", "VERSION"]),
        ("x86_64-unknown-linux-gnu", "tar.gz", &["harness-view", "README.md", "VERSION"]),
        ("aarch64-apple-darwin", "tar.gz", &["harness-view", "harness-view-app", "._harness-view", "VERSION"]),
    ];
    for (i, (t, ext, names)) in cases.iter().enumerate() {
        let rel = root.join(format!("rel{i}"));
        release(&rel);
        std::fs::write(rel.join(asset(t, ext)), app_archive(t, ext, Some(names))).unwrap();
        let m = root.join(format!("m{i}.json"));
        let ms = m.to_str().unwrap();
        assert!(ok(&run(&root, &["manifest", "--version", V, "--dir", rel.to_str().unwrap(), "-o", ms], &[])));
        assert!(ok(&run(&root, &["sign", ms], &signing)));
        let o = run(&root, &["verify", ms, "--version", V, "--key", pk.as_str(), "--dir", rel.to_str().unwrap()], &[]);
        assert!(!o.status.success(), "{t}: verify accepted an archive the client refuses ({names:?})");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains("the updater would refuse it"), "{t}: {err}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Finding 7: WITHDRAWN only ever grows. A release whose withdrawn list drops a version the last
/// published manifest withdrew gets no manifest.
#[test]
fn a_withdrawn_list_that_drops_an_entry_is_refused() {
    let root = std::env::temp_dir().join(format!("hv-release-withdrawn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let rel = root.join("rel");
    release(&rel);
    let prev = r#"{"artifacts": [], "schema": 1, "version": "1.9.0", "withdrawn": ["1.8.0", "1.8.1"]}"#;
    std::fs::write(root.join("previous.json"), prev).unwrap();
    let write = |withdrawn: &str| {
        std::fs::write(root.join("WITHDRAWN"), withdrawn).unwrap();
        let _ = std::fs::remove_file(root.join("m.json"));
        let args = ["manifest", "--version", V, "--dir", rel.to_str().unwrap(), "--withdrawn", "WITHDRAWN", "--previous", "previous.json", "-o", "m.json"];
        let o = run(&root, &args, &[]);
        (o.status.success(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let (good, err) = write("1.8.0\n");
    assert!(!good, "a list without 1.8.1 was accepted");
    assert!(err.contains("1.8.1") && !root.join("m.json").exists(), "{err}");
    assert!(write("1.8.0\n1.8.1\n1.9.0\n").0, "a list that keeps every entry and adds one was refused");
    let _ = std::fs::remove_dir_all(&root);
}

/// The client ignores a kind it does not know, so the release side is where a typo must stop:
/// such a manifest is not signed, and one that is signed anyway does not verify.
#[test]
fn a_kind_this_version_does_not_know_is_not_signed_and_does_not_verify() {
    let root = std::env::temp_dir().join(format!("hv-release-kind-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let pw = [("MINISIGN_PASSWORD", "test password")];
    assert!(ok(&run(&root, &["keygen", "--out", "key"], &pw)));
    let sk = std::fs::read_to_string(root.join("key")).unwrap();
    let pk = std::fs::read_to_string(root.join("key.pub")).unwrap().lines().nth(1).unwrap().trim().to_string();
    let signing = [("MINISIGN_SECRET_KEY", sk.as_str()), ("MINISIGN_PASSWORD", "test password")];
    let text = |kind: &str| {
        format!(
            r#"{{"artifacts": [{{"asset": "a.zip", "kind": "{kind}", "sha256": "{}", "size": 1, "target": "any"}}], "schema": 1, "version": "{V}", "withdrawn": []}}"#,
            "a".repeat(64)
        )
    };
    let refused = |o: &Output| {
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(!o.status.success() && err.contains("\"ap\" is not a kind"), "{err}");
    };
    std::fs::write(root.join("m.json"), text("app")).unwrap();
    assert!(ok(&run(&root, &["sign", "m.json"], &signing)));
    assert!(ok(&run(&root, &["verify", "m.json", "--key", &pk], &[])));
    std::fs::write(root.join("m.json"), text("ap")).unwrap();
    refused(&run(&root, &["sign", "m.json"], &signing));
    // Signed by another tool: verify refuses it on its own.
    let sk = minisign::SecretKeyBox::from_string(sk.trim()).unwrap().into_secret_key(Some("test password".into())).unwrap();
    let sig = minisign::sign(None, &sk, std::io::Cursor::new(text("ap")), Some("t"), Some("t")).unwrap();
    std::fs::write(root.join("m.json.minisig"), sig.into_string()).unwrap();
    refused(&run(&root, &["verify", "m.json", "--key", &pk], &[]));
    let _ = std::fs::remove_dir_all(&root);
}

/// Every download is in the manifest, or there is none: a missing installer or portable archive,
/// and a file the tool does not know, each stop it.
#[test]
fn the_manifest_lists_every_download_and_refuses_an_unknown_file() {
    let root = std::env::temp_dir().join(format!("hv-release-complete-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let rel = root.join("rel");
    release(&rel);
    let write = || {
        let o = run(&root, &["manifest", "--version", V, "--dir", rel.to_str().unwrap(), "-o", "m.json"], &[]);
        (o.status.success(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let (good, err) = write();
    assert!(good, "{err}");
    let text = std::fs::read_to_string(root.join("m.json")).unwrap();
    for e in std::fs::read_dir(&rel).unwrap() {
        let n = e.unwrap().file_name().to_string_lossy().into_owned();
        assert!(text.contains(&format!("\"asset\": \"{n}\"")), "{n} is not in the manifest");
    }
    for gone in [INSTALLER.to_string(), portable_asset("aarch64-apple-darwin", "tar.gz"), "spec-builder.zip".into()] {
        let kept = std::fs::read(rel.join(&gone)).unwrap();
        std::fs::remove_file(rel.join(&gone)).unwrap();
        let (good, err) = write();
        assert!(!good && err.contains(&gone), "a release without {gone} got a manifest: {err}");
        std::fs::write(rel.join(&gone), kept).unwrap();
    }
    std::fs::write(rel.join("extra.msi"), "x").unwrap();
    let (good, err) = write();
    assert!(!good && err.contains("extra.msi"), "an unlisted file went unnoticed: {err}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A portable archive without its marker is an ordinary copy under a misleading name, and an app
/// archive with the marker would turn installed copies portable.
#[test]
fn verify_requires_the_marker_in_the_portable_archive_and_only_there() {
    let root = std::env::temp_dir().join(format!("hv-release-portable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let pw = [("MINISIGN_PASSWORD", "test password")];
    assert!(ok(&run(&root, &["keygen", "--out", "key"], &pw)));
    let sk = std::fs::read_to_string(root.join("key")).unwrap();
    let pk = std::fs::read_to_string(root.join("key.pub")).unwrap().lines().nth(1).unwrap().trim().to_string();
    let signing = [("MINISIGN_SECRET_KEY", sk.as_str()), ("MINISIGN_PASSWORD", "test password")];
    let (t, ext) = ("x86_64-unknown-linux-gnu", "tar.gz");
    let marked = app_archive(t, ext, Some(&["harness-view", "harness-view-app", "harness-view.portable"]));
    for (i, (name, bytes, want)) in [
        (portable_asset(t, ext), portable_archive(t, ext, true), ""),
        (portable_asset(t, ext), portable_archive(t, ext, false), "not a portable archive"),
        (asset(t, ext), marked, "the updater would refuse it"),
    ]
    .into_iter()
    .enumerate()
    {
        let rel = root.join(format!("rel{i}"));
        release(&rel);
        std::fs::write(rel.join(&name), bytes).unwrap();
        let m = root.join(format!("m{i}.json"));
        let ms = m.to_str().unwrap();
        assert!(ok(&run(&root, &["manifest", "--version", V, "--dir", rel.to_str().unwrap(), "-o", ms], &[])));
        assert!(ok(&run(&root, &["sign", ms], &signing)));
        let o = run(&root, &["verify", ms, "--version", V, "--key", pk.as_str(), "--dir", rel.to_str().unwrap()], &[]);
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.success(), want.is_empty(), "case {i}: {err}");
        assert!(err.contains(want), "case {i}: {err}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
