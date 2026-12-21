# ADR 0004: Self-update trusts one thing, a minisign-signed manifest

- Status: accepted
- Date: 2026-12-22
- Plan items: H22, H23

## Context

ccsk's updater verifies a download against the SHA-256 that GitHub publishes for the asset, and
learns about withdrawn versions from a marker in the release notes. Both come from the same place
as the download, so they prove the file matches the release, not that the release came from the
maintainer. Review item F20 asked for an independent authenticity mechanism. #54 chose minisign
now, with Windows code signing and Apple notarisation later.

## Decision

1. Each release carries `manifest.json` and `manifest.json.minisig`. The manifest is the only
   source of truth the client accepts. Its shape (values here are placeholders):

   ```json
   {
     "artifacts": [
       {"asset": "harness-view-<version>-<target>.zip", "kind": "app",
        "sha256": "<hex digest>", "size": "<bytes, as a number>", "target": "<target triple>"}
     ],
     "schema": 1,
     "version": "<version>",
     "withdrawn": ["<version>"]
   }
   ```

   Keys and artifacts are sorted and there is no timestamp. `kind` is `app` (one archive per target
   with both binaries) or `skill` (a skill zip, with `target` set to `any`). `withdrawn` is
   cumulative.
2. The manifest is signed in CI with a minisign key held as a repository secret. The public key is
   compiled into `hv-core` as a list of at most two keys (current and next), so a key can be
   rotated by one release that both keys accept.
3. **Order of checks, each fatal:**
   1. HTTPS to an allowed host only: `api.github.com`, `github.com` and GitHub's release CDN hosts.
   2. Manifest and signature are each no larger than 256 KiB.
   3. The signature is valid under a pinned key, **before the JSON is parsed**.
   4. `schema` is 1 and `version` equals the release tag.
   5. The version is newer than the running one and is not withdrawn.
   6. An artifact exists for this target.
   7. The download goes to a newly created file; its size equals the manifest's and its streamed
      SHA-256 equals the manifest's.
   8. The archive holds only the expected file names, with no path component.
4. GitHub's own asset digest, `.sha256` side files and markers in release notes are not consulted.
5. **Apply:** unpack to a staging folder; run the staged `harness-view --version` and require the
   exact expected line; rename each installed executable aside into `update/previous/<version>/`
   and move the new one in; on any failure put the old ones back. The previous version is kept for
   `harness-view update --rollback`. Nothing is applied while an operation runs.
6. **The app checks and notifies; it installs only when the user confirms.** It checks at start and
   then every four hours while on screen, never more often than every 15 minutes, with an ETag.
   `HARNESS_VIEW_NO_UPDATE=1` turns it off. A copy it cannot replace (a read-only folder, a package
   manager's copy) is told where to download instead.
7. A copy that runs a withdrawn version is told to update even if it skipped that release.
8. Skills are installed and updated from the same manifest and only at the app's own version
   (invariant 6). Where Claude Code's own plugin command exists it is used; the verified zip is the
   fallback. Skill auto-update is off by default.
9. The request carries `User-Agent: harness-view/<version>` and nothing about the user or the
   repository.
10. The verifier is the `minisign-verify` crate. No cryptography is written here.

## Consequences

- A compromised release page, CDN or network cannot install anything without the signing key.
- Losing the key means shipping a release by hand that old copies cannot verify. The second pinned
  key is the planned way out and must be generated and stored offline before 2.0.0 ships.
- The first signed release is 2.0.0. 1.x binaries have no updater, so nothing has to be migrated.
- Until code signing lands, Windows SmartScreen and macOS Gatekeeper still warn on first run. The
  signature here protects updates, not the first download; the README says how to verify by hand.
- The verify-and-swap path gets one independent security review before 2.0.0 (#54).
