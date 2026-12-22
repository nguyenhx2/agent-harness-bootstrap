"""The scaffolding engine both skills run: plan, validate, stage, apply, journal, recover.

SOURCE OF TRUTH. This file is copied byte for byte into `harness-bootstrap/scripts/` and
`spec-builder/scripts/` by `scripts/build_plugins.py`, with a banner on top, so each skill stays
self-contained when installed alone: no runtime import crosses skills. Edit it HERE; editing a
copy turns `python scripts/build_plugins.py --check` red.

What lives here is only what the two scaffolders share identically: the template syntax
({{VAR}}, {{#IF_X}} blocks), the all-or-nothing apply with its journal, `--recover`, and the
record of what was written (.claude/harness.json, class Record). What differs - the flag sets, the
manifests, the CLI - stays in each skill's own `scaffold.py`. The per-skill values the engine
needs, the staging-folder prefix and the skill's name, are passed in by the caller.

Stdlib only. No dependencies.
"""

from __future__ import annotations

import hashlib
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
    """One file a run will write (or, with no payload, remove), and whether it is executable."""
    rel: str
    dest: Path
    payload: bytes | None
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
JOURNAL_VERSION = 2                  # 1 (before 2.0) had no hashes: nothing says which file is ours
NEW_NAME, OLD_NAME = re.compile(r"new-\d{4,}"), re.compile(r"old-\d{4,}")


def _write_journal(stage: Path, doc: dict) -> None:
    """Replace the journal atomically: a crash leaves the old version or the new, never half."""
    tmp = stage / (JOURNAL + ".tmp")
    tmp.write_text(json.dumps(doc, indent=1), encoding="utf-8")
    os.replace(tmp, stage / JOURNAL)


def _writable(path: Path) -> None:
    """Windows refuses to replace or delete a read-only file."""
    if path.is_file() and not path.is_symlink():
        path.chmod(path.stat().st_mode | stat.S_IWUSR)


def _discard(stage: Path) -> None:
    """Delete a staging folder that is done with. The journal goes first: without it nothing reads
    a half-deleted folder as an interrupted run and rolls a finished one back."""
    (stage / JOURNAL).unlink(missing_ok=True)
    for p in stage.iterdir():
        try:
            _writable(p)
        except OSError:
            pass
    shutil.rmtree(stage, ignore_errors=True)


def _journal(stage: Path, target: Path) -> dict:
    """-> the journal in `stage`. Raises ValueError unless every line of it is one this engine could
    have written. The folder sits in a repository, so somebody else may have made it: a path that
    leaves the target (or enters .git), or a payload with a name of its own, is never followed."""
    doc = json.loads((stage / JOURNAL).read_text(encoding="utf-8"))
    if isinstance(doc, dict) and doc.get("version") == 1:
        raise ValueError("a 1.x version of the skill wrote it: run --recover with that version, or "
                         "put the originals back by hand (they are the old-NNNN files in that "
                         "folder, and journal.json says where each belongs)")
    if not isinstance(doc, dict) or doc.get("version") != JOURNAL_VERSION:
        raise ValueError("another version of the skill wrote it: run --recover with that version")
    moves, created = doc.get("moves"), doc.get("created")
    if not isinstance(moves, list) or not isinstance(created, list):
        raise ValueError("it is not a journal of this skill")
    for m in moves:
        if not isinstance(m, dict) or not NEW_NAME.fullmatch(str(m.get("new"))) \
                or not (m.get("backup") is None or OLD_NAME.fullmatch(str(m["backup"]))) \
                or not (m.get("sha256") is None or isinstance(m["sha256"], str)) \
                or "sha256" not in m:
            raise ValueError(f"an entry is not one this skill writes: {m!r}")
    for rel in [m.get("dest") for m in moves] + created:
        ok = isinstance(rel, str) and rel and not Path(rel).is_absolute() and ":" not in rel \
            and within(target / rel, target)
        parts = (target / rel).resolve().relative_to(target.resolve()).parts if ok else ()
        if not parts or ".git" in {x.lower() for x in (*parts, *Path(rel).parts)}:
            raise ValueError(f"it names `{rel}`, which this skill never writes")
    return doc


