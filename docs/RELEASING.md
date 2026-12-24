# Releasing

**English** · [日本語](RELEASING.ja.md)

Both skills, `harness-bootstrap` and `spec-builder`, and the Harness View tool release together
under one version (`vX.Y.Z`). The release is CHANGELOG-driven: the GitHub release body is written from
the CHANGELOG files, never typed by hand. The `release` skill in `.claude/skills/release/` is
the executable form of this page.

```mermaid
%%{init: {"flowchart": {"rankSpacing": 30, "nodeSpacing": 20}}}%%
flowchart TD
    subgraph LOCAL["On your machine"]
        direction LR
        B["Bump version"] --> C["Write CHANGELOGs"]
        C --> P["Rebuild plugins/"]
        P --> V{"Gates<br/>green?"}
        V -->|"no"| C
    end
    subgraph CI["CI, on the tag"]
        direction LR
        G["Re-run gates"] --> X["Build and test binaries"]
        X --> Z["Build zips"]
        Z --> N["Write notes"]
        N --> A["Collect zips and binaries"] --> R(["Publish"])
    end
    LOCAL -->|"push tag"| CI
    style LOCAL fill:transparent,stroke:#888
    style CI fill:transparent,stroke:#888

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class B,C mod
    class P,Z,N,X,A det
    class V,G gate
    class R art
```

## Where the version lives

Every one of these must carry `X.Y.Z`. A stale one ships something that misreports itself or never
reaches the user.

| File | Why it matters | Checked by |
|---|---|---|
| `harness-bootstrap/SKILL.md`, `spec-builder/SKILL.md` (`version:`) | An installed skill identifies itself | `validate_release.py`, `package.py --check` |
| `tools/harness-view/Cargo.toml` | Compiled into the binary (`--version`, Windows VERSIONINFO, the status bar and About page) | `validate_release.py`, the `binaries` job |
| `tools/harness-view/Cargo.lock` | The `binaries` job builds `--locked`; a stale lock fails every platform after the tag is pushed. Run `cargo update --workspace` | `validate_release.py` |
| `.claude-plugin/marketplace.json` | The only field a `/plugin update` reads; without the bump, plugin users never get the release | `validate_release.py X.Y.Z` |
| `plugins/` (generated) | The Cursor, Codex and Agent Plugins copies of the skills | `build_plugins.py --check` |
| `docs/assets/CAPTURED.json` | The UI screenshots burn the version into their pixels | `validate_release.py X.Y.Z` |

## Procedure

1. **Bump the version** in every file in the table above except `plugins/`, which is generated,
   and `docs/assets/CAPTURED.json`, which the capture script writes. Retake the UI screenshots after the
   bump with one command, and look at every picture before committing it:

   ```bash
   py -3.13 scripts/capture/capture_screens.py <sample repository> --build
   ```

   It builds the app in debug (the capture variables do not exist in a release build), opens a copy
   of the repository, and writes the pictures of the graph, its arrangement menu, its Key, Assess, Plan and
   Settings in English, Japanese and dark with their provenance. The plan's task titles are replaced by neutral ones,
   because they are the sample owner's work. Use the harness `CAPTURED.json` names in `target`, so the figures
   stay comparable.
