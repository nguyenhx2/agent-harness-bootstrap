//! The acceptance test of slice C1 (IMPLEMENTATION.md section 10): against a release published
//! into a folder (`FolderFetch`, no socket), a good release installs and rolls back, and every
//! refusal of ADR 0004 leaves the installed copy byte for byte as it was and still working.
//!
//! The staged copy is a real `harness-view` (this crate's binary, copied into the sandbox), so the
//! version check runs a real process. In a test build it prints the version in the `VERSION` file
//! beside it (`hv_core::version`), so one binary stands for the old release and the new one. The manifest is signed with a key generated inside the test;
//! no real key is involved anywhere.

use hv_core::testkit::Sandbox;
use hv_core::update::apply::{self, CRASH_AT, FAIL_RESTORE, FAIL_SWAP_AFTER};
use hv_core::update::fetch::FolderFetch;
use hv_core::update::{has_previous, Artifact, Kept, Layout, Manifest, OnDisk, Phase, Problem, Refusal, State, Updater};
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
        ("VERSION", format!("{NEW}\n").into_bytes()),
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
        std::fs::write(install.join("VERSION"), format!("{OLD}\n")).unwrap();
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

    /// Every file of the install folder but the lock.
    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(&self.layout.install)
            .unwrap()
            .map(|e| e.unwrap())
            .filter(|e| e.path().is_file() && e.path() != self.layout.lock_file())
            .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
            .collect()
    }
}

/// No `.hv-stage-*` folder is left in the install folder.
fn no_stage(w: &World) -> bool {
    std::fs::read_dir(&w.layout.install).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".hv-stage-"))
}

fn updater<'a>(w: &World, fetch: &'a FolderFetch, current: &str) -> Updater<'a> {
    Updater { fetch, keys: vec![w.key.b64()], current: current.into(), target: Some(TARGET.into()) }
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
        match up.check(&mut State::default(), OLD) {
            Phase::Available(o) => {
                assert_eq!(o.version, NEW);
                assert!(!o.over_withdrawn);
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
        assert_eq!(has_previous(&w.layout).as_deref(), Some(OLD));
        assert!(w.layout.previous(OLD).unwrap().join(exe("harness-view-app")).is_file(), "the old version was not kept");
        assert_eq!(Kept::load(&w.layout).unwrap().sha256.len(), 4, "the kept files' digests were not recorded");
        assert!(no_stage(&w), "a stage folder was left behind");

        // Rollback puts the old files back, byte for byte.
        let up_new = Updater { current: NEW.into(), ..up };
        assert_eq!(up_new.rollback(&w.layout, OLD), Ok(OLD.to_string()));
        assert_eq!(w.files(), before, "rollback did not restore the old copy");
        assert_eq!(has_previous(&w.layout).as_deref(), Some(NEW), "the rolled-back version is not kept for a redo");
    }
}

/// Publish what `setup` writes, install, and require `want` with the installed copy untouched and
/// still starting.
fn refused(what: &str, current: &str, setup: impl FnOnce(&World), want: impl Fn(&Refusal) -> bool) {
    let w = World::new();
    std::fs::write(w.layout.install.join("VERSION"), current).unwrap();
    setup(&w);
    let before = w.files();
    let got = w.install(current);
    match &got {
        Err(Problem::Refused(r)) if want(r) => {}
        other => panic!("{what}: expected the refusal, got {other:?}"),
    }
    assert_eq!(w.files(), before, "{what}: the installed copy changed");
    assert_eq!(version_of(&w.layout.install), format!("harness-view {current}"), "{what}: the installed copy no longer starts");
    assert!(!w.layout.previous(current).unwrap().exists(), "{what}: a previous copy was kept for an install that did not happen");
    assert!(no_stage(&w), "{what}: a stage folder was left behind");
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
    assert!(matches!(up.check(&mut State::default(), OLD), Phase::Available(o) if o.over_withdrawn));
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
        for bad in ["helper.dll", "sub/README.md", "../README.md", "/etc/README.md", "..\\README.md"] {
            refused(bad, OLD, |w| {
                let mut files = small_files();
                files.push((bad, b"x".to_vec()));
                let t = top(w, format);
                w.publish(NEW, format, &archive(format, Some(&t), &files), |_| {}, |_| {}, &w.key);
            }, |r| matches!(r, Refusal::UnexpectedEntry(_) | Refusal::UnknownProgram(_)));
        }
        // An entry under another folder than the archive's own name.
        refused("other top folder", OLD, |w| {
            w.publish(NEW, format, &archive(format, Some("elsewhere"), &small_files()), |_| {}, |_| {}, &w.key);
        }, |r| matches!(r, Refusal::UnexpectedEntry(_)));
    }
}

