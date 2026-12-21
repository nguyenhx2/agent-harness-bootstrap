#!/usr/bin/env python3
"""measure_context.py - what a generated harness loads into context, per file and in total.

Two scenarios, for a fixed set of flag profiles:

  session start : CLAUDE.md, the files it @imports (one level), every .claude/rules/*.md with no
                  `paths:`, and one `- name: description` listing line per agent, command and skill
                  that is not hidden with `disable-model-invocation: true`.
  first touch   : every path-scoped rule whose `paths:` glob matches the probe file src/index.ts,
                  plus a nested CLAUDE.md on the probe's path.

Stdlib only; deterministic (no clock, no randomness, sorted output); the scaffold goes to a temp dir.
The figures feed scripts/check_numbers.py and benchmark/results/context-v1.23.0.json.

    py -3.13 scripts/measure_context.py                 # table, both profiles, current tree
    py -3.13 scripts/measure_context.py --json          # machine-readable
    py -3.13 scripts/measure_context.py --ref v1.23.0 --json > benchmark/results/context-v1.23.0.json
    py -3.13 scripts/measure_context.py --self-test     # exit 0 only if every detector fires

Exit codes: 0 ok, 1 scaffold failed, 2 bad ref or setup, 3 a detector is dead (self-test).
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import pathlib
import re
import subprocess
import sys
import tarfile
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
PROBE = "src/index.ts"
PROFILES = {
    "default": ["posix", "purpose_code", "tests", "unit", "ddd", "db", "ui", "pr_cli"],
    "lean": ["posix", "purpose_code", "solo_review", "light"],
}


def chars_per_token() -> float:
    """One number: the constant benchmark/benchmark.py uses."""
    src = (ROOT / "benchmark" / "benchmark.py").read_text(encoding="utf-8")
    m = re.search(r"^CHARS_PER_TOKEN\s*=\s*([\d.]+)", src, re.M)
    if not m:
        sys.exit("measure_context: CHARS_PER_TOKEN not found in benchmark/benchmark.py")
    return float(m.group(1))


# ---------------------------------------------------------------------------- parsing
def split_frontmatter(text: str) -> tuple[list[str], str]:
    """Real frontmatter only: between a leading `---` line and the next `---` line."""
    lines = text.replace("\r\n", "\n").split("\n")
    if not lines or lines[0].strip() != "---":
        return [], text
    for i in range(1, len(lines)):
        if lines[i].strip() == "---":
            return lines[1:i], "\n".join(lines[i + 1:])
    return [], text


def fm_scalar(fm: list[str], key: str) -> str | None:
    """Value of a top-level `key:`; handles plain, quoted and `>` / `|` block scalars."""
    for i, line in enumerate(fm):
        m = re.match(rf"{re.escape(key)}:\s*(.*)$", line)
        if not m:
            continue
        val = m.group(1).strip()
        if re.fullmatch(r"[>|][+-]?", val):
            block = []
            for nxt in fm[i + 1:]:
                if nxt.strip() and not nxt.startswith((" ", "\t")):
                    break
                block.append(nxt.strip())
            sep = " " if val.startswith(">") else "\n"
            return sep.join(b for b in block if b).strip()
        if len(val) >= 2 and val[0] == val[-1] and val[0] in "\"'":
            val = val[1:-1]
        return val
    return None


def fm_paths(fm: list[str]) -> list[str] | None:
    """The `paths:` globs, or None when the key is absent. Block list or inline list."""
    for i, line in enumerate(fm):
        m = re.match(r"paths:\s*(.*)$", line)
        if not m:
            continue
        rest = m.group(1).strip()
        items: list[str] = []
        if rest.startswith("["):
            items = re.findall(r"\"([^\"]*)\"|'([^']*)'|([^,\[\]\s]+)", rest)
            items = [a or b or c for a, b, c in items]
        elif rest:
            items = [rest]
        else:
            for nxt in fm[i + 1:]:
                s = nxt.strip()
                if s.startswith("#"):
                    continue
                if not s.startswith("- "):
                    if s:
                        break
                    continue
                items.append(s[2:].strip())
        return [x[1:-1] if len(x) >= 2 and x[0] == x[-1] and x[0] in "\"'" else x
                for x in items if x]
    return None


def glob_to_regex(glob: str) -> re.Pattern:
    """`**/` -> any directories, `**` -> anything, `*` -> not `/`, `?` -> one non-`/`, {a,b}."""
    out, i, depth = [], 0, 0
    while i < len(glob):
        if glob.startswith("**/", i):
            out.append("(?:.*/)?")
            i += 3
        elif glob.startswith("**", i):
            out.append(".*")
            i += 2
        elif glob[i] == "*":
            out.append("[^/]*")
            i += 1
        elif glob[i] == "?":
            out.append("[^/]")
            i += 1
        elif glob[i] == "{":
            out.append("(?:")
            depth += 1
            i += 1
        elif glob[i] == "}" and depth:
            out.append(")")
            depth -= 1
            i += 1
        elif glob[i] == "," and depth:
            out.append("|")
            i += 1
        else:
            out.append(re.escape(glob[i]))
            i += 1
    return re.compile("".join(out) + r"\Z")


def glob_matches(glob: str, path: str) -> bool:
    return glob_to_regex(glob).match(path) is not None


# ---------------------------------------------------------------------------- measuring
def nbytes(text: str) -> int:
    return len(text.encode("utf-8"))


def read(p: pathlib.Path) -> str:
    return p.read_text(encoding="utf-8", errors="replace")


def listing_line(path: pathlib.Path, text: str) -> str | None:
    fm, _ = split_frontmatter(text)
    if (fm_scalar(fm, "disable-model-invocation") or "").lower() == "true":
        return None
    name = fm_scalar(fm, "name") or (path.parent.name if path.name == "SKILL.md" else path.stem)
    return f"- {name}: {fm_scalar(fm, 'description') or ''}\n"


def measure_tree(root: pathlib.Path) -> dict:
    """{"session_start": {"files": [[rel, bytes]], "bytes": N}, "first_touch": {...}}."""
    start: list[list] = []
    touch: list[list] = []
    claude = root / "CLAUDE.md"
    if claude.is_file():
        text = read(claude)
        start.append(["CLAUDE.md", nbytes(text)])
        for line in text.replace("\r\n", "\n").split("\n"):
            m = re.fullmatch(r"@(\S+)", line.strip())
            if m and (root / m.group(1)).is_file():
                start.append([pathlib.PurePosixPath(m.group(1)).as_posix(),
                              nbytes(read(root / m.group(1)))])
    rules = root / ".claude" / "rules"
    for p in sorted(rules.glob("*.md")) if rules.is_dir() else []:
        text = read(p)
        fm, _ = split_frontmatter(text)
        globs = fm_paths(fm)
        rel = p.relative_to(root).as_posix()
        if globs is None:
            start.append([rel, nbytes(text)])
        elif any(glob_matches(g, PROBE) for g in globs):
            touch.append([rel, nbytes(text)])
    listings = {"agents": [], "commands": [], "skills": []}
    for kind, pattern in (("agents", ".claude/agents/*.md"), ("commands", ".claude/commands/*.md"),
                          ("skills", ".claude/skills/*/SKILL.md")):
        for p in sorted(root.glob(pattern)):
            line = listing_line(p, read(p))
            if line is not None:
                listings[kind].append(nbytes(line))
    for kind in ("agents", "commands", "skills"):
        if listings[kind]:
            start.append([f".claude/{kind} (listing)", sum(listings[kind])])
    parent = root
    for part in pathlib.PurePosixPath(PROBE).parent.parts:
        parent = parent / part
        nested = parent / "CLAUDE.md"
        if nested.is_file():
            touch.append([nested.relative_to(root).as_posix(), nbytes(read(nested))])
    return {"session_start": {"files": start, "bytes": sum(b for _, b in start)},
            "first_touch": {"files": touch, "bytes": sum(b for _, b in touch)}}


def with_tokens(m: dict, cpt: float) -> dict:
    for scenario in m.values():
        scenario["tokens"] = round(scenario["bytes"] / cpt)
    return m


# ---------------------------------------------------------------------------- scaffolding
def load_module(path: pathlib.Path, name: str):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod  # dataclasses need the module registered
    spec.loader.exec_module(mod)
    return mod


def source_tree(ref: str | None, tmp: pathlib.Path) -> pathlib.Path:
    """The repo root to scaffold from: this checkout, or `git archive <ref>` of the needed parts."""
    if ref is None:
        return ROOT
    dest = tmp / "ref"
    dest.mkdir()
    arc = tmp / "ref.tar"
    r = subprocess.run(["git", "-C", str(ROOT), "archive", "--format=tar", "-o", str(arc), ref,
                        "harness-bootstrap/assets", "harness-bootstrap/scripts",
                        "eval/guardrail_eval.py"], capture_output=True, text=True)
    if r.returncode != 0:
        print(f"measure_context: cannot archive ref {ref!r}: {r.stderr.strip()[:200]}",
              file=sys.stderr)
        sys.exit(2)
    with tarfile.open(arc) as tf:
        tf.extractall(dest, filter="data")
    arc.unlink()
    return dest


def scaffold_profile(tree: pathlib.Path, vars_: dict, flags: list[str],
                     target: pathlib.Path) -> None:
    v = json.loads(json.dumps(vars_))
    v["flags"] = flags
    v["vars"].setdefault("REPO_DIR_LIST", "repos/app")
    v["vars"].setdefault("WORKSPACE_ROOT", ".")
    v["vars"]["HOOK_RUNNER"] = "bash"
    v["vars"]["HOOK_EXT"] = "sh"
    # The interpreter the posix profiles render on any machine, pinned so the scaffolder never
    # probes: a published figure must not depend on what is installed where it was measured.
    v["vars"]["PY"] = "python3"
    vf = target.parent / f"{target.name}.vars.json"
    vf.write_text(json.dumps(v), encoding="utf-8")
    r = subprocess.run([sys.executable, str(tree / "harness-bootstrap" / "scripts" / "scaffold.py"),
                        "--target", str(target), "--vars", str(vf)],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    if r.returncode != 0:
        # A failed scaffold must never publish small numbers.
        print(f"measure_context: scaffold failed ({r.returncode}): "
              f"{(r.stdout + r.stderr).strip()[:300]}", file=sys.stderr)
        sys.exit(1)


def measure(ref: str | None) -> dict:
    cpt = chars_per_token()
    with tempfile.TemporaryDirectory(prefix="measure-context-") as td:
        tmp = pathlib.Path(td)
        tree = source_tree(ref, tmp)
        ev = load_module(tree / "eval" / "guardrail_eval.py", "measure_context_eval")
        vars_ = json.loads(json.dumps(ev.VARS))
        globs = vars_["vars"]["SOURCE_GLOBS"]
        if not any(glob_matches(g.strip().strip("\"'"), PROBE) for g in globs.split(",")):
            print(f"measure_context: probe {PROBE} does not match SOURCE_GLOBS {globs}; "
                  "measuring would silently count nothing", file=sys.stderr)
            sys.exit(2)
        profiles = {}
        for name, flags in PROFILES.items():
            target = tmp / name
            scaffold_profile(tree, vars_, flags, target)
            profiles[name] = with_tokens(measure_tree(target), cpt)
    return {"chars_per_token": cpt, "probe": PROBE, "profiles": profiles}


# ---------------------------------------------------------------------------- self-test
def self_test() -> list[str]:
    """Build a tiny fake harness and prove every detector fires. Returns the dead detectors."""
    dead: list[str] = []
    big = "x" * 10_000

    def mk(td: pathlib.Path, files: dict[str, str]) -> dict:
        for rel, text in files.items():
            p = td / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text, encoding="utf-8", newline="\n")
        return measure_tree(td)

    base_files = {"CLAUDE.md": "# c\n", ".claude/rules/base.md": "# base\n"}
    with tempfile.TemporaryDirectory(prefix="mc-selftest-") as td:
        base = mk(pathlib.Path(td), base_files)
    b_start, b_touch = base["session_start"]["bytes"], base["first_touch"]["bytes"]

    with tempfile.TemporaryDirectory(prefix="mc-selftest-") as td:
        m = mk(pathlib.Path(td), {**base_files, ".claude/rules/big.md": big})
    if m["session_start"]["bytes"] - b_start < 10_000:
        dead.append("(a) an unconditional rule does not raise session start")

    with tempfile.TemporaryDirectory(prefix="mc-selftest-") as td:
        m = mk(pathlib.Path(td), {**base_files,
                                  ".claude/rules/big.md": f"---\npaths: [\"src/**/*.ts\"]\n---\n{big}"})
    if m["session_start"]["bytes"] != b_start or m["first_touch"]["bytes"] - b_touch < 10_000:
        dead.append("(b) a path-scoped rule matching the probe is not counted at first touch only")

    with tempfile.TemporaryDirectory(prefix="mc-selftest-") as td:
        m = mk(pathlib.Path(td), {**base_files,
                                  ".claude/rules/big.md": f"---\npaths:\n  - \"docs/**\"\n---\n{big}"})
    if m["session_start"]["bytes"] != b_start or m["first_touch"]["bytes"] != b_touch:
        dead.append("(c) a rule scoped to docs/** changes a scenario")

    with tempfile.TemporaryDirectory(prefix="mc-selftest-") as td:
        m = mk(pathlib.Path(td), {**base_files, "CLAUDE.md": "# c\n@AGENTS.md\n",
                                  "AGENTS.md": big})
    if m["session_start"]["bytes"] - b_start < 10_000:
        dead.append("(d) an @import in CLAUDE.md is not expanded")

    with tempfile.TemporaryDirectory(prefix="mc-selftest-") as td:
        m = mk(pathlib.Path(td), {**base_files,
                                  ".claude/commands/hidden.md":
                                      "---\nname: hidden\ndescription: nobody sees this\n"
                                      "disable-model-invocation: true\n---\nbody\n"})
    if m["session_start"]["bytes"] != b_start:
        dead.append("(e) a command with disable-model-invocation: true is counted")

    with tempfile.TemporaryDirectory(prefix="mc-selftest-") as td:
        m = mk(pathlib.Path(td), {**base_files,
                                  ".claude/agents/a.md":
                                      "---\nname: a\ndescription: >\n  first part\n  second part\n"
                                      "model: sonnet\n---\nbody\n"})
    want = nbytes("- a: first part second part\n")
    if m["session_start"]["bytes"] - b_start != want:
        dead.append("(f) a folded `description: >` block is not read in full")

    cases = [("src/**/*.ts", "src/index.ts", True), ("src/**/*.ts", "src/a/b.ts", True),
             ("src/**/*.ts", "srcx/index.ts", False), ("src/**/*.ts", "src/index.tsx", False),
             ("src/*.ts", "src/a/b.ts", False), ("src/**/*.{ts,tsx}", "src/index.tsx", True)]
    for g, p, want_match in cases:
        if glob_matches(g, p) != want_match:
            dead.append(f"(g) glob {g!r} against {p!r} should be {want_match}")
    return dead


# ---------------------------------------------------------------------------- output
def print_table(result: dict) -> None:
    for name, prof in result["profiles"].items():
        print(f"\n== profile: {name}  ({', '.join(PROFILES[name])})")
        for scenario, label in (("session_start", "session start"), ("first_touch", "first source touch")):
            s = prof[scenario]
            print(f"  {label}")
            for rel, b in s["files"]:
                print(f"    {rel:<44}{b:>8,} B {round(b / result['chars_per_token']):>7,} tok")
            print(f"    {'total':<44}{s['bytes']:>8,} B {s['tokens']:>7,} tok")
    print(f"\ntokens are an estimate ({result['chars_per_token']} chars/token); bytes are exact")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--ref", help="measure a git ref (tag or commit) instead of this checkout")
    ap.add_argument("--self-test", action="store_true", help="run only the self-test")
    args = ap.parse_args()
    dead = self_test()
    if dead:
        for d in dead:
            print(f"DEAD DETECTOR: {d}", file=sys.stderr)
        return 3
    if args.self_test:
        print("measure_context self-test ok: every detector fires")
        return 0
    result = measure(args.ref)
    if args.json:
        print(json.dumps(result, indent=2, sort_keys=True))
    else:
        print_table(result)
    return 0


if __name__ == "__main__":
    sys.exit(main())