2. **Write the CHANGELOG entries.**
   - Each skill's own `CHANGELOG.md` and `tools/harness-view/CHANGELOG.md` get
     `## [X.Y.Z] - YYYY-MM-DD` at the top ([Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
     newest first). A skill with no functional change still gets a one-line entry saying so.
     These carry the detail: files, flags, reasons. Group under Added, Changed, Fixed and Removed. A
     Fixed entry names the failure mode, not the patch, and only a bug that was in a release.
   - The repo-root `CHANGELOG.md` gets a `## vX.Y.Z` section, which is the release page and the
     update dialog of the app. Write it for a user, as [The release notes](#the-release-notes) says.
   - No em dashes; every figure traces to a script.
3. **Regenerate the plugin tree**: `py -3.13 scripts/build_plugins.py`, and the table of released
   skill files with the releases tagged since: `py -3.13 scripts/skill_hashes.py`.
4. **Run the gates.** All must pass:

   ```bash
   py -3.13 scripts/validate_release.py X.Y.Z
   py -3.13 scripts/build_plugins.py --check
   py -3.13 scripts/package.py --version X.Y.Z --check
   py -3.13 scripts/release_notes.py --check
   py -3.13 scripts/check_release_assets.py --self-test
   py -3.13 eval/guardrail_eval.py
   py -3.13 benchmark/benchmark.py
   py -3.13 scripts/check_numbers.py
   py -3.13 scripts/check_mermaid.py
   ```

5. **Tag and push.**

   ```bash
   git tag -a vX.Y.Z -m "vX.Y.Z"
   git push origin vX.Y.Z
   ```

6. **CI publishes.** The `release` workflow re-runs the eval, the benchmark, `package.py --check`
   and `validate_release.py X.Y.Z`, builds the zips, and writes the body with
   `release_notes.py X.Y.Z`. The output of the eval and the benchmark stays with the workflow run,
   which the body links to. The `binaries` job builds the `harness-view` programs, packs one archive
   per target and the Windows installer, and starts each of them; the `manifest` job writes and checks
   `manifest.json`, and the `sign` job signs it with the release key (see
   [The update manifest](#the-update-manifest)). The release is published last, with all of them
   attached.
7. **Check what was published**: `gh release view vX.Y.Z --json assets -q '.assets[].name'`. A
   release with no assets is a tag, not a release.

## The release notes

Two styles, both written by `scripts/release_notes.py` from the CHANGELOGs:

| Style | What it is | When |
|---|---|---|
| `concise` (default) | The `## vX.Y.Z` section of the root `CHANGELOG.md` | Every release; CI publishes this one |
| `detailed` | The `## [X.Y.Z]` sections of both skills and the tool, one block each | Only when the owner asks for it |

The concise section is for someone who uses the project and does not build it. One or two sentences of
summary, then **Before you update** (what breaks, first), **Added**, **Changed**, **Fixed** and
**Removed**, using only those that apply. Each bullet is one plain sentence with what the user
notices, and one more when they have to do something. No file name, flag, rule id or internal name,
unless the user has to type it. About one screen in all.

Before:

> - **`split_review` alone decides between one reviewer and two.** `solo_review` is accepted and does
>   nothing; `team_pack` no longer splits the review.

After:

> - The full agent team, and a second reviewer, are now choices you make during setup.

`release_notes.py` refuses a section that is too long or names internals (`--check`, on every push,
and again before it writes the body). When it does, shorten the text; the detail belongs in the
changelog of the part. Under either style it adds the table "Which file do I need?" and one link to
the changelogs, below the line `<!-- end of notes -->`. The app's update dialog reads the release
body from GitHub and shows only what is above that line, as plain text, so the notes hold no bold
text, link or table. `manifest.json` carries no notes. The app reads at most 1 MiB of GitHub's answer.

For the detailed style, publish as always and then replace the body:

```bash
py -3.13 scripts/release_notes.py X.Y.Z --style detailed --run-url <the release run> -o notes.md
gh release edit vX.Y.Z --notes-file notes.md
```

## What a release holds

Every file on the page has a reader, and one name that never changes, so
`releases/latest/download/<name>` always works. `scripts/release_files.py` is the list.

| File | Manifest kind | Who needs it |
|---|---|---|
| `harness-view-windows-x64-setup.exe` | `installer` | a Windows user |
| `harness-view-windows-x64-portable.zip` | `app` | a Windows user who wants no installation; the self-update |
| `harness-view-macos-apple-silicon-portable.tar.gz` | `app` | a Mac user; the self-update |
| `harness-view-macos-intel-portable.tar.gz` | `app` | a Mac user; the self-update |
| `harness-view-linux-x64-portable.tar.gz` | `app` | a Linux user; the self-update |
| `agent-harness-bootstrap.zip` | `bundle` | someone who installs both skills by hand |
| `harness-bootstrap.zip`, `spec-builder.zip` | `skill` | the Skills page of the app; someone who wants one skill |
| `SHA256SUMS` | - | someone who checks a download |
| `manifest.json`, `manifest.json.minisig` | - | the self-update |

A new file is added to `release_files.py`, to `hv-release` and to this table, or the release fails:
`check_release_assets.py` compares the folder with the list before anything is uploaded. Ask first who
downloads it. Test output is on the workflow run. The intro clips are not in a release:
they are committed under `video/` and GitHub Pages serves them.

## What enforces this

| Rule | Enforced by |
| --- | --- |
| Each skill and the tool have a valid `## [X.Y.Z] - YYYY-MM-DD` entry, newest first | `validate_release.py X.Y.Z` (release gate) |
| A skill's newest CHANGELOG version matches its `SKILL.md`, and both skills agree | `validate_release.py`, also on every push (`eval.yml`, `guardrails` job) |
| The repo-root `CHANGELOG.md` has a `## vX.Y.Z` section, and the tag matches `SKILL.md` | `package.py --version X.Y.Z --check` |
| The plugin manifests state the licence in `LICENSE.md` | `validate_release.py` |
| The generated `plugins/` tree matches the skills | `build_plugins.py --check` (`eval.yml`) |
| The release body comes from the CHANGELOGs | `release_notes.py`, called by `release.yml`; exits non-zero when no entry exists |
| The concise notes stay short and free of internals | `release_notes.py --check` (`eval.yml`), and again when the body is written |
| Documents name only files a release carries | `check_release_assets.py --self-test` (`eval.yml`) |
| Every archive carries a `VERSION` file matching the tag | `release.yml`, "Assert VERSION is inside every archive" |
| The built binary reports the release version | the `binaries` job runs `harness-view --version` and checks the exe metadata |
| A re-run does not fail on an existing release | `gh release edit` and `gh release upload --clobber` |
| The application icons are complete and match their SVG source | `make_icons.py --check` (`eval.yml`) |
| No em dashes in the notes | convention, checked in review |
| `manifest.json` lists every download with size and SHA-256: each target's archive, the installer, every zip | `hv-release manifest` in the `manifest` job; refuses a missing or an unknown file |
| A release holds the files of `release_files.py` and no other, and the signed manifest and `SHA256SUMS` list every download | `check_release_assets.py`, in the `manifest` job (dry runs too) and again in `publish` before anything is uploaded |
| Every app archive starts from the unpacked copy and keeps its data beside it, and in the user folder once the marker is deleted | `package_app.py --check` in the `binaries` job and on three systems in `eval.yml` |
| The Windows installer is per user, deletes only its own files, and survives install, upgrade, a refused downgrade and uninstall | `check_installer.py`: the script on every push (`eval.yml`), the compiled installer in the `binaries` job and the Windows leg of `eval.yml` |
| Every app archive holds both executables, the portable marker and nothing the updater refuses | `hv-release verify --dir` runs the client's own archive rules on each one |
| A copy of 2.0.0 can still update to this release | `check_release_assets.py` runs `client_2_0.py`, a frozen copy of that client's rules, on the manifest and every app archive |
| The withdrawn list never drops a version the last published manifest withdrew | `hv-release manifest --previous` |
| The manifest is signed and the shipped app can verify it | `hv-release sign` in the `sign` job, then `hv-release verify` with the key compiled into `hv-core` |
| Only a tag push signs with the release key, in the `release-signing` environment, with no build in that job and no secret beside any build | `check_workflows.py` |

## Frozen text of an earlier release

`harness-bootstrap/assets/baseline/1.25.0.json.gz` is how the scaffolder tells an edit in a harness
that has no `.claude/harness.json`. Since 2.0 every harness carries that record, so a 2.x minor
freezes nothing by default. Freeze the release before it (`VERSION` in `scripts/freeze_baseline.py`,
keeping the 1.25.0 file) when the record alone does not cover the upgrade:

- the record's format or its hash changes, so that an existing record cannot be read;
- an existing record is known to be wrong or missing for files the release wrote.

Inside format version 1, a release may add keys and may write a file entry as an object with a
`sha256` key: the 2.0 reader accepts and keeps both. Anything else needs a higher `RECORD_VERSION`,
which every older skill refuses.

## The update manifest

From 2.0.0, Harness View updates itself, and it trusts exactly one file of a release:
`manifest.json`, signed with minisign (`tools/harness-view/docs/adr/0004-update-trust-model.md`).
GitHub's asset digests, `SHA256SUMS` and the release notes are never consulted. Two jobs of
`release.yml` make it, so the release key is in reach of one step of a tag push and nothing else:

- **`manifest`**, on every run, with no secret anywhere in the job. It builds `hv-release`
  (`tools/harness-view/crates/hv-release`, never shipped), downloads the last published
  `manifest.json` when there is one, and writes the new one:

  ```bash
  hv-release manifest --version X.Y.Z --dir files --withdrawn WITHDRAWN --previous prev/manifest.json -o manifest.json
  ```

  It then signs a copy with a throwaway key made in the job (`hv-release keygen`) and verifies it
  with `--key` and `--dir`, so a dry run exercises the whole path and still produces nothing signed
  by the release key. A signature never expires: a genuinely signed manifest from a dry run could
  later be paired with swapped assets.
- **`sign`**, on a tag push only, in the GitHub Environment `release-signing`. It builds nothing:
  it runs the `hv-release` the `manifest` job built, passes the two secrets to the one sign step,
  and verifies the result with the public keys compiled into `hv-core`.

`publish` needs `sign`, so a release whose manifest is missing a download, holds an archive the
updater would refuse, drops a withdrawn version, is not signed, or does not verify under the key
compiled into the app is never published.

### What a later release may change

Copies of 2.0.0 update themselves with the code they have, which nobody can change any more. A later
release may add a kind of download to the manifest and a plain file (text, data) to the top folder
of the app archive; a 2.0 copy ignores the first and skips the second, so the program must run
without that file. It may not add a program or library to the archive, add a folder, rename an
executable, change the archive format or raise the manifest's `schema`: every 2.0 copy would refuse
it, and `check_release_assets.py` fails the release first. `scripts/client_2_0.py` and its table are
frozen; do not edit them to get a release out. The rule and the way out are in
`tools/harness-view/docs/adr/0004-update-trust-model.md`, "Forward compatibility".

### The archives and the installer

The archive of a target is the portable download and what the self-update installs from. It carries
the marker `harness-view.portable`, which the updater skips, so an update never changes where a copy
keeps its data (ADR 0010 point 11).

The programs and the installer are not code-signed for Windows and not notarised by Apple; the
tool's README tells the user what each system shows. The installer is compiled by the Inno Setup
that the `windows-2025` runner image carries; nothing installs it. When a new image drops it or
moves to version 7, the build fails with a message rather than producing a different installer.

To rehearse all of it, start the `release` workflow by hand with a version: it builds, packs,
installs and uninstalls, and lays out the release folder, and it signs only with a throwaway key.

### The signing key

The release key is an Ed25519 minisign key. The public half is compiled into the app; the secret
half lives in two secrets of the `release-signing` environment. To create it, once, on a trusted
machine:

```bash
cd tools/harness-view
MINISIGN_PASSWORD='<a long passphrase>' cargo run -p hv-release -- keygen --out ~/harness-view-release.key
```

1. Put the printed public key line into `tools/harness-view/crates/hv-core/src/update/keys.txt`
   and commit it. A build without a key refuses every update, and the `sign` job fails.
2. Create the environment (Settings, Environments, New environment) named `release-signing`:
   - **Deployment branches and tags**: selected tags only, the rule `v*`. No branch may deploy to
     it, so a workflow started from a branch never reaches its secrets.
   - **Required reviewers**: at least one maintainer. Every tag push then waits for a person to
     approve the signing before the key is used.
3. Add two **environment** secrets to `release-signing` (not repository secrets, which every job
   could read): `MINISIGN_SECRET_KEY` with the whole contents of `~/harness-view-release.key`, and
   `MINISIGN_PASSWORD` with the passphrase. If an earlier setup put them in the repository
   secrets, delete them there.
4. Generate a second key the same way, add its public line to `keys.txt` as the second line, and
   keep both its files offline, apart from the first. **This has to ship while the first key still
   exists.** A copy trusts only the keys it was built with, so a second key made after the first is
   lost reaches nobody. A copy that knows only the lost key has to be updated by hand.

Replacing the first key, whether it is lost, leaked or just old:

1. Put the second key and its passphrase into the two secrets of `release-signing`. Every copy built
   with both keys verifies what it signs; nothing has to be signed with the old key.
2. Generate a third key, and make `keys.txt` hold the second and the third, in that order. The next
   release then carries both, and the way out exists again. Copies that skip that release still
   verify later ones as long as the second key signs them.
3. If the first key leaked, say so in the release notes: copies that were not updated still trust it.

A key made with the `minisign` tool works as well, as long as it is Ed25519: the app verifies with
`minisign-verify`, which reads only Ed25519 signatures.

To check a release by hand: `minisign -Vm manifest.json -P <public key>`, then compare the
archive's SHA-256 with its entry in `manifest.json`.

## Withdrawing a release

A release that must not be installed any more is not deleted: copies already running it need to
hear about it.

1. Mark it as a pre-release on GitHub, so it is no longer the latest.
2. Add its version to `tools/harness-view/WITHDRAWN` and publish the fix. Every later manifest
   carries the list, so a copy running a withdrawn version is told to update even if it skipped a
   release. The list only grows: `hv-release manifest --previous` refuses a release whose list
   drops a version the last published manifest withdrew.
3. Delete the withdrawn release's app archives and its signed manifest, keeping the release page
   and its notes:

   ```bash
   for a in $(gh release view vX.Y.Z --json assets -q '.assets[].name' | grep -E '^(harness-view-|manifest\.json)'); do
     gh release delete-asset vX.Y.Z "$a" --yes
   done
   ```

   A signature never expires, so while they are published, anyone can serve that old manifest
   with its archives to a copy that has not yet seen a newer manifest. A copy that has seen one
   refuses it on its own: it remembers the newest verified version and every withdrawn one.
4. Record it, with the reason, under **Removed** in the affected `CHANGELOG.md`.

A 1.x release (no updater) can still be deleted outright:

```bash
gh release delete vX.Y.Z --yes --cleanup-tag
```

The web site takes nothing from a release, so none has to be kept for it.
