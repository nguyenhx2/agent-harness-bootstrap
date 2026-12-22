---
name: release
description: Cut a release of this repo - bump the version, write the CHANGELOG section, run the eval and benchmarks, build the installable .zip artifacts with a VERSION inside, tag, and publish to GitHub with standard-format notes. Use when the user asks to "release", "cut a release", "publish a version", "tag a version", "phát hành", "ra bản mới", or after a batch of changes that should ship.
argument-hint: "[X.Y.Z] [concise|detailed]"
allowed-tools: Bash(python:*), Bash(python3:*), Bash(git:*), Bash(gh:*), Read, Write, Edit, Grep, Glob, AskUserQuestion
metadata:
  internal: true
---

# Release

Performs a release to the standard in [`docs/RELEASING.md`](../../../docs/RELEASING.md). That file is
the rule; this skill is the executable form of it. Read it if anything here is ambiguous.

**A tag with no artifact is not a release.** The single most common failure is shipping a version
nobody can install and nobody can identify once installed. Every step below exists to prevent that.

**The release notes are concise by default.** Use the detailed style only when the owner asks for it, with
`detailed` as an argument or in words ("detailed notes", "full notes"). Do not offer it, and do not
choose it because a release is large.

## Procedure

**1. Decide the version.** Semver, from what actually changed since the last tag:

```bash
git describe --tags --abbrev=0 2>/dev/null || echo "no tags yet"
git log $(git describe --tags --abbrev=0 2>/dev/null)..HEAD --oneline
```

- A skill or `harness-view` behaves differently or gains a feature - new assets, rules, agents or
  commands, a changed default: **MINOR**.
- Nothing behaves differently - fixes that restore the intended behaviour, CI, and a round that
  touches only media, the site or docs: **PATCH**.
- **MAJOR** is the owner's call, never yours. A breaking change to an asset, a `manifest.json` key
  or the scaffolder contract is the case for one: stop, say what breaks, and go on only when the
  owner has asked for that major version explicitly.

Pick the number yourself by these rules and carry on; a MINOR or PATCH bump needs no confirmation.
State the number and the reason for it (what changed, and which rule that makes it) when you
start and again in the final report.

**Then bump the version inside each skill.** Set `version: X.Y.Z` in the frontmatter of every
`SKILL.md` (`harness-bootstrap/SKILL.md`, `spec-builder/SKILL.md`). This is what makes an installed
skill self-identifying even before the packager injects its `VERSION` file, and the preflight in
step 3 fails the release if a `SKILL.md` version does not match the tag.

**And bump the tool.** `tools/harness-view/Cargo.toml`, then `cargo update --workspace` to
carry the number into `Cargo.lock`. The release workflow builds with `--locked`, which refuses to
update the lockfile, so bumping the manifest alone stops the release workflow after the tag is
already pushed - a tag with no release behind it. `validate_release.py` checks both.

**And the other carriers.** "Where the version lives" in
[`docs/RELEASING.md`](../../../docs/RELEASING.md) is the full list.
`.claude-plugin/marketplace.json` is bumped by hand; without it plugin users never receive the
release. `docs/assets/CAPTURED.json` is not typed: it records which version the UI screenshots were
captured from, so retake the screenshots from a build of X.Y.Z with
`py -3.13 scripts/capture/capture_screens.py <sample repository> --build` and let that script write the file. `plugins/` and each
skill's `.claude-plugin/plugin.json` are generated in step 2.

**2. Write the CHANGELOG entries, then rebuild the plugin tree.** The release body is
CHANGELOG-driven: CI writes it with `scripts/release_notes.py`, never by hand. Two kinds of entry, for
two readers.

- Add `## [X.Y.Z] - YYYY-MM-DD` at the top of **`harness-bootstrap/CHANGELOG.md`**,
  **`spec-builder/CHANGELOG.md`** and **`tools/harness-view/CHANGELOG.md`** (Keep a Changelog
  format, newest first). Cover only what touched that part; one with no functional change still
  gets a one-line no-op entry, because `validate_release.py X.Y.Z` requires the entry in all three.
- Then add the `## vX.Y.Z` section to the repo-root `CHANGELOG.md`. **This is the release page**, and
  what the app shows in its update dialog. Write it last, from the entries above, for a user.
- Regenerate the plugin tree: `python scripts/build_plugins.py`. It writes `plugins/`,
  `.agents/plugins/marketplace.json` and each skill's `.claude-plugin/plugin.json` with the bumped
  version; never edit any of them by hand. It stops if `.claude-plugin/marketplace.json` and
  `harness-bootstrap/SKILL.md` name different versions.
- Then validate the whole set: `python scripts/validate_release.py X.Y.Z` and
  `python scripts/build_plugins.py --check` must both pass.

**The root section, for users.** A summary of one or two sentences, then `### Before you update` (what
breaks and what to do, first), `### Added`, `### Changed`, `### Fixed`, `### Removed`; only those that
apply. About one screen.

- One plain sentence per bullet: what the user notices. One more only when they have to do something.
- No file name, flag, rule id, issue number or internal name, unless the user has to type it. No bold
  text, link or table: the app shows this as plain text.
- Leave out what no user notices: refactoring, tests, CI, a bug that was never in a release.

Before: "**`split_review` alone decides between one reviewer and two.** `solo_review` is accepted and does
nothing; `team_pack` no longer splits the review."
After: "The full agent team, and a second reviewer, are now choices you make during setup."

