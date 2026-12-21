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

## Note (slice C1, 2026-12-22): how it was built

- **Modules.** `hv-core/src/update/`: `fetch` (check 1, the `Fetch` trait, `HttpFetch` following
  redirects itself so every hop is checked, `FolderFetch` for tests), `verify` (checks 2 to 4),
  `manifest` (the schema and the version rules), `archive` (check 8), `apply` (the staged version
  line, the swap, rollback) and `mod.rs` (`Updater`: checks 5 to 7 and the order). The table at the
  top of `mod.rs` maps each check to its code. `Updater::install` repeats every check from the
  start; nothing an earlier check showed is trusted at install time.
- **Keys.** `update/keys.txt` holds the pinned public keys, one per line. It is empty until the
  maintainer creates the release key (`docs/RELEASING.md`, "The signing key"); with no key every
  update is refused and the release job's `hv-release verify` step fails. The secret key reaches
  CI as the repository secrets `MINISIGN_SECRET_KEY` and `MINISIGN_PASSWORD`.
- **Signing needs a second crate.** `minisign-verify` only verifies, so `hv-release` and the tests
  sign with the `minisign` crate (same author). It is a dependency of `hv-release` and a
  dev-dependency of `hv-core` and the CLI; neither shipped executable links it. Only Ed25519 keys
  are accepted (minisign 0.11 defaults to SLH-DSA, which `minisign-verify` cannot read).
- **Archive layout (deviation from point 3.8).** An entry is accepted as `NAME` or as
  `<archive name without extension>/NAME`, the one top folder the 1.x release step packs, with
  `NAME` from a fixed list (both executables, `README.md`, `SCHEMA.md`, `LICENSE`, `THIRD-PARTY.md`,
  `VERSION`). Anything else, including another folder, `..`, a link or a duplicate, is refused.
  Both executables must be present, so an archive without `harness-view-app` (every 1.x archive) is
  never installed. The macOS bundle and the AppImage are not self-updated yet: such a copy is
  pointed at the download page until slice F1 settles their layout.
- **The swap.** Each installed file is renamed aside in its own folder (`.<name>.hv-old`), which
  works for a running executable and never crosses a volume; the old files are then copied to
  `update/previous/<version>/`. A file Windows will not delete while it runs is removed at the
  next start. A rollback swaps the kept files back the same way and keeps the replaced ones, so it
  can itself be undone; it does not run the version line check, since the kept files are the copy
  that ran before.
- **Tests.** `crates/hv-cli/tests/update_test.rs` runs every refusal of the acceptance list
  against a release published into a folder, with this crate's own `harness-view` as the staged
  copy, and requires the installed copy to be byte-identical and still starting afterwards.
  Disabling the signature check fails three of its tests and the `hv-release` test.

## Note (slice C2, 2026-12-22): skills

- **Where.** `hv-core/src/skills.rs` searches Claude Code (`<repo>/.claude/skills`,
  `$CLAUDE_CONFIG_DIR/skills`, its plugin cache), Codex (`<repo>/.agents/skills`,
  `~/.agents/skills`, the older `$CODEX_HOME/skills`, its plugin cache) and Cursor
  (`<repo>/.cursor/skills`, `~/.cursor/skills`). A place is offered for a new install only when
  the client's folder exists. The Codex and Cursor folders follow those clients' documentation at
  the time of writing; they are one table (`places`) to correct.
- **Plugin copies are never written (deviation from point 8).** The app runs no shell, so "where
  Claude Code's own plugin command exists it is used" became: a plugin copy is listed with the
  client's own update command to run there (`/plugin update <skill>@agent-harness-bootstrap`).
  The verified zip is used for every other copy.
- **Local changes.** `<data dir>/skills/installed.json` records the SHA-256 of every file
  harness-view wrote per skill folder. A file that differs from both the new version and that
  record is a local change; the plan lists it and keeps it unless the user turns on "Replace my
  changes too". A copy installed by other means has no record, so each of its differing files
  counts as a local change: the safe reading. Nothing is deleted.
- **Links.** A skill folder that is a link, or below a link inside its client folder, is not
  written; through a link the install would land in the link's target, often a repository's
  own source tree.
- **Job.** The thread is `hv-app/src/jobs/skills.rs`, registered with one line in `jobs/mod.rs`.
  It posts Skills page messages (`Msg::Detected`, `Planned`, `Done`) rather than
  `Feed::Skills`, which the worker does not route; the inventory lives in the page's state.
  Automatic update (off by default) runs once at start and skips any copy with a local change.
