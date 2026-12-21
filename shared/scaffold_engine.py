"""The scaffolding engine both skills run: plan, validate, stage, apply, journal, recover.

SOURCE OF TRUTH. This file is copied byte for byte into `harness-bootstrap/scripts/` and
`spec-builder/scripts/` by `scripts/build_plugins.py`, with a banner on top, so each skill stays
self-contained when installed alone: no runtime import crosses skills. Edit it HERE; editing a
copy turns `python scripts/build_plugins.py --check` red.

What lives here is only what the two scaffolders share identically: the template syntax
({{VAR}}, {{#IF_X}} blocks), the all-or-nothing apply with its journal, and `--recover`. What
differs - the flag sets, the manifests, the CLI - stays in each skill's own `scaffold.py`. The
one per-skill value the engine needs, the staging-folder prefix, is passed in by the caller.

Stdlib only. No dependencies.
"""

from __future__ import annotations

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


def apply_plan(plan: list[Planned], target: Path, stage_prefix: str) -> None:
    """Stage every payload, then move each into place; on any failure undo what was moved.

    The staging folder sits inside the target so every move is a same-volume rename. Files a run
    replaces (--force) are moved aside into it first. On any exception - an OSError, Ctrl-C, a
    bug - the journal is rolled back; the staging folder is deleted only when the rollback
    restored everything, so an original that could not be put back is never thrown away.
    """
    if not plan:
        return
    target.mkdir(parents=True, exist_ok=True)
    stage = Path(tempfile.mkdtemp(prefix=stage_prefix, dir=target))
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


def leftover_stages(target: Path, stage_prefix: str) -> list[Path]:
    if not target.is_dir():
        return []
    return sorted(p for p in target.glob(stage_prefix + "*") if p.is_dir())


def recover(target: Path, stage_prefix: str) -> int:
    """--recover: roll back every interrupted run found in `target`."""
    stages = leftover_stages(target, stage_prefix)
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
