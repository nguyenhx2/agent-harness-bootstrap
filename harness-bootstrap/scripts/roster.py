"""Roster moves and harnesses from before 2.0, for scaffold.py.

Two questions the scaffolder has to answer before it may touch a harness that is already there:

  Which seats was it built with?  Its own record says so (.claude/harness.json). A harness from
      before 2.0 has none, and its vars.json cannot say either, because the seats were not
      optional then: `previous_roster` reads them off the folder, for that case only.
  Which files did its team edit?  Again the record. Without one, `baseline_digests` renders what
      the last 1.x release would have written from the same vars.json; a file equal to that is not
      an edit. Any other difference counts as one. `other_values` then says which of those
      differ only in a value, so nobody is told to delete a seat they never touched.

And two things a roster change needs: `roster_table` / `routing_table` keep the two seat tables of
vars.json true to the seats installed, and `findings_after` tries the plan on a copy, so a move
that would leave broken links is refused before anything is written.

Stdlib only.
"""
from __future__ import annotations

import gzip
import importlib.util
import json
import re
import shutil
import sys
import tempfile
from pathlib import Path

from scaffold_engine import EXEC_BITS, VAR_RE, Planned, digest, record_key, resolve_blocks, substitute

# The flags that decide which seats a harness has. Taking one out of vars.json changes nothing on
# its own: seats leave with `--prune`, a step somebody asks for.
ROSTER_FLAGS = {"team_pack", "split_review", "merge_gate"}
# The seats that ship only with `team_pack` (each still needs its own flags: qa-test `tests`,
# data-modeler `db`, merge-manager `merge_gate`). Before 2.0 they were installed by default.
PACK_SEATS = ("orchestrator", "spec-guardian", "debugger", "devops", "ba-analyst", "qa-test",
              "data-modeler", "merge-manager")
SPLIT_SEATS = ("code-reviewer", "security-reviewer")
REVIEW_SEATS = ("reviewer", *SPLIT_SEATS)
# Installed only by a code harness without the pack: it is not from before 2.0, whatever seats the
# team wrote for itself.
LEAN_MARKER = ".claude/commands/spec-lock.md"
# Installed by every harness, whatever its flags: without one, a seat file is the team's own.
HARNESS_MARKERS = (".claude/rules/agent-guardrails.md", ".claude/hooks/guard-agent-spawn.sh",
                   ".claude/hooks/guard-agent-spawn.ps1")


def seat_files(target: Path, parked: bool = True) -> set[str]:
    """-> every seat the harness has, active or (with `parked`) parked by harness-toggle."""
    return {p.stem for d in ("agents", "disabled/agents")[:2 if parked else 1]
            for p in (target / ".claude" / d).glob("*.md")}


def previous_roster(target: Path, recorded: set[str] | None) -> set[str] | None:
    """-> the roster flags the harness in `target` was built with; None when there is no harness."""
    if recorded is not None:
        return recorded & ROSTER_FLAGS
    if not any((target / m).is_file() for m in HARNESS_MARKERS):
        return None
    seats = seat_files(target)
    out = set()
    if seats & set(PACK_SEATS) and not (target / LEAN_MARKER).is_file():
        out |= {"team_pack", "merge_gate"} if "merge-manager" in seats else {"team_pack"}
    if seats & set(SPLIT_SEATS) and "reviewer" not in seats:
        out.add("split_review")
    return out


# ------------------------------------------------------------------ the seat tables of vars.json
def _names(text: str, seats: set[str]) -> set[str]:
    """The seats of `seats` that `text` names: in backticks, or bare when the name is hyphenated
    (`debugger` and `reviewer` are also ordinary words)."""
    return ({s for s in seats if f"`{s}`" in text}
            | {s for s in seats if "-" in s and re.search(rf"(?<![\w-]){s}(?![\w-])", text)})


def roster_table(table: str, absent: set[str], gate: tuple[str, ...]) -> tuple[str, list[str]]:
    """AGENT_ROSTER_TABLE without the rows of seats that are not installed. The row of a review
    seat that went becomes the row of the review gate that is there. -> (table, rows that still
    name an absent seat)."""
    def first(line: str) -> str:
        m = re.match(r"\s*\|\s*`?([\w-]+)`?", line)
        return m.group(1) if m else ""
    lines = table.split("\n")
    todo = [s for s in gate if s not in {first(ln) for ln in lines}]
    out: list[str] = []
    for line in lines:
        seat = first(line)
        if seat not in absent:
            out.append(line)
        elif seat in REVIEW_SEATS and todo:
            out += [line.replace(seat, s, 1) for s in todo]
            todo = []
    return "\n".join(out), [ln.strip() for ln in out if _names(ln, absent)]


