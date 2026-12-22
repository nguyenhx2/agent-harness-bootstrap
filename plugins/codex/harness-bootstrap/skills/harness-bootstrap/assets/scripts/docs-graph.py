#!/usr/bin/env python3
"""Check the DOCS traceability graph: which documents define which IDs, and who references whom.

The documentation twin of code-graph.py: the code map answers "may this module import that one",
this answers "which spec section, requirement, ADR and task talk about the same thing, and which
IDs nothing else ever mentions". Stdlib only.

Output:
  .claude/state/docs-graph.json    machine-readable: docs, ids (defined_in, mentioned_in), edges,
                                   orphan_ids. Query it (or grep) for "who references FR-12".
  stdout                           the counts and the orphan-ID list - the only part a reader acts on.

It writes no Markdown and no picture. A mermaid rendering of every reference edge grows with the
square of a real spec tree and costs an agent tens of thousands of tokens to read, while the orphan
list is the part anyone acts on - so that is what is printed.

An edge A -> B means document A mentions an ID that document B defines (defines = B holds the
ID's heading or table row, or failing that the most occurrences). An ID mentioned once and
referenced nowhere is an orphan: unstarted work, or a dead reference.

On request only, and only for a repo that runs a spec workflow: a build writes nothing, says why,
and exits 0 unless docs/ holds at least one requirement ID (FR-, NFR-, BR-, ADR-, TASK-, ...). A repo
with no IDs has nothing to trace; `--force` writes the file anyway. An absent docs-graph.json is
fine for every reader: spec-retract names the missing file instead of failing, the viewer shows the
map as missing and offers this command, and nothing gates on the file existing.

Usage:
  python .claude/scripts/docs-graph.py             # build the JSON, print orphans
  python .claude/scripts/docs-graph.py --check     # same, exit 1 if any orphan exists
  python .claude/scripts/docs-graph.py --force     # write the JSON even with no IDs in docs/
  python .claude/scripts/docs-graph.py --self-test # prove the gate and the check can fire
"""
from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys
from collections import defaultdict

DOC_DIRS = ("docs",)
SKIP_PARTS = {"node_modules", ".git"}
# Skip the generated maps (docs-graph.md is no longer written, but older installs carry one),
# not the whole directory that holds them. Excluding
# docs/context/ also excluded business-rules.md, which is where every BR-NN is defined, so the
# graph attributed each BR to whichever other doc happened to mention it and the real definer
# never appeared at all.
SKIP_FILES = {"code-graph.md", "docs-graph.md"}
# The ID shape, left to right:
#   PREFIX            the alternation below; NFR carries its own optional CATEGORY segment
#                     inside its alternative (NFR-SEC-01), which is why NFR is written first
#   (?:-MODULE)?      one optional module segment, 2-4 chars [A-Z0-9] with a letter first, open
#                     to EVERY prefix: FR-BLG-01, UC-PAY-03, NFR-BLG-SEC-01 (module, then
#                     category - that order, per writing-rules.md)
#   -\d{1,5}          the number, which is what anchors the whole match: it is why a plain
#                     capitalised phrase like FR-THE-BEST matches nothing, and why the module
#                     segment cannot swallow the number (a segment must start with a letter)
# A repo that never adopted modules is unaffected - the flat form FR-01 stays valid forever.
# Keep in sync with spec-builder/reference/writing-rules.md's ID table; scripts/check_id_table.py
# gates the two against each other, module segment included.
_ID_CORE = r"(?:NFR(?:-[A-Z][A-Z0-9]{1,3})?|FR|BR|US|UC|OI|AS|ADR|TASK|DP|CO|INT|SCR|BF|SH|DS|DT|R)(?:-[A-Z][A-Z0-9]{1,3})?-\d{1,5}"
ID_RE = re.compile(r"\b" + _ID_CORE + r"\b")
DEFINING_HINT = re.compile(r"^\s*(?:#{1,6}\s.*|\|\s*)?\b(?P<id>" + _ID_CORE + r")\b")


def doc_files(root: pathlib.Path) -> list[pathlib.Path]:
    out = []
    for d in DOC_DIRS:
        base = root / d
        if not base.exists():
            continue
        for p in sorted(base.rglob("*.md")):
            if set(p.relative_to(root).parts) & SKIP_PARTS:
                continue
            if p.name in SKIP_FILES:
                continue
            out.append(p)
    return out


def build(root: pathlib.Path) -> dict:
    files = doc_files(root)
    mentions: dict[str, dict[str, int]] = defaultdict(dict)   # id -> {doc: count}
    definers: dict[str, str] = {}                              # id -> doc that defines it
    define_score: dict[str, dict[str, int]] = defaultdict(dict)

    for f in files:
        rel = f.relative_to(root).as_posix()
        try:
            text = f.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for m in ID_RE.finditer(text):
            full = m.group(0)
            mentions[full][rel] = mentions[full].get(rel, 0) + 1
        for line in text.splitlines():
            dm = DEFINING_HINT.match(line)
            if dm and (line.lstrip().startswith("#") or line.lstrip().startswith("|")):
                full = dm.group("id")
                define_score[full][rel] = define_score[full].get(rel, 0) + 2

    for full, docs in mentions.items():
        scored = {d: docs[d] + define_score.get(full, {}).get(d, 0) for d in docs}
        definers[full] = max(scored, key=lambda d: (scored[d], -len(d)))

    edges: dict[tuple[str, str], int] = defaultdict(int)
    for full, docs in mentions.items():
        home = definers[full]
        for d in docs:
            if d != home:
                edges[(d, home)] += 1

    orphans = sorted(full for full, docs in mentions.items()
                     if len(docs) == 1 and sum(docs.values()) <= 1)

    return {
        "docs": sorted({d for docs in mentions.values() for d in docs} | {f.relative_to(root).as_posix() for f in files}),
        # No generated_at here. These outputs are tracked in git and are prompt-cache
        # prefix content: one volatile byte cold-misses the cache on every later run and
        # turns every docs edit into a timestamp-only diff.
        "ids": {full: {"defined_in": definers[full], "mentioned_in": sorted(docs)}
                for full, docs in sorted(mentions.items())},
        "edges": [{"from": a, "to": b, "refs": n} for (a, b), n in sorted(edges.items())],
        "orphan_ids": orphans,
    }