/// Forward compatibility: a later release may carry a file this version does not know. It installs,
/// and the file never reaches the install folder.
#[test]
fn an_unknown_plain_file_does_not_stop_an_update_and_is_not_installed() {
    let w = World::new();
    let mut files = good_files();
    files.push(("notes.txt", b"later".to_vec()));
    let format = Format::Zip;
    w.publish(NEW, format, &archive(format, Some(&top(&w, format)), &files), |_| {}, |_| {}, &w.key);
    assert_eq!(w.install(OLD), Ok(NEW.to_string()));
    assert_eq!(version_of(&w.layout.install), format!("harness-view {NEW}"));
    assert!(!w.files().contains_key("notes.txt"));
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
        assert_eq!(version_of(&w.layout.install), format!("harness-view {OLD}"));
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
    assert_eq!(up.rollback(&w.layout, ""), Err(Problem::Refused(Refusal::NoPrevious)));
}

/// Slice C2: a skill is fetched only through the signed manifest of the app's own version, with
/// the same size and digest checks as the app itself.
#[test]
fn a_skill_comes_only_from_the_signed_manifest() {
    use hv_core::skills::{fetch_skill, SkillError};
    let w = World::new();
    let skill = archive(Format::Zip, Some("harness-bootstrap"), &[("SKILL.md", b"---\nversion: 1\n---\n".to_vec())]);
    let asset = "harness-bootstrap.zip".to_string();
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

/// Review of #88, finding 4: the verified archive is unpacked through the handle it was checked
/// through. A process that swaps the file at its path after the check changes nothing.
#[test]
fn an_archive_swapped_after_its_check_is_never_read_back() {
    let w = World::new();
    w.good(Format::Zip);
    let t = top(&w, Format::Zip);
    let mut evil = good_files();
    evil[2].1 = b"readme swapped in".to_vec();
    let evil = archive(Format::Zip, Some(&t), &evil);
    let asset = w.asset(NEW, Format::Zip);
    let (install, work) = (w.layout.install.clone(), w.layout.work.clone());
    let mut swapped = false;
    let mut progress = |done: u64, total: u64| {
        if done != total || swapped {
            return;
        }
        // Wherever the download landed, replace the file at that path, as another process could.
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&install).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
        dirs.push(work.join("download"));
        for d in dirs {
            let at = d.join(&asset);
            if at.is_file() {
                let tmp = d.join("swap.tmp");
                std::fs::write(&tmp, &evil).unwrap();
                std::fs::rename(&tmp, &at).expect("the swap itself must work for this test to mean anything");
                swapped = true;
            }
        }
    };
    let fetch = FolderFetch::new(&w.rel);
    let got = updater(&w, &fetch, OLD).install(&w.layout, &mut State::default(), &mut progress);
    assert!(swapped, "the downloaded archive was not found to swap");
    assert_eq!(got, Ok(NEW.to_string()));
    assert_eq!(w.files().get("README.md").map(Vec::as_slice), Some(format!("readme {NEW}").as_bytes()), "the swapped archive was installed");
}

/// Finding 4: a kept copy that changed since it was kept is not installed by a rollback.
#[test]
fn a_rollback_refuses_a_kept_copy_that_changed() {
    let w = World::new();
    w.good(Format::Zip);
    let fetch = FolderFetch::new(&w.rel);
    let mut state = State::default();
    assert_eq!(updater(&w, &fetch, OLD).install(&w.layout, &mut state, &mut |_, _| {}), Ok(NEW.to_string()));
    let installed = w.files();
    std::fs::write(w.layout.previous(OLD).unwrap().join(exe("harness-view-app")), b"changed while kept").unwrap();
    assert_eq!(updater(&w, &fetch, NEW).rollback(&w.layout, OLD), Err(Problem::Refused(Refusal::DigestMismatch)));
    assert_eq!(w.files(), installed, "a refused rollback changed the installed copy");
    assert!(no_stage(&w));
}

