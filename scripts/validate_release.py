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
    py -3.13 scripts/validate_release.py 1.8.0     # plus: both skills carry a 1.8.0 entry
    py -3.13 scripts/validate_release.py --self-test   # prove the workspace version check fires
"""
from __future__ import annotations

import importlib.util
import json
import pathlib
import re
import sys
import tempfile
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
        return errs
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


def self_test() -> int:
    """Prove check_workspace fires: a clean copy passes, each planted drift is reported."""
    tool = ROOT / "tools" / "harness-view"
    files = ["Cargo.toml", "Cargo.lock", *(p.relative_to(tool).as_posix()
                                            for p in sorted((tool / "crates").glob("*/Cargo.toml")))]
    ws_v = tomllib.loads((tool / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    bumped = ".".join([*ws_v.split(".")[:2], str(int(ws_v.split(".")[2]) + 1)])

    def plant(edit) -> list[str]:
        with tempfile.TemporaryDirectory() as d:
            t = pathlib.Path(d)
            for f in files:
                (t / f).parent.mkdir(parents=True, exist_ok=True)
                (t / f).write_bytes((tool / f).read_bytes())
            edit(t)
            return check_workspace(t, ws_v)

    def sub(t: pathlib.Path, f: str, old: str, new: str) -> None:
        text = (t / f).read_text(encoding="utf-8")
        assert old in text, f"self-test cannot find {old!r} in {f}"
        (t / f).write_text(text.replace(old, new, 1), encoding="utf-8")

    crate = files[2]
    cases = {
        "clean copy": (lambda t: None, False),
        "a crate with its own version": (
            lambda t: sub(t, crate, "version.workspace = true", f'version = "{ws_v}"'), True),
        "workspace version not the release": (
            lambda t: sub(t, "Cargo.toml", f'version = "{ws_v}"', f'version = "{bumped}"'), True),
        "a stale Cargo.lock entry": (
            lambda t: sub(t, "Cargo.lock", f'name = "hv-core"\nversion = "{ws_v}"',
                          f'name = "hv-core"\nversion = "{bumped}"'), True),
    }
    bad = 0
    for label, (edit, should_fail) in cases.items():
        got = plant(edit)
        ok = bool(got) == should_fail
        bad += not ok
        print(f"  {'ok  ' if ok else 'FAIL'}  {label}: {got[0] if got else 'no problem reported'}")
    print("self-test " + ("passed" if not bad else f"FAILED ({bad})"))
    return 1 if bad else 0


def main() -> int:
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    required = sys.argv[1].lstrip("vV") if len(sys.argv) > 1 else None
    if required and not re.fullmatch(r"\d+\.\d+\.\d+", required):
        print(f"usage error: '{sys.argv[1]}' is not a semver version (X.Y.Z)")
        return 1

    errs: list[str] = []
    changelog_versions: dict[str, str] = {}
    skill_md_versions: dict[str, str] = {}

    for skill in SKILLS:
        base = ROOT / skill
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
    errs.extend(check_workspace(ROOT / "tools" / "harness-view", expected))

    # A release must not show an English string in the Japanese UI (ADR 0003): with a version
    # argument the translation gate runs strict. Pull requests run it with --allow-untranslated
    # from eval.yml instead, so a page can land English text before its translation.
    if required and (ROOT / "scripts" / "check_i18n.py").is_file():
        spec = importlib.util.spec_from_file_location("check_i18n", ROOT / "scripts" / "check_i18n.py")
        if spec is not None and spec.loader is not None:
            gate = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(gate)
            problems, _ = gate.check(gate.TOOL, allow_untranslated=False)
            errs.extend(f"i18n: {p}" for p in problems)

    # The tool's binaries are attached to the release, so the release body has to describe
    # them. scripts/release_notes.py reads this file; without an entry the download appears
    # on the page with nothing saying what changed in it.
    tool_cl = ROOT / "tools" / "harness-view" / "CHANGELOG.md"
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
    mkt = ROOT / ".claude-plugin" / "marketplace.json"
    if mkt.is_file():
        try:
            entries = json.loads(mkt.read_text(encoding="utf-8")).get("plugins", [])
        except ValueError as e:
            entries = []
            errs.append(f".claude-plugin/marketplace.json does not parse: {e}")
        for entry in entries:
            name, mv = entry.get("name", "?"), entry.get("version")
            if not mv:
                errs.append(f".claude-plugin/marketplace.json: plugin `{name}` has no version - "
                            "plugin users would never receive an update")
            elif required and mv != required:
                errs.append(f".claude-plugin/marketplace.json: plugin `{name}` is {mv}, the "
                            f"release is {required} - plugin users stay on the old build")
    for skill in SKILLS:
        man = ROOT / skill / ".claude-plugin" / "plugin.json"
        if not man.is_file():
            errs.append(f"{skill}/.claude-plugin/plugin.json is missing - the Claude plugin "
                        "directory refuses the plugin without it; run build_plugins.py")
            continue
        try:
            pv = json.loads(man.read_text(encoding="utf-8")).get("version")
        except ValueError as e:
            errs.append(f"{skill}/.claude-plugin/plugin.json does not parse: {e}")
            continue
        if required and pv != required:
            errs.append(f"{skill}/.claude-plugin/plugin.json is {pv}, the release is {required} "
                        "- Claude Code reads this version first; run build_plugins.py")

    # The harness-view UI screenshots burn the running binary's version into their
    # footer pixels, where no text gate can see it: the shipped assess screenshot read
    # v1.12.0 for two releases while the release page said v1.14.0. The retake script
    # records what it captured in docs/assets/CAPTURED.json; a release whose screenshots
    # were captured by any other version ships a picture of the wrong product.
    cap = ROOT / "docs" / "assets" / "CAPTURED.json"
    if cap.is_file():
        try:
            cap_v = json.loads(cap.read_text(encoding="utf-8")).get("tool_version")
        except ValueError as e:
            cap_v = None
            errs.append(f"docs/assets/CAPTURED.json does not parse: {e}")
        if required and cap_v and cap_v != required:
            errs.append(f"docs/assets/CAPTURED.json: the UI screenshots were captured from "
                        f"v{cap_v}, the release is {required} - retake them "
                        "(scripts/capture/capture-screens.mjs) so the footer in the "
                        "pixels matches the release")
    elif required:
        errs.append("docs/assets/CAPTURED.json is missing - the UI screenshots have no "
                    "recorded provenance")

    # A plugin manifest states the licence to whoever installs it, and it is generated from a
    # constant rather than read from LICENSE - so the two can disagree silently. They did: the
    # licence moved from MIT to PolyForm Noncommercial and all four manifests kept saying MIT,
    # which is the copy a user actually receives. Cheap to check, expensive to get wrong.
    lic = ROOT / "LICENSE.md"
    if lic.is_file():
        head = lic.read_text(encoding="utf-8", errors="replace")[:400]
        expected = ("AGPL-3.0-only" if "GNU AFFERO GENERAL PUBLIC LICENSE" in head
                    else "PolyForm-Noncommercial-1.0.0" if "PolyForm Noncommercial" in head
                    else "MIT" if "MIT License" in head else None)
        if expected is None:
            errs.append("LICENSE does not name a licence this check knows - teach it the new one "
                        "rather than leaving the manifests unchecked")
        else:
            for man in sorted([*ROOT.glob("plugins/**/plugin.json"),
                               *(ROOT / s / ".claude-plugin" / "plugin.json" for s in SKILLS)]):
                if not man.is_file():
                    continue
                try:
                    got = json.loads(man.read_text(encoding="utf-8")).get("license")
                except ValueError as e:
                    errs.append(f"{man.relative_to(ROOT).as_posix()} does not parse: {e}")
                    continue
                if got != expected:
                    errs.append(f"{man.relative_to(ROOT).as_posix()} says license {got!r} but "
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