def rollback(stage: Path, target: Path) -> tuple[list[str], list[str]]:
    """Undo the journaled moves in `stage`. -> (what could not be restored, what was kept because
    somebody changed it since). Raises ValueError, with nothing touched, on a foreign journal.

    Each journal entry is written before its move, so an entry may describe a move that never
    happened. The staging folder says which: a backup that is still there was moved aside and
    goes back; a staged new file that is gone was moved into place and is removed again - if its
    content is still what the run wrote. Otherwise it is somebody's work: it stays, and the
    original goes beside it.
    """
    doc = _journal(stage, target)
    problems: list[str] = []
    kept: list[str] = []
    for m in reversed(doc["moves"]):
        dest = target / m["dest"]
        backup = stage / m["backup"] if m["backup"] else None
        try:
            placed = m["sha256"] is not None and not (stage / m["new"]).exists()
            there = dest.exists() or dest.is_symlink()
            theirs = there and not (placed and dest.is_file()
                                    and digest(dest.read_bytes()) == m["sha256"])
            if backup is None:
                if placed and theirs:
                    kept.append(f"{m['dest']}: changed after the interruption")
                elif placed and there:
                    _writable(dest)
                    dest.unlink()
            elif backup.exists() or backup.is_symlink():
                if theirs:
                    beside, n = dest.with_name(dest.name + ".orig"), 1
                    while beside.exists() or beside.is_symlink():
                        n += 1
                        beside = dest.with_name(f"{dest.name}.orig{n}")
                    os.replace(backup, beside)
                    kept.append(f"{m['dest']}: changed after the interruption; the version from "
                                f"before the run is in {beside.name}")
                else:
                    _writable(dest)
                    os.replace(backup, dest)
        except OSError as e:
            problems.append(f"{m['dest']}: {type(e).__name__}: {e}")
    for rel in reversed(doc["created"]):
        try:
            (target / rel).rmdir()
        except OSError:
            pass                                  # not empty, or already gone: leave it
    return problems, kept


def apply_plan(plan: list[Planned], target: Path, stage_prefix: str) -> None:
    """Stage every payload, then move each into place; on any failure undo what was moved.

    The staging folder sits inside the target so every move is a same-volume rename. Files a run
    replaces or removes are moved aside into it first. On any exception - an OSError, Ctrl-C, a
    bug - the journal is rolled back; the staging folder is deleted only when the rollback
    restored everything, so an original that could not be put back is never thrown away.
    """
    if not plan:
        return
    target.mkdir(parents=True, exist_ok=True)
    stage = Path(tempfile.mkdtemp(prefix=stage_prefix, dir=target))
    journal: dict = {"version": JOURNAL_VERSION, "moves": [], "created": []}
    try:
        _write_journal(stage, journal)
        # The folder is at the root of the repository, where no .gitignore of ours reaches.
        (stage / ".gitignore").write_text("*\n", encoding="utf-8")
        staged: list[tuple[Path, Planned]] = []
        for i, f in enumerate(plan):
            tmp = stage / f"new-{i:04d}"
            if f.payload is None:                     # a removal: nothing to stage
                staged.append((tmp, f))
                continue
            tmp.write_bytes(f.payload)
            if f.dest.exists():
                tmp.chmod(stat.S_IMODE(f.dest.stat().st_mode))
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
                                     "new": tmp.name, "backup": backup,
                                     "sha256": None if f.payload is None else digest(f.payload)})
            _write_journal(stage, journal)
            if backup:
                os.replace(f.dest, stage / backup)
            if f.payload is not None:
                os.replace(tmp, f.dest)
    except BaseException as exc:
        try:
            problems, _ = rollback(stage, target)
        except (OSError, ValueError) as e:
            problems = [f"the journal could not be read back ({e})"]
        if problems:
            raise ScaffoldError(
                f"the run failed ({type(exc).__name__}: {exc}) and {len(problems)} file(s) could "
                f"not be restored: {'; '.join(problems)}. Nothing was deleted: the originals and "
                f"the journal are in {stage}. Fix the cause (a file held open, a permission) and "
                f"run again with --recover.") from exc
        _discard(stage)
        raise
    _discard(stage)


