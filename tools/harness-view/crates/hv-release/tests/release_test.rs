//! The acceptance check of slice C1 for the release tool: `hv-release verify` accepts what
//! `hv-release manifest` and `sign` wrote, with a key `hv-release keygen` made inside the test,
//! and refuses a missing target, a changed archive, a changed manifest and another key.

use std::path::Path;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_hv-release");
const V: &str = "2.0.0";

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

/// A release folder with every target's archive and both skill zips.
fn release(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    for (t, ext) in [
        ("aarch64-apple-darwin", "tar.gz"),
        ("x86_64-apple-darwin", "tar.gz"),
        ("x86_64-pc-windows-msvc", "zip"),
        ("x86_64-unknown-linux-gnu", "tar.gz"),
    ] {
        std::fs::write(dir.join(format!("harness-view-{V}-{t}.{ext}")), format!("archive {t}")).unwrap();
    }
    for s in ["harness-bootstrap", "spec-builder"] {
        std::fs::write(dir.join(format!("{s}-v{V}.zip")), format!("skill {s}")).unwrap();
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
    std::fs::write(&win, "changed").unwrap();
    assert!(!verify(&[]), "verify accepted a changed archive");
    std::fs::write(&win, "archive x86_64-pc-windows-msvc").unwrap();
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
