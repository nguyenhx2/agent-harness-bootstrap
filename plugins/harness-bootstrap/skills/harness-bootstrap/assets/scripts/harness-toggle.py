#!/usr/bin/env python3
"""Turn rules, commands, and hooks on or off at runtime - reversibly.

The only sanctioned mutator for enable/disable state. Mechanics:

  rule/command/ .claude/rules/X.md      <->  .claude/disabled/rules/X.md
  agent         .claude/commands/X.md   <->  .claude/disabled/commands/X.md
                .claude/agents/X.md     <->  .claude/disabled/agents/X.md
  hook          .claude/hooks/X.{sh,ps1} ->  .claude/disabled/hooks/  AND its
                settings.json registration objects are removed; the removed
                objects (with their event/matcher/position) are saved verbatim
                in .claude/disabled.json so `enable` restores them exactly.

.claude/disabled.json is a COMMITTED file (the team shares it; scaffold re-runs
read it and skip re-adding what it lists). It is written canonically: sorted
keys, indent 2, trailing newline, no dates. settings.json is rewritten with
indent 2 preserving key order - the first toggle normalizes its formatting,
after which disable/enable round-trips are byte-identical.

Safety tiers (hardcoded, not configurable):
  HARD - protect-secrets, guard-agent-spawn, protect-harness hooks; security-privacy,
         agent-guardrails rules; the review-changes command; the orchestrator
         and reviewer SEATS. Disabling needs --confirm "disable <name>" typed
         literally by the USER.
  SOFT - guard-main-commit, check-commit-msg, protect-adr hooks; the
         ai-governance rule; and EVERY agent seat, by category rather than by
         name - parking a seat the routing table still lists is a dispatch to
         nowhere. Disabling needs --yes.
Parking a seat is reversible and recorded; ADDING or RETIRING one is still a
roster change and goes through /harness-update.

Parity: tools/harness-view/src/toggle.rs implements this same contract for the
native viewer. The tier tables and the confirmation phrase must match.

Every mutation is serialised and recoverable (shared with harness-view's
journal.rs, which reads and writes the same two files the same way):
  1. take an exclusive OS lock on .claude/state/toggle.lock (fcntl.flock on
     POSIX, msvcrt.locking on Windows - released by the OS if the process dies);
  2. roll back any journal an interrupted mutation left behind;
  3. write .claude/state/toggle-journal.json - every file about to be rewritten
     with its ORIGINAL contents (null: it did not exist), and every move about to
     be made - before anything changes;
  4. make the changes; 5. delete the journal.
Recovery always rolls BACK: moves are undone in reverse order, then every
original is restored (null = remove the file). The user repeats the toggle.
Journal: {"version": 1, "op": "disable|enable|agent|reference", "item":
"kind/name", "originals": {"<rel path>": "<contents>" | null}, "moves":
[{"from": "<rel>", "to": "<rel>"}]} - sorted keys, indent 2, no timestamp,
every path under .claude/. A journal that breaks this schema or names any
other file is reported and left in place, never guessed at.

Usage:
  python .claude/scripts/harness-toggle.py list [--target <root>]
  python .claude/scripts/harness-toggle.py disable rule/performance --reason "..."
  python .claude/scripts/harness-toggle.py enable  hook/specs-reminder
  python .claude/scripts/harness-toggle.py reapply

Exit codes: 0 ok, 1 error (including another toggle holding the lock), 2 safety
refusal. Stdlib only.
"""
from __future__ import annotations

import argparse
import errno
import json
import os
import pathlib
import re
import secrets
import shutil
import sys
import time

# Importing a sibling script must not leave bytecode in .claude/scripts/: a stray .pyc there
# is an untracked file, and verify-plan.py would ask for a review of it.
sys.dont_write_bytecode = True

KINDS = ("rule", "command", "hook", "agent")
DIRS = {"rule": "rules", "command": "commands", "hook": "hooks",
        "agent": "agents"}

HARD = {"hook/protect-secrets", "hook/guard-agent-spawn", "hook/protect-harness",
        "rule/security-privacy", "rule/agent-guardrails",
        "command/review-changes",
        # the seats the rest of the harness assumes: only the orchestrator
        # spawns, and the review seats ARE the code-review gate
        "agent/orchestrator", "agent/code-reviewer",
        "agent/security-reviewer", "agent/reviewer", "agent/spec-guardian"}
SOFT = {"hook/guard-main-commit", "hook/check-commit-msg",
        "hook/protect-adr", "rule/ai-governance"}


JOURNAL = ".claude/state/toggle-journal.json"
LOCK = ".claude/state/toggle.lock"
LOCK_WAIT = 5.0           # a toggle takes milliseconds; waiting longer means it is stuck
OPS = ("disable", "enable", "agent", "reference")
FIXED_TARGETS = (".claude/settings.json", ".claude/disabled.json",
                 ".claude/state/references.json")