def routing_table(table: str, absent: set[str], gate: tuple[str, ...]) -> tuple[str, list[str]]:
    """ROUTING_TABLE with absent seats taken out of the cells that hold nothing but owners: a
    review seat becomes the installed gate, a cell left empty says who does the work now. A row
    that names an absent seat in any other way is returned as it is, for a person to change."""
    def cell(text: str) -> str:
        parts = [t for t in re.split(r"\s*(?:,|/|\+|&|\band\b|\bthen\b)\s*", text.strip()) if t]
        names = [t.strip("`") for t in parts]
        if not set(names) & absent or not all(
                t.startswith("`") or n in absent or n == "main session"
                for t, n in zip(parts, names)):
            return text
        keep: list[str] = []
        for n in names:
            keep += [s for s in (gate if n in absent and n in REVIEW_SEATS
                                 else () if n in absent else (n,)) if s not in keep]
        pad = lambda s: f" {s} "  # noqa: E731
        return pad(", ".join(n if n == "main session" else f"`{n}`" for n in keep)
                   or "main session")
    out = []
    for line in table.split("\n"):
        if line.lstrip().startswith("|"):
            line = "|".join(cell(c) if c.strip() else c for c in line.split("|"))
        out.append(line)
    return "\n".join(out), [ln.strip() for ln in out if _names(ln, absent)]


# ------------------------------------------------------------- what the last 1.x release wrote
def _baselines(assets: Path, given: set[str], target: Path, wanted, variables: dict):
    """-> (the entries of every frozen release for these flags as (entry, text with its blocks
    resolved or None, sha256 or None), the variables once per interpreter the harness may name)."""
    flags = set(given) - {"team_pack", "split_review"}   # as that release derived them
    if "mixed_os" in flags:
        flags |= {"windows", "posix"}
    if not any(f.startswith("purpose_") for f in flags):
        flags.add("purpose_code")
    if flags & {"purpose_research", "purpose_strategy", "purpose_docs"}:
        flags.add("checker")
    try:      # the interpreter is detected per machine: take what this harness names (with
              # mixed_os its settings allow all three, so any of them may be the one in the text)
        found = re.findall(r"Bash\((python[\d.]*|py -3[\d.]*) \.claude/scripts/:\*\)",
                           (target / ".claude/settings.json").read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError):
        found = []
    entries = []
    for f in sorted((assets / "baseline").glob("*.json.gz")):
        doc = json.loads(gzip.decompress(f.read_bytes()))
        for e in doc["files"]:
            if wanted(e, flags):
                text = doc["text"].get(e["src"])
                entries.append((e, None if text is None else resolve_blocks(text, flags),
                                doc["sha256"].get(e["src"])))
    return entries, [dict(variables, PY=py) for py in sorted(set(found) or {variables["PY"]})]


def baseline_digests(assets: Path, given: set[str], variables: dict, target: Path, wanted,
                     finish) -> dict[str, set[str]]:
    """-> path -> the digests of what each release in assets/baseline/ would have written for this
    vars.json (scripts/freeze_baseline.py makes those files). `wanted` and `finish` are the
    scaffolder's own manifest test and settings.json post-processing: neither changed since."""
    entries, renders = _baselines(assets, given, target, wanted, variables)
    out: dict[str, set[str]] = {}
    for e, body, sha in entries:
        rel, _ = substitute(e["dest"], variables, e["src"])
        shas = out.setdefault(record_key(rel), set())
        if body is None:
            shas.add(sha)
            continue
        for values in renders:
            text, _ = substitute(body, values, e["src"])
            shas.add(digest(finish(rel, text).encode("utf-8")))
    return out


def _seen_values(body: str, values: dict, have: str) -> dict[str, set[str]]:
    """-> variable -> the values `have` shows for it, where they are not the ones in `values`."""
    out: dict[str, set[str]] = {}
    lines, on_disk = body.split("\n"), have.split("\n")
    present = set(on_disk)
    rendered = [substitute(ln, values, "")[0] for ln in lines]
    for i, (line, now) in enumerate(zip(lines, rendered)):
        names = set(VAR_RE.findall(line))
        if not names or now in present:
            continue
        for name in names:
            # Every other variable as it is now, this one the same text wherever it occurs.
            parts = [re.escape(substitute(p, values, "")[0])
                     for p in line.split("{{" + name + "}}")]
            if "\n" not in now and any(re.search(r"\w", p) for p in parts):
                pat = re.compile(parts[0] + "(?P<v>.+?)" + "(?P=v)".join(parts[1:]))
                hits = {m["v"] for m in map(pat.fullmatch, on_disk) if m}
            elif len(parts) == 2 and 0 < i < len(lines) - 1:     # a table: what is between
                m = re.search(r"(?:^|\n)" + re.escape(rendered[i - 1].split("\n")[-1] + "\n")
                              + parts[0] + "(?P<v>.+?)" + parts[1]
                              + re.escape("\n" + rendered[i + 1].split("\n")[0]), have, re.S)
                hits = {m["v"]} if m else set()
            else:
                hits = set()
            if len(hits) == 1:
                out.setdefault(name, set()).update(hits)
    return out


