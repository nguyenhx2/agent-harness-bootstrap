#!/usr/bin/env python3
"""Run this repository's pipeline gates, and prove that each one can still fail.

Every gate lives in one file, `.claude/gates.json`: the command, the directory it runs in, the
paths it covers, and a known-bad fixture. The local runner (this script), the GitHub Actions
workflow and the GitLab pipeline all run the gates through this script, so a command is written
once and the three never disagree.

A gate that matches nothing looks exactly like a clean codebase: it prints ok and exits 0. So a
gate is not trusted until it has been seen to fail. `prove` runs each gate twice:

  1. on the tree as it is - it must pass;
  2. with its fixture planted (a lint error, a type error, a failing test, a fake key) - it must
     fail, and its output must name the planted defect.

  PROVEN  passed clean, failed on the plant          the gate works
  DEAD    passed clean, passed on the plant too      it cannot fail: fix the command or its scope
  RED     failed on the clean tree                    nothing to compare: fix the tree or the gate
  SKIP    its tool or project file is not here        install it; CI (`--require`) counts this

Planted files are named `gates_prove*` / `gates-prove*` / `gatesprove/`, are never written over an
existing file, and are removed afterwards; Python tool caches go to a temporary folder (a compiler's
own output, such as cargo's target/, stays where the project keeps it). Each plant is recorded in .claude/state/gates-prove.json
before it is written, so a run killed half-way is cleaned up by the next run.

Usage:
    gates.py list
    gates.py run   [--stack S ...] [--only ID,ID] [--changed REF] [--require]
    gates.py prove [--stack S ...] [--only ID,ID] [--require] [--fail-on dead|any] [--verbose]
    gates.py check                     # gates.json is well formed and every stack has a CI job
    gates.py --self-test

`--target DIR` names the repository root (default: the repo this script is installed in).
Exit 0 clean, 1 a gate failed (or is DEAD, RED, or SKIP under --require), 2 usage or config error.

Stdlib only; every tool is a subprocess.
"""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

CONFIG_REL = ".claude/gates.json"
JOURNAL_REL = ".claude/state/gates-prove.json"
# The CI renderings this script knows how to read, and how each one names the stack a job runs.
CI_FILES = {
    ".github/workflows/gates.yml": r"--stack\s+\"?{stack}\"?(?![\w-])",
    ".gitlab-ci.yml": r"GATES_STACK:\s*\"?{stack}\"?(?![\w-])",
}
ID_RE = re.compile(r"^[a-z0-9][a-z0-9-]*$")
PLANT_NAME = re.compile(r"gates[_-]?prove", re.I)
DEFAULT_TIMEOUT = 900
TAIL = 15


class ConfigError(Exception):
    pass


@dataclass
class Gate:
    id: str
    stack: str
    kind: str
    cmd: list[str]
    cwd: str = "."
    paths: list[str] = field(default_factory=lambda: ["**"])
    needs: list[str] = field(default_factory=list)
    fail_on_output: bool = False
    timeout: int = DEFAULT_TIMEOUT
    plant: list[dict] = field(default_factory=list)
    expect: str = ""


@dataclass
class Outcome:
    gate: str
    status: str
    detail: str
    output: str = ""


# ----------------------------------------------------------------------------- config
def load(root: Path) -> list[Gate]:
    path = root / CONFIG_REL
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise ConfigError(f"{CONFIG_REL} not found under {root}")
    except (UnicodeDecodeError, json.JSONDecodeError) as e:
        raise ConfigError(f"{CONFIG_REL} is not valid JSON: {e}")
    problems = config_problems(data)
    if problems:
        raise ConfigError(f"{CONFIG_REL}: " + "; ".join(problems))
    out = []
    for g in data["gates"]:
        prove = g.get("prove") or {}
        out.append(Gate(id=g["id"], stack=g["stack"], kind=g.get("kind", ""), cmd=list(g["cmd"]),
                        cwd=g.get("cwd", ".") or ".", paths=list(g.get("paths") or ["**"]),
                        needs=list(g.get("needs") or []),
                        fail_on_output=bool(g.get("fail_on_output", False)),
                        timeout=int(g.get("timeout", DEFAULT_TIMEOUT)),
                        plant=list(prove.get("plant") or []), expect=str(prove.get("expect", ""))))
    return out


