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
       {"asset": "harness-view-<system>-portable.zip", "kind": "app",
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
2. The manifest is signed in CI with a minisign key held as an environment secret of
   `release-signing`, which only a `v*` tag can deploy to and a reviewer must approve (never a
   repository secret, which every job could read). The public key is
   compiled into `hv-core` as a list of at most two keys (current and next), so a key can be
   replaced without stranding the copies that already know the next one.
3. **Order of checks, each fatal:**
   1. HTTPS to an allowed host only: `api.github.com`, `github.com` and GitHub's release CDN hosts.
   2. Manifest and signature are each no larger than 256 KiB.
   3. The signature is valid under a pinned key, **before the JSON is parsed**.
   4. `schema` is 1 and `version` equals the release tag.
   5. The version is newer than the running one and is not withdrawn.
   6. An artifact exists for this target.
   7. The download goes to a newly created file; its size equals the manifest's and its streamed
      SHA-256 equals the manifest's.
   8. The archive holds only the expected file names, with no path component (what is done with a
      name this version does not know is under "Forward compatibility").
4. GitHub's own asset digest, `SHA256SUMS` and markers in release notes are not consulted.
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
   fallback. Skill auto-update is off by default. What will be written is reviewed on a page of its
   own before anything is (ADR 0014, point 9).
9. The request carries `User-Agent: harness-view/<version>` and nothing about the user or the
   repository.
10. The verifier is the `minisign-verify` crate. No cryptography is written here.

## Consequences

- A compromised release page, CDN or network cannot install anything without the signing key.
- Losing the key strands every copy that pins only that key: nothing it can verify will ever be
  signed again, and it has to be updated by hand. The second key is the way out only for copies
  built with it, so it is pinned before the first can be lost, from 2.0.0 on
  (`docs/RELEASING.md`, "The signing key").
- The first signed release is 2.0.0. 1.x binaries have no updater, so nothing has to be migrated.
- Until code signing lands, Windows SmartScreen and macOS Gatekeeper still warn on first run. The
  signature here protects updates, not the first download; the README says how to verify by hand.
- The verify-and-swap path gets one independent security review before 2.0.0 (#54).

## Forward compatibility (frozen with 2.0.0)

A published client cannot be changed, so what 2.0.0 accepts limits every later release for as long
as 2.0 copies should still update themselves. The rules of that client:

- **Manifest.** `schema` stays 1. An entry of an unknown `kind` is ignored, as is a field it does
  not know; every entry, known or not, still needs a plain file name, a lower-case SHA-256, a size
  and a target of letters, digits, `_` and `-`. Nothing may be removed or renamed. The release side
  is stricter: `hv-release` refuses a kind its own version does not know, so a typo cannot ship.
- **App archive.** Any plain name, found by its kind and target, `.zip` (stored or deflated) or `.tar.gz`, with
  both executables under their 2.0.0 names, flat in one top folder named like the archive. An unknown plain file in that
  folder is skipped: never written, and named in the log. The copy after that update lacks the file
  until its next update, so the new version must run without it.
- **The portable marker** `harness-view.portable` is skipped the same way, and is optional.
- **What still refuses.** An absolute path, `..`, a folder, a link, a device, a duplicate, a hidden
  name, another spelling of a known name or of the marker, and the size limits. An unknown
  program or library (`.exe`, `.dll`, `.so*`, `.dylib`, `.sys`, `.bat`, `.cmd`, `.ps1`, `.sh`, or a
  Unix execute bit) refuses too, and tells the user to download the new version by hand: skipping
  it would install a program that does not start.
- **The staged check.** `harness-view --version` prints `harness-view <version>` first and exits.

`scripts/client_2_0.py` is a frozen copy of the first three points. `check_release_assets.py` runs
it on the assembled files, in the dry run and before publishing, so a release that would strand 2.0
copies fails there even when the current client accepts it. The Rust client and the copy are tested
with one table, `tests/update-client-2.0.json`. Neither is edited to let a release through. A change
2.0 cannot take (another schema, a new library, another layout) needs a last release in the old form
that brings a client able to read the new one, or the decision, in the release notes, that 2.0
copies are updated by hand.

## Note (slice C1, 2026-12-22): how it was built

- **Modules.** `hv-core/src/update/`: `fetch` (check 1, the `Fetch` trait, `HttpFetch` following
  redirects itself so every hop is checked, `FolderFetch` for tests), `verify` (checks 2 to 4),
  `manifest` (the schema and the version rules), `archive` (check 8), `apply` (the staged version
  line, the swap, rollback) and `mod.rs` (`Updater`: checks 5 to 7 and the order). The table at the
  top of `mod.rs` maps each check to its code. `Updater::install` repeats every check from the
  start; nothing an earlier check showed is trusted at install time.
- **Keys.** `update/keys.txt` holds the pinned public keys, one per line: the one
  that signs the releases and the one that will replace it (`docs/RELEASING.md`, "The signing
  key"). Without a key every update would be refused, and the release job's `hv-release verify`
  step would fail. The secret key reaches
  CI as the environment secrets `MINISIGN_SECRET_KEY` and `MINISIGN_PASSWORD` of `release-signing`.
- **Signing needs a second crate.** `minisign-verify` only verifies, so `hv-release` and the tests
  sign with the `minisign` crate (same author). It is a dependency of `hv-release` and a
  dev-dependency of `hv-core` and the CLI; neither shipped executable links it. Only Ed25519 keys
  are accepted (minisign 0.11 defaults to SLH-DSA, which `minisign-verify` cannot read).
- **Archive layout (deviation from point 3.8).** An entry is accepted as `NAME` or as
  `<archive name without extension>/NAME`, the one top folder the 1.x release step packs, with
  `NAME` from a fixed list (both executables, `README.md`, `SCHEMA.md`, `LICENSE`, `THIRD-PARTY.md`,
  `VERSION`). Another folder, `..`, a link or a duplicate is refused; an unknown plain file is
  skipped ("Forward compatibility" above).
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

## Note (slice F1, 2026-12-22): more kinds in the manifest

Point 1 names two kinds. There are four: `app` and `skill`, which the client installs, and
`installer` and `bundle`, which it never does; they are listed so that every published download has a
signed digest to check by hand. The app archive for a target is still the only thing an update
installs. It carries the portable marker, which check 8 skips (ADR 0010 point 11). In a portable
copy the updater's work folder (`state.json`) is in `harness-view-data/update/`.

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
- **Several copies (2.1).** The ticked copies share one review and one confirmation. Each copy has
  its own plan, its own "Replace my changes too" and its own result; each skill is downloaded once.
  The job writes only when the confirmed folders are exactly the planned ones, in order. A copy that
  cannot be planned or fails while it is written says so and the others go on: a copy is a folder of
  its own, so nothing in one depends on another. Only a copy the app may write, at an older or
  unknown version, can be ticked, and every other row says why it cannot.

## Note (security review of C1, 2026-12-22): what changed, and what remains

A review of the C1 implementation found seven problems. What was done about each:

- **The release key.** The manifest job had no condition, so a manual dry run from any ref
  produced a manifest signed with the real key, and the key sat in the env of
  `cargo build -p hv-release`, where every build script and proc-macro could read it. Now the
  `manifest` job builds and writes with no secret in the job and signs a copy with a throwaway key;
  a separate `sign` job, on a tag push only, in the `release-signing` environment (v* tags, a
  required reviewer), builds nothing and hands the two secrets to its one sign step.
  `scripts/check_workflows.py` fails on a secret beside a build and on a release-key signing job
  without the tag condition, the environment, or with a build in it.
- **Packaging.** The release job packed only `harness-view`, so every update would have ended in
  `MissingFile`, and macOS tar could add `._*` entries. Both executables are packed now, with
  `COPYFILE_DISABLE=1`, and `hv-release verify --dir` runs this client's own entry rules
  (`archive::inspect`) on every app archive before anything is signed.
- **Replay.** A signature never expires, and withdrawal was read only from the manifest being
  installed. `state.json` now keeps the newest version of any verified manifest and every version
  any verified manifest withdrew; an older manifest is refused as `Superseded`, and a withdrawal
  stays in force. A withdrawn release's archives and manifest are deleted from its release page
  (docs/RELEASING.md), and `hv-release manifest --previous` refuses a withdrawn list that drops an
  entry.
- **Elevated runs.** The verified archive was opened again by path in the user's data folder, and
  a rollback installed `previous/<v>/` with no check. Now the download and the unpacked files live
  in a fresh, randomly named `.hv-stage-*` folder inside the install folder, the archive is unpacked
  through the handle its digest was checked through, and the kept copies moved from
  `update/previous/<v>/` to `.hv-previous/<v>/` inside the install folder (a deviation from point
  5). They carry SHA-256 digests in `state.json` and are checked after being copied into a fresh
  stage; `state.previous` names a folder only when it is `X.Y.Z`.
- **Archive tests.** Symlink, hardlink, device, FIFO, duplicate, case-colliding and `._` entries
  each have a test; duplicates are now refused by name, case-insensitively.
- **Interrupted swaps** (replaced by the design review note below). An orphaned `.<name>.hv-old` whose new file is missing is put back at the
  next start, not deleted; a file that cannot be put back is named in the error; `update.lock` (a
  system file lock, so a crash never leaves it held) keeps the CLI and the app from updating one
  copy at once.

**Residual risks, accepted for now:**

- **First contact.** Replay protection works only for a copy that has seen a newer verified
  manifest. A copy that never checked after a release was withdrawn can still be served the old,
  validly signed manifest with its archives by anyone holding them (a mirror, a cache, a saved
  copy), and installs that version. Deleting the withdrawn assets narrows this to copies of those
  files kept elsewhere; closing it needs an expiring signature (a signed "latest" statement with a
  date), which minisign's trusted comment could carry in a later schema.
- **The user's own data folder.** The newest version seen and the withdrawn list live in
  `state.json` in the user's data folder, which a process of that user can rewrite, and so reset
  replay protection. Such a process can replace a user-writable install's executables directly
  anyway, and a protected install's update still needs a validly signed release.
- **The lock** can be held by any process that can write the install folder, which blocks updates
  (`Busy`). That denies an update; it installs nothing.

## Note (design review, 2026-12-22): one copy, several processes, any crash

- **What belongs to the copy lives with the copy.** The lock (`.hv-update.lock`) and the record of
  the rollback copy (`.hv-previous/kept.json`: the version and the SHA-256 of each file) are in the
  install folder. In the data folder they followed the user, so two data folders used with one
  install (`HV_HOME`, two accounts) did not exclude each other and disagreed about the rollback.
  `state.json` stays in the data folder: it holds only what this user's checks have seen.
- **Everything is read again under the lock.** The app can stay open while
  `harness-view update --apply` replaces it. An install asks the installed `harness-view` for its
  version, not the running process; when that is already the offered version it is reported as
  installed and nothing is swapped, since installing it over itself would make it its own rollback.
  A rollback goes only to the version the user was shown. `state.json` is merged with what is on
  disk at every save: the newest version seen and the withdrawn list only ever grow.
- **A swap is all or nothing across a crash.** `.hv-swap` is written before the first rename and
  removed after the last. A start that finds it puts every old file back and removes the added
  ones, so a new command line never stays beside an old app. The files are swapped one at a time, so
  at least one executable is always there to be started, and the copy is recognised while the other
  exists only as `.<name>.hv-old`. A test stops the swap, the keeping and the repair at every step.
- **One rollback copy.** Once the replaced version is recorded, every other version under
  `.hv-previous` is deleted.

## Note (release page, 2026-12-22, H39): names, and the notes in the dialog

Decided before 2.0.0 was published, so no copy exists that follows the older rule.

- **Names are for people and carry no version** (`scripts/release_files.py`). The client never reads
  meaning from one: it finds the app archive by kind and target, and a skill of its own version as
  `<skill>.zip`. A later release may rename an app archive; 2.0 copies still find it.
- **The marker is skipped, not refused.** The archive is also the portable download. Refusing the marker
  kept an update from turning an installed copy portable; never writing it keeps the same promise. It
  is not among the names the swap installs, and a link, a folder, a duplicate, another spelling or an
  executable of that name still refuses. `update_test.rs` updates both kinds of copy from an archive with
  the marker.
- **The notes in the dialog** are the release body from GitHub's API, unsigned text shown as plain text;
  the manifest carries none. The dialog shows what is above the line `<!-- end of notes -->`, and the
  whole body when there is no such line. Nothing is decided from it.

## Note (2.1, #113): the installed version is known, and Windows' list follows it

- **What is installed is read, not remembered.** `OnDisk` asks the installed `harness-view` for its
  version when the app starts, before each check, and when the file has changed (looked at every
  half minute), so an update made by another window or by the command line shows too. One that does
  not answer is read from the `VERSION` file beside it. Nothing is read while `.hv-swap` is there.
- **Check 5 compares with the newer of the two**, the running version and the installed one. The
  release that waits for a restart is not offered again, a newer one is, and the withdrawn notice is
  about the version compared with. This only refuses more: nothing older than the running version
  passes that did not before. After a rollback the version that still runs is not offered again
  either.
- **An install of the installed version is a refusal** (`AlreadyInstalled`), before anything is
  downloaded, and no longer a success: only the caller decides that it is not an error.
- **Restart** starts the program in the install folder, not the path the running one has now (the
  swap renamed that). The new program says `ready` on its output once its window works; the old one
  closes only then. A version without this (after a rollback) counts as started when it still runs
  after ten seconds.
- **Windows' list of apps** (`update/listed.rs`). After an install and a rollback, and at the app's
  start for an update an older version made, `DisplayVersion` of our installer's entry is set to the
  installed version, only when its `InstallLocation` is this folder and the copy is not portable.
  Nothing reads it back: the installer compares the `VERSION` file and writes the whole entry again,
  and its uninstaller does not look at it. A failure is a line in the log.