ITEM_EXTS = (".md", ".sh", ".ps1")
# Test hook: die after this many filesystem steps, exactly as a killed process would - the
# journal stays behind. Used by eval/guardrail_eval.py; unset in normal use.
FAIL_AFTER = os.environ.get("HARNESS_TOGGLE_FAIL_AFTER", "")


class JournalError(Exception):
    pass


def _within(base: str, p: str) -> bool:
    try:
        return os.path.normcase(os.path.commonpath([base, p])) == os.path.normcase(base)
    except ValueError:   # another drive
        return False


def claude_dir(root: pathlib.Path) -> str:
    """The repository's own .claude/, every link followed - refused unless it is still inside the
    canonical repository root. Containment is measured against this, so a `.claude` that links to
    /etc must not become the box everything else is checked against."""
    root_c = os.path.realpath(root)
    claude = os.path.realpath(root / ".claude")
    if not _within(root_c, claude):
        raise JournalError("refused: .claude resolves outside the repository (through a symlink "
                           "or junction); nothing was changed")
    return claude


def entry_inside(root: pathlib.Path, p: pathlib.Path) -> None:
    """`p`'s DIRECTORY, every link followed, is inside the repository's own .claude/; `p`'s own
    name is not followed - a move renames a link, never the file it points to."""
    if not _within(claude_dir(root), os.path.realpath(p.parent)):
        raise JournalError(f"refused: {p.relative_to(root).as_posix()} is carried out of .claude/ "
                           "by a symlink or junction; nothing was changed")


def writable(root: pathlib.Path, p: pathlib.Path) -> None:
    """A file about to be written or journaled: contained, and not itself a link. Writing through
    a link changes a file nobody asked about; replacing the link silently undoes a setup the user
    made on purpose. harness-view refuses the same way (contain::writable_file)."""
    entry_inside(root, p)
    if os.path.islink(p):
        raise JournalError(f"refused: {p.relative_to(root).as_posix()} is a symbolic link; "
                           "harness-toggle does not write through a link - edit the file it "
                           "points to, or replace the link with a regular file")


