#!/usr/bin/env python3
"""Lint every hook PowerShell script with PSScriptAnalyzer.

Each .sh hook has a .ps1 twin, and on Windows the twin is what blocks. check_shell.py covers the
POSIX half; this covers the other one, so neither flavour is the unlinted one.

What is linted (globbed, so a new hook cannot be forgotten):
  .claude/hooks/*.ps1, harness-bootstrap/assets/**/*.ps1, spec-builder/assets/**/*.ps1
The generated plugins/ tree is a byte copy of the assets and is not linted twice.

PSScriptAnalyzer is a PowerShell module, run through `pwsh` (or Windows PowerShell 5.1 when that
is all there is) as a subprocess - never a Python import (repo-invariants.md section 1). Locally a
missing PowerShell or module SKIPS loudly; with --require, or under CI=true, it fails (see
gate_prereq.py).

    python scripts/check_ps.py                     lint, exit 1 on any finding
    python scripts/check_ps.py --warn-only         report findings, exit 0 (rollout mode)
    python scripts/check_ps.py --severity warning  only Warning, Error and ParseError findings
    python scripts/check_ps.py --require           a missing analyzer is a failure
    python scripts/check_ps.py --self-test         prove the analyzer still fires, then exit

--warn-only exists for the rollout only: the hooks carry findings that predate this gate. It never
hides a missing tool, an empty corpus or a self-test failure.
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

import gate_prereq

ROOT = pathlib.Path(__file__).resolve().parent.parent
GLOBS = (".claude/hooks/*.ps1", "harness-bootstrap/assets/**/*.ps1",
         "spec-builder/assets/**/*.ps1")
# Lowest level reported -> the PSScriptAnalyzer severities that includes.
SEVERITIES = {
    "information": ["Information", "Warning", "Error", "ParseError"],
    "warning": ["Warning", "Error", "ParseError"],
    "error": ["Error", "ParseError"],
}
NO_MODULE = 3          # the runner's exit code when PSScriptAnalyzer is not installed
TIMEOUT = 600

# The paths travel in a UTF-8 file, not on the command line, so no quoting rule of either shell
# ever touches them. The result comes back as JSON on stdout.
RUNNER = r"""
param([string]$ListFile, [string]$Severities)
$ErrorActionPreference = 'Stop'
if (-not (Get-Module -ListAvailable -Name PSScriptAnalyzer)) { exit 3 }
Import-Module PSScriptAnalyzer
$sev = $Severities -split ','
$paths = [System.IO.File]::ReadAllLines($ListFile, [System.Text.Encoding]::UTF8)
$out = New-Object System.Collections.ArrayList
foreach ($p in $paths) {
    if (-not $p) { continue }
    foreach ($r in @(Invoke-ScriptAnalyzer -Path $p -Severity $sev)) {
        [void]$out.Add([ordered]@{
            path = $p; line = $r.Line; col = $r.Column
            level = "$($r.Severity)"; code = $r.RuleName; msg = $r.Message
        })
    }
}
$json = ConvertTo-Json -InputObject @($out) -Depth 3 -Compress
$bytes = [System.Text.Encoding]::UTF8.GetBytes($json)
$stdout = [Console]::OpenStandardOutput()
$stdout.Write($bytes, 0, $bytes.Length)
$stdout.Flush()
"""

# PSAvoidUsingInvokeExpression is a Warning-level rule PSScriptAnalyzer has shipped since 1.0;
# the twin does the same job without it.
BAD = "param([string]$Cmd)\nInvoke-Expression $Cmd\n"
GOOD = "param([string]$Name)\n[Console]::Out.WriteLine(\"hello $Name\")\n"


def find_shell() -> str | None:
    return shutil.which("pwsh") or (shutil.which("powershell") if os.name == "nt" else None)


def targets() -> list[pathlib.Path]:
    return sorted({p for g in GLOBS for p in ROOT.glob(g) if p.is_file()})


def lint(shell: str, files: list[pathlib.Path],
         severity: str) -> tuple[list[dict], str | None, bool]:
    """-> (findings, error, module_missing)."""
    with tempfile.TemporaryDirectory() as td:
        t = pathlib.Path(td)
        runner, listing = t / "run.ps1", t / "files.txt"
        # A BOM keeps Windows PowerShell 5.1 from reading the runner as ANSI.
        runner.write_text(RUNNER, encoding="utf-8-sig")
        listing.write_text("\n".join(str(f) for f in files) + "\n", encoding="utf-8")
        args = [shell, "-NoProfile", "-NonInteractive"]
        if os.name == "nt":
            args += ["-ExecutionPolicy", "Bypass"]
        args += ["-File", str(runner), "-ListFile", str(listing),
                 "-Severities", ",".join(SEVERITIES[severity])]
        try:
            r = subprocess.run(args, capture_output=True, text=True, encoding="utf-8",
                               errors="replace", timeout=TIMEOUT)
        except (OSError, subprocess.TimeoutExpired) as e:
            return [], f"could not run {shell}: {e}", False
    if r.returncode == NO_MODULE:
        return [], None, True
    if r.returncode != 0:
        return [], (f"{pathlib.Path(shell).name} exited {r.returncode}: "
                    f"{(r.stderr or r.stdout).strip()[:600]}"), False
    try:
        raw = json.loads(r.stdout.strip() or "[]")
    except ValueError as e:
        return [], f"the analyzer's output is not JSON ({e}): {r.stdout[:300]}", False
    if isinstance(raw, dict):            # ConvertTo-Json unwraps a one-element array on 5.1
        raw = [raw]
    findings = []
    for f in raw:
        p = pathlib.Path(str(f.get("path", "")))
        rel = p.relative_to(ROOT).as_posix() if p.is_relative_to(ROOT) else p.name
        findings.append({"path": rel, "line": f.get("line"), "col": f.get("col"),
                         "level": f.get("level"), "code": f.get("code"),
                         "msg": " ".join(str(f.get("msg", "")).split())})
    return findings, None, False


def self_test(shell: str) -> tuple[list[str], bool]:
    """-> (problems, module_missing)."""
    problems = gate_prereq.self_test()
    with tempfile.TemporaryDirectory() as td:
        t = pathlib.Path(td)
        (t / "bad.ps1").write_text(BAD, encoding="utf-8")
        (t / "good.ps1").write_text(GOOD, encoding="utf-8")
        bad, err, missing = lint(shell, [t / "bad.ps1"], "warning")
        if missing:
            return problems, True
        if err:
            problems.append(f"analysing a known-bad snippet failed outright: {err}")
        elif not any(f["code"] == "PSAvoidUsingInvokeExpression" for f in bad):
            problems.append(f"a known-bad snippet produced no PSAvoidUsingInvokeExpression "
                            f"finding (got {[f['code'] for f in bad]}): the analyzer cannot "
                            f"go red")
        good, err, _ = lint(shell, [t / "good.ps1"], "information")
        if err:
            problems.append(f"analysing a clean snippet failed outright: {err}")
        elif good:
            problems.append(f"a clean snippet produced findings: {good}")
    return problems, False


def annotate(f: dict) -> str:
    text = f"{f['level']}: {f['msg']} [{f['code']}]"
    if os.environ.get("GITHUB_ACTIONS") == "true":
        return f"::warning file={f['path']},line={f['line']},col={f['col']}::{text}"
    return f"  {f['path']}:{f['line']}:{f['col']}: {text}"


def main() -> int:
    ap = argparse.ArgumentParser(description="PSScriptAnalyzer over every hook .ps1 file.")
    ap.add_argument("--severity", choices=sorted(SEVERITIES), default="information",
                    help="lowest level reported (default: information, i.e. everything)")
    ap.add_argument("--warn-only", action="store_true",
                    help="report findings but exit 0 (rollout mode)")
    ap.add_argument("--require", action="store_true",
                    help="a missing analyzer fails instead of skipping (implied by CI=true)")
    ap.add_argument("--self-test", action="store_true", help="run only the self-test")
    a = ap.parse_args()
    require = gate_prereq.required(sys.argv)
    install = ("Install PowerShell 7 and run `Install-Module PSScriptAnalyzer -Scope "
               "CurrentUser`.")

    shell = find_shell()
    if shell is None:
        return gate_prereq.absent("PowerShell", "no hook .ps1 file was analysed", install,
                                  require)
    problems, missing = self_test(shell)
    if missing:
        return gate_prereq.absent("PSScriptAnalyzer", "no hook .ps1 file was analysed",
                                  install, require)
    if problems:
        print("FAIL: check_ps self-test - this gate cannot be trusted:")
        for p in problems:
            print(f"  {p}")
        return 1
    print("  self-test: a known-bad snippet fires PSAvoidUsingInvokeExpression, its fixed twin "
          "is clean")
    if a.self_test:
        return 0

    files = targets()
    if not files:
        print(f"FAIL: no .ps1 file matched {', '.join(GLOBS)}. The hooks moved, or the globs "
              f"rotted - either way nothing was analysed.")
        return 1
    findings, err, _ = lint(shell, files, a.severity)
    if err:
        print(f"FAIL: {err}")
        return 1
    for f in findings:
        print(annotate(f))
    by_level: dict[str, int] = {}
    for f in findings:
        by_level[str(f["level"])] = by_level.get(str(f["level"]), 0) + 1
    detail = ", ".join(f"{n} {lvl}" for lvl, n in sorted(by_level.items())) or "none"
    print(f"\n  {len(files)} hook script(s) analysed at severity >= {a.severity}: "
          f"{len(findings)} finding(s) ({detail}).")
    if findings and a.warn_only:
        print("  --warn-only: reported, not failed. Drop the flag once the hooks are clean.")
        return 0
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
