//! Checks 2 to 4 of ADR 0004: size, signature, schema and tag. The signature is checked on the raw
//! bytes, before the JSON parser sees them, with `minisign-verify` (no cryptography is written
//! here, point 10). Only pre-hashed (`ED`) signatures are accepted, the form every current
//! minisign writes.

use super::manifest::Manifest;
use super::Refusal;

/// Largest manifest or signature read (check 2).
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;

/// The public keys compiled in: `keys.txt`, one base64 minisign public key per line (the second
/// line of a `minisign.pub` file), `#` for comments, at most two (current and next, ADR 0004
/// point 2). Empty until the maintainer adds the release key; with no key every update is refused.
pub fn pinned_keys() -> Vec<String> {
    include_str!("keys.txt")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(2)
        .map(str::to_string)
        .collect()
}

/// Check 2 and 3: both files are small enough and `signature` is a valid minisign signature of
/// `manifest` under one of `keys`.
pub fn verify(manifest: &[u8], signature: &[u8], keys: &[String]) -> Result<(), Refusal> {
    if manifest.len() > MAX_MANIFEST_BYTES || signature.len() > MAX_MANIFEST_BYTES {
        return Err(Refusal::TooLarge);
    }
    if keys.is_empty() {
        return Err(Refusal::NoKey);
    }
    let text = std::str::from_utf8(signature).map_err(|_| Refusal::BadSignature)?;
    let sig = minisign_verify::Signature::decode(text).map_err(|_| Refusal::BadSignature)?;
    for k in keys {
        let Ok(pk) = minisign_verify::PublicKey::from_base64(k) else { continue };
        if pk.verify(manifest, &sig, false).is_ok() {
            return Ok(());
        }
    }
    Err(Refusal::BadSignature)
}

/// Checks 2 to 4 in order: verify, then parse, then require `version` to equal the release tag
/// the manifest was downloaded from.
pub fn open(manifest: &[u8], signature: &[u8], keys: &[String], tag: &str) -> Result<Manifest, Refusal> {
    verify(manifest, signature, keys)?;
    let m = Manifest::parse(manifest)?;
    if m.version != tag {
        return Err(Refusal::VersionMismatch { tag: tag.to_string(), manifest: m.version });
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_key_file_holds_at_most_two_keys_that_decode() {
        for k in pinned_keys() {
            assert!(minisign_verify::PublicKey::from_base64(&k).is_ok(), "keys.txt holds a key that does not decode: {k}");
        }
    }

    #[test]
    fn no_key_refuses_everything() {
        assert_eq!(verify(b"{}", b"x", &[]), Err(Refusal::NoKey));
        assert_eq!(verify(&vec![b' '; MAX_MANIFEST_BYTES + 1], b"x", &["k".into()]), Err(Refusal::TooLarge));
    }
}
