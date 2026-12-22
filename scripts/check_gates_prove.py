#!/usr/bin/env python3
"""Gate that every pipeline gate harness-bootstrap generates can be seen to fail, per stack.

For each stack the skill renders gates for (TypeScript, Python, Go, Rust, plus the stack-neutral
secret scan and SAST), this copies a small passing project from eval/fixtures/gates/<stack>/,
scaffolds a harness into it with the `ci` flag and that stack's flag, and runs the INSTALLED
`.claude/scripts/gates.py prove` there. Every gate must come back PROVEN: green on the fixture as
committed, red with its planted defect, and the red output must name the plant. DEAD or RED fails
this check, and so does a proof that leaves a file behind in the project it ran in.

The gates call third-party tools (eslint, ruff, go, cargo, gitleaks, semgrep), and this
repository installs nothing to run a check (repo-invariants.md section 1). So a stack whose tools
are not on this machine is reported SKIP, by name, and does not fail the run - except under
--require, which turns every SKIP into a failure. GitHub's Ubuntu runners carry Go and Rust, so
CI proves those two on every run; the rest are proven wherever the tools are installed
(`--install` runs `npm install` in the TypeScript fixture first).

A self-test runs first and proves the detector: a gate neutralised in the installed gates.json
(a format check that no longer fails on output, a command swapped for one that always passes)
must come back DEAD. It needs only the Go toolchain and Python; without Go it is skipped loudly
locally and fails under --require or CI=true (gate_prereq.py). A stack whose tools are missing is
never a failure in CI unless --require is passed: the runner installs no linters on purpose.

    python scripts/check_gates_prove.py [--stack S ...] [--install] [--require] [--verbose]

Exit 0 clean, 1 a gate DEAD or RED (or SKIP under --require), or a dead check.
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

import gate_prereq
from check_integration import CI_VARS  # one set of `ci` scaffold vars for every gate

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCAFFOLD = ROOT / "harness-bootstrap" / "scripts" / "scaffold.py"
FIXTURES = ROOT / "eval" / "fixtures" / "gates"
# stack -> (fixture folder, scaffold flag, the stack name in gates.json)
STACKS = {
    "ts": ("ts", "ci_ts", "ts"),
    "python": ("python", "ci_py", "python"),
    "go": ("go", "ci_go", "go"),
    "rust": ("rust", "ci_rust", "rust"),
    # secret scan and SAST belong to every harness with `ci`; the Python fixture carries them
    "any": ("python", None, "any"),
}

def base_vars() -> dict:
    sys.path.insert(0, str(ROOT / "eval"))
    import guardrail_eval as G  # stdlib-only; the same vars the eval and the CI matrix use
    v = json.loads(json.dumps(G.VARS))
    v["vars"].update(CI_VARS)
    v["vars"]["PY"] = "python3" if os.name != "nt" else "python"
    return v


def scaffold(target: pathlib.Path, flags: list[str]) -> tuple[int, str]:
    v = base_vars()
    v["flags"] = ["posix", "purpose_code", "pr_cli", "ci", *flags]
    vf = target.parent / f"{target.name}.vars.json"
    vf.write_text(json.dumps(v), encoding="utf-8")
    r = subprocess.run([sys.executable, str(SCAFFOLD), "--target", str(target), "--vars", str(vf)],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    return r.returncode, r.stdout + r.stderr


def files_of(target: pathlib.Path) -> set[str]:
    """The project's files, less what its own compiler and package manager write there."""
    own = {".git", "node_modules", "target"}
    return {r.as_posix() for p in target.rglob("*") if p.is_file()
            for r in [p.relative_to(target)] if not own & set(r.parts)} - {"Cargo.lock"}