def safe_rel(p: object) -> bool:
    """True for a relative path that stays inside the folder it is joined to."""
    if not isinstance(p, str) or not p.strip():
        return False
    s = p.replace("\\", "/")
    return not (s.startswith(("/", "~")) or ":" in s or ".." in s.split("/"))


def config_problems(data: object) -> list[str]:
    """-> what is wrong with a parsed gates.json (empty = well formed)."""
    if not isinstance(data, dict) or not isinstance(data.get("gates"), list):
        return ['the top level must be an object with a "gates" list']
    if data.get("schema") != 1:
        return [f'"schema" must be 1 (got {data.get("schema")!r})']
    out: list[str] = []
    seen: set[str] = set()
    for i, g in enumerate(data["gates"]):
        where = f"gates[{i}]"
        if not isinstance(g, dict):
            out.append(f"{where} is not an object")
            continue
        gid = g.get("id")
        if not isinstance(gid, str) or not ID_RE.match(gid):
            out.append(f"{where}.id must be lower-case letters, digits and hyphens")
        elif gid in seen:
            out.append(f"{where}.id `{gid}` is used twice")
        else:
            seen.add(gid)
            where = f"gate `{gid}`"
        if not isinstance(g.get("stack"), str) or not g["stack"]:
            out.append(f"{where} has no stack")
        cmd = g.get("cmd")
        if not (isinstance(cmd, list) and cmd and all(isinstance(c, str) and c for c in cmd)):
            out.append(f"{where}.cmd must be a non-empty list of strings (an argv, no shell)")
        if "cwd" in g and not safe_rel(g["cwd"]) and g["cwd"] != ".":
            out.append(f"{where}.cwd must be a relative path inside the repository")
        for n in g.get("needs") or []:
            if not safe_rel(n):
                out.append(f"{where}.needs entry {n!r} must be a relative path")
        prove = g.get("prove")
        plants = prove.get("plant") if isinstance(prove, dict) else None
        if not plants:
            out.append(f"{where} has no prove.plant: a gate with no known-bad fixture can never "
                       "be shown to fail, so it is DEAD by definition")
            continue
        for j, p in enumerate(plants):
            if not (isinstance(p, dict) and safe_rel(p.get("to"))):
                out.append(f"{where}.prove.plant[{j}].to must be a relative path")
                continue
            if not PLANT_NAME.search(p["to"]):
                out.append(f"{where}.prove.plant[{j}].to `{p['to']}` must carry `gates_prove`, "
                           "`gates-prove` or `gatesprove` in its path, so a leftover is "
                           "unmistakable")
            lines = p.get("lines")
            if not (isinstance(lines, list) and lines and all(isinstance(x, str) for x in lines)):
                out.append(f"{where}.prove.plant[{j}].lines must be a non-empty list of strings")
        exp = prove.get("expect", "")
        if exp:
            try:
                re.compile(exp)
            except re.error as e:
                out.append(f"{where}.prove.expect is not a valid regular expression: {e}")
    return out


# ----------------------------------------------------------------------------- running
def resolve_tool(name: str, cwd: Path, root: Path) -> str | None:
    """The executable for argv[0]: project-local installs first (node_modules/.bin, .venv), then
    PATH. On Windows `which` also finds the .cmd shims npm writes."""
    if "/" in name or "\\" in name:
        p = (cwd / name) if not Path(name).is_absolute() else Path(name)
        return str(p) if p.is_file() else None
    local = [cwd / "node_modules" / ".bin", cwd / ".venv" / "Scripts", cwd / ".venv" / "bin",
             root / ".venv" / "Scripts", root / ".venv" / "bin"]
    for d in local:
        if d.is_dir():
            hit = shutil.which(name, path=str(d))
            if hit:
                return hit
    return shutil.which(name)


def tail(text: str, n: int = TAIL) -> str:
    lines = [ln.rstrip() for ln in text.strip().splitlines()]
    return "\n".join(lines[-n:])


def gate_env(scratch: str | None = None) -> dict[str, str]:
    env = dict(os.environ)
    # Non-interactive and plain: test runners leave watch mode, nothing waits on a prompt, and the
    # output a person reads is not full of colour codes.
    env.update({"CI": "true", "NO_COLOR": "1", "FORCE_COLOR": "0", "CARGO_TERM_COLOR": "never",
                "PYTHONUTF8": "1", "PYTHONIOENCODING": "utf-8"})
    if scratch:
        # prove leaves the tree as it found it: Python tools keep their caches elsewhere, so no
        # trace of a planted file stays in one.
        env.update({"PYTHONDONTWRITEBYTECODE": "1",
                    "RUFF_CACHE_DIR": str(Path(scratch) / "ruff"),
                    "MYPY_CACHE_DIR": str(Path(scratch) / "mypy"),
                    "PYTEST_ADDOPTS": (env.get("PYTEST_ADDOPTS", "")
                                       + " -p no:cacheprovider").strip()})
    return env


