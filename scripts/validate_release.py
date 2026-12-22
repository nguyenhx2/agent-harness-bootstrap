#!/usr/bin/env python3
"""Version-sync gate for the two skills' CHANGELOGs. Run by CI and before cutting a release.

Checks (all cheap, all deterministic):
  1. every skill has a CHANGELOG.md
  2. its newest entry is a valid `## [X.Y.Z] - YYYY-MM-DD` heading
  3. entries are newest-first (by semver, not by file order)
  4. the newest CHANGELOG version matches that skill's SKILL.md frontmatter `version:`
  5. both skills' SKILL.md frontmatter agree on the version - they are released together as one
     repo version, so one skill bumped without the other is a half-finished release

With a version argument, additionally:
  6. every skill has an entry for exactly that version - the release gate CI runs before
     publishing, so a tag can never ship a placeholder body

Exit 0 = clean (prints one summary line). Exit 1 = problems (printed one per line).

    py -3.13 scripts/validate_release.py           # structure + sync only
    py -3.13 scripts/validate_release.py 1.8.0     # plus: both skills carry a 1.8.0 entry,
                                                   # and every Japanese UI string is translated
    py -3.13 scripts/validate_release.py --self-test
"""
from __future__ import annotations

import importlib.util
import json
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
SKILLS = ("harness-bootstrap", "spec-builder")

ENTRY = re.compile(r"^##\s*\[(\d+\.\d+\.\d+)\]\s*-\s*(\d{4}-\d{2}-\d{2})\s*$", re.M)
# Any bracketed version heading, valid or not - the delta against ENTRY is a malformed heading
# (usually a bad or missing date) that release_notes.py would happily extract; catch it here with
# a clear message instead of letting the two scripts disagree about what counts as an entry.
LOOSE_ENTRY = re.compile(r"^##\s*\[(\d+\.\d+\.\d+)\][^\n]*$", re.M)


def ver_tuple(v: str) -> tuple[int, int, int]:
    return tuple(int(x) for x in v.split("."))  # type: ignore[return-value]


def skill_md_version(path: pathlib.Path) -> str | None:
    if not path.is_file():
        return None
    text = path.read_text(encoding="utf-8")
    m = re.search(r"^version:\s*(.+?)\s*$", text, re.MULTILINE)
    return m.group(1).lstrip("vV") if m else None


