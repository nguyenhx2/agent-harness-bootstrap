// Adapted from ccsk (MIT), src/update.rs (is_newer, is_skipped, the check and download flow).
//! The verified self-update (ADR 0004). One thing is trusted: `manifest.json`, signed with
//! minisign by the release job. GitHub's own asset digests, `.sha256` files and anything in the
//! release notes are never consulted.
//!
//! The order of checks, each fatal (ADR 0004 point 3), and where each one lives:
//!
//! | # | Check | Where |
//! |---|---|---|
//! | 1 | HTTPS to an allowed host, every redirect hop too | `fetch::check_url`, `HttpFetch` |
//! | 2 | manifest and signature at most 256 KiB each | `verify::verify`, `read_capped` |
//! | 3 | signature valid under a pinned key, before parsing | `verify::verify` |
//! | 4 | schema 1, version equals the release tag | `verify::open` |
//! | 5 | newer than the running version, or the installed one when that is newer, and than any verified manifest seen before, not withdrawn by it or by any manifest seen before | `Updater::offer`, `State::remember` |
//! | 6 | an artifact for this target | `Updater::offer` |
//! | 7 | new file; size and streamed SHA-256 equal the manifest's | `download` |
//! | 8 | only the expected file names, no path; an unknown plain file is skipped, an unknown program refused | `archive::unpack` |
//! | - | under a lock, in a fresh stage inside the install folder; staged `harness-view --version` prints the version; swap with rollback | `apply` |
//!
//! The versions compared under the lock are those of the installed files, asked from the installed
//! `harness-view`: another harness-view may have updated the copy since this process started.
//!
//! `Updater::install` runs all of them again from the start: what an earlier check showed the
//! user is never trusted at install time. The tests of every refusal are in
//! `crates/hv-cli/tests/update_test.rs` (they need a real `harness-view` to run as the staged
//! copy); the unit tests here cover the parts that need no executable.

pub mod apply;
pub mod archive;
pub mod fetch;
pub mod listed;
pub mod manifest;
pub mod verify;

pub use apply::{Kept, Layout};
pub use fetch::{Fetch, FetchError, HttpFetch};
pub use manifest::{is_newer, Artifact, Manifest};
pub use verify::{pinned_keys, verify};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, Write};
use std::path::Path;

/// The repository whose releases carry the app.
pub const REPO: &str = "nguyenhx2/agent-harness-bootstrap";

/// Largest answer read from the release API (the notes of one release).
const MAX_API_BYTES: usize = 1024 * 1024;

pub fn api_latest_url() -> String {
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

pub fn download_base() -> String {
    format!("https://github.com/{REPO}/releases/download/")
}

/// A release file's URL, built here from a checked version and a plain name, never taken from an
/// answer of the API.
pub fn download_url(version: &str, name: &str) -> String {
    format!("{}v{version}/{name}", download_base())
}

pub fn release_page(version: &str) -> String {
    format!("https://github.com/{REPO}/releases/tag/v{version}")
}

pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases")
}

/// The target triple this copy was built for, when releases carry one for it (ADR 0010).
pub fn this_target() -> Option<&'static str> {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("x86_64", "windows") => Some("x86_64-pc-windows-msvc"),
        ("aarch64", "macos") => Some("aarch64-apple-darwin"),
        ("x86_64", "macos") => Some("x86_64-apple-darwin"),
        ("x86_64", "linux") => Some("x86_64-unknown-linux-gnu"),
        _ => None,
    }
}

/// `HARNESS_VIEW_NO_UPDATE` set to anything but `0`: no check, no network (ADR 0004 point 6).
pub fn disabled_by_env() -> bool {
    std::env::var_os("HARNESS_VIEW_NO_UPDATE").is_some_and(|v| !v.is_empty() && v != "0")
}

/// `latest` stays quiet only while it is the skipped version or older: skipping 2.0.1 still
/// announces 2.1.0.
pub fn is_skipped(latest: &str, skipped: &str) -> bool {
    !skipped.trim().is_empty() && !is_newer(latest, skipped.trim())
}

