//! The acceptance test of slice C1 (IMPLEMENTATION.md section 10): against a release published
//! into a folder (`FolderFetch`, no socket), a good release installs and rolls back, and every
//! refusal of ADR 0004 leaves the installed copy byte for byte as it was and still working.
//!
//! The staged copy is a real `harness-view` (this crate's binary, copied into the sandbox), so the
//! version check runs a real process. The manifest is signed with a key generated inside the test;
//! no real key is involved anywhere.

use hv_core::testkit::Sandbox;
use hv_core::update::apply::FAIL_SWAP_AFTER;
use hv_core::update::fetch::FolderFetch;
use hv_core::update::{Artifact, Layout, Manifest, Phase, Problem, Refusal, State, Updater};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

const BIN: &str = env!("CARGO_BIN_EXE_harness-view");
const NEW: &str = hv_core::VERSION;
const OLD: &str = "1.0.0";
const TARGET: &str = "test-target";

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

struct Key {
    pk: minisign::PublicKey,
    sk: minisign::SecretKey,
}

impl Key {
    fn new() -> Key {
        let kp = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
        Key { pk: kp.pk, sk: kp.sk }
    }
    fn b64(&self) -> String {
        self.pk.to_base64()
    }
    fn sign(&self, bytes: &[u8]) -> String {
        minisign::sign(Some(&self.pk), &self.sk, std::io::Cursor::new(bytes), Some("test"), Some("test"))
            .unwrap()
            .into_string()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Zip,
    TarGz,
}

fn archive(format: Format, top: Option<&str>, files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let name = |n: &str| match top {
        Some(t) => format!("{t}/{n}"),
        None => n.to_string(),
    };
    match format {
        Format::Zip => {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (n, b) in files {
                w.start_file(name(n), opt).unwrap();
                w.write_all(b).unwrap();
            }
            w.finish().unwrap().into_inner()
        }
        Format::TarGz => {
            let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::none());
            let mut t = tar::Builder::new(gz);
            for (n, b) in files {
                let mut h = tar::Header::new_gnu();
                h.set_size(b.len() as u64);
                h.set_mode(0o755);
                h.set_entry_type(tar::EntryType::Regular);
                // set_path refuses `..`; write the raw name so hostile names can be tested.
                let raw = name(n);
                let field = &mut h.as_old_mut().name;
                field[..raw.len()].copy_from_slice(raw.as_bytes());
                h.set_cksum();
                t.append(&h, b.as_slice()).unwrap();
            }
            t.into_inner().unwrap().finish().unwrap()
        }
    }
}

/// The files of a good release archive, with the real harness-view as its CLI. Archives are
/// stored uncompressed: deflating a debug binary in a debug build is what would make this slow.
fn good_files() -> Vec<(&'static str, Vec<u8>)> {
    files_with(std::fs::read(BIN).unwrap())
}

/// The same files with a stand-in for the CLI, for refusals that come before the staged copy runs.
fn small_files() -> Vec<(&'static str, Vec<u8>)> {
    files_with(b"stand-in for harness-view".to_vec())
}

fn files_with(cli: Vec<u8>) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        (Box::leak(exe("harness-view").into_boxed_str()), cli),
        (Box::leak(exe("harness-view-app").into_boxed_str()), format!("app {NEW}").into_bytes()),
        ("README.md", format!("readme {NEW}").into_bytes()),
    ]
}

struct World {
    sb: Sandbox,
    key: Key,
    rel: PathBuf,
    layout: Layout,
}

impl World {
    fn new() -> World {
        let sb = Sandbox::new();
        let rel = sb.dir.join("release");
        let install = sb.dir.join("install");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::copy(BIN, install.join(exe("harness-view"))).unwrap();
        std::fs::write(install.join(exe("harness-view-app")), format!("app {OLD}")).unwrap();
        std::fs::write(install.join("README.md"), format!("readme {OLD}")).unwrap();
        let layout = Layout { install, work: sb.home.join("update") };
        World { sb, key: Key::new(), rel, layout }
    }

    fn asset(&self, version: &str, format: Format) -> String {
        let ext = if format == Format::Zip { "zip" } else { "tar.gz" };
        format!("harness-view-{version}-{TARGET}.{ext}")
    }

