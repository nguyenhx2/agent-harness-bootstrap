//! hv-release: the release job's tool for the update manifest (ADR 0004, IMPLEMENTATION.md
//! section 11). Never shipped.
//!
//! ```text
//! hv-release manifest --version X.Y.Z --dir DIR [--withdrawn FILE] [--previous FILE] [-o manifest.json]
//!     write the manifest from the real files in DIR, one entry per published download: for each
//!     target the app archive and the portable one, the Windows installer, and the zips of
//!     scripts/package.py. Fails when one is missing or DIR holds a file it does not know, or when --previous (the last published manifest.json) withdrew a
//!     version the new list leaves out: WITHDRAWN only ever grows
//! hv-release sign FILE [--key-env NAME] [--password-env NAME]
//!     write FILE.minisig with the secret key in $NAME (default MINISIGN_SECRET_KEY, the
//!     contents of a minisign secret key file) and its password (default MINISIGN_PASSWORD)
//! hv-release verify FILE [--version X.Y.Z] [--key BASE64]... [--dir DIR]
//!     what the client does: signature (the keys compiled into hv-core unless --key is given),
//!     schema, tag; with --dir also every artifact's size and SHA-256, and every app archive
//!     against the client's own entry rules (hv_core::update::archive), so an archive the
//!     updater would refuse is never published
//! hv-release keygen --out FILE [--password-env NAME]
//!     a new Ed25519 key pair: FILE (secret, password-protected) and FILE.pub
//! ```

use anyhow::{bail, Context, Result};
use hv_core::update::{archive, manifest::is_semver, verify, Artifact, Manifest};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The four targets of ADR 0010; a release without an archive for each is refused.
const TARGETS: [&str; 4] = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"];
/// The skills, installed from the same manifest (ADR 0004 point 8).
const SKILLS: [&str; 2] = ["harness-bootstrap", "spec-builder"];
/// Both skills in one zip (scripts/package.py).
const BUNDLE: &str = "agent-harness-bootstrap";
/// The target with an installer (ADR 0010 point 3).
const INSTALLER_TARGET: &str = "x86_64-pc-windows-msvc";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("manifest") => manifest(&args[1..]),
        Some("sign") => sign(&args[1..]),
        Some("verify") => verify_cmd(&args[1..]),
        Some("keygen") => keygen(&args[1..]),
        _ => Err(anyhow::anyhow!("usage: hv-release manifest|sign|verify|keygen (see the top of src/main.rs)")),
    };
    if let Err(e) = result {
        eprintln!("hv-release: {e:#}");
        std::process::exit(1);
    }
}

/// `--name value` pairs and bare arguments.
struct Args {
    named: Vec<(String, String)>,
    bare: Vec<String>,
}

impl Args {
    fn parse(args: &[String]) -> Result<Args> {
        let (mut named, mut bare) = (Vec::new(), Vec::new());
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if a.starts_with('-') {
                let v = it.next().with_context(|| format!("{a} needs a value"))?;
                named.push((a.clone(), v.clone()));
            } else {
                bare.push(a.clone());
            }
        }
        Ok(Args { named, bare })
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.named.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
    fn all(&self, name: &str) -> Vec<String> {
        self.named.iter().filter(|(n, _)| n == name).map(|(_, v)| v.clone()).collect()
    }
    fn file(&self) -> Result<PathBuf> {
        self.bare.first().map(PathBuf::from).context("which file?")
    }
}

fn digest(path: &Path) -> Result<(String, u64)> {
    let mut f = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let k = std::io::Read::read(&mut f, &mut buf)?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
    Ok((h.finalize().iter().map(|b| format!("{b:02x}")).collect(), n))
}

/// The versions in a WITHDRAWN file.
fn withdrawn(path: Option<&str>) -> Result<Vec<String>> {
    let Some(p) = path else { return Ok(Vec::new()) };
    let text = std::fs::read_to_string(p).with_context(|| format!("read {p}"))?;
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if !is_semver(line) {
            bail!("{p}: {line:?} is not X.Y.Z");
        }
        out.push(line.to_string());
    }
    Ok(out)
}