def write_outputs(root: pathlib.Path, graph: dict) -> None:
    state = root / ".claude" / "state"
    state.mkdir(parents=True, exist_ok=True)
    (state / "docs-graph.json").write_text(json.dumps(graph, indent=2) + "\n", encoding="utf-8")


def worth_building(graph: dict) -> tuple[bool, str]:
    """A spec workflow leaves requirement IDs in docs/; without one there is nothing to trace."""
    if graph["ids"]:
        return True, f"{len(graph['ids'])} requirement ID(s) in {len(graph['docs'])} doc(s)"
    if not graph["docs"]:
        return False, "no docs/ tree with Markdown files"
    return False, f"{len(graph['docs'])} doc(s) but no requirement ID (FR-, BR-, ADR-, TASK-, ...)"


def run(root: pathlib.Path, check: bool, force: bool) -> tuple[int, list[str]]:
    if not root.is_dir():
        raise NotADirectoryError(f"--target {root} is not a directory")
    graph = build(root)
    ok, why = worth_building(graph)
    if not (ok or force):
        return 0, [f"docs-graph: no spec workflow to trace here ({why}); nothing written. "
                   "It runs when docs/ defines requirement IDs, or with --force."]
    write_outputs(root, graph)
    lines = [f"docs-graph: {len(graph['docs'])} docs, {len(graph['ids'])} IDs, "
             f"{len(graph['edges'])} edges, {len(graph['orphan_ids'])} orphan(s) "
             f"-> .claude/state/docs-graph.json"]
    lines += [f"  orphan {i}  (only in {graph['ids'][i]['defined_in']})" for i in graph["orphan_ids"]]
    return (1 if check and graph["orphan_ids"] else 0), lines


def self_test() -> list[str]:
    """Build fixture repos and prove the gate and the orphan check can each fire."""
    import tempfile
    dead: list[str] = []

    def case(files: dict[str, str], check: bool = False, force: bool = False):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            for rel, text in files.items():
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_text(text, encoding="utf-8")
            rc, lines = run(root, check, force)
            out = root / ".claude" / "state" / "docs-graph.json"
            return rc, "\n".join(lines), out.is_file() and json.loads(out.read_text(encoding="utf-8"))

    spec = {"docs/spec.md": "## FR-01 Login\nDone by TASK-01.\n", "docs/tasks.md": "TASK-01 does FR-01\n"}
    rc, _, g = case(spec)
    if rc != 0 or not g or "FR-01" not in g["ids"] or not g["edges"]:
        dead.append("a repo with spec IDs and a cross-reference was not traced")
    rc, msg, g = case({"README.md": "x\n"})
    if g or rc != 0 or "nothing written" not in msg or "no docs/ tree" not in msg:
        dead.append("a repo with no docs/ was built, or its refusal failed or stayed silent")
    rc, msg, g = case({"docs/notes.md": "# Notes\nFile counts are not a threshold, ids are. ABC-12\n"})
    if g or rc != 0:
        dead.append("docs/ without a requirement ID was built (no workflow to trace)")
    if not case({"docs/notes.md": "# Notes\n"}, force=True)[2]:
        dead.append("--force did not write below the threshold")
    rc, msg, g = case({"docs/spec.md": "## FR-02 Lonely\n"}, check=True)
    if rc != 1 or "FR-02" not in msg:
        dead.append("--check passed an orphan ID")
    rc, _, g = case(spec, check=True)
    if rc != 0:
        dead.append("--check failed a fully referenced ID")
    rc, _, g = case({"docs/a.md": "FR-1 and FR-1 again\n"}, check=True)
    if rc != 0:
        dead.append("an ID mentioned twice in one doc was called an orphan")
    with tempfile.TemporaryDirectory() as tmp:
        f = pathlib.Path(tmp) / "settings.json"
        f.write_text("{}", encoding="utf-8")
        try:
            run(f, False, False)
            dead.append("--target a file exited 0 instead of failing")
        except NotADirectoryError:
            pass
    return dead


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--target", type=pathlib.Path, default=pathlib.Path("."))
    ap.add_argument("--check", action="store_true", help="exit 1 if orphan IDs exist")
    ap.add_argument("--force", action="store_true",
                    help="write the JSON even when docs/ holds no requirement ID")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        dead = self_test()
        for d in dead:
            print(f"docs-graph self-test: DEAD - {d}")
        print("docs-graph self-test: " + ("FAILED" if dead else "ok"))
        return 1 if dead else 0
    rc, lines = run(args.target.resolve(), args.check, args.force)
    print("\n".join(lines))
    return rc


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