def execute(gate: Gate, root: Path, scratch: str | None = None) -> tuple[str, int, str]:
    """-> ("ran" | "skip", exit code, output or the skip reason). A gate with `fail_on_output`
    fails when it prints anything to stdout: gofmt -l lists unformatted files and exits 0."""
    cwd = root / gate.cwd
    if not cwd.is_dir():
        return "skip", 0, f"its directory `{gate.cwd}` does not exist"
    for n in gate.needs:
        if not (cwd / n).exists():
            return "skip", 0, f"`{n}` is missing in `{gate.cwd}` (install or create it first)"
    exe = resolve_tool(gate.cmd[0], cwd, root)
    if exe is None:
        return "skip", 0, f"`{gate.cmd[0]}` was not found (not installed, or not on PATH)"
    try:
        r = subprocess.run([exe, *gate.cmd[1:]], cwd=str(cwd), env=gate_env(scratch),
                           stdin=subprocess.DEVNULL, capture_output=True, text=True,
                           encoding="utf-8", errors="replace", timeout=gate.timeout)
    except subprocess.TimeoutExpired:
        return "ran", 124, f"timed out after {gate.timeout}s"
    except OSError as e:
        return "skip", 0, f"`{gate.cmd[0]}` could not be started: {e}"
    out = (r.stdout or "") + (r.stderr or "")
    code = r.returncode
    if gate.fail_on_output and code == 0 and (r.stdout or "").strip():
        code = 1
    return "ran", code, out


# ----------------------------------------------------------------------------- planting
def plant_text(p: dict) -> str:
    lines = [ln[::-1] for ln in p["lines"]] if p.get("reversed") else list(p["lines"])
    return "\n".join(lines) + "\n"