fn manifest(args: &[String]) -> Result<()> {
    let a = Args::parse(args)?;
    let version = a.get("--version").context("--version is required")?;
    if !is_semver(version) {
        bail!("--version {version:?} is not X.Y.Z");
    }
    let dir = PathBuf::from(a.get("--dir").context("--dir is required")?);
    let mut artifacts = Vec::new();
    let mut add = |asset: String, kind: &str, target: &str| -> Result<()> {
        let path = dir.join(&asset);
        if !path.is_file() {
            bail!("{asset} is missing from {}", dir.display());
        }
        let (sha256, size) = digest(&path)?;
        artifacts.push(Artifact { asset, kind: kind.into(), sha256, size, target: target.into() });
        Ok(())
    };
    for t in TARGETS {
        let found: Vec<String> = ["zip", "tar.gz"]
            .iter()
            .map(|ext| format!("harness-view-{version}-{t}.{ext}"))
            .filter(|n| dir.join(n).is_file())
            .collect();
        let [asset] = found.as_slice() else { bail!("expected exactly one archive for {t} in {}, found {found:?}", dir.display()) };
        add(asset.clone(), "app", t)?;
        let ext = if asset.ends_with(".zip") { "zip" } else { "tar.gz" };
        add(format!("harness-view-{version}-{t}-portable.{ext}"), "portable", t)?;
    }
    add(format!("harness-view-{version}-{INSTALLER_TARGET}-setup.exe"), "installer", INSTALLER_TARGET)?;
    for s in SKILLS {
        add(format!("{s}-v{version}.zip"), "skill", "any")?;
        add(format!("{s}.zip"), "bundle", "any")?;
    }
    add(format!("{BUNDLE}-v{version}.zip"), "bundle", "any")?;
    add(format!("{BUNDLE}.zip"), "bundle", "any")?;
    // What is published is what is signed: a file nobody listed here is a mistake, not an extra.
    for e in std::fs::read_dir(&dir).with_context(|| format!("read {}", dir.display()))? {
        let name = e?.file_name().to_string_lossy().into_owned();
        if !artifacts.iter().any(|a| a.asset == name) {
            bail!("{} holds {name}, which is not a known release file; nothing would list it", dir.display());
        }
    }
    let m = Manifest { artifacts, schema: 1, version: version.into(), withdrawn: withdrawn(a.get("--withdrawn"))? };
    if let Some(prev) = a.get("--previous") {
        let bytes = std::fs::read(prev).with_context(|| format!("read {prev}"))?;
        let p = Manifest::parse(&bytes).map_err(|r| anyhow::anyhow!("{prev} is not a manifest: {r:?}"))?;
        let dropped: Vec<&String> = p.withdrawn.iter().filter(|v| !m.withdraws(v)).collect();
        if !dropped.is_empty() {
            bail!("release {} withdrew {dropped:?}, which the withdrawn list of {version} leaves out; WITHDRAWN only ever grows (an older signed manifest must never be the last word)", p.version);
        }
    }
    // What the client will read must be what was written: parse it back with the client's rules.
    let bytes = m.to_bytes();
    known_kinds(&Manifest::parse(&bytes).map_err(|r| anyhow::anyhow!("the manifest would be refused: {r:?}"))?)?;
    let out = a.get("-o").unwrap_or("manifest.json");
    std::fs::write(out, &bytes).with_context(|| format!("write {out}"))?;
    println!("hv-release: wrote {out} ({} artifacts, version {version})", m.artifacts.len());
    Ok(())
}

/// A release lists only kinds this version knows. The client ignores an unknown one, so without
/// this a mistyped `kind` would ship and the download it names would never be found.
fn known_kinds(m: &Manifest) -> Result<()> {
    match m.unknown_kind() {
        Some(a) => bail!("{}: {:?} is not a kind of artifact this version knows", a.asset, a.kind),
        None => Ok(()),
    }
}

fn secret(a: &Args) -> Result<minisign::SecretKey> {
    let key_env = a.get("--key-env").unwrap_or("MINISIGN_SECRET_KEY");
    let pw_env = a.get("--password-env").unwrap_or("MINISIGN_PASSWORD");
    let text = std::env::var(key_env).ok().filter(|v| !v.trim().is_empty()).with_context(|| format!("${key_env} is empty"))?;
    let sk_box = minisign::SecretKeyBox::from_string(text.trim()).map_err(|e| anyhow::anyhow!("${key_env}: {e}"))?;
    let password = std::env::var(pw_env).unwrap_or_default();
    let sk = if password.is_empty() { sk_box.into_unencrypted_secret_key() } else { sk_box.into_secret_key(Some(password)) };
    let sk = sk.map_err(|e| anyhow::anyhow!("the secret key does not open: {e}"))?;
    if sk.algorithm() != minisign::KeyAlgorithm::Ed25519 {
        bail!("the key is not Ed25519; the client (minisign-verify) verifies only Ed25519 signatures");
    }
    Ok(sk)
}

