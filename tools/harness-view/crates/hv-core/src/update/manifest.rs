//! `manifest.json`, the one file of a release the client trusts (ADR 0004, point 1), and the
//! version rules it is read with. A manifest is parsed only after its signature was verified
//! (`verify::open`); this module never sees unsigned bytes in the client.
//!
//! The shape is fixed by schema 1. Keys come out sorted (the struct fields are declared in that
//! order), artifacts are sorted, and there is no timestamp, so the same release always gives the
//! same bytes (repo invariant 4).

use super::Refusal;
use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;

/// What a release file is. The client installs only the first two; the others are listed so that
/// every published download has a signed digest, and are never chosen by the updater:
/// - `app`: one archive per target with both executables, what the self-update installs;
/// - `skill`: a skill's versioned zip;
/// - `portable`: the `app` files with the portable marker, for a first download;
/// - `installer`: the Windows installer;
/// - `bundle`: another zip of the skills (both in one, or under an unversioned name).
///
/// A later release may list more kinds. The client ignores an entry of a kind it does not know
/// (ADR 0004, "Forward compatibility"); `hv-release` refuses one (`Manifest::unknown_kind`), so a
/// typo is not published.
pub const KINDS: [&str; 5] = ["app", "skill", "portable", "installer", "bundle"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub artifacts: Vec<Artifact>,
    pub schema: u32,
    pub version: String,
    /// Every version ever withdrawn, cumulative.
    pub withdrawn: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Artifact {
    /// A plain file name of the release, never a path.
    pub asset: String,
    /// One of `KINDS`, or a kind of a later release.
    pub kind: String,
    /// Lower-case hex.
    pub sha256: String,
    pub size: u64,
    /// A target triple, or `any` for a skill.
    pub target: String,
}

/// `X.Y.Z`, numbers without leading zeros: the only version form a release uses.
pub fn is_semver(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()) && (p.len() == 1 || !p.starts_with('0'))
        })
}

/// `a` is newer than `b`. Both are compared as three numbers; a part that does not parse counts
/// as 0, so a malformed version never looks newer than a real one.
pub fn is_newer(a: &str, b: &str) -> bool {
    fn parts(v: &str) -> [u64; 3] {
        let mut out = [0; 3];
        for (i, p) in v.split('.').take(3).enumerate() {
            out[i] = p.trim().parse().unwrap_or(0);
        }
        out
    }
    parts(a) > parts(b)
}

/// A name the release may use for a file: letters, digits, `.`, `_`, `-`, not starting with a dot.
pub fn is_plain_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 128
        && !n.starts_with('.')
        && n.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

impl Manifest {
    /// Read a manifest whose signature was already verified. Every field is checked for its form:
    /// a signed file from a buggy release script must still not name a path or a bad digest. The
    /// one thing not checked is whether a `kind` is known: copies of this version must be able to
    /// read the manifest of a release that adds one.
    pub fn parse(bytes: &[u8]) -> Result<Manifest, Refusal> {
        let m: Manifest = serde_json::from_slice(bytes).map_err(|e| Refusal::Unreadable(e.to_string()))?;
        if m.schema != SCHEMA {
            return Err(Refusal::Unreadable(format!("schema {} is not {SCHEMA}", m.schema)));
        }
        let bad = |what: &str| Err(Refusal::Unreadable(what.to_string()));
        if !is_semver(&m.version) {
            return bad("the version is not X.Y.Z");
        }
        if !m.withdrawn.iter().all(|v| is_semver(v)) {
            return bad("a withdrawn version is not X.Y.Z");
        }
        for a in &m.artifacts {
            let hex = a.sha256.len() == 64 && a.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
            let target_ok = !a.target.is_empty() && a.target.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
            if !is_plain_name(&a.asset) || !hex || !target_ok {
                return bad("an artifact entry is malformed");
            }
        }
        Ok(m)
    }