class Locked:
    """An exclusive hold on this harness's mutations, for the `with` block."""

    def __init__(self, root: pathlib.Path):
        self.root = root
        self.path = root / LOCK
        self.fh = None

    def __enter__(self) -> "Locked":
        # .claude/state is checked before and after it is made: a link there would put the lock
        # (and the journal beside it) wherever it points.
        writable(self.root, self.path)
        self.path.parent.mkdir(parents=True, exist_ok=True)
        writable(self.root, self.path)
        flags = (os.O_RDWR | os.O_CREAT | getattr(os, "O_BINARY", 0)
                 | getattr(os, "O_NOFOLLOW", 0))
        # The lock holds no data, but nobody else needs to open it: owner-only.
        self.fh = os.fdopen(os.open(self.path, flags, 0o600), "r+b")
        start = time.monotonic()
        while True:
            try:
                if os.name == "nt":
                    import msvcrt
                    self.fh.seek(0)
                    msvcrt.locking(self.fh.fileno(), msvcrt.LK_NBLCK, 1)
                else:
                    import fcntl
                    fcntl.flock(self.fh.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                return self
            except OSError:
                if time.monotonic() - start >= LOCK_WAIT:
                    self.fh.close()
                    raise JournalError(f"another change to this harness is still running (it "
                                       f"holds {LOCK}); try again")
                time.sleep(0.02)

    def __exit__(self, *exc) -> None:
        try:
            if os.name == "nt":
                import msvcrt
                self.fh.seek(0)
                msvcrt.locking(self.fh.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                import fcntl
                fcntl.flock(self.fh.fileno(), fcntl.LOCK_UN)
        except OSError:
            pass
        self.fh.close()


def is_target(rel: str) -> bool:
    """Is `rel` a file a mutation ever changes: a fixed file, or an item file directly in
    .claude/<kind>s/ or .claude/disabled/<kind>s/?"""
    if rel in FIXED_TARGETS:
        return True
    parts = rel.split("/")
    if len(parts) == 3 and parts[0] == ".claude":
        d, f = parts[1], parts[2]
    elif len(parts) == 4 and parts[:2] == [".claude", "disabled"]:
        d, f = parts[2], parts[3]
    else:
        return False
    return (d in DIRS.values() and not f.startswith(".")
            and any(f.endswith(x) and len(f) > len(x) for x in ITEM_EXTS))


def resolve(root: pathlib.Path, rel: str) -> pathlib.Path:
    """A journal path -> the file, or JournalError when it is not one a mutation touches, or a
    symlink carries it out of the repository's own .claude/."""
    plain = ("\\" not in rel and rel.startswith(".claude/")
             and all(p and p not in (".", "..") and ":" not in p for p in rel.split("/")))
    if not plain:
        raise JournalError(f"refused: {JOURNAL} names `{rel}`, which is not a path under .claude/")
    if not is_target(rel):
        raise JournalError(f"refused: {JOURNAL} names `{rel}`, which no toggle or editor ever "
                           "changes")
    p = root.joinpath(*rel.split("/"))
    # The entry itself, not what a link at the end points to: a move renames the link, and an
    # original is never restored through one (parse_journal refuses that).
    if not _within(claude_dir(root), os.path.realpath(p.parent)):
        raise JournalError(f"refused: {JOURNAL} names `{rel}`, which a symlink carries out of "
                           ".claude/")
    return p


def rel_of(root: pathlib.Path, p: pathlib.Path) -> str:
    rel = p.relative_to(root).as_posix()
    resolve(root, rel)  # never journal a path the recovery would refuse
    return rel


def read_original(p: pathlib.Path) -> str | None:
    try:
        with open(p, encoding="utf-8", newline="") as fh:
            return fh.read()
    except FileNotFoundError:
        return None
    except (OSError, UnicodeDecodeError) as e:
        raise JournalError(f"could not read {p.name} to journal it ({e}); nothing was changed")


def replace(src: pathlib.Path, dst: pathlib.Path) -> None:
    """os.replace, retried briefly: on Windows a rename fails while another process (a reader
    outside the lock - harness-view, a hook, an editor) has the destination open."""
    for attempt in range(40):
        try:
            os.replace(src, dst)
            return
        except PermissionError:
            if os.name != "nt" or attempt == 39:
                raise
            time.sleep(0.05)


def write_file(root: pathlib.Path, p: pathlib.Path, text: str) -> None:
    """Replace `p` with exactly `text` (UTF-8, newlines as given). The temporary file is created
    exclusively, under a name nobody can have planted, in the checked directory: a fixed `x.tmp`
    that already exists as a link would have been opened, truncated and written through."""
    writable(root, p)
    p.parent.mkdir(parents=True, exist_ok=True)
    writable(root, p)
    tmp = p.with_name(f".{p.name}.{os.getpid()}.{secrets.token_hex(8)}.tmp")
    flags = (os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0)
             | getattr(os, "O_NOFOLLOW", 0))
    # Created owner-only; a file being replaced then gets its own mode back (an executable hook
    # stays executable), and a new file stays owner-only.
    fd = os.open(tmp, flags, 0o600)
    try:
        with os.fdopen(fd, "wb") as fh:
            fh.write(text.encode("utf-8"))
            try:
                os.chmod(fh.fileno(), os.stat(p).st_mode & 0o777)
            except (OSError, NotImplementedError, TypeError):
                pass  # no original, or a platform without fchmod (Windows): keep 0o600
        replace(tmp, p)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def same_entry(a: pathlib.Path, b: pathlib.Path) -> bool:
    """Are `a` and `b` one file under two names - what a move interrupted between its link and
    its unlink leaves? Two links count as one when they point to the same place."""
    try:
        sa, sb = os.lstat(a), os.lstat(b)
    except OSError:
        return False
    if os.path.islink(a) and os.path.islink(b):
        return os.readlink(a) == os.readlink(b)
    return sa.st_ino != 0 and (sa.st_ino, sa.st_dev) == (sb.st_ino, sb.st_dev)


def move_noreplace(root: pathlib.Path, src: pathlib.Path, dst: pathlib.Path) -> None:
    """Rename `src` to `dst`, never over an existing `dst` - decided by the filesystem in one
    step, not by a check a process outside the lock can race. Windows: os.rename refuses an
    existing target. POSIX: a hard link refuses one too, then the old name goes; a symlink is
    recreated as a link (os.symlink also refuses an existing name), so it moves as a link and
    whatever it points to stays put. Where hard links are unsupported, the check-then-rename
    fallback is the best that filesystem allows."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    try:
        if os.name == "nt":
            for attempt in range(40):
                try:
                    os.rename(src, dst)
                    return
                except FileExistsError:
                    raise
                except PermissionError:
                    if attempt == 39:
                        raise
                    time.sleep(0.05)
        elif os.path.islink(src):
            os.symlink(os.readlink(src), dst)
            os.unlink(src)
        else:
            try:
                os.link(src, dst)
            except OSError as e:
                if isinstance(e, FileExistsError) or e.errno not in (
                        errno.EPERM, errno.ENOTSUP, errno.EOPNOTSUPP, errno.EMLINK, errno.EXDEV):
                    raise
                if os.path.lexists(dst):
                    raise FileExistsError(errno.EEXIST, "exists", str(dst)) from e
                os.rename(src, dst)
                return
            os.unlink(src)
    except FileExistsError:
        raise JournalError(f"refused: {dst.relative_to(root).as_posix()} already exists, and "
                           "moving onto it would destroy it - compare the two copies and remove "
                           "the one you do not want first") from None


class Plan:
    """What a mutation is about to do, written to the journal before any of it happens."""

    def __init__(self, root: pathlib.Path, op: str, item: str):
        self.root, self.op, self.item = root, op, item
        self.originals: dict[str, str | None] = {}
        self.moves: list[dict[str, str]] = []
        self.steps = 0

    def keep(self, p: pathlib.Path) -> None:
        rel = rel_of(self.root, p)
        writable(self.root, p)   # recovery would restore it through the link
        if rel not in self.originals:
            self.originals[rel] = read_original(p)

    def moving(self, src: pathlib.Path, dst: pathlib.Path) -> None:
        self.moves.append({"from": rel_of(self.root, src), "to": rel_of(self.root, dst)})

    def write(self) -> None:
        doc = {"version": 1, "op": self.op, "item": self.item,
               "originals": self.originals, "moves": self.moves}
        write_file(self.root, self.root / JOURNAL,
                   json.dumps(doc, indent=2, sort_keys=True, ensure_ascii=False) + "\n")

    def step(self) -> None:
        """One filesystem change done. The test hook dies here, as a killed process would."""
        self.steps += 1
        if FAIL_AFTER and str(self.steps) == FAIL_AFTER:
            print(f"interrupted after step {self.steps} (HARNESS_TOGGLE_FAIL_AFTER)",
                  file=sys.stderr)
            sys.stderr.flush()
            os._exit(9)


def commit(root: pathlib.Path) -> None:
    (root / JOURNAL).unlink(missing_ok=True)


def parse_journal(root: pathlib.Path, text: str):
    """Check the whole journal before recovery touches the disk."""
    def bad(why: str) -> JournalError:
        return JournalError(f"{JOURNAL} is left from an interrupted change but {why}; nothing "
                            "was changed - fix or remove it by hand")
    try:
        doc = json.loads(text)
    except ValueError as e:
        raise bad(f"does not parse ({e})")
    if not isinstance(doc, dict):
        raise bad("is not a JSON object")
    extra = sorted(set(doc) - {"version", "op", "item", "originals", "moves"})
    if extra:
        raise bad(f"has an unknown field `{extra[0]}`")
    if type(doc.get("version")) is not int or doc["version"] != 1:   # not 1.0, not true
        raise bad("has a missing or unknown version")
    if doc.get("op") not in OPS:
        raise bad("has a missing or unknown `op`")
    if not isinstance(doc.get("item"), str):
        raise bad("has no string `item`")
    if not isinstance(doc.get("moves"), list):
        raise bad("has no `moves` array")
    moves = []
    for i, m in enumerate(doc["moves"]):
        if not (isinstance(m, dict) and set(m) == {"from", "to"}
                and isinstance(m["from"], str) and isinstance(m["to"], str)):
            raise bad(f'move {i} is not {{"from": string, "to": string}}')
        moves.append((resolve(root, m["from"]), resolve(root, m["to"])))
    if not isinstance(doc.get("originals"), dict):
        raise bad("has no `originals` object")
    originals = []
    for k, v in doc["originals"].items():
        if v is not None and not isinstance(v, str):
            raise bad(f"records `{k}` as neither a string nor null")
        p = resolve(root, k)
        # Restoring an original rewrites the file, so it must not be a link - the rule every
        # writer here follows (writable), and harness-view's.
        if os.path.islink(p):
            raise JournalError(f"refused: {JOURNAL} names `{k}`, which is a symbolic link; "
                               "nothing was changed - fix or remove it by hand")
        originals.append((p, v))
    return moves, originals


def recover_locked(root: pathlib.Path) -> bool:
    """Roll a leftover journal back. The caller holds the lock. -> whether there was one."""
    jp = root / JOURNAL
    try:
        text = jp.read_text(encoding="utf-8")
    except FileNotFoundError:
        return False
    moves, originals = parse_journal(root, text)
    # lexists, not exists: a moved relative symlink can dangle in its new directory, and exists()
    # would follow it, answer false, skip the move back and drop the journal with it.
    for src, dst in reversed(moves):
        if not os.path.lexists(dst):
            continue
        if os.path.lexists(src):
            if same_entry(src, dst):   # killed between a move's link and its unlink
                os.unlink(dst)
                continue
            raise JournalError(
                f"{JOURNAL} is left from an interrupted change, but both "
                f"{src.relative_to(root).as_posix()} and {dst.relative_to(root).as_posix()} "
                "exist, so moving one back would destroy the other; the journal is kept - "
                "compare the two copies, remove the one you do not want, and run again")
        move_noreplace(root, dst, src)
    for p, original in originals:
        if original is None:
            if os.path.lexists(p):
                p.unlink()
        elif read_original(p) != original:
            write_file(root, p, original)
    commit(root)
    return True


def mutate(root: pathlib.Path, op: str, item: str, body) -> int:
    """Run `body(plan)` under the lock, journaled. body records (keep/moving) and then calls
    plan.write() before its first change, and plan.step() after each one."""
    with Locked(root):
        if recover_locked(root):
            print(f"rolled back an interrupted change recorded in {JOURNAL}", file=sys.stderr)
        plan = Plan(root, op, item)
        try:
            rc = body(plan)
        except BaseException as e:
            if (root / JOURNAL).is_file():
                try:
                    recover_locked(root)
                    raise JournalError(f"{item}: {e} - every change was rolled back") from e
                except JournalError:
                    raise
                except Exception as e2:
                    raise JournalError(f"{item}: {e} - and rolling back failed too ({e2}); "
                                       f"{JOURNAL} is kept for the next run") from e
            raise
        commit(root)
        if rc == 0:
            regen_graph(root)   # still under the lock: the next toggle reads what this one wrote
        return rc


def die(msg: str, code: int = 1) -> int:
    print(msg, file=sys.stderr)
    return code


def load_json(p: pathlib.Path):
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None


def write_disabled(claude: pathlib.Path, entries: list[dict]) -> None:
    entries = sorted(entries, key=lambda e: (e["kind"], e["name"]))
    write_file(claude.parent, claude / "disabled.json",
                 json.dumps({"disabled": entries, "version": 1},
                            indent=2, sort_keys=True) + "\n")


class CorruptLedger(Exception):
    pass


def read_disabled(claude: pathlib.Path) -> list[dict]:
    """A missing ledger means nothing is disabled. A CORRUPT ledger must never
    be treated as empty - that would silently orphan every quarantine record -
    so it raises and the caller aborts."""
    p = claude / "disabled.json"
    if not p.is_file():
        return []
    data = load_json(p)
    if isinstance(data, dict) and isinstance(data.get("disabled"), list):
        return [e for e in data["disabled"]
                if isinstance(e, dict) and e.get("kind") and e.get("name")]
    raise CorruptLedger(f"{p} is unreadable - fix or delete it. Refusing to "
                        "proceed: treating a corrupt ledger as empty would "
                        "destroy the quarantine records it holds.")


def write_settings(claude: pathlib.Path, data: dict) -> None:
    # indent 2, key order preserved (NOT sorted - order is semantic here)
    write_file(claude.parent, claude / "settings.json", json.dumps(data, indent=2) + "\n")


def item_files(claude: pathlib.Path, kind: str, name: str,
               disabled: bool) -> list[pathlib.Path]:
    base = claude / "disabled" / DIRS[kind] if disabled else claude / DIRS[kind]
    if kind == "hook":
        return [p for p in (base / f"{name}.sh", base / f"{name}.ps1") if p.is_file()]
    p = base / f"{name}.md"
    return [p] if p.is_file() else []


def canonical_name(claude: pathlib.Path, kind: str, name: str) -> str:
    """Resolve the caller's name to the actual on-disk stem, case-insensitively.

    NTFS resolves paths without case, so `hook/Protect-Secrets` would move the
    real protect-secrets files while a case-SENSITIVE safety check waves it
    through. Canonicalizing first makes the guard and the move agree."""
    want = name.casefold()
    for base in (claude / DIRS[kind], claude / "disabled" / DIRS[kind]):
        if base.is_dir():
            for p in sorted(base.iterdir()):
                if p.is_file() and p.stem.casefold() == want:
                    return p.stem
    return name


def strip_registration(settings: dict, name: str) -> list[dict]:
    """Remove every hook object whose command references hooks/<name>. and
    return the removed objects with their coordinates (for exact restore)."""
    removed: list[dict] = []
    hooks = settings.get("hooks")
    if not isinstance(hooks, dict):
        return removed
    needle = f"hooks/{name}.".casefold()
    for event, groups in hooks.items():
        if not isinstance(groups, list):
            continue
        emptied: set[int] = set()
        for gi, g in enumerate(groups):
            if not isinstance(g, dict):
                continue
            orig = g.get("hooks") or []
            kept = []
            for hi, h in enumerate(orig):
                cmd = h.get("command", "") if isinstance(h, dict) else ""
                if needle in cmd.replace("\\", "/").casefold():
                    removed.append({"event": event,
                                    "matcher": g.get("matcher", "*"),
                                    "group_index": gi, "hook_index": hi,
                                    "hook": h})
                else:
                    kept.append(h)
            if orig and not kept and len(kept) != len(orig):
                emptied.add(gi)
            g["hooks"] = kept
        # only drop groups THIS strip emptied - a group that was already empty
        # belongs to someone else's state and is not ours to garbage-collect
        hooks[event] = [g for gi, g in enumerate(groups)
                        if not (gi in emptied and isinstance(g, dict)
                                and not g.get("hooks"))]
    return removed


def restore_registration(settings: dict, regs: list[dict]) -> None:
    hooks = settings.setdefault("hooks", {})
    for r in regs:
        event, matcher = r.get("event"), r.get("matcher", "*")
        groups = hooks.setdefault(event, [])
        group = next((g for g in groups if isinstance(g, dict)
                      and g.get("matcher", "*") == matcher), None)
        if group is None:
            group = {"matcher": matcher, "hooks": []}
            groups.insert(min(r.get("group_index", len(groups)), len(groups)),
                          group)
        arr = group.setdefault("hooks", [])
        if r["hook"] in arr:
            continue  # already registered (e.g. a hand re-add) - never duplicate
        arr.insert(min(r.get("hook_index", len(arr)), len(arr)), r["hook"])


def regen_graph(root: pathlib.Path) -> None:
    """Re-run harness-graph.py in-process; script-driven mutations do not fire
    the Edit/Write graph-stale hook, so the graph is refreshed here."""
    hg = root / ".claude" / "scripts" / "harness-graph.py"
    if not hg.is_file():
        return
    import importlib.util
    try:
        spec = importlib.util.spec_from_file_location("harness_graph", hg)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        old = sys.argv
        sys.argv = ["harness-graph.py", "--target", str(root), "--quiet"]
        try:
            mod.main()
        finally:
            sys.argv = old
    except Exception:
        pass  # the graph is a view; never fail a toggle over it


def inventory(claude: pathlib.Path) -> dict[str, list[str]]:
    out: dict[str, list[str]] = {}
    for kind, sub in DIRS.items():
        for state, base in (("active", claude / sub),
                            ("disabled", claude / "disabled" / sub)):
            names = set()
            if base.is_dir():
                pats = ("*.sh", "*.ps1") if kind == "hook" else ("*.md",)
                for pat in pats:
                    names.update(p.stem for p in base.glob(pat))
            out.setdefault(state, []).extend(f"{kind}/{n}" for n in sorted(names))
    return out


def cmd_list(claude: pathlib.Path) -> int:
    inv = inventory(claude)
    entries = {f"{e['kind']}/{e['name']}": e for e in read_disabled(claude)}
    print("active:")
    for item in inv.get("active", []):
        print(f"  {item}")
    print("disabled:")
    for item in inv.get("disabled", []):
        why = entries.get(item, {}).get("reason", "")
        print(f"  {item}" + (f"  ({why})" if why else ""))
    if not inv.get("disabled"):
        print("  (none)")
    return 0


NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")


def parse_item(item: str) -> tuple[str, str]:
    if "/" not in item:
        raise ValueError(f"expected <kind>/<name>, got `{item}`")
    kind, name = item.split("/", 1)
    kind = {"cmd": "command"}.get(kind, kind)
    if kind not in KINDS:
        raise ValueError(f"unknown kind `{kind}` - use rule|command|hook")
    # The name becomes a path component. Reject separators and dot-dot so a
    # crafted name can never reach outside .claude/<dir>/.
    if ("/" in name or "\\" in name or ".." in name
            or not NAME_RE.match(name)):
        raise ValueError(f"invalid name `{name}` - a bare item name only "
                         "(letters, digits, dot, dash, underscore)")
    return kind, name


def check_safety(kind: str, name: str, confirm: str | None, yes: bool) -> int:
    # Membership is case-insensitive: the HARD/SOFT sets are lowercase and the
    # name has been canonicalized, but casefold again so a name that matched
    # no on-disk file (and so kept its typed case) still cannot slip the tier.
    key = f"{kind}/{name.casefold()}"
    if key in HARD:
        want = f"disable {name}"
        if confirm != want:
            return die(
                f"{key} is a HARD-protected control. Disabling it removes a "
                f"guardrail the rest of the harness assumes.\n"
                f"If the USER really wants this, they must type the phrase "
                f"`{want}` and it must be passed as:\n"
                f"  --confirm \"{want}\"\n"
                f"Never synthesize this phrase on the user's behalf.", 2)
    elif (key in SOFT or kind == "agent") and not yes:
        # Agents are SOFT by category, not by name: whatever a seat is called,
        # the orchestrator's routing table still points at it.
        why = ("is a roster seat the routing table still lists"
               if kind == "agent" else "is a protected control")
        return die(f"{key} {why} - re-run with --yes to "
                   f"confirm the user asked for this.", 2)
    return 0


def refuse_occupied(root: pathlib.Path, dst: pathlib.Path) -> None:
    """A move never lands on an existing file: os.replace would destroy it without a word, and
    the journal records only the source. Checked for every move before the journal is written,
    so the common case is refused before anything changes; a file that appears after this check
    is still refused, by move_noreplace, and the journal is then kept for a person to resolve."""
    if os.path.lexists(dst):
        raise JournalError(f"refused: {dst.relative_to(root).as_posix()} already exists, and "
                           "moving onto it would destroy it - compare the two copies and remove "
                           "the one you do not want first")


def move(plan: Plan, src: pathlib.Path, dst: pathlib.Path) -> None:
    move_noreplace(plan.root, src, dst)
    plan.step()


def do_disable(root: pathlib.Path, kind: str, name: str, reason: str) -> int:
    return mutate(root, "disable", f"{kind}/{name}",
                  lambda plan: _disable(plan, kind, name, reason))


def _disable(plan: Plan, kind: str, name: str, reason: str) -> int:
    root = plan.root
    claude = root / ".claude"
    entries = read_disabled(claude)
    if any(e["kind"] == kind and e["name"] == name for e in entries):
        return die(f"{kind}/{name} is already disabled - "
                   f"run `reapply` if its files came back.")
    files = item_files(claude, kind, name, disabled=False)
    if not files:
        inv = inventory(claude)
        return die(f"no active {kind} named `{name}`.\nactive: "
                   + ", ".join(inv.get("active", [])))

    entry: dict = {"kind": kind, "name": name,
                   "from": f".claude/{DIRS[kind]}/{files[0].name}",
                   "reason": reason or ""}
    settings = None
    if kind == "hook":
        sj = claude / "settings.json"
        settings = load_json(sj)
        if sj.is_file() and not isinstance(settings, dict):
            # Proceeding would quarantine the files while the registration
            # stays live: a registered hook whose script is gone. Refuse.
            return die(f"cannot disable {kind}/{name}: {sj} exists but is "
                       "unreadable, so its registration cannot be removed. "
                       "Fix settings.json first.")
        regs = strip_registration(settings, name) if isinstance(settings, dict) else []
        if regs:
            entry["registration"] = regs
        else:
            settings = None

    # Work out every change, journal it, then make it: settings first, then files, then the
    # ledger - an interruption anywhere is rolled back to exactly the state before.
    qdir = claude / "disabled" / DIRS[kind]
    moves = [(f, qdir / f.name) for f in files]
    for _, dst in moves:
        refuse_occupied(root, dst)
    if settings is not None:
        plan.keep(claude / "settings.json")
    plan.keep(claude / "disabled.json")
    for src, dst in moves:
        plan.moving(src, dst)
    plan.write()
    if settings is not None:
        write_settings(claude, settings)
        plan.step()
    for src, dst in moves:
        move(plan, src, dst)
    entries.append(entry)
    write_disabled(claude, entries)
    plan.step()
    print(f"disabled {kind}/{name}"
          + (f" ({len(entry.get('registration', []))} registration(s) removed)"
             if kind == "hook" else ""))
    return 0


def do_enable(root: pathlib.Path, kind: str, name: str) -> int:
    return mutate(root, "enable", f"{kind}/{name}", lambda plan: _enable(plan, kind, name))


def _enable(plan: Plan, kind: str, name: str) -> int:
    claude = plan.root / ".claude"
    entries = read_disabled(claude)
    entry = next((e for e in entries
                  if e["kind"] == kind and e["name"] == name), None)
    files = item_files(claude, kind, name, disabled=True)
    if entry is None and not files:
        return die(f"{kind}/{name} is not disabled.")

    # The mirror of the case below, and the one that was missing: a ledger entry with NO
    # quarantined files. Enabling moved nothing, restored the settings.json registration, and
    # consumed the record - leaving every matching tool call pointed at a script that is not
    # there, with no ledger left for `reapply` to repair from. Refuse, and keep the record.
    if entry is not None and not files:
        return die(f"cannot enable {kind}/{name}: its ledger entry exists but no file is "
                   f"quarantined under .claude/disabled/{DIRS[kind]}/. Restoring the "
                   "registration would point it at a missing script. Put the file back, or "
                   "drop the entry from .claude/disabled.json by hand. The record is kept.")

    # A hook's saved registration must be restorable BEFORE anything moves:
    # dropping the record while settings.json is missing or unparseable would
    # leave the hook permanently unregistered while reporting success.
    settings = None
    if kind == "hook" and entry and entry.get("registration"):
        settings = load_json(claude / "settings.json")
        if not isinstance(settings, dict):
            return die(f"cannot enable {kind}/{name}: .claude/settings.json is "
                       "missing or unreadable, so its saved registration cannot "
                       "be restored. Fix settings.json first - the disabled.json "
                       "record has been kept.")

    adir = claude / DIRS[kind]
    moves = [(f, adir / f.name) for f in files]
    for _, dst in moves:
        refuse_occupied(plan.root, dst)
    if settings is not None:
        plan.keep(claude / "settings.json")
    if entry:
        plan.keep(claude / "disabled.json")
    for src, dst in moves:
        plan.moving(src, dst)
    plan.write()
    for src, dst in moves:
        move(plan, src, dst)
    if settings is not None:
        restore_registration(settings, entry["registration"])
        write_settings(claude, settings)
        plan.step()
    if entry:
        entries.remove(entry)
        write_disabled(claude, entries)
        plan.step()
    print(f"enabled {kind}/{name}")
    return 0


def do_reapply(root: pathlib.Path) -> int:
    """Repair verb: after a scaffold --force or a hand edit resurrected a
    disabled item, quarantine it again and re-strip its registration."""
    return mutate(root, "disable", "reapply", _reapply)


def _reapply(plan: Plan) -> int:
    claude = plan.root / ".claude"
    entries = read_disabled(claude)
    if not entries:
        print("disabled.json is empty - nothing to reapply.")
        return 0
    settings = load_json(claude / "settings.json")
    removals: list[pathlib.Path] = []   # pristine scaffold copies; the quarantined one is kept
    moves: list[tuple[pathlib.Path, pathlib.Path]] = []
    settings_changed = False
    fixed = 0
    for e in entries:
        kind, name = e["kind"], e["name"]
        if kind not in DIRS:
            print(f"  [warn] disabled.json entry with unknown kind "
                  f"`{kind}/{name}` - skipped", file=sys.stderr)
            continue
        for f in item_files(claude, kind, name, disabled=False):
            quarantined = claude / "disabled" / DIRS[kind] / f.name
            if quarantined.is_file():
                removals.append(f)
            else:
                moves.append((f, quarantined))
            fixed += 1
        if kind == "hook" and isinstance(settings, dict):
            regs = strip_registration(settings, name)
            if regs and not e.get("registration"):
                e["registration"] = regs
            if regs:
                settings_changed = True
                fixed += 1
    if not fixed:
        print(f"reapply: 0 correction(s) for {len(entries)} disabled item(s).")
        return 0
    for _, dst in moves:
        refuse_occupied(plan.root, dst)
    if settings_changed:
        plan.keep(claude / "settings.json")
    plan.keep(claude / "disabled.json")
    for f in removals:
        plan.keep(f)
    for src, dst in moves:
        plan.moving(src, dst)
    plan.write()
    for f in removals:
        f.unlink()
        plan.step()
    for src, dst in moves:
        move(plan, src, dst)
    if settings_changed:
        write_settings(claude, settings)
        plan.step()
    write_disabled(claude, entries)
    plan.step()
    print(f"reapply: {fixed} correction(s) for {len(entries)} disabled item(s).")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Toggle rules/commands/hooks.")
    ap.add_argument("verb", choices=("disable", "enable", "list", "reapply"))
    ap.add_argument("item", nargs="?", help="<kind>/<name>, e.g. rule/performance")
    ap.add_argument("--reason", default="", help="recorded in disabled.json")
    ap.add_argument("--confirm", default=None,
                    help='HARD items: the literal phrase `disable <name>`, typed by the user')
    ap.add_argument("--yes", action="store_true", help="SOFT items: confirm")
    ap.add_argument("--target", type=pathlib.Path, default=pathlib.Path("."))
    a = ap.parse_args()

    root = a.target.resolve()
    if not (root / ".claude").is_dir():
        return die(f"no .claude/ under {root}")

    try:
        if a.verb == "list":
            # Read-only, but a list taken mid-way through an interrupted change would show a
            # state that never existed: roll it back first, under the same lock.
            with Locked(root):
                if recover_locked(root):
                    print(f"rolled back an interrupted change recorded in {JOURNAL}",
                          file=sys.stderr)
            return cmd_list(root / ".claude")
        if a.verb == "reapply":
            rc = do_reapply(root)
        else:
            if not a.item:
                return die("disable/enable need an item: <kind>/<name>")
            try:
                kind, name = parse_item(a.item)
            except ValueError as e:
                return die(str(e))
            # resolve the typed name to the real on-disk case (NTFS-safe) so the
            # safety tier, the file move, and the registration strip all agree
            name = canonical_name(root / ".claude", kind, name)
            if a.verb == "disable":
                rc = check_safety(kind, name, a.confirm, a.yes)
                if rc:
                    return rc
                rc = do_disable(root, kind, name, a.reason)
            else:
                rc = do_enable(root, kind, name)
        return rc
    except (CorruptLedger, JournalError) as e:
        return die(str(e))
    except OSError as e:
        return die(f"harness-toggle: {e}")


if __name__ == "__main__":
    # Output is UTF-8 whatever the console or pipe defaults to (cp1252, cp932), so a non-ASCII
    # path never ends the run, and a CLI error is one line and exit 2, never a traceback
    # (HARNESS_DEBUG=1 shows the traceback).
    for _stream in (sys.stdout, sys.stderr):
        if hasattr(_stream, "reconfigure"):
            _stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(130)
    except Exception as exc:
        import os as _os
        if _os.environ.get("HARNESS_DEBUG"):
            raise
        if isinstance(exc, UnicodeDecodeError):
            msg = (f"a file it read is not valid UTF-8 ({exc.reason} at byte {exc.start})"
                   " - save it as UTF-8")
        else:
            msg = f"{type(exc).__name__}: {exc}"
        print(f"{pathlib.Path(__file__).name}: error: {msg}", file=sys.stderr)
        sys.exit(2)