def other_values(assets: Path, given: set[str], variables: dict, target: Path, wanted, finish,
                 files: dict[str, bytes]) -> tuple[dict[str, str], set[str]]:
    """Which of `files` are exactly what an earlier release wrote, only from other values than
    vars.json holds now? -> (those values, those files).

    This explains a CONFLICT and never lifts one. The text cannot say whether the value changed in
    vars.json or somebody changed it in the files, and the second is an edit."""
    entries, renders = _baselines(assets, given, target, wanted, variables)
    bodies: dict[str, list[str]] = {}
    for e, body, _ in entries:
        if body is not None:
            bodies.setdefault(substitute(e["dest"], variables, e["src"])[0], []).append(body)
    texts = {rel: data.decode("utf-8", "replace").replace("\r\n", "\n")
             for rel, data in files.items() if rel in bodies}

    def matched(values: dict) -> set[str]:
        return {rel for rel in texts for body in bodies[rel]
                if finish(rel, substitute(body, values, rel)[0]) == texts[rel]}

    best: tuple[dict[str, str], set[str]] = ({}, set())
    for base in renders:
        votes: dict[str, dict[str, int]] = {}
        for rel, text in texts.items():
            for body in bodies[rel]:
                for name, seen in _seen_values(body, base, text).items():
                    for v in seen:
                        votes.setdefault(name, {}).setdefault(v, 0)
                        votes[name][v] += 1
        was = {n: max(sorted(c), key=c.__getitem__) for n, c in votes.items()}
        got = matched({**base, **was})
        for name in sorted(was):              # keep only the values the match needs
            fewer = {k: v for k, v in was.items() if k != name}
            again = matched({**base, **fewer})
            if len(again) >= len(got):
                was, got = fewer, again
        if base["PY"] != variables["PY"] and got:
            was = {"PY": base["PY"], **was}
        if len(got) > len(best[1]):
            best = was, got
    return best


# ------------------------------------------------------------------------ try it before writing
def load_checker(assets: Path):
    """The harness-check.py this skill ships, as a module."""
    spec = importlib.util.spec_from_file_location(
        "_harness_check", assets / "scripts" / "harness-check.py")
    if spec is None or spec.loader is None:
        raise OSError(f"harness-check.py not found under {assets}")
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    return mod


def findings_after(plan: list[Planned], target: Path, assets: Path) -> list:
    """-> what harness-check would report once `plan` is applied, found on a copy of the harness.

    All of it, because a roster move has to end clean - except that a seat missing from the routing
    table counts only when the plan caused it: at scaffold time that table is still being written."""
    hc = load_checker(assets)

    def run(root: Path) -> dict:
        return {(f.check, f.file, f.message): f for f in hc.run(root, "full")}

    now = run(target)
    with tempfile.TemporaryDirectory(prefix="harness-try-") as tmp:
        copy = Path(tmp) / "repo"
        copy.mkdir()
        for d in (".claude", "docs"):
            if (target / d).is_dir():
                shutil.copytree(target / d, copy / d, ignore_dangling_symlinks=True,
                                ignore=shutil.ignore_patterns("worktrees", "__pycache__", "*.lock"))
        for f in ("AGENTS.md", "CLAUDE.md"):
            if (target / f).is_file():
                shutil.copyfile(target / f, copy / f)
        # The copy holds no source tree, so a link into it looks broken there and is not.
        artefact = run(copy).keys() - now.keys()
        for p in plan:
            dest = copy / p.dest.relative_to(target)
            if p.payload is None:
                dest.unlink(missing_ok=True)
                drop_empty_dirs(dest, copy)
            else:
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(p.payload)
                if p.executable:
                    dest.chmod(dest.stat().st_mode | EXEC_BITS)
        after = run(copy)
    soft = hc.STAGE_SKIPS["scaffold"] | hc.WARN_CHECKS
    return [f for k, f in after.items() if k not in artefact and f.check not in hc.WARN_CHECKS
            and (k not in now or f.check not in soft)]


def drop_empty_dirs(removed: Path, target: Path) -> None:
    """Remove the folders a deleted file leaves empty, down to .claude/<kind>/, which stays."""
    for d in removed.parents:
        if d == target or len(d.relative_to(target).parts) <= 2:
            return
        try:
            d.rmdir()
        except OSError:
            return