def prove(target: pathlib.Path, stack: str) -> tuple[int, dict]:
    r = subprocess.run([sys.executable, str(target / ".claude" / "scripts" / "gates.py"), "prove",
                        "--stack", stack, "--json", "--target", str(target)],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    try:
        return r.returncode, json.loads(r.stdout)
    except ValueError:
        return r.returncode, {"results": [], "error": (r.stdout + r.stderr)[-600:]}


def prepare(stack: str, work: pathlib.Path, install: bool) -> tuple[pathlib.Path | None, str]:
    """-> (a fixture copy with the harness scaffolded in, or None, and why not)."""
    folder, flag, _ = STACKS[stack]
    target = work / stack
    shutil.copytree(FIXTURES / folder, target)
    if install and stack == "ts":
        npm = shutil.which("npm")
        if npm is None:
            return None, "npm is not installed"
        r = subprocess.run([npm, "install", "--no-audit", "--no-fund", "--silent"], cwd=target,
                           capture_output=True, text=True, encoding="utf-8", errors="replace")
        if r.returncode:
            return None, f"npm install failed: {(r.stdout + r.stderr)[-300:]}"
    # The harness is scaffolded into a git repository, as it always is in real use.
    subprocess.run(["git", "init", "-q"], cwd=target, capture_output=True)
    rc, log = scaffold(target, [flag] if flag else [])
    if rc != 0 and "DEAD" not in log:
        return None, f"scaffold exited {rc}: {log[-600:]}"
    return target, ""


def run(stacks: list[str], work: pathlib.Path, install: bool, verbose: bool
        ) -> tuple[list[str], list[str]]:
    """-> (failures, skips)."""
    fails, skips = [], []
    for stack in stacks:
        target, why = prepare(stack, work, install)
        if target is None:
            fails.append(f"[{stack}] {why}")
            continue
        _, out = prove(target, STACKS[stack][2])
        # The scaffold proved the gates too, so this one look covers both runs.
        left = sorted(f for f in files_of(target)
                      if re.search(r"cache|gates[_-]?prove", f, re.I))
        if left:
            fails.append(f"[{stack}] prove left files behind: {left[:5]}")
        if not out["results"]:
            fails.append(f"[{stack}] gates.py prove gave no results: {out.get('error', '')}")
            continue
        for r in out["results"]:
            line = f"[{stack}] {r['status']:<6} {r['gate']}: {r['detail']}"
            print(f"  {line}")
            if verbose and r["status"] in ("PROVEN", "DEAD", "RED"):
                for ln in r["output"].splitlines()[-12:]:
                    print(f"        | {ln}")
            if r["status"] in ("DEAD", "RED"):
                fails.append(line)
            elif r["status"] == "SKIP":
                skips.append(line)
    return fails, skips


def self_test(work: pathlib.Path) -> list[str] | None:
    """-> the detector cases that did not fire; None when Go is not installed here."""
    if shutil.which("go") is None or shutil.which("gofmt") is None:
        return None
    target, why = prepare("go", work, False)
    if target is None:
        return [f"could not prepare the Go fixture: {why}"]
    cfg_path = target / ".claude" / "gates.json"
    original = cfg_path.read_text(encoding="utf-8")
    dead = []
    _, out = prove(target, "go")
    got = {r["gate"]: r["status"] for r in out["results"]}
    if got.get("go-format") != "PROVEN":
        dead.append(f"the unmodified Go gates did not prove (got {got})")
    for label, gate, change in (
            ("gofmt -l without fail_on_output", "go-format",
             lambda g: g.pop("fail_on_output", None)),
            ("a test command swapped for one that always passes", "go-test",
             lambda g: g.update(cmd=["go", "version"])),
            ("a vet run aimed at a folder the plant is not in", "go-vet",
             lambda g: g.update(cmd=["go", "vet", "."]))):
        cfg = json.loads(original)
        for g in cfg["gates"]:
            if g["id"] == gate:
                change(g)
        cfg_path.write_text(json.dumps(cfg, indent=2), encoding="utf-8")
        _, out = prove(target, "go")
        status = {r["gate"]: r["status"] for r in out["results"]}.get(gate)
        if status != "DEAD":
            dead.append(f"{label}: `{gate}` came back {status}, not DEAD")
    cfg_path.write_text(original, encoding="utf-8")
    left = [p.relative_to(target).as_posix() for p in target.rglob("*gatesprove*")]
    if left:
        dead.append(f"prove left planted files behind: {left}")
    return dead


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--stack", action="append", choices=sorted(STACKS), default=None)
    ap.add_argument("--install", action="store_true", help="npm install in the TypeScript fixture")
    ap.add_argument("--require", action="store_true", help="a stack whose tools are missing fails")
    ap.add_argument("--verbose", action="store_true", help="show what each plant made a gate say")
    args = ap.parse_args()
    work = pathlib.Path(tempfile.mkdtemp(prefix="check-gates-prove-"))
    try:
        dead = self_test(work / "self")
        if dead is None:
            rc = gate_prereq.absent("go", "the DEAD detector was not mutation-tested",
                                    "Install Go, or run this where it is installed.",
                                    gate_prereq.required(sys.argv))
            if rc:
                return rc
        elif dead:
            print("DEAD CHECK - check_gates_prove cannot be trusted:")
            for d in dead:
                print(f"  {d}")
            return 1
        else:
            print("self-test: ok - a neutralised gate comes back DEAD, a working one PROVEN")
        fails, skips = run(args.stack or list(STACKS), work / "run", args.install, args.verbose)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    for f in fails:
        print(f"  FAIL  {f}")
    if skips:
        print(f"  {len(skips)} gate(s) skipped: their tools are not installed here"
              + (" - --require makes that a failure" if args.require else ""))
    bad = fails + (skips if args.require else [])
    print("gates prove: " + ("clean" if not bad else f"{len(bad)} problem(s)"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
