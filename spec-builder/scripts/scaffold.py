#!/usr/bin/env python3
"""Deterministic scaffolder for spec-builder.

Twin fork of harness-bootstrap/scripts/scaffold.py - same engine, separate
manifest. A fix to the engine belongs in both files.

Copies the spec section templates into a target repo, substituting {{VARS}} and
resolving conditional blocks. Never overwrites an existing file unless --force:
existing files are reported as KEPT (identical) or CONFLICT (differs), which is
what reconciliation on an existing spec set needs.

All or nothing. A run first PLANS every file (destination, bytes, mode) and
VALIDATES the plan - unresolved variables in a path or a body, a destination
outside the target, two entries writing one path. Any problem refuses the run
before a byte is written, so a failed run leaves an existing docs/specs/ exactly
as it was. A valid plan is STAGED in a temporary folder inside the target, then
APPLIED by renaming each file into place. Every step is written to a journal in
the staging folder BEFORE it happens, so a failure or a Ctrl-C part-way rolls back
what was moved, and a run that was killed outright leaves the journal behind: the
next run refuses to touch the target until `--recover` has put every file back
as it was. A file that cannot be restored stays in the staging folder, never
deleted, and the run says where.

Sections are SELECTIVE, and the selection has to be a recorded decision before
anything is written: see the section-selection gate below.

Stdlib only. No dependencies.

Usage:
    python scaffold.py --target <repo> --vars vars.json [--dry-run] [--force]
    python scaffold.py --target <repo> --vars vars.json --only specs/
    python scaffold.py --target <repo> --recover     # undo a run that was interrupted
    python scaffold.py --target <repo> --vars vars.json --module BLG:billing --module CAT:catalog

A purpose flag other than purpose_code (purpose_research / purpose_strategy / purpose_docs), without
purpose_code, scaffolds the light contract from assets/manifest-light.json instead.

vars.json shape:
    {
      "vars":  { "PROJECT_NAME": "acme", "PROJECT_SLUG": "acme",
                 "PROJECT_PURPOSE": "...", "DOC_OWNER": "..." },
      "flags": ["ai", "ui", "db", "flows", "access", "integration",
                "assumptions", "feasibility", "design", "stakeholders"]
    }

Template syntax inside asset files:
    {{VAR_NAME}}                       -> substituted from vars
    {{#IF_UI}} ... {{/IF_UI}}          -> kept only if flag "ui" is set
    {{^IF_UI}} ... {{/IF_UI}}          -> kept only if flag "ui" is NOT set

Manifest (assets/manifest.json) entries:
    {"src": "claude/rules/frontend.md", "dest": ".claude/rules/frontend.md",
     "when": ["ui"], "subst": true, "mode": "644"}
  - "when" is an AND over flags; omit for unconditional.
  - "when_any" is an OR over flags.
  - "subst": false copies bytes verbatim (use for anything containing literal braces).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import stat
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

VAR_RE = re.compile(r"\{\{([A-Z0-9_]+)\}\}")
BLOCK_RE = re.compile(
    r"\{\{(?P<neg>[#^])IF_(?P<flag>[A-Z0-9_]+)\}\}"
    r"(?P<body>.*?)"
    r"\{\{/IF_(?P=flag)\}\}",
    re.DOTALL,
)


class ScaffoldError(Exception):
    pass


@dataclass
class Planned:
    """One file a run will write: where, what, and whether it is executable."""
    rel: str
    dest: Path
    payload: bytes
    executable: bool


def within(path: Path, root: Path) -> bool:
    """True when `path` stays inside `root` once `..` and links are resolved."""
    try:
        path.resolve().relative_to(root.resolve())
        return True
    except ValueError:
        return False


EXEC_BITS = stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH


STAGE_PREFIX = ".spec-builder-stage-"
JOURNAL = "journal.json"


def _write_journal(stage: Path, doc: dict) -> None:
    """Replace the journal atomically: a crash leaves the old version or the new, never half."""
    tmp = stage / (JOURNAL + ".tmp")
    tmp.write_text(json.dumps(doc, indent=1), encoding="utf-8")
    os.replace(tmp, stage / JOURNAL)


def rollback(stage: Path, target: Path) -> list[str]:
    """Undo the journaled moves in `stage`. -> what could not be restored (empty = all of it).

    Each journal entry is written before its move, so an entry may describe a move that never
    happened. The staging folder says which: a backup that is still there was moved aside and
    goes back; a staged new file that is gone was moved into place and is removed again.
    """
    doc = json.loads((stage / JOURNAL).read_text(encoding="utf-8"))
    problems: list[str] = []
    for m in reversed(doc.get("moves", [])):
        dest = target / m["dest"]
        try:
            if m.get("backup"):
                backup = stage / m["backup"]
                if backup.exists():
                    os.replace(backup, dest)
            elif not (stage / m["new"]).exists():
                dest.unlink(missing_ok=True)
        except OSError as e:
            problems.append(f"{m['dest']}: {type(e).__name__}: {e}")
    for rel in reversed(doc.get("created", [])):
        try:
            (target / rel).rmdir()
        except OSError:
            pass                                  # not empty, or already gone: leave it
    return problems


def apply_plan(plan: list[Planned], target: Path) -> None:
    """Stage every payload, then move each into place; on any failure undo what was moved.

    The staging folder sits inside the target so every move is a same-volume rename. Files a run
    replaces (--force) are moved aside into it first. On any exception - an OSError, Ctrl-C, a
    bug - the journal is rolled back; the staging folder is deleted only when the rollback
    restored everything, so an original that could not be put back is never thrown away.
    """
    if not plan:
        return
    target.mkdir(parents=True, exist_ok=True)
    stage = Path(tempfile.mkdtemp(prefix=STAGE_PREFIX, dir=target))
    journal: dict = {"version": 1, "moves": [], "created": []}
    try:
        _write_journal(stage, journal)
        staged: list[tuple[Path, Planned]] = []
        for i, f in enumerate(plan):
            tmp = stage / f"new-{i:04d}"
            tmp.write_bytes(f.payload)
            if f.executable:
                tmp.chmod(tmp.stat().st_mode | EXEC_BITS)
            staged.append((tmp, f))
        for i, (tmp, f) in enumerate(staged):
            missing = [d for d in (f.dest.parent, *f.dest.parent.parents)
                       if not d.exists() and within(d, target)]
            if missing:
                journal["created"] += [d.relative_to(target).as_posix()
                                       for d in reversed(missing)]
                _write_journal(stage, journal)
                f.dest.parent.mkdir(parents=True, exist_ok=True)
            backup = f"old-{i:04d}" if f.dest.exists() else None
            journal["moves"].append({"dest": f.dest.relative_to(target).as_posix(),
                                     "new": tmp.name, "backup": backup})
            _write_journal(stage, journal)
            if backup:
                os.replace(f.dest, stage / backup)
            os.replace(tmp, f.dest)
    except BaseException as exc:
        try:
            problems = rollback(stage, target)
        except (OSError, ValueError) as e:
            problems = [f"the journal could not be read back ({e})"]
        if problems:
            raise ScaffoldError(
                f"the run failed ({type(exc).__name__}: {exc}) and {len(problems)} file(s) could "
                f"not be restored: {'; '.join(problems)}. Nothing was deleted: the originals and "
                f"the journal are in {stage}. Fix the cause (a file held open, a permission) and "
                f"run again with --recover.") from exc
        shutil.rmtree(stage, ignore_errors=True)
        raise
    shutil.rmtree(stage, ignore_errors=True)


def leftover_stages(target: Path) -> list[Path]:
    if not target.is_dir():
        return []
    return sorted(p for p in target.glob(STAGE_PREFIX + "*") if p.is_dir())


def recover(target: Path) -> int:
    """--recover: roll back every interrupted run found in `target`."""
    stages = leftover_stages(target)
    if not stages:
        print(f"Nothing to recover: no interrupted run in {target}.")
        return 0
    failed = 0
    for stage in stages:
        if not (stage / JOURNAL).is_file():
            shutil.rmtree(stage, ignore_errors=True)   # killed while staging: nothing was moved
            print(f"  removed {stage.name}: it never moved a file")
            continue
        try:
            problems = rollback(stage, target)
        except (OSError, ValueError) as e:
            problems = [f"the journal could not be read ({e})"]
        if problems:
            failed += 1
            print(f"  FAIL {stage.name}: {'; '.join(problems)} - kept, run --recover again",
                  file=sys.stderr)
        else:
            shutil.rmtree(stage, ignore_errors=True)
            print(f"  restored {stage.name}: every file is back as it was before that run")
    return 2 if failed else 0


def resolve_blocks(text: str, flags: set[str]) -> str:
    """Resolve {{#IF_X}}/{{^IF_X}} blocks. Innermost-first via repeated passes."""
    prev = None
    while prev != text:
        prev = text

        def repl(m: re.Match[str]) -> str:
            flag = m.group("flag").lower()
            present = flag in flags
            want = m.group("neg") == "#"
            return m.group("body") if present == want else ""

        text = BLOCK_RE.sub(repl, text)
    return text


def verbatim_payload(src: Path) -> bytes:
    """-> the bytes a `"subst": false` asset is written with: its own, but always LF.

    The templated path reads text, which already turns CRLF into LF. This one copies bytes, so
    without this it shipped whatever line endings the skill's checkout holds - on Windows, with
    `core.autocrlf`, that is CRLF for every asset `.gitattributes` does not pin to LF - and a
    harness scaffolded there differed from one scaffolded anywhere else. Binary assets (not
    UTF-8, or holding a NUL) are copied untouched.
    """
    data = src.read_bytes()
    if b"\0" in data:
        return data
    try:
        data.decode("utf-8")
    except UnicodeDecodeError:
        return data
    return data.replace(b"\r\n", b"\n")


def substitute(text: str, variables: dict[str, str], src: str) -> tuple[str, set[str]]:
    """Replace {{VAR}}. Returns (text, set of vars that were missing)."""
    missing: set[str] = set()

    def repl(m: re.Match[str]) -> str:
        key = m.group(1)
        if key in variables:
            return str(variables[key])
        missing.add(key)
        return m.group(0)  # leave the placeholder visible rather than blanking it

    return VAR_RE.sub(repl, text), missing


# The closed set this skill actually understands. Every one is consumed by a manifest `when`
# or by an {{#IF_}} block in a template. Without this check a typo silently dropped a whole
# spec section and still exited 0, which is the same failure the harness twin was hardened
# against.
SECTION_FLAGS = {"access", "ai", "db", "design", "feasibility", "flows",
                 "integration", "stakeholders", "ui"}
# The same purpose profiles harness-bootstrap's vars.json carries, so one vars.json can drive both
# skills. Any purpose other than code, WITHOUT purpose_code, selects the light contract
# (assets/manifest-light.json): README, 05, 11 and 13, with 05 shaped for research questions,
# decisions or a docs scope. No purpose, or purpose_code among them, is the full set it always was.
PURPOSE_FLAGS = {"purpose_code", "purpose_research", "purpose_strategy", "purpose_docs"}
KNOWN_FLAGS = SECTION_FLAGS | PURPOSE_FLAGS
LIGHT_FLAG = "light_contract"           # derived, never written in vars.json


def is_light(flags: set[str]) -> bool:
    purposes = flags & PURPOSE_FLAGS
    return bool(purposes) and "purpose_code" not in purposes


def validate_flags(flags: set[str]) -> list[str]:
    """-> list of human-readable problems; empty means the flag set is sane."""
    unknown = sorted(flags - KNOWN_FLAGS)
    if unknown:
        return [f"unknown flag(s): {', '.join(unknown)}. "
                f"Valid flags: {', '.join(sorted(KNOWN_FLAGS))}"]
    if is_light(flags) and flags & SECTION_FLAGS:
        return [f"the light contract ({', '.join(sorted(flags & PURPOSE_FLAGS))}) has no optional "
                f"sections, but section flag(s) {', '.join(sorted(flags & SECTION_FLAGS))} are "
                f"set. Those sections describe a code product: add purpose_code for the full set, "
                f"or drop them."]
    return []


# ---------------------------------------------------------------- section-selection gate
# Sections are selective. Which optional ones a project gets is a JUDGEMENT, and this
# scaffolder refuses to act on an unrecorded one. The decision lives in the target repo at
# docs/specs/.sections.json, written during elicitation, before any section is scaffolded:
#
#     {
#       "version": 1,
#       "selected": {"02-stakeholders": "the transcript names five stakeholder groups"},
#       "excluded": {"10-ui-ux-wireframes": "batch service, the source shows no screens"},
#       "decided_by": "elicitation"          // or "user-explicit"
#     }
#
# The rules, all enforced below:
#   - core sections (README, 01, 03, 05, 07, 11, 13) appear in NEITHER map: they are not
#     decisions, so a reason for them would be theatre;
#   - every OPTIONAL section the manifest knows appears in EXACTLY ONE map - no silent
#     omissions, because an omission is exactly the unrecorded decision this gate exists
#     to catch;
#   - every reason is non-empty and grounded in the source material or in a choice the
#     user made outright;
#   - "selected" and vars.json's flags say the same thing, since the flags are what
#     actually decide the files on disk.
#
# Why a file and not a paragraph: reference/elicitation.md has specified the setup batch
# (one AskUserQuestion, multi-select, core fixed and not offered) since v1.8.0, and a real
# run skipped it and scaffolded all fourteen sections flat. Every empty section shipped
# that way erodes trust in the filled ones, and the user never got asked. A rule that
# lives only in instructions is skippable; the repo's answer is a mechanism that refuses.
SECTIONS_DIR = "docs/specs"
SECTIONS_STATE = f"{SECTIONS_DIR}/.sections.json"
DECIDED_BY = {"elicitation", "user-explicit"}


def section_map(manifest: list[dict]) -> tuple[dict[str, set[str]], list[str]]:
    """Split the manifest's docs/specs/ entries into optional and core.

    -> ({section key: the flags that gate it}, [core section keys]). A section's key is
    its filename stem, which is the name .sections.json uses: derived from the manifest,
    never a second hand-maintained list that could disagree with it.
    """
    optional: dict[str, set[str]] = {}
    core: list[str] = []
    for entry in manifest:
        dest = str(entry["dest"]).replace("\\", "/")
        if not dest.startswith(SECTIONS_DIR + "/"):
            continue
        key = Path(dest).stem
        gates = set(entry.get("when") or []) | set(entry.get("when_any") or [])
        if gates:
            optional[key] = gates
        else:
            core.append(key)
    return optional, sorted(core)


def check_selection(target: Path, optional: dict[str, set[str]], core: list[str],
                    flags: set[str]) -> list[str]:
    """-> list of human-readable problems; empty means the selection may be scaffolded."""
    state = target / SECTIONS_STATE
    if not state.is_file():
        return [f"{SECTIONS_STATE} is missing: the section selection was never recorded."]
    try:
        doc = json.loads(state.read_text(encoding="utf-8"))
    except (json.JSONDecodeError, UnicodeDecodeError) as e:
        return [f"{SECTIONS_STATE} is not readable JSON: {e}"]
    if not isinstance(doc, dict):
        return [f"{SECTIONS_STATE} must be a JSON object, not {type(doc).__name__}."]

    problems: list[str] = []
    selected = doc.get("selected")
    excluded = doc.get("excluded")
    for name, m in (("selected", selected), ("excluded", excluded)):
        if not isinstance(m, dict):
            problems.append(f'{SECTIONS_STATE}: "{name}" must be an object mapping '
                            f"section -> reason.")
    if problems:
        return problems
    decided = doc.get("decided_by")
    if decided not in DECIDED_BY:
        problems.append(f'{SECTIONS_STATE}: "decided_by" is {decided!r}; it must be one '
                        f"of {', '.join(sorted(DECIDED_BY))}.")

    known = set(optional)
    for name, m in (("selected", selected), ("excluded", excluded)):
        for key, reason in sorted(m.items()):
            if key in core:
                problems.append(f'{SECTIONS_STATE}: "{name}" lists the core section '
                                f"`{key}`. Core sections are installed always and are "
                                f"not decisions - remove it.")
            elif key not in known:
                problems.append(f'{SECTIONS_STATE}: "{name}" lists `{key}`, which is not '
                                f"an optional section in this manifest. Known: "
                                f"{', '.join(sorted(known))}.")
            if not isinstance(reason, str) or not reason.strip():
                problems.append(f'{SECTIONS_STATE}: `{key}` in "{name}" has no reason. '
                                f"Every decision carries a one-line reason grounded in "
                                f"the source material or in the user's explicit choice.")

    for key in sorted(known):
        in_sel, in_exc = key in selected, key in excluded
        if in_sel and in_exc:
            problems.append(f"{SECTIONS_STATE}: `{key}` is in both selected and excluded. "
                            f"Each optional section belongs to exactly one.")
        elif not in_sel and not in_exc:
            problems.append(f"{SECTIONS_STATE}: `{key}` is in neither selected nor "
                            f"excluded. A section nobody decided about is the failure this "
                            f"gate exists to catch - decide it, with a reason.")

    # The flags are what actually put files on disk, so a disagreement between them and the
    # recorded decision means one of the two is a lie, and there is no safe way to guess which.
    for key in sorted(known):
        gate = optional[key]
        have = gate & flags
        if key in selected and not have:
            problems.append(f"vars.json disagrees with the selection: `{key}` is selected "
                            f"but none of its flag(s) {', '.join(sorted(gate))} is set, so "
                            f"the scaffolder would skip it.")
        if key in excluded and have:
            problems.append(f"vars.json disagrees with the selection: `{key}` is excluded "
                            f"but flag(s) {', '.join(sorted(have))} are set, so the "
                            f"scaffolder would write it anyway.")
    return problems


def refuse_selection(target: Path, problems: list[str],
                     optional: dict[str, set[str]]) -> None:
    print("FAIL: the section selection is not recorded, so nothing was written.",
          file=sys.stderr)
    for p in problems:
        print(f"  {p}", file=sys.stderr)
    print(
        f"\nWhat to produce, before re-running:\n"
        f"  {(target / SECTIONS_STATE).as_posix()}\n"
        f'  {{"version": 1,\n'
        f'   "selected": {{"<section>": "<one-line reason from the source material>"}},\n'
        f'   "excluded": {{"<section>": "<one-line reason>"}},\n'
        f'   "decided_by": "elicitation"}}   // or "user-explicit"\n'
        f"\nEvery one of these optional sections goes in exactly one map, with a reason:\n"
        f"  {', '.join(sorted(optional))}\n"
        f"Core sections go in neither. `selected` must match vars.json's flags "
        f"({'; '.join(f'{k} -> {", ".join(sorted(v))}' for k, v in sorted(optional.items()))}).\n"
        f"\nHow the decision is reached: reference/elicitation.md, the setup batch - one\n"
        f"AskUserQuestion, multi-select, core fixed and not offered, each optional section\n"
        f"pre-selected only where the source material shows it is real.",
        file=sys.stderr)


# ---------------------------------------------------------------------------- module folders
# A spec set that covers more than one product module puts each module's OWN sections under
# docs/specs/modules/<folder>/ and leaves the cross-cutting ones at the root. Which sections are
# module-owned is a property of what they describe, not of the manifest, so it is stated here:
# 05/07/08/09/10 describe one module's behaviour, data, interfaces and screens; the README index,
# 01, 03, 11 and 13 describe the product. 12 ships at the root by default and is moved by hand
# when the buildability risk belongs to one module alone (writing-rules.md, "Module folders").
#
# The IDs inside a module folder carry the module's code (FR-BLG-01), because the docs graph is
# flat: two modules that each define a bare FR-01 collapse into one node. The scaffolder exposes
# {{MODULE_CODE}} and {{MODULE_NAME}} so a template can say so in the module's own terms.
MODULE_SECTIONS = {
    "05-functional-requirements",
    "07-non-functional-requirements",
    "08-data-model",
    "09-integration-interface",
    "10-ui-ux-wireframes",
}
MODULES_DIR = f"{SECTIONS_DIR}/modules"
MODULE_CODE_RE = re.compile(r"^[A-Z][A-Z0-9]{1,3}$")     # 2-4 chars, first a letter
MODULE_FOLDER_RE = re.compile(r"^[a-z0-9][a-z0-9-]*$")


def parse_modules(specs: list[str]) -> tuple[list[tuple[str, str]], list[str]]:
    """`CODE:folder` strings -> ([(code, folder)], problems). Order is preserved."""
    modules: list[tuple[str, str]] = []
    problems: list[str] = []
    for spec in specs:
        code, sep, folder = spec.partition(":")
        if not sep or not folder:
            problems.append(f"--module {spec!r}: expected CODE:folder-name, e.g. BLG:billing.")
            continue
        if not MODULE_CODE_RE.match(code):
            problems.append(f"--module {spec!r}: `{code}` is not a module code. Codes are 2-4 "
                            f"uppercase [A-Z0-9] with a letter first (BLG, CAT, PAY2) - the "
                            f"same shape the ID segment and the docs-graph regex accept.")
            continue
        if not MODULE_FOLDER_RE.match(folder):
            problems.append(f"--module {spec!r}: `{folder}` is not a folder name. Use lowercase "
                            f"letters, digits, and hyphens.")
            continue
        for seen_code, seen_folder in modules:
            if seen_code == code:
                problems.append(f"--module {spec!r}: code `{code}` was already given for "
                                f"`{seen_folder}`. One code, one module - a shared code makes "
                                f"two modules' IDs collide, which is what the code prevents.")
            if seen_folder == folder:
                problems.append(f"--module {spec!r}: folder `{folder}` was already given for "
                                f"code `{seen_code}`.")
        modules.append((code, folder))
    return modules, problems


def dest_plan(dest_rel: str, modules: list[tuple[str, str]]) -> list[tuple[str, dict[str, str]]]:
    """One manifest dest -> the paths to write, each with its extra template variables.

    Without --module, and for every cross-cutting section, that is the dest unchanged and no
    extra variables. A module-owned section becomes one copy per module under modules/<folder>/.
    """
    if not modules:
        return [(dest_rel, {})]
    prefix = SECTIONS_DIR + "/"
    if not dest_rel.startswith(prefix) or "/" in dest_rel[len(prefix):]:
        return [(dest_rel, {})]                       # not a top-level docs/specs/ section
    if Path(dest_rel).stem not in MODULE_SECTIONS:
        return [(dest_rel, {})]
    name = Path(dest_rel).name
    return [(f"{MODULES_DIR}/{folder}/{name}",
             {"MODULE_CODE": code, "MODULE_NAME": folder})
            for code, folder in modules]


def modularize(text: str, code: str) -> str:
    """Seed a module copy's sample IDs with the module's code, and re-root its links.

    A freshly scaffolded module set otherwise reproduces the exact hazard the module segment
    exists to prevent: every module's copy of 05 carries the template's bare `FR-01`, so two
    unfilled modules collide in the docs graph until an author renumbers by hand. And the
    templates' relative links (`04-business-flows.md`, `12-technical-feasibility.md`) point at
    ROOT sections, which from `modules/<folder>/` is two directories up - left as-is they are
    dead links in every module copy.

    Only the prefixes DEFINED in module-owned sections are seeded (FR, UC, US, BR, INT, SCR,
    and NFR's category form). BF, DS, DT, SH, OI, AS, CO, DP and R are defined in root sections and
    stay bare - prefixing them would invent IDs that nothing defines. HTML comments are left
    untouched: they are template guidance that describes both forms, and injecting the code
    there would garble the explanation of the flat form.
    """
    stashed: list[str] = []

    def stash(m: "re.Match[str]") -> str:
        stashed.append(m.group(0))
        return f"\x00C{len(stashed) - 1}\x00"

    text = re.sub(r"<!--.*?-->", stash, text, flags=re.S)
    # Bare numeric form only, so the transform cannot double-inject an already-seeded ID.
    text = re.sub(r"\b(FR|UC|US|BR|INT|SCR)-(\d{1,5})\b", rf"\1-{code}-\2", text)
    text = re.sub(r"\b(NFR)-([A-Z]{2,4})-(\d{1,5})\b", rf"\1-{code}-\2-\3", text)
    # Anchors are the lowercase twin of the same IDs ({#fr-01}, (#fr-01), ...md#fr-01).
    text = re.sub(r"#(fr|uc|us|int|scr)-(\d{1,5})\b", rf"#\1-{code.lower()}-\2", text)

    def reroot(m: "re.Match[str]") -> str:
        target = m.group(2)
        stem = target.split("#", 1)[0]
        stem = stem[:-3] if stem.endswith(".md") else stem
        if stem not in MODULE_SECTIONS:
            return m.group(1) + "../../" + target
        return m.group(0)

    # Markdown links to sibling section files: module-owned targets stay siblings (the module
    # folder holds its own copy), cross-cutting targets live at the spec root, two levels up.
    text = re.sub(r"(\]\()((?:README|\d\d-)[A-Za-z0-9-]*\.md(?:#[A-Za-z0-9-]+)?)(?=\))",
                  reroot, text)
    for i, c in enumerate(stashed):
        text = text.replace(f"\x00C{i}\x00", c)
    return text


def wanted(entry: dict, flags: set[str]) -> bool:
    need_all = entry.get("when") or []
    need_any = entry.get("when_any") or []
    if need_all and not set(need_all).issubset(flags):
        return False
    if need_any and not (set(need_any) & flags):
        return False
    return True


def main() -> int:
    ap = argparse.ArgumentParser(description="Scaffold the spec section set into a repo.")
    ap.add_argument("--target", required=True, type=Path, help="repo root to write into")
    ap.add_argument("--vars", type=Path, help="path to vars.json (required unless --recover)")
    ap.add_argument("--assets", type=Path, default=None, help="assets dir (default: ../assets)")
    ap.add_argument("--only", default=None, help="only process entries whose src starts with this")
    ap.add_argument("--module", action="append", default=[], metavar="CODE:folder",
                    help="repeatable: scaffold the module-owned sections (05, 07, 08, 09, 10) "
                         "into docs/specs/modules/<folder>/, once per module. CODE is the ID "
                         "segment those sections' IDs carry (BLG -> FR-BLG-01)")
    ap.add_argument("--dry-run", action="store_true", help="report actions, write nothing")
    ap.add_argument("--force", action="store_true", help="overwrite CONFLICT files")
    ap.add_argument("--recover", action="store_true",
                    help="undo a run that was interrupted part-way, then exit")
    args = ap.parse_args()
    if args.recover:
        return recover(args.target.resolve())
    if args.vars is None:
        ap.error("--vars is required (unless --recover)")
    interrupted = [p for p in leftover_stages(args.target.resolve()) if (p / JOURNAL).is_file()]
    if interrupted:
        print(f"FAIL: an earlier run was interrupted part-way and left {len(interrupted)} "
              f"journal(s) in {args.target}: {', '.join(p.name for p in interrupted)}. Nothing "
              f"was written. Run `scaffold.py --target {args.target} --recover` to put every "
              f"file back as it was before that run, then run this again.", file=sys.stderr)
        return 1

    assets = (args.assets or Path(__file__).resolve().parent.parent / "assets").resolve()
    manifest_path = assets / "manifest.json"
    if not manifest_path.is_file():
        raise ScaffoldError(f"manifest not found: {manifest_path}")

    try:
        cfg = json.loads(args.vars.read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise ScaffoldError(f"vars file not found: {args.vars}")
    except UnicodeDecodeError as e:
        raise ScaffoldError(f"{args.vars} is not UTF-8 text ({e.reason} at byte {e.start})")
    except json.JSONDecodeError as e:
        raise ScaffoldError(f"{args.vars} is not valid JSON: {e}")
    if not isinstance(cfg, dict):
        raise ScaffoldError(f"{args.vars} must be a JSON object with \"vars\" and \"flags\"")
    variables = cfg.get("vars", {})
    raw_flags = cfg.get("flags", [])
    if not isinstance(variables, dict):
        raise ScaffoldError(f'{args.vars}: "vars" must be an object of NAME -> value')
    if not isinstance(raw_flags, list) or not all(isinstance(f, str) for f in raw_flags):
        raise ScaffoldError(f'{args.vars}: "flags" must be a list of strings')
    flags: set[str] = {f.lower() for f in raw_flags}
    flag_problems = validate_flags(flags)
    if flag_problems:
        for problem in flag_problems:
            print(f"FAIL: {problem}", file=sys.stderr)
        return 1

    light = is_light(flags)
    if light:
        flags.add(LIGHT_FLAG)
        manifest_path = assets / "manifest-light.json"
        if args.module:
            print("FAIL: --module splits a code product's sections by module; the light contract "
                  "has one 05. Drop --module, or add purpose_code for the full set.",
                  file=sys.stderr)
            return 1
        if not manifest_path.is_file():
            raise ScaffoldError(f"manifest not found: {manifest_path}")

    modules, module_problems = parse_modules(args.module)
    if module_problems:
        for problem in module_problems:
            print(f"FAIL: {problem}", file=sys.stderr)
        return 1
    try:
        manifest: list[dict] = json.loads(manifest_path.read_text(encoding="utf-8"))["files"]
    except (ValueError, KeyError, TypeError) as e:
        raise ScaffoldError(f"{manifest_path} is not a valid manifest: {type(e).__name__}: {e}")

    target = args.target.resolve()

    # The gate runs before target.mkdir and before a single byte is written, and it covers
    # --dry-run too: a dry run reports what a real run would install, so it has to be
    # answering for the same recorded decision. Non-section assets (the slash commands) are
    # not section decisions - a run scoped away from docs/specs/ passes through untouched.
    optional_sections, core_sections = section_map(manifest)
    sections_in_scope = any(
        (not args.only or str(e["src"]).startswith(args.only))
        and str(e["dest"]).replace("\\", "/").startswith(SECTIONS_DIR + "/")
        for e in manifest
    )
    # The light contract has no optional section, so there is no selection to record: its four
    # files are the whole shape, chosen by the purpose flag.
    if sections_in_scope and not light:
        problems = check_selection(target, optional_sections, core_sections, flags)
        if problems:
            refuse_selection(target, problems, optional_sections)
            return 1

    added: list[str] = []
    kept: list[str] = []
    conflicts: list[str] = []
    skipped: list[str] = []
    all_missing: dict[str, set[str]] = {}

    # This skill writes into .claude/commands/, the same namespace harness-toggle.py
    # quarantines. Without this, `/harness-toggle disable command/spec-ingest` was undone by
    # the next spec-builder run, silently. Only rules, commands and hooks inside their own
    # .claude/ directory may be honored: a ledger entry naming a root file must never
    # withhold an asset from a scaffold.
    TOGGLE_PREFIX = {"rule": ".claude/rules/", "command": ".claude/commands/",
                     "hook": ".claude/hooks/"}
    disabled_dests: set[str] = set()
    dj = target / ".claude" / "disabled.json"
    if dj.is_file():
        try:
            for e in json.loads(dj.read_text(encoding="utf-8")).get("disabled", []):
                if not (isinstance(e, dict) and e.get("from")):
                    continue
                frm = str(e["from"]).replace("\\", "/")
                kind = e.get("kind")
                prefix = TOGGLE_PREFIX.get(kind)
                if (prefix is None or not frm.startswith(prefix)
                        or ".." in frm or "/" in frm[len(prefix):]):
                    print(f"  [warn] disabled.json entry ignored (kind `{kind}`, from "
                          f"`{frm}`): only rules, commands, and hooks inside their own "
                          ".claude/ directories can be disabled.", file=sys.stderr)
                    continue
                disabled_dests.add(frm)
        except (json.JSONDecodeError, TypeError, AttributeError):
            print(f"FAIL: {dj} is unreadable - fix or delete it before re-running (a corrupt "
                  "ledger must not resurrect disabled controls).", file=sys.stderr)
            return 1

    disabled_skips: list[str] = []

    # ---- plan: every file, its bytes and its destination, before anything is written ----
    plan: list[Planned] = []
    problems: list[str] = []
    claimed: dict[str, str] = {}
    for entry in manifest:
        src_rel = entry["src"]
        if args.only and not src_rel.startswith(args.only):
            continue
        if not wanted(entry, flags):
            skipped.append(src_rel)
            continue
        if entry["dest"].replace("\\", "/") in disabled_dests:
            disabled_skips.append(entry["dest"])
            continue

        src = assets / src_rel
        if not src.is_file():
            raise ScaffoldError(f"manifest points at a missing asset: {src}")

        # The destination may be parameterised, and a placeholder left in a PATH is the same
        # failure as one left in a body: it used to be discarded here and written as a file
        # literally named {{VAR}}.
        dest_rel, dest_missing = substitute(entry["dest"], variables, src_rel)
        if dest_missing:
            all_missing.setdefault(src_rel, set()).update(dest_missing)
        do_subst = entry.get("subst", True)

        # One manifest entry can land in several places: a module-owned section is written once
        # per --module. Without --module this is the single unchanged dest it always was.
        for dest_rel, module_vars in dest_plan(dest_rel.replace("\\", "/"), modules):
            dest = target / dest_rel
            if not within(dest, target):
                problems.append(f"{src_rel}: destination `{dest_rel}` resolves outside the "
                                f"target {target}")
                continue
            key = os.path.normcase(str(dest.resolve()))
            if key in claimed:
                problems.append(f"{src_rel} and {claimed[key]} both write `{dest_rel}`")
                continue
            claimed[key] = src_rel

            if do_subst:
                try:
                    raw = src.read_text(encoding="utf-8")
                except UnicodeDecodeError as e:
                    raise ScaffoldError(f"asset {src_rel} is not UTF-8 text ({e.reason} at byte "
                                        f"{e.start}); mark it \"subst\": false to copy it "
                                        f"verbatim")
                body = resolve_blocks(raw, flags)
                body, missing = substitute(body, {**variables, **module_vars}, src_rel)
                if missing:
                    all_missing.setdefault(src_rel, set()).update(missing)
                if module_vars:
                    body = modularize(body, module_vars["MODULE_CODE"])
                payload = body.encode("utf-8")
            else:
                payload = verbatim_payload(src)

            if dest.is_dir():
                problems.append(f"`{dest_rel}` is a directory in the target, so {src_rel} "
                                f"cannot be written there")
                continue
            if dest.exists():
                existing = dest.read_bytes()
                if existing == payload:
                    kept.append(dest_rel)
                    continue
                conflicts.append(dest_rel)
                if not args.force:
                    continue

            plan.append(Planned(dest_rel, dest, payload, bool(entry.get("exec"))))

    # ---- validate: any problem refuses the whole run, so nothing is half-written ----
    if all_missing or problems:
        if all_missing:
            print("\nUNRESOLVED VARIABLES - nothing was written:", file=sys.stderr)
            for src_rel, keys in sorted(all_missing.items()):
                print(f"  {src_rel}: {', '.join(sorted(keys))}", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        print("\nFAIL: the plan is invalid, so nothing was written"
              + (" - add the missing variables to vars.json and re-run." if all_missing
                 else "."), file=sys.stderr)
        return 1

    # ---- stage and apply ----
    if not args.dry_run:
        try:
            apply_plan(plan, target)
        except OSError as e:
            print(f"FAIL: could not write the spec set ({type(e).__name__}: {e}). Every file "
                  f"this run had moved into place was rolled back.", file=sys.stderr)
            return 2
    added = [f.rel for f in plan]

    # ---- report -------------------------------------------------------------
    def show(label: str, items: list[str]) -> None:
        if not items:
            return
        print(f"\n{label} ({len(items)}):")
        for i in sorted(items):
            print(f"  {i}")

    verb = "WOULD ADD" if args.dry_run else "ADDED"
    show(verb, added)
    show("KEPT (already identical)", kept)
    show("DISABLED (respected - listed in .claude/disabled.json, not re-added)", disabled_skips)
    show("CONFLICT (exists and differs - not written)" if not args.force
         else "OVERWRITTEN (--force)", conflicts)
    if light:
        print(f"\nLIGHT CONTRACT ({', '.join(sorted(flags & PURPOSE_FLAGS))}): README, 05, 11 and "
              f"13 only - 05 holds the contract items as FR-nn, so the task board, the docs graph "
              f"and spec-check.py read it unchanged.")
    if modules:
        print("\nMODULE FORM - the module-owned sections were written once per module:")
        for code, folder in modules:
            print(f"  {code} -> {MODULES_DIR}/{folder}/   (its IDs carry -{code}-: FR-{code}-01)")
        print(f"  cross-cutting sections stayed at {SECTIONS_DIR}/. Declare the code -> folder "
              f"map in {SECTIONS_DIR}/README.md.")
    if skipped:
        print(f"\nSKIPPED by flags ({len(skipped)}): {', '.join(sorted(skipped)[:8])}"
              f"{' ...' if len(skipped) > 8 else ''}")

    print(
        f"\nSummary: {len(added)} written, {len(kept)} kept, "
        f"{len(conflicts)} conflict, {len(skipped)} skipped by flags, "
        f"{len(disabled_skips)} disabled."
    )

    if conflicts and not args.force:
        print(
            "\nCONFLICTS are not an error. Brownfield rule: reconcile them by hand\n"
            "(keep-adapt-add-flag) - never clobber content the user wrote. Re-run with\n"
            "--force only for files you have decided to replace."
        )
    return 0


def cli() -> int:
    """main() with one-line errors: an agent reads stderr, and a traceback is noise to it."""
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        return main()
    except KeyboardInterrupt:
        return 130
    except (ScaffoldError, OSError, ValueError) as e:
        print(f"error: {' '.join(str(e).split())}", file=sys.stderr)
        return 2
    except Exception as e:  # noqa: BLE001 - reported in one line; the traceback is opt-in
        if os.environ.get("SPEC_BUILDER_DEBUG"):
            raise
        print(f"error: unexpected {type(e).__name__}: {' '.join(str(e).split())} "
              f"(set SPEC_BUILDER_DEBUG=1 for the traceback)", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(cli())