/// Why the updater refused a release. Each is a check of ADR 0004 that failed.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    HostNotAllowed(String),
    TooLarge,
    /// No public key is compiled in.
    NoKey,
    BadSignature,
    Unreadable(String),
    VersionMismatch { tag: String, manifest: String },
    NotNewer { version: String, running: String },
    /// The files on disk are this version already, whatever the running one is.
    AlreadyInstalled(String),
    /// A verified manifest of `newest` was seen before: an older signed manifest is a replay.
    Superseded { version: String, newest: String },
    Withdrawn(String),
    NoArtifact,
    SizeMismatch { want: u64, got: u64 },
    DigestMismatch,
    UnexpectedEntry(String),
    /// The new version ships a program or library this version does not know how to install.
    UnknownProgram(String),
    MissingFile(String),
    /// The staged `harness-view --version` printed this, or could not run (the reason).
    StagedVersion(String),
    SwapFailed(String),
    /// Nothing to roll back to.
    NoPrevious,
    /// Another harness-view is updating this copy right now.
    Busy,
    Io(String),
}

impl Refusal {
    /// One sentence for the user, in the UI language.
    pub fn describe(&self) -> String {
        use crate::i18n::{tr, trf};
        match self {
            Refusal::HostNotAllowed(u) => trf("Refused to download from {}: not a GitHub release host.", &[u]),
            Refusal::TooLarge => tr("The release file is larger than the updater accepts."),
            Refusal::NoKey => tr("This build has no release key, so it cannot verify an update."),
            Refusal::BadSignature => tr("The release manifest is not signed by the release key."),
            Refusal::Unreadable(why) => trf("The release manifest cannot be read: {}", &[why]),
            Refusal::VersionMismatch { tag, manifest } => {
                trf("The manifest says version {} but the release is {}.", &[manifest, tag])
            }
            Refusal::NotNewer { version, running } => {
                trf("Version {} is not newer than the running {}.", &[version, running])
            }
            Refusal::AlreadyInstalled(v) => trf("Version {} is installed already; nothing was replaced.", &[v]),
            Refusal::Superseded { version, newest } => {
                trf("Version {} is older than {}, which this copy has already seen; an old release is not installed again.", &[version, newest])
            }
            Refusal::Withdrawn(v) => trf("Version {} was withdrawn.", &[v]),
            Refusal::NoArtifact => tr("The release has no download for this system."),
            Refusal::SizeMismatch { want, got } => {
                trf("The download has {} bytes; the manifest says {}.", &[got, want])
            }
            Refusal::DigestMismatch => tr("The download does not match the manifest's SHA-256."),
            Refusal::UnexpectedEntry(n) => trf("The archive holds an unexpected entry: {}", &[n]),
            Refusal::UnknownProgram(n) => {
                trf("The new version needs {}, which this version cannot install. Download the new version by hand from {}", &[n, &releases_page()])
            }
            Refusal::MissingFile(n) => trf("The archive has no {}.", &[n]),
            Refusal::StagedVersion(got) => trf("The new Harness View did not report the expected version ({}).", &[got]),
            Refusal::SwapFailed(why) => trf("The files could not be replaced, so nothing was changed: {}", &[why]),
            Refusal::NoPrevious => tr("No previous version is kept."),
            Refusal::Busy => tr("Another Harness View is updating this copy right now."),
            Refusal::Io(why) => trf("A file could not be written: {}", &[why]),
        }
    }
}

/// Why a check or an install did not get through.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// No release is published yet.
    NoRelease,
    RateLimited,
    Offline(String),
    Refused(Refusal),
}

impl Problem {
    pub fn describe(&self) -> String {
        use crate::i18n::{tr, trf};
        match self {
            Problem::NoRelease => tr("No release is published yet."),
            Problem::RateLimited => tr("GitHub is limiting requests for now. Try again later."),
            Problem::Offline(why) => trf("Could not reach GitHub: {}", &[why]),
            Problem::Refused(r) => r.describe(),
        }
    }
}

impl From<Refusal> for Problem {
    fn from(r: Refusal) -> Problem {
        Problem::Refused(r)
    }
}