/// Finding 4: the version in kept.json becomes a path component only when it is X.Y.Z.
#[test]
fn a_previous_that_is_not_a_version_is_never_a_path() {
    let w = World::new();
    let fetch = FolderFetch::new(&w.rel);
    let escape = w.layout.install.join("elsewhere");
    std::fs::create_dir_all(&escape).unwrap();
    for f in [exe("harness-view"), exe("harness-view-app")] {
        std::fs::write(escape.join(&f), b"x").unwrap();
    }
    let digests = [exe("harness-view"), exe("harness-view-app")].map(|n| (n.clone(), apply::sha256_file(&escape.join(&n)).unwrap()));
    let kept = Kept { version: "../elsewhere".into(), sha256: digests.into_iter().collect() };
    std::fs::create_dir_all(w.layout.install.join(".hv-previous")).unwrap();
    std::fs::write(w.layout.install.join(".hv-previous").join("kept.json"), serde_json::to_vec(&kept).unwrap()).unwrap();
    assert_eq!(has_previous(&w.layout), None);
    let before = w.files();
    assert_eq!(updater(&w, &fetch, NEW).rollback(&w.layout, ""), Err(Problem::Refused(Refusal::NoPrevious)));
    assert_eq!(w.files(), before);
}

/// Finding 6: a crash between renaming a file aside and moving the new one in leaves the old copy
/// as `.<name>.hv-old`; the next start puts it back instead of deleting the only copy.
#[test]
fn an_interrupted_swap_is_repaired_on_the_next_start() {
    let w = World::new();
    let before = w.files();
    let app = exe("harness-view-app");
    std::fs::rename(w.layout.install.join(&app), w.layout.install.join(format!(".{app}.hv-old"))).unwrap();
    apply::remove_old_copies(&w.layout);
    assert_eq!(w.files(), before, "the orphaned old copy was not put back");
}

/// Finding 6: when an old file cannot be put back after a failed swap, the error says so and the
/// old file is kept for the next start, which restores it.
#[test]
fn a_failed_restore_is_reported_and_repaired_later() {
    let w = World::new();
    FAIL_SWAP_AFTER.store(1, Ordering::Relaxed);
    FAIL_RESTORE.store(true, Ordering::Relaxed);
    w.good(Format::Zip);
    let before = w.files();
    let got = w.install(OLD);
    FAIL_SWAP_AFTER.store(usize::MAX, Ordering::Relaxed);
    FAIL_RESTORE.store(false, Ordering::Relaxed);
    match &got {
        Err(Problem::Refused(Refusal::SwapFailed(why))) => assert!(why.contains("was not put back"), "the stuck file is not named: {why}"),
        other => panic!("expected a failed swap, got {other:?}"),
    }
    assert!(w.layout.install.join(format!(".{}.hv-old", exe("harness-view"))).is_file(), "the old copy was not kept");
    apply::remove_old_copies(&w.layout);
    assert_eq!(w.files(), before);
}

/// Finding 6: the CLI and the app never update one copy at once.
#[test]
fn an_update_while_another_runs_is_refused() {
    let w = World::new();
    w.good(Format::Zip);
    let before = w.files();
    let held = apply::lock(&w.layout).unwrap();
    assert!(matches!(apply::lock(&w.layout), Err(Refusal::Busy)));
    assert_eq!(w.install(OLD), Err(Problem::Refused(Refusal::Busy)));
    let fetch = FolderFetch::new(&w.rel);
    assert_eq!(updater(&w, &fetch, NEW).rollback(&w.layout, ""), Err(Problem::Refused(Refusal::Busy)));
    assert_eq!(w.files(), before);
    drop(held);
    assert_eq!(w.install(OLD), Ok(NEW.to_string()), "the lock was not released");
}

