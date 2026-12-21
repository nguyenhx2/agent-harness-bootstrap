#!/usr/bin/env python3
"""Lint every hook shell script with shellcheck.

The hooks are the enforcement layer: a guard that mis-quotes a variable or loses a pipeline stage
does not error, it allows. The guardrail eval proves each hook's verdict on known payloads; it does
not prove the script is robust against inputs nobody wrote a case for. shellcheck reads the script
itself, which is the other half.

What is linted (globbed, so a new hook cannot be forgotten):
  .claude/hooks/*.sh                 this repository's own hooks
  harness-bootstrap/assets/**/*.sh   the hooks every scaffolded harness ships
  spec-builder/assets/**/*.sh        none today; covered so one cannot arrive unlinted
The generated plugins/ tree is a byte copy of the assets and is not linted twice. Templates are
linted as they are: a {{VAR}} placeholder sits inside quotes in every hook, where it is a word.

shellcheck is a subprocess, not an import (repo-invariants.md section 1). Locally a missing
shellcheck SKIPS loudly; with --require, or under CI=true, it fails (see gate_prereq.py).
Set SHELLCHECK=/path/to/shellcheck to use a binary that is not on PATH.

    python scripts/check_shell.py                    lint, exit 1 on any finding
    python scripts/check_shell.py --warn-only        report findings, exit 0 (rollout mode)
    python scripts/check_shell.py --severity warning only warning and error findings
    python scripts/check_shell.py --require          a missing shellcheck is a failure
    python scripts/check_shell.py --self-test        prove the linter still fires, then exit

--warn-only exists for the rollout only: the hooks carry findings that predate this gate, and the
gate lands first so they can be fixed against it. It never hides a missing tool, an empty corpus or
a self-test failure.
"""
from __future__ import annotations

import argparse
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

import gate_prereq

ROOT = pathlib.Path(__file__).resolve().parent.parent
GLOBS = (".claude/hooks/*.sh", "harness-bootstrap/assets/**/*.sh", "spec-builder/assets/**/*.sh")
SEVERITIES = ("error", "warning", "info", "style")
# gcc format: path:line:col: level: message [SCnnnn]
GCC = re.compile(r"^(?P<path>.+?):(?P<line>\d+):(?P<col>\d+): (?P<level>\w+): "
                 r"(?P<msg>.*?)(?: \[(?P<code>SC\d+)\])?$")
TIMEOUT = 300

# A snippet with one finding shellcheck has reported at warning level for years (SC2164: a `cd`
# that can fail, followed by a command that then runs in the wrong directory), and its fixed twin.
BAD = "#!/usr/bin/env bash\ncd \"$1\"\nrm -f ./*.tmp\n"
GOOD = "#!/usr/bin/env bash\ncd \"$1\" || exit 1\nrm -f ./*.tmp\n"


def find_tool() -> str | None:
    override = os.environ.get("SHELLCHECK")
    if override:
        return override if pathlib.Path(override).is_file() else None
    return shutil.which("shellcheck")


def targets() -> list[pathlib.Path]:
    found = {p for g in GLOBS for p in ROOT.glob(g) if p.is_file()}
    return sorted(found)


def lint(tool: str, files: list[pathlib.Path], severity: str,
         cwd: pathlib.Path) -> tuple[list[dict], str | None]:
    """-> (findings, error). error is set when shellcheck itself failed rather than reported."""
    args = [tool, "--norc", "--format=gcc", f"--severity={severity}",
            *[f.relative_to(cwd).as_posix() if f.is_relative_to(cwd) else f.as_posix() for f in files]]
    try:
        r = subprocess.run(args, cwd=str(cwd), capture_output=True, text=True,
                           encoding="utf-8", errors="replace", timeout=TIMEOUT)
    except (OSError, subprocess.TimeoutExpired) as e:
        return [], f"could not run shellcheck: {e}"
    # 0 = clean, 1 = findings; anything else is shellcheck failing (bad option, unreadable file).
    if r.returncode not in (0, 1):
        return [], f"shellcheck exited {r.returncode}: {(r.stderr or r.stdout).strip()[:400]}"
    findings = []
    for line in r.stdout.splitlines():
        m = GCC.match(line.strip())
        if m:
            findings.append({k: m.group(k) for k in ("path", "line", "col", "level", "msg",
                                                     "code")})
    if r.returncode == 1 and not findings:
        return [], f"shellcheck reported findings this gate could not parse: {r.stdout[:400]}"
    return findings, None