fn sign(args: &[String]) -> Result<()> {
    let a = Args::parse(args)?;
    let file = a.file()?;
    let bytes = std::fs::read(&file).with_context(|| format!("read {}", file.display()))?;
    let m = Manifest::parse(&bytes).map_err(|r| anyhow::anyhow!("not a manifest: {r:?}"))?;
    known_kinds(&m)?;
    let sk = secret(&a)?;
    // No timestamp in the trusted comment (repo invariant 4): the same manifest gets the same text.
    let comment = format!("harness-view {} manifest", m.version);
    let sig = minisign::sign(None, &sk, std::io::Cursor::new(&bytes), Some(&comment), Some("signature from the harness-view release key"))
        .map_err(|e| anyhow::anyhow!("sign: {e}"))?;
    let out = PathBuf::from(format!("{}.minisig", file.display()));
    std::fs::write(&out, sig.into_string()).with_context(|| format!("write {}", out.display()))?;
    println!("hv-release: wrote {}", out.display());
    Ok(())
}

fn verify_cmd(args: &[String]) -> Result<()> {
    let a = Args::parse(args)?;
    let file = a.file()?;
    let bytes = std::fs::read(&file).with_context(|| format!("read {}", file.display()))?;
    let sig_path = PathBuf::from(format!("{}.minisig", file.display()));
    let sig = std::fs::read(&sig_path).with_context(|| format!("read {}", sig_path.display()))?;
    let given = a.all("--key");
    let keys = if given.is_empty() { verify::pinned_keys() } else { given };
    let m = match a.get("--version") {
        Some(v) => verify::open(&bytes, &sig, &keys, v),
        None => verify::verify(&bytes, &sig, &keys).and_then(|_| Manifest::parse(&bytes)),
    }
    .map_err(|r| anyhow::anyhow!("refused: {}", r.describe()))?;
    known_kinds(&m)?;
    if let Some(dir) = a.get("--dir") {
        for art in &m.artifacts {
            let (sha256, size) = digest(&Path::new(dir).join(&art.asset))?;
            if sha256 != art.sha256 || size != art.size {
                bail!("{} does not match the manifest", art.asset);
            }
            let open = || std::fs::File::open(Path::new(dir).join(&art.asset));
            match art.kind.as_str() {
                "app" => archive::inspect(open()?, &art.asset, &art.target)
                    .map_err(|r| anyhow::anyhow!("{}: the updater would refuse it: {}", art.asset, r.describe()))?,
                "portable" => archive::inspect_portable(open()?, &art.asset, &art.target)
                    .map_err(|r| anyhow::anyhow!("{}: not a portable archive: {}", art.asset, r.describe()))?,
                _ => continue,
            };
        }
    }
    println!("hv-release: {} verifies ({} artifacts, version {})", file.display(), m.artifacts.len(), m.version);
    Ok(())
}

fn keygen(args: &[String]) -> Result<()> {
    let a = Args::parse(args)?;
    let out = PathBuf::from(a.get("--out").context("--out is required")?);
    if out.exists() {
        bail!("{} exists; refusing to overwrite a key", out.display());
    }
    let pw_env = a.get("--password-env").unwrap_or("MINISIGN_PASSWORD");
    let password = std::env::var(pw_env).ok().filter(|p| !p.is_empty()).with_context(|| format!("${pw_env} is empty; a release key needs a password"))?;
    let kp = minisign::KeyPair::generate_encrypted_keypair(minisign::KeyAlgorithm::Ed25519, Some(password))
        .map_err(|e| anyhow::anyhow!("keygen: {e}"))?;
    let sk = kp.sk.to_box(Some("harness-view release key")).map_err(|e| anyhow::anyhow!("{e}"))?.into_string();
    let pk = kp.pk.to_box().map_err(|e| anyhow::anyhow!("{e}"))?.into_string();
    std::fs::OpenOptions::new().write(true).create_new(true).open(&out).and_then(|mut f| std::io::Write::write_all(&mut f, sk.as_bytes()))?;
    std::fs::write(PathBuf::from(format!("{}.pub", out.display())), &pk)?;
    println!("hv-release: wrote {} and {}.pub\npublic key for crates/hv-core/src/update/keys.txt:\n{}", out.display(), out.display(), kp.pk.to_base64());
    Ok(())
}