    /// Publish release `tag` with `bytes` as its archive. `edit` changes the manifest before it is
    /// signed, `tamper` the signed bytes after.
    fn publish(&self, tag: &str, format: Format, bytes: &[u8], edit: impl FnOnce(&mut Manifest), tamper: impl FnOnce(&mut Vec<u8>), signer: &Key) {
        let _ = std::fs::remove_dir_all(&self.rel);
        let dir = self.rel.join(format!("v{tag}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(self.rel.join("latest.json"), format!("{{\"tag_name\": \"v{tag}\", \"body\": \"Notes of {tag}\"}}")).unwrap();
        let asset = self.asset(tag, format);
        std::fs::write(dir.join(&asset), bytes).unwrap();
        let sha256: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
        let mut m = Manifest {
            artifacts: vec![Artifact { asset, kind: "app".into(), sha256, size: bytes.len() as u64, target: TARGET.into() }],
            schema: 1,
            version: tag.into(),
            withdrawn: vec![],
        };
        edit(&mut m);
        let mut mb = m.to_bytes();
        let sig = signer.sign(&mb);
        tamper(&mut mb);
        std::fs::write(dir.join("manifest.json"), &mb).unwrap();
        std::fs::write(dir.join("manifest.json.minisig"), sig).unwrap();
    }

    fn good(&self, format: Format) {
        let top = self.asset(NEW, format);
        let top = top.trim_end_matches(".zip").trim_end_matches(".tar.gz").to_string();
        self.publish(NEW, format, &archive(format, Some(&top), &good_files()), |_| {}, |_| {}, &self.key);
    }

    fn install(&self, current: &str) -> Result<String, Problem> {
        let fetch = FolderFetch::new(&self.rel);
        let up = Updater { fetch: &fetch, keys: vec![self.key.b64()], current: current.into(), target: Some(TARGET.into()) };
        up.install(&self.layout, &mut State::default(), &mut |_, _| {})
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(&self.layout.install)
            .unwrap()
            .map(|e| e.unwrap())
            .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
            .collect()
    }
}

fn version_of(dir: &Path) -> String {
    let out = std::process::Command::new(dir.join(exe("harness-view"))).arg("--version").output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn a_good_release_installs_and_rolls_back() {
    for format in [Format::Zip, Format::TarGz] {
        let w = World::new();
        w.good(format);
        let before = w.files();

        // The check offers it, verified.
        let fetch = FolderFetch::new(&w.rel);
        let up = Updater { fetch: &fetch, keys: vec![w.key.b64()], current: OLD.into(), target: Some(TARGET.into()) };
        match up.check(&mut State::default()) {
            Phase::Available(o) => {
                assert_eq!(o.version, NEW);
                assert!(!o.running_withdrawn);
            }
            other => panic!("expected an offer, got {other:?}"),
        }

        let mut state = State::default();
        assert_eq!(up.install(&w.layout, &mut state, &mut |_, _| {}), Ok(NEW.to_string()));
        let after = w.files();
        assert_eq!(after.get(&exe("harness-view-app")).map(Vec::as_slice), Some(format!("app {NEW}").as_bytes()));
        assert_eq!(after.get("README.md").map(Vec::as_slice), Some(format!("readme {NEW}").as_bytes()));
        assert!(after.keys().all(|k| !k.starts_with('.')), "a renamed-aside file was left: {:?}", after.keys());
        assert_eq!(version_of(&w.layout.install), format!("harness-view {NEW}"));
        assert_eq!(state.previous, OLD);
        assert!(w.layout.previous(OLD).join(exe("harness-view-app")).is_file(), "the old version was not kept");
        assert!(!w.layout.staging().exists(), "the staging folder was left behind");

        // Rollback puts the old files back, byte for byte.
        let up_new = Updater { current: NEW.into(), ..up };
        assert_eq!(up_new.rollback(&w.layout, &mut state), Ok(OLD.to_string()));
        assert_eq!(w.files(), before, "rollback did not restore the old copy");
        assert_eq!(state.previous, NEW, "the rolled-back version is not kept for a redo");
    }
}

/// Publish what `setup` writes, install, and require `want` with the installed copy untouched and
/// still starting.
fn refused(what: &str, current: &str, setup: impl FnOnce(&World), want: impl Fn(&Refusal) -> bool) {
    let w = World::new();
    setup(&w);
    let before = w.files();
    let got = w.install(current);
    match &got {
        Err(Problem::Refused(r)) if want(r) => {}
        other => panic!("{what}: expected the refusal, got {other:?}"),
    }
    assert_eq!(w.files(), before, "{what}: the installed copy changed");
    assert_eq!(version_of(&w.layout.install), format!("harness-view {NEW}"), "{what}: the installed copy no longer starts");
    assert!(!w.layout.previous(current).exists(), "{what}: a previous copy was kept for an install that did not happen");
    drop(w.sb);
}

fn top(w: &World, format: Format) -> String {
    w.asset(NEW, format).trim_end_matches(".zip").trim_end_matches(".tar.gz").to_string()
}

#[test]
fn a_flipped_manifest_byte_is_refused() {
    refused("flipped byte", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |_| {}, |b| {
            let i = b.iter().position(|&c| c == b'1').unwrap();
            b[i] = b'2';
        }, &w.key);
    }, |r| *r == Refusal::BadSignature);
}

#[test]
fn a_signature_by_another_key_is_refused() {
    refused("other key", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |_| {}, |_| {}, &Key::new());
    }, |r| *r == Refusal::BadSignature);
}