impl From<FetchError> for Problem {
    fn from(e: FetchError) -> Problem {
        match e {
            FetchError::NotFound => Problem::NoRelease,
            FetchError::RateLimited => Problem::RateLimited,
            FetchError::HostRefused(u) => Problem::Refused(Refusal::HostNotAllowed(u)),
            e @ (FetchError::Offline(_) | FetchError::Status(_)) => Problem::Offline(e.to_string()),
        }
    }
}

/// The newest release as the API lists it. Only the tag is used to find the manifest; the notes
/// are shown as plain text.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub version: String,
    pub notes: String,
}

/// A verified release this copy can update to.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub version: String,
    pub notes: String,
    pub artifact: Artifact,
    /// The version this one was compared with: the running one, or a newer one that is installed
    /// and waits for a restart.
    pub over: String,
    /// `over` was withdrawn: say so even if the user skipped this release.
    pub over_withdrawn: bool,
}

/// Where an update stands, as the app shows it.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    /// Checks are off (`HARNESS_VIEW_NO_UPDATE`).
    Off,
    /// Not checked yet.
    Idle,
    Checking,
    UpToDate { latest: String },
    Available(Offer),
    Downloading { version: String, done: u64, total: u64 },
    Installing { version: String },
    /// Installed; it runs after a restart. A check that finds nothing newer leaves it so.
    Installed { version: String },
    RolledBack { version: String },
    Failed(Problem),
}

/// What the app's update job posts to the worker (`view::Feed::Update`).
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub phase: Phase,
    /// The version `rollback` would put back; empty for none.
    pub previous: String,
    /// A verified manifest withdrew that version.
    pub previous_withdrawn: bool,
    /// This copy can replace its own files; otherwise the app points at the download page.
    pub can_self_update: bool,
    /// The version of the files on disk, as they say it themselves (`OnDisk`). Another one than the
    /// running one waits for a restart, whatever `phase` says.
    pub installed: String,
    /// A verified manifest withdrew that version.
    pub installed_withdrawn: bool,
}

/// Where a copy stands whose files on disk are not the version that runs.
fn waiting(installed: &str, running: &str) -> Phase {
    let version = installed.to_string();
    if is_newer(installed, running) { Phase::Installed { version } } else { Phase::RolledBack { version } }
}

/// `phase` once the files on disk were seen to be `installed` while `running` runs: this process did
/// not put them there, so what it knew may be over. A newer offer stays, and so does an operation
/// of its own.
pub fn seen_on_disk(phase: Phase, installed: &str, running: &str) -> Phase {
    let stays = match &phase {
        Phase::Off | Phase::Checking | Phase::Downloading { .. } | Phase::Installing { .. } => true,
        Phase::Available(o) => is_newer(&o.version, installed),
        _ => false,
    };
    match phase {
        phase if stays => phase,
        Phase::Installed { .. } | Phase::RolledBack { .. } | Phase::Available(_) if installed == running => Phase::Idle,
        phase if installed == running => phase,
        _ => waiting(installed, running),
    }
}

/// The version of the files this process was started from, read from them and not remembered: the
/// command line or another window may replace them at any time. Asking them means starting a
/// process, so that is done only when the file has changed.
#[derive(Debug)]
pub struct OnDisk {
    install: Option<std::path::PathBuf>,
    asked: Option<(u64, std::time::SystemTime)>,
    pub version: String,
}

impl OnDisk {
    /// For the copy in `install`; until it answers, and without one, `running`.
    pub fn new(install: Option<std::path::PathBuf>, running: &str) -> OnDisk {
        OnDisk { install, asked: None, version: running.to_string() }
    }

    /// Look again. True when the version is another one than before.
    pub fn look(&mut self) -> bool {
        let Some(dir) = &self.install else { return false };
        let Some(stamp) = apply::stamp(dir) else { return false };
        if self.asked == Some(stamp) {
            return false;
        }
        let Some(v) = apply::settled_version(dir) else { return false };
        // Replaced again while it answered: the next look asks the newer file.
        if apply::stamp(dir) != Some(stamp) {
            return false;
        }
        self.asked = Some(stamp);
        std::mem::replace(&mut self.version, v) != self.version
    }
}