    /// The canonical bytes: sorted, pretty, one trailing newline. What `hv-release manifest` writes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut m = self.clone();
        m.artifacts.sort();
        m.withdrawn.sort_by(|a, b| if is_newer(a, b) { std::cmp::Ordering::Greater } else if is_newer(b, a) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal });
        m.withdrawn.dedup();
        let mut out = serde_json::to_vec_pretty(&m).unwrap_or_default();
        out.push(b'\n');
        out
    }

    /// The first entry of a kind this version does not know. The client ignores such an entry; a
    /// release must not carry one, because the version that writes it knows every kind it ships.
    pub fn unknown_kind(&self) -> Option<&Artifact> {
        self.artifacts.iter().find(|a| !KINDS.contains(&a.kind.as_str()))
    }

    /// The app archive for `target`.
    pub fn app_for(&self, target: &str) -> Option<&Artifact> {
        self.artifacts.iter().find(|a| a.kind == "app" && a.target == target)
    }

    /// `version` was withdrawn.
    pub fn withdraws(&self, version: &str) -> bool {
        self.withdrawn.iter().any(|v| v == version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Manifest {
        Manifest {
            artifacts: vec![Artifact {
                asset: "harness-view-2.0.0-x86_64-pc-windows-msvc.zip".into(),
                kind: "app".into(),
                sha256: "a".repeat(64),
                size: 10,
                target: "x86_64-pc-windows-msvc".into(),
            }],
            schema: 1,
            version: "2.0.0".into(),
            withdrawn: vec![],
        }
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("garbage", "0.0.1"));
        assert!(is_semver("10.0.1") && !is_semver("1.0") && !is_semver("01.0.0") && !is_semver("1.0.0-rc1"));
    }

    /// The updater installs the `app` archive only: taking the portable one would turn an
    /// installed copy portable, and the installer is not an archive at all.
    #[test]
    fn only_the_app_archive_is_offered_to_the_updater() {
        let mut m = good();
        for kind in ["portable", "installer", "bundle", "skill"] {
            m.artifacts.insert(0, Artifact { asset: format!("a-{kind}.zip"), kind: kind.into(), ..good().artifacts[0].clone() });
        }
        let m = Manifest::parse(&m.to_bytes()).unwrap();
        assert_eq!(m.app_for("x86_64-pc-windows-msvc").unwrap().asset, "harness-view-2.0.0-x86_64-pc-windows-msvc.zip");
    }

    /// A release after this one may add a kind: the rest of its manifest still works. Its entry
    /// keeps the form every entry has, and the release side sees it (`hv-release` refuses it).
    #[test]
    fn an_entry_of_an_unknown_kind_is_ignored_but_still_checked_for_its_form() {
        let mut m = good();
        m.artifacts.insert(0, Artifact { asset: "harness-view-2.1.0.msix".into(), kind: "msix".into(), ..good().artifacts[0].clone() });
        let read = Manifest::parse(&serde_json::to_vec(&m).unwrap()).expect("an unknown kind stranded this client");
        assert_eq!(read.app_for("x86_64-pc-windows-msvc"), Some(&good().artifacts[0]));
        assert_eq!(read.unknown_kind().map(|a| a.kind.as_str()), Some("msix"));
        assert_eq!(good().unknown_kind(), None);
        for (asset, sha) in [("../x.msix", "a".repeat(64)), ("x.msix", "zz".into())] {
            m.artifacts[0].asset = asset.into();
            m.artifacts[0].sha256 = sha;
            assert!(Manifest::parse(&serde_json::to_vec(&m).unwrap()).is_err(), "{asset}: a malformed entry passed because its kind is unknown");
        }
    }

    #[test]
    fn a_manifest_round_trips_and_malformed_fields_are_refused() {
        let m = good();
        assert_eq!(Manifest::parse(&m.to_bytes()).unwrap(), m);
        let text = String::from_utf8(m.to_bytes()).unwrap();
        assert!(text.find("\"artifacts\"").unwrap() < text.find("\"schema\"").unwrap(), "keys are not sorted");
        for (what, edit) in [
            ("path asset", Box::new(|m: &mut Manifest| m.artifacts[0].asset = "../x.zip".into()) as Box<dyn Fn(&mut Manifest)>),
            ("short digest", Box::new(|m: &mut Manifest| m.artifacts[0].sha256 = "ab".into())),
            ("upper digest", Box::new(|m: &mut Manifest| m.artifacts[0].sha256 = "A".repeat(64))),
            ("schema", Box::new(|m: &mut Manifest| m.schema = 2)),
            ("version", Box::new(|m: &mut Manifest| m.version = "2.0".into())),
            ("withdrawn", Box::new(|m: &mut Manifest| m.withdrawn = vec!["latest".into()])),
        ] {
            let mut m = good();
            edit(&mut m);
            assert!(Manifest::parse(&serde_json::to_vec(&m).unwrap()).is_err(), "{what} was accepted");
        }
    }
}