#[test]
fn no_pinned_key_refuses_everything() {
    let w = World::new();
    w.good(Format::Zip);
    let before = w.files();
    let fetch = FolderFetch::new(&w.rel);
    let up = Updater { fetch: &fetch, keys: vec![], current: OLD.into(), target: Some(TARGET.into()) };
    assert_eq!(up.install(&w.layout, &mut State::default(), &mut |_, _| {}), Err(Problem::Refused(Refusal::NoKey)));
    assert_eq!(w.files(), before);
}

#[test]
fn a_manifest_version_that_differs_from_the_tag_is_refused() {
    refused("version mismatch", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |m| m.version = "9.9.9".into(), |_| {}, &w.key);
    }, |r| matches!(r, Refusal::VersionMismatch { .. }));
}

#[test]
fn a_downgrade_is_refused() {
    refused("downgrade", "99.0.0", |w| w.good(Format::Zip), |r| matches!(r, Refusal::NotNewer { .. }));
}

#[test]
fn a_withdrawn_version_is_refused() {
    refused("withdrawn", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |m| m.withdrawn = vec![NEW.into()], |_| {}, &w.key);
    }, |r| matches!(r, Refusal::Withdrawn(_)));
}

#[test]
fn a_running_withdrawn_version_is_told_to_update() {
    let w = World::new();
    let a = archive(Format::Zip, None, &small_files());
    w.publish(NEW, Format::Zip, &a, |m| m.withdrawn = vec![OLD.into()], |_| {}, &w.key);
    let fetch = FolderFetch::new(&w.rel);
    let up = Updater { fetch: &fetch, keys: vec![w.key.b64()], current: OLD.into(), target: Some(TARGET.into()) };
    assert!(matches!(up.check(&mut State::default()), Phase::Available(o) if o.running_withdrawn));
}

#[test]
fn a_wrong_size_is_refused_both_ways() {
    refused("size too small", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |m| m.artifacts[0].size -= 1, |_| {}, &w.key);
    }, |r| matches!(r, Refusal::SizeMismatch { .. }));
    refused("size too large", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |m| m.artifacts[0].size += 1, |_| {}, &w.key);
    }, |r| matches!(r, Refusal::SizeMismatch { .. }));
}

#[test]
fn a_wrong_digest_is_refused() {
    refused("digest", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |m| m.artifacts[0].sha256 = "0".repeat(64), |_| {}, &w.key);
    }, |r| *r == Refusal::DigestMismatch);
}

#[test]
fn an_archive_with_an_extra_or_a_path_carrying_entry_is_refused() {
    for format in [Format::Zip, Format::TarGz] {
        for bad in ["notes.txt", "sub/README.md", "../README.md", "/etc/README.md", "..\\README.md"] {
            refused(bad, OLD, |w| {
                let mut files = small_files();
                files.push((bad, b"x".to_vec()));
                let t = top(w, format);
                w.publish(NEW, format, &archive(format, Some(&t), &files), |_| {}, |_| {}, &w.key);
            }, |r| matches!(r, Refusal::UnexpectedEntry(_)));
        }
        // An entry under another folder than the archive's own name.
        refused("other top folder", OLD, |w| {
            w.publish(NEW, format, &archive(format, Some("elsewhere"), &small_files()), |_| {}, |_| {}, &w.key);
        }, |r| matches!(r, Refusal::UnexpectedEntry(_)));
    }
}

#[test]
fn an_archive_without_both_executables_is_refused() {
    refused("missing app", OLD, |w| {
        let files: Vec<_> = small_files().into_iter().filter(|(n, _)| !n.starts_with("harness-view-app")).collect();
        w.publish(NEW, Format::Zip, &archive(Format::Zip, None, &files), |_| {}, |_| {}, &w.key);
    }, |r| matches!(r, Refusal::MissingFile(_)));
}