def sha(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def write_journal(root: Path, entry: dict | None) -> None:
    j = root / JOURNAL_REL
    if entry is None:
        j.unlink(missing_ok=True)
        return
    j.parent.mkdir(parents=True, exist_ok=True)
    j.write_text(json.dumps(entry, indent=2, sort_keys=True) + "\n", encoding="utf-8",
                 newline="\n")


def recover(root: Path) -> list[str]:
    """Remove what an interrupted prove planted. A file that no longer holds the planted bytes was
    edited since, so it is kept and named instead."""
    j = root / JOURNAL_REL
    if not j.is_file():
        return []
    notes = []
    try:
        entry = json.loads(j.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return [f"{JOURNAL_REL} is unreadable; check for leftover gates_prove files by hand"]
    for f in entry.get("files", []):
        if not isinstance(f, dict) or not safe_rel(f.get("path")):
            continue
        p = root / f["path"]
        if not p.is_file():
            continue
        if sha(p.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")) == f["sha256"]:
            p.unlink()
            notes.append(f"removed `{f['path']}`, left by an interrupted prove")
        else:
            notes.append(f"kept `{f['path']}`: it was planted by an interrupted prove but has been "
                         "edited since")
    for d in sorted(entry.get("dirs", []), key=len, reverse=True):
        p = root / str(d)
        if safe_rel(d) and p.is_dir() and not any(p.iterdir()):
            p.rmdir()
    write_journal(root, None)
    return notes


class Planted:
    """Context manager: writes a gate's fixture files, and always takes them away again."""

    def __init__(self, gate: Gate, root: Path):
        self.gate, self.root = gate, root
        self.files: list[Path] = []
        self.dirs: list[Path] = []

    def __enter__(self) -> list[str]:
        cwd = self.root / self.gate.cwd
        plan = []
        for p in self.gate.plant:
            dest = cwd / p["to"]
            if dest.exists():
                raise ConfigError(f"gate `{self.gate.id}`: `{dest.relative_to(self.root).as_posix()}`"
                                  " already exists; prove never writes over a file")
            plan.append((dest, plant_text(p)))
        dirs = []
        for dest, _ in plan:
            missing = []
            d = dest.parent
            while not d.exists():
                missing.append(d)
                d = d.parent
            dirs += [m for m in missing if m not in dirs]
        rel = lambda x: x.relative_to(self.root).as_posix()  # noqa: E731
        write_journal(self.root, {"files": [{"path": rel(d), "sha256": sha(t)} for d, t in plan],
                                  "dirs": [rel(d) for d in dirs]})
        self.dirs = sorted(dirs, key=lambda x: len(x.parts))
        for d in self.dirs:
            d.mkdir(exist_ok=True)
        for dest, text in plan:
            dest.write_text(text, encoding="utf-8", newline="\n")
            self.files.append(dest)
        return [rel(d) for d, _ in plan]

    def __exit__(self, *exc) -> None:
        for f in self.files:
            f.unlink(missing_ok=True)
        for d in sorted(self.dirs, key=lambda x: len(x.parts), reverse=True):
            # A tool may leave a cache inside a folder that only exists for the plant (go test
            # does not, cargo and pytest can): the folder was created here, so it goes.
            shutil.rmtree(d, ignore_errors=True)
        write_journal(self.root, None)


# ----------------------------------------------------------------------------- the verbs
def select(gates: list[Gate], stacks: list[str] | None, only: str | None) -> list[Gate]:
    out = gates
    if stacks:
        out = [g for g in out if g.stack in stacks]
    if only:
        ids = {x.strip() for x in only.split(",") if x.strip()}
        unknown = ids - {g.id for g in gates}
        if unknown:
            raise ConfigError(f"--only names unknown gate(s): {', '.join(sorted(unknown))}")
        out = [g for g in out if g.id in ids]
    return out


def glob_re(pattern: str) -> re.Pattern[str]:
    """`**` crosses folders, `*` and `?` stay inside one."""
    out, i = "", 0
    while i < len(pattern):
        if pattern.startswith("**/", i):
            out += "(?:.*/)?"
            i += 3
        elif pattern.startswith("**", i):
            out += ".*"
            i += 2
        elif pattern[i] == "*":
            out += "[^/]*"
            i += 1
        elif pattern[i] == "?":
            out += "[^/]"
            i += 1
        else:
            out += re.escape(pattern[i])
            i += 1
    return re.compile(f"^{out}$")


def changed_files(root: Path, ref: str) -> list[str]:
    def git(*args: str) -> list[str]:
        r = subprocess.run(["git", *args], cwd=str(root), capture_output=True, text=True,
                           encoding="utf-8", errors="replace")
        if r.returncode != 0:
            raise ConfigError(f"git {' '.join(args)} failed: {r.stderr.strip()[:200]}")
        return [ln for ln in r.stdout.splitlines() if ln.strip()]
    return sorted(set(git("diff", "--name-only", ref, "--")
                      + git("ls-files", "--others", "--exclude-standard")))


def touched(gate: Gate, files: list[str]) -> bool:
    base = "" if gate.cwd in (".", "") else gate.cwd.replace("\\", "/").strip("/") + "/"
    pats = [glob_re(p) for p in gate.paths]
    for f in files:
        if base and not f.startswith(base):
            continue
        rel = f[len(base):]
        if any(p.match(rel) for p in pats):
            return True
    return False


def cmd_list(gates: list[Gate]) -> int:
    for g in gates:
        print(f"  {g.id:<14} {g.stack:<8} {g.kind:<10} (in {g.cwd}) {' '.join(g.cmd)}")
    print(f"{len(gates)} gate(s) in {CONFIG_REL}")
    return 0


def cmd_run(gates: list[Gate], root: Path, require: bool, changed: str | None) -> int:
    if changed is not None:
        files = changed_files(root, changed)
        picked = [g for g in gates if touched(g, files)]
        print(f"{len(files)} changed file(s) since {changed}: {len(picked)} of {len(gates)} "
              "gate(s) cover them")
        gates = picked
    failed = skipped = 0
    for g in gates:
        how, code, out = execute(g, root)
        if how == "skip":
            skipped += 1
            print(f"  SKIP  {g.id:<14} {out}")
        elif code == 0:
            print(f"  PASS  {g.id}")
        else:
            failed += 1
            print(f"  FAIL  {g.id:<14} exit {code}\n{indent(tail(out))}")
    bad = failed + (skipped if require else 0)
    print(f"gates run: {len(gates) - failed - skipped} passed, {failed} failed, {skipped} skipped"
          + (" (--require: a skipped gate fails the run)" if require and skipped else ""))
    return 1 if bad else 0


def indent(text: str) -> str:
    return "\n".join(f"        | {ln}" for ln in text.splitlines()) if text else ""


def prove_one(g: Gate, root: Path) -> Outcome:
    with tempfile.TemporaryDirectory(prefix="gates-prove-", ignore_cleanup_errors=True) as td:
        return _prove(g, root, td)


def _prove(g: Gate, root: Path, scratch: str) -> Outcome:
    how, code, out = execute(g, root, scratch)
    if how == "skip":
        return Outcome(g.id, "SKIP", out)
    if code != 0:
        return Outcome(g.id, "RED", f"exit {code} on the clean tree; prove needs a passing tree to "
                       "compare against", out)
    with Planted(g, root) as planted:
        how, bad, out = execute(g, root, scratch)
    names = ", ".join(planted)
    if how == "skip":
        return Outcome(g.id, "SKIP", out)
    if bad == 0:
        return Outcome(g.id, "DEAD", f"still exit 0 with {names} planted: this gate cannot fail",
                       out)
    if g.expect and not re.search(g.expect, out):
        return Outcome(g.id, "DEAD", f"exit {bad} with {names} planted, but the output never "
                       f"matches `{g.expect}`: it failed for another reason, not the plant", out)
    return Outcome(g.id, "PROVEN", f"clean: exit 0; planted {names}: exit {bad}", out)


def cmd_prove(gates: list[Gate], root: Path, require: bool, fail_on: str, verbose: bool,
              as_json: bool) -> int:
    for note in recover(root):
        print(f"  note: {note}", file=sys.stderr)  # stdout is JSON under --json
    results = []
    for g in gates:
        o = prove_one(g, root)
        results.append(o)
        if as_json:
            continue
        print(f"  {o.status:<6}  {o.gate:<14} {o.detail}")
        if o.status in ("DEAD", "RED") or (verbose and o.status == "PROVEN"):
            print(indent(tail(o.output)))
    count = {s: sum(o.status == s for o in results) for s in ("PROVEN", "DEAD", "RED", "SKIP")}
    if as_json:
        print(json.dumps({"results": [o.__dict__ | {"output": tail(o.output, 40)}
                                      for o in results], "count": count}, indent=2))
    else:
        print(f"gates prove: {count['PROVEN']} proven, {count['DEAD']} dead, {count['RED']} red, "
              f"{count['SKIP']} skipped")
        if count["DEAD"]:
            print("A DEAD gate passes whatever the code does. Fix its command, its directory or "
                  "its plant path in .claude/gates.json, then run prove again.")
    bad = count["DEAD"]
    if fail_on == "any":
        bad += count["RED"] + (count["SKIP"] if require else 0)
    return 1 if bad else 0


def check_problems(root: Path, gates: list[Gate]) -> list[str]:
    out = []
    stacks = sorted({g.stack for g in gates})
    present = [rel for rel in CI_FILES if (root / rel).is_file()]
    for rel in present:
        text = (root / rel).read_text(encoding="utf-8", errors="replace")
        for s in stacks:
            if not re.search(CI_FILES[rel].format(stack=re.escape(s)), text):
                out.append(f"{rel} has no job for stack `{s}`: its gates would never run in CI")
        if "schedule" not in text:
            out.append(f"{rel} has no schedule: nothing re-proves the gates when a config change "
                       "neutralises one")
    return out


def cmd_check(root: Path) -> int:
    gates = load(root)
    found = check_problems(root, gates)
    for f in found:
        print(f"  FAIL  {f}")
    print(f"gates check: {len(gates)} gate(s), {len(found)} problem(s)")
    return 1 if found else 0


# ----------------------------------------------------------------------------- self-test
TOOL = """import pathlib, sys
mode = sys.argv[1]
bad = [p for p in pathlib.Path('.').rglob('*.txt') if 'BAD' in p.read_text()]
if mode == 'find':
    for p in bad: print(f'{p.as_posix()}: BAD line')
    sys.exit(1 if bad else 0)
if mode == 'list':
    for p in bad: print(p.as_posix())
    sys.exit(0)
if mode == 'other':
    sys.exit(1 if bad else 0)
sys.exit({'dead': 0, 'red': 1}[mode])
"""


def self_test() -> list[str]:
    """-> the detectors that did not fire (empty = every verdict is reachable and correct)."""
    problems: list[str] = []
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        (root / ".claude" / "state").mkdir(parents=True)
        (root / "src").mkdir()
        (root / "src" / "ok.txt").write_text("fine\n", encoding="utf-8")
        tool = root / "tool.py"
        tool.write_text(TOOL, encoding="utf-8")

        def gate(gid: str, mode: str, **kw) -> dict:
            g = {"id": gid, "stack": "t", "kind": "lint", "cmd": [sys.executable, str(tool), mode],
                 "paths": ["src/**"],
                 "prove": {"plant": [{"to": "src/gates_prove_x/bad.txt", "lines": ["BAD"]}],
                           "expect": "gates_prove_x"}}
            g.update(kw)
            return g
        cfg = {"schema": 1, "gates": [
            gate("fires", "find"),
            gate("dead", "dead"),
            gate("red", "red"),
            gate("silent-list", "list"),
            gate("listed", "list", fail_on_output=True),
            gate("wrong-reason", "other", prove={"plant": [{"to": "src/gates_prove_y.txt",
                                                             "lines": ["BAD"]}],
                                                   "expect": "never-printed"}),
            gate("absent", "find", cmd=["no-such-tool-for-gates-self-test"]),
            gate("reversed", "find", prove={"plant": [{"to": "src/gates_prove_r.txt",
                                                        "lines": ["DAB"], "reversed": True}],
                                              "expect": "gates_prove_r"}),
        ]}
        (root / CONFIG_REL).write_text(json.dumps(cfg), encoding="utf-8")
        gates = load(root)
        want = {"fires": "PROVEN", "dead": "DEAD", "red": "RED", "silent-list": "DEAD",
                "listed": "PROVEN", "wrong-reason": "DEAD", "absent": "SKIP",
                "reversed": "PROVEN"}
        for g in gates:
            got = prove_one(g, root).status
            if got != want[g.id]:
                problems.append(f"prove classified `{g.id}` as {got}, expected {want[g.id]}")
        left = sorted(p.relative_to(root).as_posix() for p in root.rglob("*gates_prove*"))
        if left or (root / JOURNAL_REL).exists():
            problems.append(f"prove left planted files or its journal behind: {left}")

        # the verdict decides the exit code
        def code(gid: str, require: bool, fail_on: str) -> int:
            with contextlib.redirect_stdout(io.StringIO()):
                return cmd_prove([g for g in gates if g.id == gid], root, require, fail_on,
                                 False, False)
        if code("dead", False, "dead") != 1:
            problems.append("a DEAD gate did not fail `prove --fail-on dead`")
        if code("red", False, "dead") != 0:
            problems.append("a RED gate failed `prove --fail-on dead` (only DEAD should)")
        if code("red", False, "any") != 1:
            problems.append("a RED gate did not fail `prove --fail-on any`")
        if code("absent", False, "any") != 0 or code("absent", True, "any") != 1:
            problems.append("a skipped gate did not fail `prove --require`, or failed without it")
        if code("fires", True, "any") != 0:
            problems.append("a PROVEN gate failed the prove run")

        # an interrupted run is cleaned up, an edited leftover is kept
        stray = root / "src" / "gates_prove_x"
        stray.mkdir()
        (stray / "bad.txt").write_text("BAD\n", encoding="utf-8")
        (root / "src" / "gates_prove_y.txt").write_text("edited by hand\n", encoding="utf-8")
        write_journal(root, {"files": [{"path": "src/gates_prove_x/bad.txt", "sha256": sha("BAD\n")},
                                       {"path": "src/gates_prove_y.txt", "sha256": sha("BAD\n")}],
                             "dirs": ["src/gates_prove_x"]})
        recover(root)
        if stray.exists() or not (root / "src" / "gates_prove_y.txt").exists():
            problems.append("recover did not remove the planted leftover, or removed an edited one")
        (root / "src" / "gates_prove_y.txt").unlink()
        try:
            with Planted(gates[0], root):
                raise RuntimeError("interrupted")
        except RuntimeError:
            pass
        if any(root.rglob("*gates_prove*")):
            problems.append("an exception while planted left the fixture behind")
        (root / "src" / "gates_prove_x").mkdir()
        (root / "src" / "gates_prove_x" / "bad.txt").write_text("mine\n", encoding="utf-8")
        try:
            with Planted(gates[0], root):
                pass
            problems.append("prove wrote over an existing file")
        except ConfigError:
            pass
        if (root / "src" / "gates_prove_x" / "bad.txt").read_text(encoding="utf-8") != "mine\n":
            problems.append("an existing file at a plant path was changed")
        shutil.rmtree(root / "src" / "gates_prove_x")

        # selection by changed paths
        if not touched(gates[0], ["src/a/b.txt"]) or touched(gates[0], ["docs/x.md"]):
            problems.append("--changed selection matched the wrong paths")
        sub = Gate(id="s", stack="t", kind="", cmd=["x"], cwd="web", paths=["**/*.ts"])
        if not touched(sub, ["web/src/a.ts"]) or touched(sub, ["api/src/a.ts"]):
            problems.append("--changed selection ignored the gate's directory")

        # config validation
        for label, mutate in (
                ("no plant", lambda g: g.pop("prove")),
                ("unsafe plant path", lambda g: g["prove"]["plant"][0].update(to="../x/gates_prove")),
                ("plant without the marker", lambda g: g["prove"]["plant"][0].update(to="src/x.txt")),
                ("shell string command", lambda g: g.update(cmd="tool --all")),
                ("bad id", lambda g: g.update(id="Has Space"))):
            g = gate("v", "find")
            mutate(g)
            if not config_problems({"schema": 1, "gates": [g]}):
                problems.append(f"gates.json with {label} was accepted")
        if config_problems({"schema": 1, "gates": [gate("a", "find"), gate("b", "find")]}):
            problems.append("a well-formed gates.json was refused")

        # CI coverage
        wf = root / ".github" / "workflows" / "gates.yml"
        wf.parent.mkdir(parents=True)
        wf.write_text("on:\n  schedule:\n    - cron: '0 0 * * 1'\njobs:\n  t:\n    steps:\n"
                      "      - run: python3 .claude/scripts/gates.py run --stack t\n",
                      encoding="utf-8")
        if check_problems(root, gates):
            problems.append("a workflow with a job for every stack and a schedule was flagged")
        wf.write_text("on: push\njobs:\n  t:\n    steps:\n      - run: gates.py run --stack tt\n",
                      encoding="utf-8")
        found = check_problems(root, gates)
        if not any("no job for stack `t`" in f for f in found):
            problems.append("a workflow missing a stack's job was not flagged")
        if not any("no schedule" in f for f in found):
            problems.append("a workflow with no weekly prove was not flagged")
    return problems


# ----------------------------------------------------------------------------- entry point
def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("verb", nargs="?", choices=("list", "run", "prove", "check"))
    ap.add_argument("--target", type=Path, default=None, help="repository root")
    ap.add_argument("--stack", action="append", default=None, help="only this stack (repeatable)")
    ap.add_argument("--only", default=None, help="only these gate ids, comma separated")
    ap.add_argument("--changed", default=None, metavar="REF",
                    help="run: only gates whose paths cover a file changed since REF")
    ap.add_argument("--require", action="store_true",
                    help="a gate that cannot run (tool missing) fails instead of skipping")
    ap.add_argument("--fail-on", choices=("dead", "any"), default="any",
                    help="prove: fail on DEAD only, or on DEAD, RED and (with --require) SKIP")
    ap.add_argument("--verbose", action="store_true", help="prove: show what each plant made a gate say")
    ap.add_argument("--json", action="store_true", help="prove: machine-readable results")
    ap.add_argument("--self-test", action="store_true", help="prove this script's own verdicts")
    args = ap.parse_args(argv)
    if args.self_test:
        problems = self_test()
        for p in problems:
            print(f"  FAIL  {p}")
        print("gates.py self-test: " + ("ok - every verdict fires on its case" if not problems
                                        else f"{len(problems)} problem(s)"))
        return 1 if problems else 0
    if args.verb is None:
        ap.error("name a verb: list, run, prove or check")
    root = (args.target or Path(__file__).resolve().parents[2]).resolve()
    if args.verb == "check":
        return cmd_check(root)
    gates = select(load(root), args.stack, args.only)
    if not gates:
        print("no gate matches the selection")
        return 0
    if args.verb == "list":
        return cmd_list(gates)
    if args.verb == "run":
        return cmd_run(gates, root, args.require, args.changed)
    return cmd_prove(gates, root, args.require, args.fail_on, args.verbose, args.json)


def cli() -> int:
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        return main()
    except ConfigError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        return 130


if __name__ == "__main__":
    sys.exit(cli())