/// Finding 3: signatures never expire, so once a newer verified manifest was seen, an older one
/// (served again from an old release) is refused, and what any manifest withdrew stays withdrawn.
#[test]
fn an_older_signed_manifest_is_not_installed_after_a_newer_one() {
    let w = World::new();
    let fetch = FolderFetch::new(&w.rel);
    let mut state = State::default();
    w.publish("99.0.0", Format::Zip, &archive(Format::Zip, None, &small_files()), |_| {}, |_| {}, &w.key);
    assert!(matches!(updater(&w, &fetch, OLD).check(&mut state, OLD), Phase::Available(o) if o.version == "99.0.0"));
    assert_eq!(state.newest_seen, "99.0.0");
    w.good(Format::Zip);
    let before = w.files();
    let got = updater(&w, &fetch, OLD).install(&w.layout, &mut state, &mut |_, _| {});
    assert!(matches!(got, Err(Problem::Refused(Refusal::Superseded { .. }))), "{got:?}");
    assert_eq!(w.files(), before);
    // The remembered state is on disk, so a restart refuses it too.
    assert_eq!(State::load(&w.layout).newest_seen, "99.0.0");

    // Even a process that knows nothing yet learns it from the file; without the file, the
    // withdrawal alone decides.
    let got = updater(&w, &fetch, OLD).install(&w.layout, &mut State::default(), &mut |_, _| {});
    assert!(matches!(got, Err(Problem::Refused(Refusal::Superseded { .. }))), "{got:?}");
    std::fs::remove_file(w.layout.state_file()).unwrap();
    let mut state = State { withdrawn_seen: vec![NEW.into()], ..State::default() };
    let got = updater(&w, &fetch, OLD).install(&w.layout, &mut state, &mut |_, _| {});
    assert_eq!(got, Err(Problem::Refused(Refusal::Withdrawn(NEW.into()))), "a version an earlier manifest withdrew was installed");
    assert_eq!(w.files(), before);
}