def check_workspace(tool: pathlib.Path, expected: str | None) -> list[str]:
    """The harness-view workspace carries one version, and Cargo.lock agrees with it.

    - the root Cargo.toml has `[workspace.package] version = "X.Y.Z"`, equal to `expected`;
    - every crate under `crates/` takes `version.workspace = true` - a crate with a literal version
      of its own is the drift this exists to stop, even when the number happens to match today;
    - Cargo.lock lists every workspace package at that version. The release builds with --locked,
      which refuses to update the lock, so a stale entry fails all four platform builds AFTER the
      tag is pushed. That happened on v1.12.1.
    """
    rel = "tools/harness-view"
    errs: list[str] = []
    root_toml = tool / "Cargo.toml"
    if not root_toml.is_file():
        return [f"{rel}/Cargo.toml is missing - the binaries' version and licence come from it, "
                "so nothing about them was checked"]
    try:
        root = tomllib.loads(root_toml.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as e:
        return [f"{rel}/Cargo.toml does not parse: {e}"]
    ws_v = root.get("workspace", {}).get("package", {}).get("version")
    if not isinstance(ws_v, str) or not re.fullmatch(r"\d+\.\d+\.\d+", ws_v):
        return [f"{rel}/Cargo.toml has no [workspace.package] version = \"X.Y.Z\""]
    if expected and ws_v != expected:
        errs.append(f"{rel}/Cargo.toml is {ws_v} but the repo version is {expected} - bump it, "
                    "or the released binaries report the wrong version")

    packages: list[str] = []
    crates = sorted(p for p in (tool / "crates").glob("*/Cargo.toml"))
    if not crates:
        errs.append(f"{rel}/crates/ holds no crate - the workspace has nothing to release")
    for man in crates:
        where = man.relative_to(tool).as_posix()
        try:
            pkg = tomllib.loads(man.read_text(encoding="utf-8")).get("package", {})
        except tomllib.TOMLDecodeError as e:
            errs.append(f"{rel}/{where} does not parse: {e}")
            continue
        name = pkg.get("name")
        if not isinstance(name, str):
            errs.append(f"{rel}/{where} has no package name")
            continue
        packages.append(name)
        if pkg.get("version") != {"workspace": True}:
            errs.append(f"{rel}/{where}: package `{name}` sets its own version "
                        f"({pkg.get('version')!r}) - use `version.workspace = true`, the "
                        "workspace has one version")

    lock = tool / "Cargo.lock"
    if not lock.is_file():
        errs.append(f"{rel}/Cargo.lock is missing - the release builds with --locked")
        return errs
    try:
        locked = tomllib.loads(lock.read_text(encoding="utf-8")).get("package", [])
    except tomllib.TOMLDecodeError as e:
        return errs + [f"{rel}/Cargo.lock does not parse: {e}"]
    local = {p.get("name"): p.get("version") for p in locked if "source" not in p}
    for name in packages:
        got = local.get(name)
        if got is None:
            errs.append(f"{rel}/Cargo.lock has no entry for the workspace package `{name}` - "
                        "`cargo update --workspace` regenerates it")
        elif got != ws_v:
            errs.append(f"{rel}/Cargo.lock says `{name}` is {got} but the workspace is {ws_v} - "
                        "run `cargo update --workspace`, or the release workflow's "
                        "`cargo build --locked` fails on every platform")
    return errs


def load_object(path: pathlib.Path, root: pathlib.Path, errs: list[str]) -> dict | None:
    """A JSON file that must hold an object, or None with the reason appended to errs.

    Valid JSON of the wrong shape - an array, null, a bare string - is as broken as a syntax
    error for every check below, and used to end the gate in an AttributeError traceback.
    """
    rel = path.relative_to(root).as_posix()
    try:
        doc = json.loads(path.read_text(encoding="utf-8"))
    except (ValueError, OSError) as e:
        errs.append(f"{rel} does not parse: {e}")
        return None
    if not isinstance(doc, dict):
        errs.append(f"{rel} must be a JSON object, not {type(doc).__name__}")
        return None
    return doc


def validate(root: pathlib.Path, required: str | None) -> tuple[list[str], dict[str, str]]:
    """-> (problems, {skill: SKILL.md version}). Empty problems means the tree is releasable."""
    errs: list[str] = []
    changelog_versions: dict[str, str] = {}
    skill_md_versions: dict[str, str] = {}

    for skill in SKILLS:
        base = root / skill
        changelog = base / "CHANGELOG.md"
        skill_md = base / "SKILL.md"

        if not skill_md.is_file():
            errs.append(f"{skill}/SKILL.md is missing")
        else:
            v = skill_md_version(skill_md)
            if v is None:
                errs.append(f"{skill}/SKILL.md has no 'version:' in its frontmatter")
            else:
                skill_md_versions[skill] = v

        if not changelog.is_file():
            errs.append(f"{skill}/CHANGELOG.md is missing")
            continue

        text = changelog.read_text(encoding="utf-8")
        entries = ENTRY.findall(text)
        loose = LOOSE_ENTRY.findall(text)

        strict_versions = [v for v, _ in entries]
        for v in loose:
            if v not in strict_versions:
                errs.append(f"{skill}/CHANGELOG.md: heading for {v} is malformed - the required "
                            "form is '## [X.Y.Z] - YYYY-MM-DD'")
        seen: set[str] = set()
        for v in strict_versions:
            if v in seen:
                errs.append(f"{skill}/CHANGELOG.md: duplicate entry for {v} - merge the two "
                            "sections, release notes would silently use only the first")
            seen.add(v)

        if not entries:
            errs.append(f"{skill}/CHANGELOG.md: no '## [X.Y.Z] - YYYY-MM-DD' entry found")
            continue

        newest_version, _newest_date = entries[0]
        order = [ver_tuple(v) for v, _ in entries]
        if order != sorted(order, reverse=True):
            errs.append(f"{skill}/CHANGELOG.md: entries are not newest-first")

        changelog_versions[skill] = newest_version

        if required and required not in strict_versions:
            errs.append(f"{skill}/CHANGELOG.md: no entry for {required} - every skill needs one "
                        "for the version being released (a no-op note is fine)")

        skill_v = skill_md_versions.get(skill)
        if skill_v is not None and skill_v != newest_version:
            errs.append(
                f"{skill}: CHANGELOG.md's newest entry is {newest_version} but "
                f"SKILL.md frontmatter says {skill_v} - bump one to match the other"
            )

    # The native viewer ships as release artifacts with the version compiled into each binary
    # (Windows VERSIONINFO, `--version`). tools/harness-view is a Cargo workspace with ONE version,
    # declared in its root manifest; a drift here means a downloaded .exe reports a version the
    # release never had. Checked here rather than left to a human.
    expected = required or (next(iter(set(skill_md_versions.values())), None)
                            if len(set(skill_md_versions.values())) == 1 else None)
    errs.extend(check_workspace(root / "tools" / "harness-view", expected))

    # A release must not show an English string in the Japanese UI (ADR 0003): with a version
    # argument the translation gate runs strict. Pull requests run it with --allow-untranslated
    # from eval.yml instead, so a page can land English text before its translation.
    gate_py = root / "scripts" / "check_i18n.py"
    if required and gate_py.is_file():
        spec = importlib.util.spec_from_file_location("check_i18n", gate_py)
        if spec is not None and spec.loader is not None:
            gate = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(gate)
            problems, _ = gate.check(root / "tools" / "harness-view", allow_untranslated=False)
            errs.extend(f"i18n: {p}" for p in problems)

    # The tool's binaries are attached to the release, so the release body has to describe
    # them. scripts/release_notes.py reads this file; without an entry the download appears
    # on the page with nothing saying what changed in it.
    tool_cl = root / "tools" / "harness-view" / "CHANGELOG.md"
    if not tool_cl.is_file():
        errs.append("tools/harness-view/CHANGELOG.md is missing - the release body needs it")
    elif required:
        text = tool_cl.read_text(encoding="utf-8")
        if not re.search(rf"^##\s*\[{re.escape(required)}\]\s*-\s*\d{{4}}-\d{{2}}-\d{{2}}\s*$",
                         text, re.M):
            errs.append(
                f"tools/harness-view/CHANGELOG.md has no '## [{required}] - YYYY-MM-DD' entry - "
                "the release attaches its binaries, so it must say what changed in them"
            )

    # The plugin marketplace is the THIRD place the version lives, and one a /plugin update
    # actually reads. A release that bumps the SKILL.md files but not marketplace.json ships an
    # update that plugin users never receive - silently, which is how the version badge went
    # stale for five releases before it was gated. Each skill folder also carries its own
    # `.claude-plugin/plugin.json` (the Claude plugin directory requires it), and Claude Code
    # prefers that version over the marketplace entry's, so it is checked below as well.
    mkt = root / ".claude-plugin" / "marketplace.json"
    if not mkt.is_file():
        errs.append(".claude-plugin/marketplace.json is missing - plugin users would receive "
                    "no update, and nothing here would say so")
    else:
        doc = load_object(mkt, root, errs)
        entries = doc.get("plugins", []) if doc is not None else []
        if not isinstance(entries, list) or not all(isinstance(e, dict) for e in entries):
            errs.append('.claude-plugin/marketplace.json: "plugins" must be a list of objects')
            entries = []
        for entry in entries:
            name, mv = entry.get("name", "?"), entry.get("version")
            if not mv:
                errs.append(f".claude-plugin/marketplace.json: plugin `{name}` has no version - "
                            "plugin users would never receive an update")
            elif required and mv != required:
                errs.append(f".claude-plugin/marketplace.json: plugin `{name}` is {mv}, the "
                            f"release is {required} - plugin users stay on the old build")
    for skill in SKILLS:
        man = root / skill / ".claude-plugin" / "plugin.json"
        if not man.is_file():
            errs.append(f"{skill}/.claude-plugin/plugin.json is missing - the Claude plugin "
                        "directory refuses the plugin without it; run build_plugins.py")
            continue
        doc = load_object(man, root, errs)
        if doc is None:
            continue
        pv = doc.get("version")
        if required and pv != required:
            errs.append(f"{skill}/.claude-plugin/plugin.json is {pv}, the release is {required} "
                        "- Claude Code reads this version first; run build_plugins.py")

    # The harness-view UI screenshots burn the running binary's version into their
    # footer pixels, where no text gate can see it: the shipped assess screenshot read
    # v1.12.0 for two releases while the release page said v1.14.0. The retake
    # (scripts/capture/capture_screens.py)
    # records what it captured in docs/assets/CAPTURED.json; a release whose screenshots
    # were captured by any other version ships a picture of the wrong product.
    cap = root / "docs" / "assets" / "CAPTURED.json"
    if cap.is_file():
        doc = load_object(cap, root, errs)
        cap_v = doc.get("tool_version") if doc is not None else None
        if required and cap_v and cap_v != required:
            errs.append(f"docs/assets/CAPTURED.json: the UI screenshots were captured from "
                        f"v{cap_v}, the release is {required} - retake them "
                        "(scripts/capture/capture_screens.py <repository> --build) so the "
                        "version in the pixels matches the release")
    elif required:
        errs.append("docs/assets/CAPTURED.json is missing - the UI screenshots have no "
                    "recorded provenance")

    # A plugin manifest states the licence to whoever installs it, and it is generated from a
    # constant rather than read from LICENSE - so the two can disagree silently. They did: the
    # licence moved from MIT to PolyForm Noncommercial and all four manifests kept saying MIT,
    # which is the copy a user actually receives. Cheap to check, expensive to get wrong.
    lic = root / "LICENSE.md"
    if not lic.is_file():
        errs.append("LICENSE.md is missing - the plugin manifests' licence cannot be checked "
                    "against it")
    else:
        head = lic.read_text(encoding="utf-8", errors="replace")[:400]
        expected = ("AGPL-3.0-only" if "GNU AFFERO GENERAL PUBLIC LICENSE" in head
                    else "PolyForm-Noncommercial-1.0.0" if "PolyForm Noncommercial" in head
                    else "MIT" if "MIT License" in head else None)
        if expected is None:
            errs.append("LICENSE does not name a licence this check knows - teach it the new one "
                        "rather than leaving the manifests unchecked")
        else:
            for man in sorted([*root.glob("plugins/**/plugin.json"),
                               *(root / s / ".claude-plugin" / "plugin.json" for s in SKILLS)]):
                if not man.is_file():
                    continue
                doc = load_object(man, root, errs)
                if doc is None:
                    continue
                got = doc.get("license")
                if got != expected:
                    errs.append(f"{man.relative_to(root).as_posix()} says license {got!r} but "
                                f"LICENSE is {expected} - regenerate with build_plugins.py")

    # Both skills are released together under one repo version - a version present in one
    # SKILL.md and not the other means the release is half-bumped.
    distinct_skill_md = set(skill_md_versions.values())
    if len(distinct_skill_md) > 1:
        detail = ", ".join(f"{s}={v}" for s, v in sorted(skill_md_versions.items()))
        errs.append(f"SKILL.md versions disagree across skills ({detail}) - they must match")

    distinct_changelog = set(changelog_versions.values())
    if len(distinct_changelog) > 1:
        detail = ", ".join(f"{s}={v}" for s, v in sorted(changelog_versions.items()))
        errs.append(f"CHANGELOG.md newest versions disagree across skills ({detail}) - they "
                    "must match, even if one skill's entry is a no-op note")

    return errs, skill_md_versions


# ------------------------------------------------------------------ self-test
# A synthetic release tree, version 1.0.0, that passes every check. Each mutation below breaks
# exactly one thing a release has shipped broken before, and must be reported.
_FIXTURE = {
    "harness-bootstrap/SKILL.md": "---\nname: harness-bootstrap\nversion: 1.0.0\n---\n",
    "spec-builder/SKILL.md": "---\nname: spec-builder\nversion: 1.0.0\n---\n",
    "harness-bootstrap/CHANGELOG.md": "# Changelog\n\n## [1.0.0] - 2026-01-02\n\n## [0.9.0] - 2026-01-01\n",
    "spec-builder/CHANGELOG.md": "# Changelog\n\n## [1.0.0] - 2026-01-02\n",
    "harness-bootstrap/.claude-plugin/plugin.json": '{"version": "1.0.0", "license": "AGPL-3.0-only"}',
    "spec-builder/.claude-plugin/plugin.json": '{"version": "1.0.0", "license": "AGPL-3.0-only"}',
    "tools/harness-view/Cargo.toml": '[workspace]\nmembers = ["crates/*"]\n\n[workspace.package]\nversion = "1.0.0"\n',
    "tools/harness-view/crates/hv-core/Cargo.toml": '[package]\nname = "hv-core"\nversion.workspace = true\n',
    "tools/harness-view/crates/hv-cli/Cargo.toml": '[package]\nname = "harness-view"\nversion.workspace = true\n',
    "tools/harness-view/Cargo.lock": ('[[package]]\nname = "harness-view"\nversion = "1.0.0"\n\n'
                                      '[[package]]\nname = "hv-core"\nversion = "1.0.0"\n'),
    "tools/harness-view/CHANGELOG.md": "# Changelog\n\n## [1.0.0] - 2026-01-02\n",
    ".claude-plugin/marketplace.json": '{"plugins": [{"name": "harness-bootstrap", "version": "1.0.0"}]}',
    "docs/assets/CAPTURED.json": '{"tool_version": "1.0.0"}',
    "LICENSE.md": "GNU AFFERO GENERAL PUBLIC LICENSE\nVersion 3\n",
}
# label -> (file, old, new, a phrase the resulting error must contain); new None deletes the
# file. The phrase pins each mutation to the check meant to catch it: without it, a broken check
# can hide behind a neighbour that happens to fire on the same edit.
_MUTATIONS = {
    "Cargo.toml behind the skills": ("tools/harness-view/Cargo.toml", '"1.0.0"', '"0.9.0"',
                                     "Cargo.toml is 0.9.0 but the repo version"),
    "Cargo.lock behind Cargo.toml": ("tools/harness-view/Cargo.lock", '"1.0.0"', '"0.9.0"',
                                     "Cargo.lock says `harness-view` is 0.9.0"),
    "a crate with its own version": ("tools/harness-view/crates/hv-core/Cargo.toml",
                                     "version.workspace = true", 'version = "1.0.0"',
                                     "package `hv-core` sets its own version"),
    "a crate missing from Cargo.lock": ("tools/harness-view/Cargo.lock",
                                        '\n[[package]]\nname = "hv-core"\nversion = "1.0.0"\n', "",
                                        "no entry for the workspace package `hv-core`"),
    "one skill bumped alone": ("spec-builder/SKILL.md", "1.0.0", "1.0.1",
                               "SKILL.md versions disagree"),
    "CHANGELOG behind SKILL.md": ("spec-builder/CHANGELOG.md", "[1.0.0]", "[0.9.9]",
                                  "SKILL.md frontmatter says 1.0.0"),
    "malformed CHANGELOG date": ("harness-bootstrap/CHANGELOG.md", "2026-01-02", "soon",
                                 "is malformed"),
    "entries out of order": ("harness-bootstrap/CHANGELOG.md", "[0.9.0]", "[1.1.0]",
                             "not newest-first"),
    "marketplace on the old version": (".claude-plugin/marketplace.json", "1.0.0", "0.9.0",
                                       "plugin users stay on the old build"),
    "plugin.json licence stale": ("spec-builder/.claude-plugin/plugin.json", "AGPL-3.0-only",
                                  "MIT", "says license 'MIT'"),
    "screenshots from another version": ("docs/assets/CAPTURED.json", "1.0.0", "0.9.0",
                                         "captured from v0.9.0"),
    "Cargo.toml missing": ("tools/harness-view/Cargo.toml", None, None,
                           "Cargo.toml is missing"),
    "Cargo.lock missing": ("tools/harness-view/Cargo.lock", None, None,
                           "Cargo.lock is missing"),
    "marketplace.json missing": (".claude-plugin/marketplace.json", None, None,
                                 "marketplace.json is missing"),
    "LICENSE missing": ("LICENSE.md", None, None, "LICENSE.md is missing"),
    # Valid JSON of the wrong shape: each used to end the gate in a traceback.
    "marketplace.json is an array": (".claude-plugin/marketplace.json",
                                     '{"plugins": [{"name": "harness-bootstrap", "version": '
                                     '"1.0.0"}]}', "[]", "marketplace.json must be a JSON object"),
    "plugin.json is null": ("spec-builder/.claude-plugin/plugin.json",
                            '{"version": "1.0.0", "license": "AGPL-3.0-only"}', "null",
                            "plugin.json must be a JSON object"),
    "CAPTURED.json is an array": ("docs/assets/CAPTURED.json", '{"tool_version": "1.0.0"}',
                                  "[1]", "CAPTURED.json must be a JSON object"),
    "plugins is not a list": (".claude-plugin/marketplace.json", '"plugins": [',
                              '"plugins": "x", "y": [',
                              '"plugins" must be a list of objects'),
}


def self_test() -> list[str]:
    import tempfile
    failures: list[str] = []

    def build(base: pathlib.Path) -> pathlib.Path:
        for rel, text in _FIXTURE.items():
            f = base / rel
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_text(text, encoding="utf-8", newline="\n")
        return base

    with tempfile.TemporaryDirectory() as td:
        errs, _ = validate(build(pathlib.Path(td)), "1.0.0")
        if errs:
            failures.append(f"the clean fixture fails: {errs}")
    for label, (rel, old, new, expect) in _MUTATIONS.items():
        with tempfile.TemporaryDirectory() as td:
            f = build(pathlib.Path(td)) / rel
            if new is None:
                f.unlink()
            else:
                text = f.read_text(encoding="utf-8")
                if old not in text:
                    failures.append(f"{label}: mutation anchor {old!r} not in the fixture")
                    continue
                f.write_text(text.replace(old, new, 1), encoding="utf-8", newline="\n")
            errs, _ = validate(pathlib.Path(td), "1.0.0")
            if not any(expect in e for e in errs):
                failures.append(f"{label}: not detected (expected an error containing "
                                f"{expect!r}, got {errs})")
    return failures


def main() -> int:
    args = [a for a in sys.argv[1:] if a != "--self-test"]
    dead = self_test()
    if dead:
        print("VALIDATION FAILED: the self-test shows this gate cannot be trusted:")
        for d in dead:
            print(f"  - DEAD CHECK: {d}")
        return 1
    if "--self-test" in sys.argv[1:]:
        print(f"ok: self-test - the clean fixture passes, {len(_MUTATIONS)} mutations each "
              f"detected")
        return 0
    required = args[0].lstrip("vV") if args else None
    if required and not re.fullmatch(r"\d+\.\d+\.\d+", required):
        print(f"usage error: '{args[0]}' is not a semver version (X.Y.Z)")
        return 1
    errs, skill_md_versions = validate(ROOT, required)
    distinct_skill_md = set(skill_md_versions.values())
    if errs:
        print(f"VALIDATION FAILED ({len(errs)} problem(s)):")
        for e in errs:
            print("  - " + e)
        return 1

    version = next(iter(distinct_skill_md)) if distinct_skill_md else "?"
    print(f"ok: {len(SKILLS)} skill(s) valid, repo version {version}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