# ---------------------------------------------------------------- the record of what was written
# .claude/harness.json, committed with the harness. Each skill owns one section and carries the
# others through untouched:
#
#   {"skills": {"<skill>": {"files": {"<path>": "<sha256>"}, "flags": [...], "version": "X.Y.Z"}},
#    "version": 1}
#
# A later 2.x may write an entry as an object, {"sha256": ..., more}, and may add keys anywhere: this
# reader takes both forms and carries what it does not know through untouched. `flags` holds what
# the user chose (and a roster kept from an older harness), never the flags derived from those.
#
# It answers one question: is this file still what the scaffolder wrote? A matching hash means the
# next run may replace it, because nothing anybody typed is lost. Anything else - a different hash,
# no entry, no record, a record git left conflict markers in - means "do not know", and a file
# nobody can vouch for is never overwritten. That is also why a badly merged record is harmless:
# an entry can only match content a scaffolder really wrote.
RECORD = ".claude/harness.json"
RECORD_VERSION = 1


def digest(data: bytes) -> str:
    """sha256 with CRLF read as LF, so a checkout under core.autocrlf is not an edit. Bytes that
    are not UTF-8 text are hashed as they are."""
    try:
        data.decode("utf-8")
        data = data.replace(b"\r\n", b"\n")
    except UnicodeDecodeError:
        pass
    return hashlib.sha256(data).hexdigest()


def record_key(rel: str) -> str:
    """A file parked by harness-toggle is the same file: one entry, whichever folder it is in."""
    return rel.replace("\\", "/").replace(".claude/disabled/", ".claude/", 1)


def newer(a: str, b: str) -> bool:
    """Is version `a` newer than `b`? Semver order, on the numbers there are ("2.1" is 2.1.0);
    False when either does not start with a number."""
    def num(x: str) -> tuple[int, str]:      # orders like the number, however long it is
        return len(x.lstrip("0")), x.lstrip("0")

    def key(v: str):
        m = re.match(r"[vV]?([0-9]+(?:\.[0-9]+)*)(?:-([0-9A-Za-z.-]+))?", str(v).strip())
        if not m:
            return None
        nums = [num(x) for x in m[1].split(".")]
        while nums and not nums[-1][0]:
            nums.pop()
        pre = [(0, num(x), "") if x.isdigit() else (1, (0, ""), x)
               for x in (m[2] or "").split(".") if x]
        return nums, not pre, pre                                         # a release is last
    ka, kb = key(a), key(b)
    return ka is not None and kb is not None and ka > kb