`python scripts/release_notes.py --check` refuses a section that is too long or names internals. Shorten
the text; do not raise the limits to get a release out.

**The entries of the parts, for the detail.** Group under **Added / Changed / Fixed / Removed**, with
breaking changes in their own section first. Files, flags and reasons belong here.

- One item, one line: what it is and the one-clause why. Link to a doc instead of explaining at length.
- For a **Fixed** entry, name the **failure mode**, not just the patch. "Fixed a bug in the hooks"
  tells a reader nothing; "hooks failed OPEN under WSL, so the guardrails silently stopped guarding"
  tells them whether they were exposed.

In both: no em-dashes, no hype, no unsourced numbers - every figure must trace to a script in this repo,
and a modelled figure says it is modelled. Include a count only when it changed (e.g. `15 -> 21 cases`).

**3. Preflight.** This is the gate, not a formality:

```bash
python scripts/package.py --version X.Y.Z --check
```

It refuses on a non-semver version, a missing `## vX.Y.Z` CHANGELOG section, a missing `SKILL.md`, a
`SKILL.md` whose `version:` does not match the tag, or a scaffolder with no manifest. If it fails, fix
the cause - do not work around it.

**4. Prove the harness still works.** All must exit 0. Do not ship a harness whose guardrails do not
block, whose diagrams do not render, or whose figures contradict the scripts.

```bash
python eval/guardrail_eval.py                       # every case green; the count is derived, never hardcoded
python benchmark/benchmark.py                       # must exit 0
python harness-bootstrap/scripts/port.py --self-test # Cursor/Codex adapter, must be 34/34
python scripts/check_numbers.py                     # figures match the scripts
python scripts/check_mermaid.py                     # every diagram renders (needs node)
python scripts/release_notes.py --check             # the notes are short and plain
python scripts/check_release_assets.py --self-test  # a release holds the listed files and no other
```

**5. Build the artifacts.**

```bash
python scripts/package.py --version X.Y.Z
```

Produces, under `dist/`: one `.zip` per skill, one bundle `.zip`, and `SHA256SUMS`. Each archive
carries a `VERSION` file **inside the skill directory**, so an installed skill is self-identifying.
The script verifies this and prints it - read the output rather than assuming.

The apps, the installer and the signed manifest are built by CI only. `scripts/release_files.py` lists
every file of a release; the output of the eval and the benchmark stays with the workflow run.

**6. Tag and publish.** Read the notes as a user would, then push the tag; never hand-write the body.

```bash
python scripts/release_notes.py X.Y.Z               # what the page will say; fails when it is not concise
git tag -a vX.Y.Z -m "vX.Y.Z"
git push origin vX.Y.Z
```

CI writes the same notes and publishes (idempotently: it edits and re-uploads if the release already
exists). Do not publish by hand: only CI can sign the manifest, and without it no app updates.

**Only when the owner asked for detailed notes**, replace the body once CI has published:

```bash
python scripts/release_notes.py X.Y.Z --style detailed --run-url <the release run> -o notes.md
gh release edit vX.Y.Z --notes-file notes.md
```

**7. Verify what you published.** Do not report success from the fact that the command exited 0:

```bash
gh release view vX.Y.Z --json assets -q '.assets[].name'
```

Confirm it is the list of `scripts/release_files.py`. If it is empty, the release is a tag and must be
fixed or withdrawn.

## Withdrawing a bad release

If a release shipped without artifacts, or with a red eval, withdraw it rather than leaving it for
someone to install. The steps are "Withdrawing a release" in
[`docs/RELEASING.md`](../../../docs/RELEASING.md); follow them there, in order.

From 2.0.0 a withdrawn release is not deleted. It is marked a pre-release, its version goes into
`tools/harness-view/WITHDRAWN` and the fix is published, and only its app archives and its signed
manifest are removed. Copies already running it learn from the next manifest that they must update,
and the page and its notes stay. `gh release delete --cleanup-tag` is for a 1.x release only, which
has no updater.

Either way, record it under **Removed** in the affected `CHANGELOG.md`, with the reason.

## Quality gate

- [ ] Version is semver and chosen by the rules in step 1, and the number and its reason were
      stated. A MAJOR bump only on the owner's explicit request.
- [ ] `version:` in every `SKILL.md` frontmatter matches the tag.
- [ ] Each skill's `CHANGELOG.md` and `tools/harness-view/CHANGELOG.md` have a
      `## [X.Y.Z] - YYYY-MM-DD` entry (no-op note allowed), the root `CHANGELOG.md` has its
      `## vX.Y.Z` section, and `validate_release.py X.Y.Z` passes.
- [ ] `marketplace.json` and `CAPTURED.json` carry X.Y.Z, and `build_plugins.py --check` passes.
- [ ] `package.py --version X.Y.Z --check` passes.
- [ ] `guardrail_eval.py` is fully green (the count is derived, never hardcoded), `benchmark.py`
      exits 0, `port.py --self-test` is 34/34, `check_numbers.py` and `check_mermaid.py` pass.
- [ ] `dist/` contains the two skill zips, the bundle and `SHA256SUMS`.
- [ ] Each zip carries `VERSION` inside the skill directory (the packager prints this - check it).
- [ ] `gh release view` lists the attached assets. A release with no assets is not done.
- [ ] Notes were written by `release_notes.py`, concise unless the owner asked for detailed, and
      `release_notes.py --check` passes. Someone who has never seen this repository's code
      understands every line; breaking changes (if any) come first.
- [ ] No em-dashes anywhere in the notes.