/// `update/state.json` (written with `write_atomic`, IMPLEMENTATION.md section 8): what this user's
/// checks have seen. What is installed, and what a rollback puts back, is never here but with the
/// install (`Kept`): this file can serve several copies, and outlives any of them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Unix seconds of the last check that got an answer. A failed one does not count.
    pub checked_at: u64,
    pub etag: String,
    pub latest: Option<ReleaseInfo>,
    /// The newest version of any verified manifest: an older one is never installed again.
    pub newest_seen: String,
    /// Every version any verified manifest withdrew.
    pub withdrawn_seen: Vec<String>,
}

impl State {
    pub fn load(layout: &Layout) -> State {
        crate::store::read_json(&layout.state_file()).unwrap_or_default()
    }

    /// Remember what a verified manifest says: its version, if newer, and what it withdraws.
    pub fn remember(&mut self, m: &Manifest) {
        if is_newer(&m.version, &self.newest_seen) {
            self.newest_seen = m.version.clone();
        }
        for v in &m.withdrawn {
            if !self.withdrawn_seen.contains(v) {
                self.withdrawn_seen.push(v.clone());
            }
        }
        self.withdrawn_seen.sort();
    }

    /// A verified manifest withdrew `version`.
    pub fn withdrew(&self, version: &str) -> bool {
        self.withdrawn_seen.iter().any(|v| v == version)
    }

    fn withdraws(&self, m: &Manifest, version: &str) -> bool {
        m.withdraws(version) || self.withdrew(version)
    }

    /// Take in what another process saved. Versions seen and withdrawals only ever add up; of the
    /// rest, what this process knows is as new or newer.
    fn absorb(&mut self, disk: State) {
        if is_newer(&disk.newest_seen, &self.newest_seen) {
            self.newest_seen = disk.newest_seen;
        }
        self.withdrawn_seen.extend(disk.withdrawn_seen);
        self.withdrawn_seen.sort();
        self.withdrawn_seen.dedup();
        if disk.checked_at <= now() {
            self.checked_at = self.checked_at.max(disk.checked_at);
        }
        if self.latest.is_none() {
            self.latest = disk.latest;
            self.etag = disk.etag;
        }
    }

    /// Merge with the file and write it. The app and the command line both keep a `State` for as
    /// long as they run: writing it back whole would undo what the other one saved meanwhile.
    pub fn save(&mut self, layout: &Layout) {
        let _held = state_lock(layout);
        self.absorb(State::load(layout));
        let mut bytes = serde_json::to_vec_pretty(self).unwrap_or_default();
        bytes.push(b'\n');
        if let Err(e) = crate::store::write_atomic(&layout.state_file(), &bytes) {
            crate::log::warn(format!("update: state not saved: {e:#}"));
        }
    }
}