class Record:
    """One skill's section of .claude/harness.json."""

    def __init__(self, target: Path, skill: str, version: str):
        self.dest, self.skill, self.version = target / RECORD, skill, version
        self.doc: dict = {"skills": {}, "version": RECORD_VERSION}
        self.section: dict = {}
        self.files: dict = {}                   # path -> its entry, as read
        self.flags: set[str] | None = None      # None: unknown (no record, or none readable)
        self.unreadable = ""
        self.too_new = ""       # who wrote it, when that was a newer version: do not run at all
        if not self.dest.exists() and not self.dest.is_symlink():
            return
        try:
            if self.dest.is_symlink():
                raise ValueError("it is a symbolic link")
            doc = json.loads(self.dest.read_text(encoding="utf-8-sig"))
            if not isinstance(doc, dict) or type(doc.get("version")) is not int \
                    or not isinstance(doc.get("skills"), dict):
                raise ValueError(f"it is not a version {RECORD_VERSION} record")
            if doc["version"] > RECORD_VERSION:
                self.too_new = f"record format {doc['version']}, this one knows {RECORD_VERSION}"
                return
            if doc["version"] < RECORD_VERSION:
                raise ValueError(f"it is not a version {RECORD_VERSION} record")
            mine = doc["skills"].get(skill, {"files": {}})
            if not isinstance(mine, dict) or not isinstance(mine.get("files"), dict):
                raise ValueError(f"its `{skill}` section has no `files`")
        except (OSError, ValueError, RecursionError) as e:
            self.unreadable = " ".join(str(e).split())
            return
        if newer(mine.get("version", ""), version):
            self.too_new = f"{skill} {mine['version']}, this is {version}"
            return
        self.doc, self.section, self.files = doc, mine, dict(mine["files"])
        if isinstance(mine.get("flags"), list):
            self.flags = {f for f in mine["flags"] if isinstance(f, str)}

    def refusal(self) -> str:
        """-> why this run must not touch the harness at all ("" when it may)."""
        return (f"FAIL: this harness was written by a newer version ({self.too_new}). Running an "
                f"older one would put older text back. Nothing was written: update the skill "
                f"`{self.skill}`, then run this again.") if self.too_new else ""

    def note(self) -> str:
        """-> the line to print when the record is there and cannot be used ("" otherwise)."""
        return (f"{RECORD} is not readable ({self.unreadable}): this run treats every file that "
                "differs as edited, and leaves the record as it is. Resolve the merge in it, or "
                "delete it, and run again.") if self.unreadable else ""

    def _sha(self, rel: str) -> str | None:
        e = self.files.get(record_key(rel))
        e = e.get("sha256") if isinstance(e, dict) else e
        return e if isinstance(e, str) else None

    def wrote(self, rel: str, data: bytes) -> bool | None:
        """Is `data` what the scaffolder last wrote at `rel`? None: there is no entry to ask."""
        have = self._sha(rel)
        return None if have is None else have == digest(data)

    def put(self, rel: str, payload: bytes) -> None:
        key, sha = record_key(rel), digest(payload)
        entry = self.files.get(key)
        self.files[key] = dict(entry, sha256=sha) if isinstance(entry, dict) else sha

    def drop(self, rel: str) -> None:
        self.files.pop(record_key(rel), None)

    def planned(self, flags: set[str] | None) -> Planned | None:
        """-> the record as a file of the same transaction, or None when nothing changes."""
        if self.unreadable or self.too_new:
            return None
        mine = dict(self.section, files=self.files, version=self.version)
        if flags is not None:
            mine["flags"] = sorted(flags)
        doc = dict(self.doc, skills=dict(self.doc["skills"], **{self.skill: mine}))
        body = (json.dumps(doc, indent=2, sort_keys=True, ensure_ascii=False) + "\n").encode("utf-8")
        if self.dest.is_file() and digest(self.dest.read_bytes()) == digest(body):
            return None
        return Planned(RECORD, self.dest, body, False)


def skill_version(assets: Path) -> str:
    """-> the version in the SKILL.md beside `assets`."""
    try:
        m = re.search(r"^version:[ \t]*(\S+)", (assets.parent / "SKILL.md").read_text(
            encoding="utf-8"), re.M)
    except OSError:
        m = None
    return m.group(1) if m else "unknown"


def leftover_stages(target: Path, stage_prefix: str) -> list[Path]:
    if not target.is_dir():
        return []
    root = target.resolve()             # a link under our name is not a folder we made
    return sorted(p for p in target.glob(stage_prefix + "*")
                  if p.is_dir() and p.resolve() == root / p.name)


def recover(target: Path, stage_prefix: str) -> int:
    """--recover: roll back every interrupted run found in `target`."""
    stages = leftover_stages(target, stage_prefix)
    if not stages:
        print(f"Nothing to recover: no interrupted run in {target}.")
        return 0
    failed = 0
    for stage in stages:
        if not (stage / JOURNAL).is_file():
            _discard(stage)             # killed while staging, or after the run was complete
            print(f"  removed {stage.name}: it has no move to undo")
            continue
        try:
            problems, kept = rollback(stage, target)
        except (OSError, ValueError, RecursionError) as e:
            failed += 1
            print(f"  FAIL {stage.name}: its journal was not followed: {e}. No file was touched. If "
                  "no run of yours was interrupted here, the folder came with the repository: look "
                  "at it, then delete it.", file=sys.stderr)
            continue
        for line in kept:
            print(f"  KEPT {line}")
        if problems:
            failed += 1
            print(f"  FAIL {stage.name}: {'; '.join(problems)} - kept, run --recover again",
                  file=sys.stderr)
        else:
            _discard(stage)
            print(f"  restored {stage.name}: every {'other ' if kept else ''}file is back as it was "
                  "before that run")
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