#[test]
fn a_staged_copy_that_reports_another_version_or_does_not_run_is_refused() {
    // The release says 99.0.0; the staged harness-view prints this build's version.
    refused("staged version", OLD, |w| {
        w.publish("99.0.0", Format::Zip, &archive(Format::Zip, None, &good_files()), |_| {}, |_| {}, &w.key);
    }, |r| matches!(r, Refusal::StagedVersion(_)));
    refused("staged not a program", OLD, |w| {
        let mut files = small_files();
        files[0].1 = b"not a program".to_vec();
        w.publish(NEW, Format::Zip, &archive(Format::Zip, None, &files), |_| {}, |_| {}, &w.key);
    }, |r| matches!(r, Refusal::StagedVersion(_)));
}

#[test]
fn a_failed_swap_puts_everything_back() {
    for after in [0, 1, 2] {
        let w = World::new();
        // Set while this test holds the sandbox lock, so no other test sees it.
        FAIL_SWAP_AFTER.store(after, Ordering::Relaxed);
        w.good(Format::Zip);
        let before = w.files();
        let got = w.install(OLD);
        FAIL_SWAP_AFTER.store(usize::MAX, Ordering::Relaxed);
        assert!(matches!(got, Err(Problem::Refused(Refusal::SwapFailed(_)))), "after {after}: {got:?}");
        assert_eq!(w.files(), before, "after {after}: the installed copy changed");
        assert_eq!(version_of(&w.layout.install), format!("harness-view {NEW}"));
    }
}

#[test]
fn a_release_without_this_target_is_refused() {
    refused("no artifact", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |m| m.artifacts[0].target = "other-target".into(), |_| {}, &w.key);
    }, |r| *r == Refusal::NoArtifact);
}

#[test]
fn an_oversized_manifest_is_refused_before_it_is_verified() {
    refused("oversized manifest", OLD, |w| {
        let a = archive(Format::Zip, None, &small_files());
        w.publish(NEW, Format::Zip, &a, |_| {}, |b| b.extend(std::iter::repeat_n(b' ', 300 * 1024)), &w.key);
    }, |r| *r == Refusal::TooLarge);
}

#[test]
fn rollback_without_a_kept_version_is_refused() {
    let w = World::new();
    let fetch = FolderFetch::new(&w.rel);
    let up = Updater { fetch: &fetch, keys: vec![w.key.b64()], current: NEW.into(), target: Some(TARGET.into()) };
    assert_eq!(up.rollback(&w.layout, &mut State::default()), Err(Problem::Refused(Refusal::NoPrevious)));
}

/// Slice C2: a skill is fetched only through the signed manifest of the app's own version, with
/// the same size and digest checks as the app itself.
#[test]
fn a_skill_comes_only_from_the_signed_manifest() {
    use hv_core::skills::{fetch_skill, SkillError};
    let w = World::new();
    let skill = archive(Format::Zip, Some("harness-bootstrap"), &[("SKILL.md", b"---\nversion: 1\n---\n".to_vec())]);
    let asset = format!("harness-bootstrap-v{NEW}.zip");
    let sha256: String = Sha256::digest(&skill).iter().map(|b| format!("{b:02x}")).collect();
    let publish = |signer: &Key| {
        let art = Artifact { asset: asset.clone(), kind: "skill".into(), sha256: sha256.clone(), size: skill.len() as u64, target: "any".into() };
        w.publish(NEW, Format::Zip, b"app", |m| m.artifacts.push(art), |_| {}, signer);
        std::fs::write(w.rel.join(format!("v{NEW}")).join(&asset), &skill).unwrap();
    };
    let fetch = FolderFetch::new(&w.rel);
    let up = Updater { fetch: &fetch, keys: vec![w.key.b64()], current: NEW.into(), target: Some(TARGET.into()) };
    let work = w.sb.home.join("skills");

    publish(&w.key);
    let got = fetch_skill(&up, "harness-bootstrap", &work).expect("a good skill zip is fetched");
    assert_eq!(std::fs::read(&got).unwrap(), skill);
    assert_eq!(
        fetch_skill(&up, "spec-builder", &work),
        Err(SkillError::Fetch(Problem::Refused(Refusal::NoArtifact))),
        "a skill the manifest does not list"
    );

    let mut flipped = skill.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 1;
    std::fs::write(w.rel.join(format!("v{NEW}")).join(&asset), &flipped).unwrap();
    assert_eq!(fetch_skill(&up, "harness-bootstrap", &work), Err(SkillError::Fetch(Problem::Refused(Refusal::DigestMismatch))));

    publish(&Key::new());
    assert_eq!(fetch_skill(&up, "harness-bootstrap", &work), Err(SkillError::Fetch(Problem::Refused(Refusal::BadSignature))));
}