/// Held for the moment `state.json` is read and written back. Its own lock, not the update's: a
/// check must not make an install answer `Busy`. After two seconds the save goes ahead without
/// it, since a lost ETag matters less than an app that hangs.
fn state_lock(layout: &Layout) -> Option<std::fs::File> {
    std::fs::create_dir_all(&layout.work).ok()?;
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(layout.work.join("state.lock")).ok()?;
    for _ in 0..100 {
        if f.try_lock().is_ok() {
            return Some(f);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    None
}

/// The folder of this copy and the updater's work folder, when this copy can replace its own
/// files: both executables sit as plain files in one folder this user can write (one of them may
/// be the `.<name>.hv-old` of an interrupted update, for `apply::tidy` to put back), and the copy is
/// not inside a macOS bundle or an AppImage (those are replaced whole; until packaging (F1) adds
/// that, they are pointed at the download page).
pub fn layout_for_this_copy() -> Option<Layout> {
    let install = this_install()?;
    let probe = install.join(format!(".hv-write-test-{}", std::process::id()));
    let writable = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    writable.then(|| Layout { install, work: crate::paths::data_dir().join("update") })
}

/// The folder both executables of this copy sit in, also when this user cannot write it (a system
/// package). `None` inside a macOS bundle or an AppImage.
pub fn this_install() -> Option<std::path::PathBuf> {
    if std::env::var_os("APPIMAGE").is_some() {
        return None;
    }
    let install = crate::paths::exe_dir()?;
    if install.to_string_lossy().replace('\\', "/").contains(".app/Contents/") {
        return None;
    }
    apply::is_a_copy(&install).then_some(install)
}

/// A fetched body and its ETag; `None` when the server answered "not modified".
type Fetched = Option<(Vec<u8>, Option<String>)>;

/// Read at most `max` bytes of a fetched body; more is check 2's `TooLarge`.
fn read_capped(fetch: &dyn Fetch, url: &str, max: usize, etag: Option<&str>) -> Result<Fetched, Problem> {
    fetch::check_url(url)?;
    match fetch.get(url, etag)? {
        fetch::Got::NotModified => Ok(None),
        fetch::Got::Body { body, etag } => {
            let mut buf = Vec::new();
            body.take(max as u64 + 1).read_to_end(&mut buf).map_err(|e| Problem::Offline(e.to_string()))?;
            if buf.len() > max {
                return Err(Refusal::TooLarge.into());
            }
            Ok(Some((buf, etag)))
        }
    }
}

/// Check 7: stream `url` into a new file `dest`, at most `want.size` bytes, and require the size
/// and the SHA-256 the manifest gives. On any failure the file is deleted. Returns the file still
/// open and rewound: what was checked is read through this handle, never by opening `dest` again.
pub fn download(fetch: &dyn Fetch, url: &str, want: &Artifact, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<std::fs::File, Problem> {
    fetch::check_url(url)?;
    let fetch::Got::Body { body, .. } = fetch.get(url, None)? else {
        return Err(Problem::Offline("unexpected answer".into()));
    };
    let io = |e: std::io::Error| Problem::Refused(Refusal::Io(e.to_string()));
    // A new file, never through a link left in its place.
    let _ = std::fs::remove_file(dest);
    let mut out = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(dest).map_err(io)?;
    let result = (|| {
        let mut body = body.take(want.size + 1);
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = body.read(&mut buf).map_err(|e| Problem::Offline(e.to_string()))?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > want.size {
                return Err(Refusal::SizeMismatch { want: want.size, got: done }.into());
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(io)?;
            progress(done, want.size);
        }
        if done != want.size {
            return Err(Refusal::SizeMismatch { want: want.size, got: done }.into());
        }
        let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if got != want.sha256 {
            return Err(Refusal::DigestMismatch.into());
        }
        out.sync_all().map_err(io)?;
        out.rewind().map_err(io)
    })();
    match result {
        Ok(()) => Ok(out),
        Err(e) => {
            drop(out);
            let _ = std::fs::remove_file(dest);
            Err(e)
        }
    }
}

/// The updater for one copy: how it reaches the network, which keys it trusts, what it runs.
pub struct Updater<'a> {
    pub fetch: &'a dyn Fetch,
    pub keys: Vec<String>,
    /// The running version.
    pub current: String,
    pub target: Option<String>,
}

impl<'a> Updater<'a> {
    /// The updater of this executable: the pinned keys, this build's version and target.
    pub fn for_this_copy(fetch: &'a dyn Fetch) -> Updater<'a> {
        Updater { fetch, keys: pinned_keys(), current: crate::version(), target: this_target().map(String::from) }
    }

    /// The newest release. With `state`, its ETag is sent and an unchanged answer reuses the
    /// release remembered there.
    pub fn latest(&self, state: &mut State) -> Result<ReleaseInfo, Problem> {
        #[derive(Deserialize)]
        struct Gh {
            tag_name: String,
            #[serde(default)]
            body: Option<String>,
        }
        let etag = (!state.etag.is_empty() && state.latest.is_some()).then_some(state.etag.as_str());
        let got = read_capped(self.fetch, &api_latest_url(), MAX_API_BYTES, etag)?;
        let info = match got {
            None => state.latest.clone().ok_or(Problem::Offline("an empty cache".into()))?,
            Some((bytes, etag)) => {
                let gh: Gh = serde_json::from_slice(&bytes).map_err(|e| Problem::Offline(format!("unexpected reply: {e}")))?;
                let version = gh.tag_name.strip_prefix('v').unwrap_or(&gh.tag_name).to_string();
                if !manifest::is_semver(&version) {
                    return Err(Refusal::Unreadable("the release tag is not vX.Y.Z".into()).into());
                }
                let info = ReleaseInfo { version, notes: gh.body.unwrap_or_default().trim().to_string() };
                state.etag = etag.unwrap_or_default();
                state.latest = Some(info.clone());
                info
            }
        };
        Ok(info)
    }

    /// Checks 2 to 4 for the release `version`.
    pub fn manifest(&self, version: &str) -> Result<Manifest, Problem> {
        let max = verify::MAX_MANIFEST_BYTES;
        let read = |name: &str| -> Result<Vec<u8>, Problem> {
            read_capped(self.fetch, &download_url(version, name), max, None)?
                .map(|(b, _)| b)
                .ok_or(Problem::Offline("unexpected answer".into()))
        };
        let bytes = read("manifest.json")?;
        let sig = read("manifest.json.minisig")?;
        Ok(verify::open(&bytes, &sig, &self.keys, version)?)
    }

    /// Checks 5 and 6 on a verified manifest: what a copy at version `current` would install from
    /// it. `state` is what earlier verified manifests said (`State::remember`): signatures never
    /// expire, so an old signed manifest replayed later must not undo a newer one's version or
    /// withdrawals.
    fn offer_over(&self, current: &str, m: &Manifest, notes: &str, state: &State) -> Result<Offer, Refusal> {
        if !is_newer(&m.version, current) {
            return Err(Refusal::NotNewer { version: m.version.clone(), running: current.to_string() });
        }
        if is_newer(&state.newest_seen, &m.version) {
            return Err(Refusal::Superseded { version: m.version.clone(), newest: state.newest_seen.clone() });
        }
        if state.withdraws(m, &m.version) {
            return Err(Refusal::Withdrawn(m.version.clone()));
        }
        let target = self.target.as_deref().ok_or(Refusal::NoArtifact)?;
        let artifact = m.app_for(target).ok_or(Refusal::NoArtifact)?.clone();
        Ok(Offer { version: m.version.clone(), notes: notes.to_string(), artifact, over: current.to_string(), over_withdrawn: state.withdraws(m, current) })
    }

    /// One check: the newest release and, when it is newer, its verified offer. `installed` is the
    /// version of the files on disk (`OnDisk`). When that is newer than the running one the release
    /// is compared with it, so what waits for a restart is not offered again; and while nothing
    /// newer than both is out, the answer is that it still waits.
    pub fn check(&self, state: &mut State, installed: &str) -> Phase {
        let over = if is_newer(installed, &self.current) { installed } else { &self.current };
        let mut run = || -> Result<Phase, Problem> {
            let latest = self.latest(state)?;
            if !is_newer(&latest.version, over) {
                return Ok(if installed == self.current { Phase::UpToDate { latest: latest.version } } else { waiting(installed, &self.current) });
            }
            let m = self.manifest(&latest.version)?;
            state.remember(&m);
            Ok(Phase::Available(self.offer_over(over, &m, &latest.notes, state)?))
        };
        match run() {
            Ok(phase) => {
                state.checked_at = now();
                phase
            }
            Err(p) => Phase::Failed(p),
        }
    }

    /// The version of the installed files; this process's own when they cannot say.
    fn installed(&self, layout: &Layout) -> String {
        apply::installed_version(layout).unwrap_or_else(|| self.current.clone())
    }

    /// Every check from the start, then download, unpack, verify the staged copy and swap it in,
    /// under the update lock. Returns the installed version. When the newest release is on disk
    /// already, put there by this process or another one, it is refused (`AlreadyInstalled`) and
    /// nothing is downloaded: installing it over itself would keep it as its own rollback. `progress(done, total)` follows the download.
    /// `state` is saved whatever the outcome, so what a verified manifest said is kept.
    pub fn install(&self, layout: &Layout, state: &mut State, progress: &mut dyn FnMut(u64, u64)) -> Result<String, Problem> {
        let _held = apply::lock(layout)?;
        apply::tidy(layout);
        state.absorb(State::load(layout));
        let result = self.install_locked(layout, state, progress);
        if let Ok(v) = &result {
            listed::follow(&layout.install, v);
        }
        state.save(layout);
        result
    }

    fn install_locked(&self, layout: &Layout, state: &mut State, progress: &mut dyn FnMut(u64, u64)) -> Result<String, Problem> {
        let latest = self.latest(state)?;
        let m = self.manifest(&latest.version)?;
        state.remember(&m);
        let current = self.installed(layout);
        if m.version == current {
            return Err(Refusal::AlreadyInstalled(m.version).into());
        }
        let offer = self.offer_over(&current, &m, &latest.notes, state)?;
        let io = |e: std::io::Error| Problem::Refused(Refusal::Io(e.to_string()));
        let stage = layout.new_stage().map_err(io)?;
        let result = (|| {
            let archive = stage.join(&offer.artifact.asset);
            let url = download_url(&offer.version, &offer.artifact.asset);
            let file = download(self.fetch, &url, &offer.artifact, &archive, progress)?;
            let files = stage.join("files");
            std::fs::create_dir(&files).map_err(io)?;
            let names = archive::unpack(file, &offer.artifact.asset, &files)?;
            Ok::<_, Problem>(apply::apply(layout, &files, &names, &offer.version, &current)?)
        })();
        let _ = std::fs::remove_dir_all(&stage);
        result.map(|()| offer.version)
    }

    /// Put the kept previous version back, under the update lock. Returns it. `shown` is the version
    /// the user was offered ("" for whichever is kept): when another harness-view changed the copy
    /// meanwhile, what is kept now may be another one, and that one was not asked for.
    pub fn rollback(&self, layout: &Layout, shown: &str) -> Result<String, Problem> {
        let _held = apply::lock(layout)?;
        apply::tidy(layout);
        let kept = Kept::load(layout).ok_or(Refusal::NoPrevious)?;
        let current = self.installed(layout);
        if !shown.is_empty() && shown != kept.version {
            return if shown == current { Ok(current) } else { Err(Refusal::NoPrevious.into()) };
        }
        apply::rollback(layout, &kept, &current)?;
        listed::follow(&layout.install, &kept.version);
        Ok(kept.version)
    }
}

/// Unix seconds now.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The version a rollback would put back, if one is kept.
pub fn has_previous(layout: &Layout) -> Option<String> {
    Kept::load(layout).map(|k| k.version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipping_a_version_never_hides_a_newer_one() {
        assert!(is_skipped("2.0.1", "2.0.1"));
        assert!(!is_skipped("2.1.0", "2.0.1"));
        assert!(!is_skipped("2.1.0", ""));
        assert!(is_skipped("2.0.0", "2.0.1"));
    }

    fn offered(version: &str) -> Phase {
        let artifact = Artifact { asset: "a.zip".into(), kind: "app".into(), sha256: String::new(), size: 1, target: "t".into() };
        Phase::Available(Offer { version: version.into(), notes: String::new(), artifact, over: "2.0.0".into(), over_withdrawn: false })
    }

    #[test]
    fn files_another_process_replaced_change_what_this_one_says() {
        let waits = Phase::Installed { version: "2.0.2".into() };
        for before in [Phase::Idle, offered("2.0.2"), Phase::UpToDate { latest: "2.0.0".into() }, Phase::Failed(Problem::NoRelease)] {
            assert_eq!(seen_on_disk(before, "2.0.2", "2.0.0"), waits);
        }
        // Something newer than what was installed is still news, and work under way is not cut.
        assert_eq!(seen_on_disk(offered("2.0.3"), "2.0.2", "2.0.0"), offered("2.0.3"));
        assert_eq!(seen_on_disk(Phase::Checking, "2.0.2", "2.0.0"), Phase::Checking);
        // Back to what runs: nothing waits any more.
        assert_eq!(seen_on_disk(waits, "2.0.0", "2.0.0"), Phase::Idle);
        assert_eq!(seen_on_disk(Phase::Idle, "1.9.0", "2.0.0"), Phase::RolledBack { version: "1.9.0".into() });
    }

    #[test]
    fn urls_are_built_from_a_checked_version_and_stay_on_allowed_hosts() {
        assert!(fetch::check_url(&api_latest_url()).is_ok());
        assert!(fetch::check_url(&download_url("2.0.0", "manifest.json")).is_ok());
        assert_eq!(download_url("2.0.0", "a.zip"), format!("https://github.com/{REPO}/releases/download/v2.0.0/a.zip"));
    }
}