def self_test(tool: str) -> list[str]:
    problems = gate_prereq.self_test()
    m = GCC.match("a/b.sh:3:1: warning: Use 'cd ... || exit'. [SC2164]")
    if not m or m.group("code") != "SC2164" or m.group("line") != "3":
        problems.append("the gcc-format parser no longer reads a shellcheck finding")
    with tempfile.TemporaryDirectory() as td:
        t = pathlib.Path(td)
        (t / "bad.sh").write_text(BAD, encoding="utf-8", newline="\n")
        (t / "good.sh").write_text(GOOD, encoding="utf-8", newline="\n")
        bad, err = lint(tool, [t / "bad.sh"], "warning", t)
        if err:
            problems.append(f"linting a known-bad snippet failed outright: {err}")
        elif not any(f["code"] == "SC2164" for f in bad):
            problems.append(f"a known-bad snippet produced no SC2164 finding (got "
                            f"{[f['code'] for f in bad]}): the linter cannot go red")
        good, err = lint(tool, [t / "good.sh"], "style", t)
        if err:
            problems.append(f"linting a clean snippet failed outright: {err}")
        elif good:
            problems.append(f"a clean snippet produced findings: {good}")
    return problems


def annotate(f: dict) -> str:
    where = f"{f['path']}:{f['line']}:{f['col']}"
    text = f"{f['level']}: {f['msg']} [{f['code']}]"
    if os.environ.get("GITHUB_ACTIONS") == "true":
        return f"::warning file={f['path']},line={f['line']},col={f['col']}::{text}"
    return f"  {where}: {text}"


def main() -> int:
    ap = argparse.ArgumentParser(description="shellcheck every hook .sh file.")
    ap.add_argument("--severity", choices=SEVERITIES, default="style",
                    help="lowest level reported (default: style, i.e. everything)")
    ap.add_argument("--warn-only", action="store_true",
                    help="report findings but exit 0 (rollout mode)")
    ap.add_argument("--require", action="store_true",
                    help="a missing shellcheck fails instead of skipping (implied by CI=true)")
    ap.add_argument("--self-test", action="store_true", help="run only the self-test")
    a = ap.parse_args()

    tool = find_tool()
    if tool is None:
        return gate_prereq.absent(
            "shellcheck", "no hook .sh file was linted",
            "Install it (apt install shellcheck, brew install shellcheck, scoop install "
            "shellcheck) or point SHELLCHECK at the binary.",
            gate_prereq.required(sys.argv))

    problems = self_test(tool)
    if problems:
        print("FAIL: check_shell self-test - this gate cannot be trusted:")
        for p in problems:
            print(f"  {p}")
        return 1
    print("  self-test: a known-bad snippet fires SC2164, its fixed twin is clean")
    if a.self_test:
        return 0

    files = targets()
    if not files:
        print(f"FAIL: no .sh file matched {', '.join(GLOBS)}. The hooks moved, or the globs "
              f"rotted - either way nothing was linted.")
        return 1
    findings, err = lint(tool, files, a.severity, ROOT)
    if err:
        print(f"FAIL: {err}")
        return 1

    for f in findings:
        print(annotate(f))
    by_level: dict[str, int] = {}
    for f in findings:
        by_level[f["level"]] = by_level.get(f["level"], 0) + 1
    detail = ", ".join(f"{n} {lvl}" for lvl, n in sorted(by_level.items())) or "none"
    print(f"\n  {len(files)} hook script(s) linted at severity >= {a.severity}: "
          f"{len(findings)} finding(s) ({detail}).")
    if findings and a.warn_only:
        print("  --warn-only: reported, not failed. Drop the flag once the hooks are clean.")
        return 0
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