/// An update keeps the mode it finds (ADR 0010 point 11). Both directions, with the same archive:
/// a portable copy keeps its marker, its data and its state through an update and a rollback; an
/// installed copy (the installer's `unins000.*` beside the executables) gets no marker, and the
/// uninstaller's files stay as they were.
#[test]
fn an_update_keeps_the_mode_and_the_data_of_the_copy() {
    use hv_core::paths::{PORTABLE_DATA, PORTABLE_MARKER};
    for portable in [true, false] {
        let mut w = World::new();
        let dir = w.layout.install.clone();
        let mine: Vec<(PathBuf, &[u8])> = if portable {
            w.layout.work = dir.join(PORTABLE_DATA).join("update");
            vec![
                (dir.join(PORTABLE_MARKER), b"my own words"),
                (dir.join(PORTABLE_DATA).join("config.json"), b"{\"theme\": \"dark\"}"),
                (dir.join(PORTABLE_DATA).join("ops-log").join("a.jsonl"), b"{}\n"),
            ]
        } else {
            vec![(dir.join("unins000.exe"), b"uninstaller"), (dir.join("unins000.dat"), b"what it laid down")]
        };
        for (path, body) in &mine {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        let kept = |when: &str| {
            for (path, body) in &mine {
                assert_eq!(std::fs::read(path).ok().as_deref(), Some(*body), "{} changed by {when} (portable: {portable})", path.display());
            }
            assert_eq!(dir.join(PORTABLE_MARKER).exists(), portable, "{when} changed the mode");
            assert_eq!(dir.join(PORTABLE_DATA).exists(), portable, "{when} made or removed a portable data folder");
        };
        w.good(Format::Zip);
        let fetch = FolderFetch::new(&w.rel);
        let up = updater(&w, &fetch, OLD);
        let mut state = State::default();
        assert_eq!(up.install(&w.layout, &mut state, &mut |_, _| {}), Ok(NEW.to_string()));
        assert_eq!(version_of(&dir), format!("harness-view {NEW}"));
        kept("the update");
        assert!(w.layout.state_file().is_file(), "the update's own state is not in this copy's data folder");
        let up_new = Updater { current: NEW.into(), ..up };
        assert_eq!(up_new.rollback(&w.layout, OLD), Ok(OLD.to_string()));
        kept("the rollback");

        // The archive a release publishes carries the marker: it installs, and the mode stays.
        let top = w.asset(NEW, Format::Zip).trim_end_matches(".zip").to_string();
        let mut files = good_files();
        files.push((PORTABLE_MARKER, b"x".to_vec()));
        w.publish(NEW, Format::Zip, &archive(Format::Zip, Some(&top), &files), |_| {}, |_| {}, &w.key);
        assert_eq!(updater(&w, &fetch, OLD).install(&w.layout, &mut State::default(), &mut |_, _| {}), Ok(NEW.to_string()));
        assert_eq!(version_of(&dir), format!("harness-view {NEW}"));
        kept("an update from the portable download");
    }
}

/// A stage with the new release's files, one of which (LICENSE) the installed copy lacks.
fn stage(w: &World) -> (PathBuf, Vec<String>) {
    let staged = w.sb.dir.join("staged");
    let _ = std::fs::remove_dir_all(&staged);
    std::fs::create_dir_all(&staged).unwrap();
    let mut names = Vec::new();
    for (n, b) in good_files().into_iter().chain([("LICENSE", b"licence".to_vec())]) {
        std::fs::write(staged.join(n), b).unwrap();
        names.push(n.to_string());
    }
    #[cfg(unix)]
    std::fs::set_permissions(staged.join("harness-view"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    (staged, names)
}

/// Run `f` with a crash at step `at`; whether it crashed.
fn crashes(at: usize, f: impl FnOnce()) -> bool {
    CRASH_AT.store(at, Ordering::Relaxed);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    CRASH_AT.store(usize::MAX, Ordering::Relaxed);
    if let Err(p) = r {
        assert_eq!(p.downcast_ref::<&str>(), Some(&"injected crash"), "another panic");
        return true;
    }
    false
}

/// Design review of 2.0, finding 2. An update cut short anywhere is repaired by the next start,
/// through the real path: a real harness-view in the install folder, which finds its own copy
/// (`layout_for_this_copy`) even while an executable is missing. The result is wholly the old
/// version or wholly the new one, never a new command line beside an old app, and at every crash
/// point at least one executable is there to be started.
#[test]
fn an_update_cut_short_at_any_point_is_repaired_by_the_next_start() {
    let (mut old_back, mut new_kept, mut one_missing) = (0, 0, 0);
    for at in 0.. {
        let w = World::new();
        let before = w.files();
        let (staged, names) = stage(&w);
        let after: BTreeMap<String, Vec<u8>> = names.iter().map(|n| (n.clone(), std::fs::read(staged.join(n)).unwrap())).collect();
        let crashed = crashes(at, || apply::apply(&w.layout, &staged, &names, NEW, OLD).unwrap());
        let there = [exe("harness-view"), exe("harness-view-app")].iter().filter(|n| w.layout.install.join(n).is_file()).count();
        assert!(there > 0, "crash {at}: nothing is left to start");
        one_missing += usize::from(there == 1);
        // Without a kept version the start repairs, and `--rollback` then has nothing to do.
        let _ = std::fs::remove_dir_all(w.layout.install.join(".hv-previous"));
        // Started under another name, so that it can stand for whichever executable is there.
        let starter = w.layout.install.join(exe("starter"));
        std::fs::copy(BIN, &starter).unwrap();
        let out = std::process::Command::new(&starter).arg("update").arg("--rollback").env_remove("HARNESS_VIEW_NO_UPDATE").output().unwrap();
        std::fs::remove_file(&starter).unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!said.contains("cannot replace its own files"), "crash {at}: the copy was not recognised");
        let now = w.files();
        if now == before {
            old_back += 1;
        } else {
            assert!(now == after, "crash {at}: neither the old version nor the new one ({:?})\n{said}", now.keys());
            new_kept += 1;
        }
        if !crashed {
            break;
        }
    }
    assert!(old_back > 9 && new_kept > 0 && one_missing > 1, "the crashes did not cover the swap: {old_back} {new_kept} {one_missing}");
}

/// The repair itself can be cut short, and the start after that finishes it.
#[test]
fn a_repair_cut_short_is_finished_by_the_start_after_it() {
    // A new command line beside the old app, no app at all, and everything placed but not finished.
    for first in [2, 3, 9] {
        for at in 0.. {
            let w = World::new();
            let before = w.files();
            let (staged, names) = stage(&w);
            assert!(crashes(first, || apply::apply(&w.layout, &staged, &names, NEW, OLD).unwrap()));
            let crashed = crashes(at, || apply::remove_old_copies(&w.layout));
            apply::remove_old_copies(&w.layout);
            assert!(w.files() == before, "crash {first}, then {at}: {:?}", w.files().keys());
            if !crashed {
                assert!(at > 0, "the repair has no crash point");
                break;
            }
        }
    }
}

/// Design review of 2.0, finding 3. The app is open at 1.0.0 while `harness-view update --apply`
/// installs the new version. The app must see what is installed: it reports the version, replaces
/// nothing, and the rollback copy stays 1.0.0 instead of becoming the new version itself.
#[test]
fn an_app_open_across_an_update_by_the_command_line_does_not_install_it_again() {
    let w = World::new();
    w.good(Format::Zip);
    let fetch = FolderFetch::new(&w.rel);
    let app = updater(&w, &fetch, OLD);
    let mut app_state = State::load(&w.layout);
    assert!(matches!(app.check(&mut app_state, OLD), Phase::Available(_)));
    app_state.save(&w.layout);

    assert_eq!(updater(&w, &fetch, OLD).install(&w.layout, &mut State::load(&w.layout), &mut |_, _| {}), Ok(NEW.to_string()));
    let installed = w.files();
    let kept = Kept::load(&w.layout).unwrap();

    let mut disk = OnDisk::new(Some(w.layout.install.clone()), OLD);
    assert!(disk.look() && disk.version == NEW && !disk.look(), "the app does not see what is installed");
    assert_eq!(app.check(&mut app_state, &disk.version), Phase::Installed { version: NEW.into() });
    app_state.save(&w.layout);
    let mut downloaded = false;
    // Not only a button that is gone: the updater itself refuses it.
    let again = app.install(&w.layout, &mut app_state, &mut |_, _| downloaded = true);
    assert_eq!(again, Err(Problem::Refused(Refusal::AlreadyInstalled(NEW.into()))));
    assert!(!downloaded, "the installed version was downloaded again");
    assert!(w.files() == installed, "the installed files changed");
    assert_eq!(Kept::load(&w.layout), Some(kept), "the rollback copy changed");
    assert_eq!(app.rollback(&w.layout, OLD), Ok(OLD.to_string()));
    assert_eq!(version_of(&w.layout.install), format!("harness-view {OLD}"));

    // The app still offers "Go back to 1.0.0", but the command line went back already: what is
    // kept now is the new version, and going "back" to it is not what was asked for.
    let files = w.files();
    assert_eq!(app.rollback(&w.layout, OLD), Ok(OLD.to_string()));
    assert_eq!(app.rollback(&w.layout, "0.9.0"), Err(Problem::Refused(Refusal::NoPrevious)));
    assert!(w.files() == files, "a rollback nobody asked for was made");
}

/// Issue #113: what a check says while another version than the running one is on disk. The newer of
/// the two is what a release is compared with, for its age and for its withdrawal.
#[test]
fn a_check_compares_with_the_installed_version_when_that_is_newer() {
    let w = World::new();
    let fetch = FolderFetch::new(&w.rel);
    let publish = |tag: &str, withdrawn: &[&str]| {
        w.publish(tag, Format::Zip, b"app", |m| m.withdrawn = withdrawn.iter().map(|v| v.to_string()).collect(), |_| {}, &w.key);
    };
    let check = |running: &str, installed: &str| updater(&w, &fetch, running).check(&mut State::default(), installed);
    let version = "3.0.2".to_string();
    publish("3.0.2", &[]);
    assert!(matches!(check("3.0.0", "3.0.0"), Phase::Available(o) if o.over == "3.0.0"));
    assert_eq!(check("3.0.0", "3.0.2"), Phase::Installed { version: version.clone() });
    // An older release than the installed one is nothing new either.
    assert_eq!(check("3.0.0", "3.0.9"), Phase::Installed { version: "3.0.9".into() });
    // Rolled back: the version that runs is not offered again at once, one after it is.
    assert_eq!(check("3.0.2", "3.0.0"), Phase::RolledBack { version: "3.0.0".into() });
    assert_eq!(check("3.0.2", "3.0.2"), Phase::UpToDate { latest: version });
    publish("3.0.3", &["3.0.2"]);
    for (running, installed) in [("3.0.0", "3.0.2"), ("3.0.2", "3.0.0")] {
        match check(running, installed) {
            Phase::Available(o) => assert_eq!((o.version.as_str(), o.over.as_str(), o.over_withdrawn), ("3.0.3", "3.0.2", true)),
            other => panic!("{running} with {installed} installed: {other:?}"),
        }
    }
    // Withdrawn itself, it is refused, and the older one goes on waiting for its restart.
    publish("3.0.3", &["3.0.3"]);
    assert_eq!(check("3.0.0", "3.0.2"), Phase::Failed(Problem::Refused(Refusal::Withdrawn("3.0.3".into()))));
}

/// While the files are being replaced they are of two versions: nothing is read from them then.
#[test]
fn a_swap_under_way_is_not_read_as_an_installed_version() {
    let w = World::new();
    let mut disk = OnDisk::new(Some(w.layout.install.clone()), NEW);
    std::fs::write(w.layout.install.join(".hv-swap"), "{}").unwrap();
    assert!(!disk.look() && disk.version == NEW);
    std::fs::remove_file(w.layout.install.join(".hv-swap")).unwrap();
    assert!(disk.look() && disk.version == OLD, "not looked at again once the swap was over");
    // A command line that does not answer: the VERSION file beside it, never the running version.
    std::fs::write(w.layout.install.join(exe("harness-view")), "not a program").unwrap();
    std::fs::write(w.layout.install.join("VERSION"), "1.0.1\n").unwrap();
    assert!(disk.look() && disk.version == "1.0.1");
}

/// Issue #113: Windows' list of apps names the version that is installed, after the installer's.
#[cfg(windows)]
#[test]
fn windows_lists_the_version_an_update_and_a_rollback_leave() {
    use hv_core::update::listed::registry::private::Listed;
    let w = World::new();
    w.good(Format::Zip);
    let list = Listed::new(&w.sb.dir.join("hive"), &w.layout.install, OLD);
    assert_eq!(w.install(OLD), Ok(NEW.to_string()));
    assert_eq!(list.version(), NEW);
    let fetch = FolderFetch::new(&w.rel);
    assert_eq!(updater(&w, &fetch, NEW).rollback(&w.layout, OLD), Ok(OLD.to_string()));
    assert_eq!(list.version(), OLD);
    // An update that was refused leaves the list alone.
    w.publish("99.0.0", Format::Zip, b"no archive", |_| {}, |_| {}, &w.key);
    assert!(w.install(OLD).is_err());
    assert_eq!(list.version(), OLD);
}

/// The same finding for what the checks have seen: a process saves what it learned and keeps what
/// others saved meanwhile.
#[test]
fn two_processes_saving_their_state_lose_nothing() {
    let w = World::new();
    let mut app = State { newest_seen: "2.0.0".into(), etag: "a".into(), checked_at: 5, ..State::default() };
    let mut cli = State::load(&w.layout);
    cli.newest_seen = "2.2.0".into();
    cli.withdrawn_seen = vec!["2.0.0".into()];
    cli.checked_at = 9;
    cli.save(&w.layout);
    app.withdrawn_seen = vec!["2.1.0".into()];
    app.save(&w.layout);
    let disk = State::load(&w.layout);
    assert_eq!((disk.newest_seen.as_str(), disk.checked_at), ("2.2.0", 9));
    assert_eq!(disk.withdrawn_seen, ["2.0.0", "2.1.0"]);
    assert_eq!(app, disk, "the process does not know what it just read");
}

#[test]
fn only_the_version_just_replaced_is_kept() {
    let w = World::new();
    w.good(Format::Zip);
    let kept = w.layout.install.join(".hv-previous");
    for old in ["0.8.0", "0.9.0"] {
        std::fs::create_dir_all(kept.join(old)).unwrap();
        std::fs::write(kept.join(old).join("README.md"), "old").unwrap();
    }
    assert_eq!(w.install(OLD), Ok(NEW.to_string()));
    let mut there: Vec<String> = std::fs::read_dir(&kept).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    there.sort();
    assert_eq!(there, [OLD, "kept.json"]);
}

/// When the replaced version cannot be kept the update still counts, and nothing offers a rollback.
#[test]
fn a_version_that_could_not_be_kept_is_not_offered() {
    let w = World::new();
    w.good(Format::Zip);
    std::fs::write(w.layout.install.join(".hv-previous"), "in the way").unwrap();
    assert_eq!(w.install(OLD), Ok(NEW.to_string()));
    assert_eq!(has_previous(&w.layout), None);
}

#[test]
fn a_failed_check_does_not_count_as_the_last_one() {
    let w = World::new();
    let fetch = FolderFetch::new(&w.rel);
    let mut state = State { checked_at: 5, ..State::default() };
    assert!(matches!(updater(&w, &fetch, OLD).check(&mut state, OLD), Phase::Failed(_)));
    assert_eq!(state.checked_at, 5);
    w.good(Format::Zip);
    assert!(matches!(updater(&w, &fetch, OLD).check(&mut state, OLD), Phase::Available(_)));
    assert!(state.checked_at > 5);
}
