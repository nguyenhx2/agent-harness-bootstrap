#!/usr/bin/env python3
"""The workflows must not run a string nobody checked, and only a tag push may publish.

Three rules over .github/workflows/*.yml, each one a hole that existed in release.yml. Rules 1
and 2 also cover the workflow templates the harness-bootstrap skill ships
(harness-bootstrap/assets/**/*.yml.tmpl): a template becomes a workflow in someone else's repo.

  1. No `${{ ... }}` inside a `run:` block. GitHub expands an expression into the script text
     BEFORE the shell parses it, so a value containing a quote and a semicolon becomes code. Every
     value reaches a script through `env:` instead, where it is data. This holds for values that
     look harmless too (matrix entries): one rule with no exceptions is the one that survives the
     next edit.
  2. A job that runs `gh release create|upload|edit|delete` carries a job-level `if:` requiring
     `github.event_name == 'push'`. A manual dispatch can be started from a tag ref, so a
     ref-only condition let a dry run overwrite a real release's assets with --clobber.
  3. release.yml's "Resolve version from the tag" step, run for real under bash, exports only
     strict X.Y.Z semver: injection payloads, an embedded newline, a pre-release suffix and a
     leading zero are all refused before anything reaches $GITHUB_OUTPUT or $GITHUB_ENV.

The YAML is read line by line - the gates are stdlib-only (repo-invariants.md section 1) and
these workflows use one block style throughout. Rule 3 needs bash; locally a missing bash SKIPS
that rule loudly, and with --require or CI=true it fails (gate_prereq.py).

    python scripts/check_workflows.py
    python scripts/check_workflows.py --self-test
"""
from __future__ import annotations

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

import gate_prereq

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
TEMPLATES = ROOT / "harness-bootstrap" / "assets"
RELEASE = WORKFLOWS / "release.yml"
RESOLVE_STEP = "Resolve version from the tag"

RUN_KEY = re.compile(r"^(?P<indent>\s*)(?:-\s+)?run:\s*(?P<rest>.*)$")
JOB_HEAD = re.compile(r"^  (?P<name>[A-Za-z0-9_-]+):\s*$")
JOB_IF = re.compile(r"^    if:\s*(?P<cond>.+)$")
PUBLISH = re.compile(r"\bgh\s+release\s+(?:create|upload|edit|delete)\b")
PUSH_ONLY = re.compile(r"github\.event_name\s*==\s*'push'")


def run_blocks(text: str) -> list[tuple[int, str]]:
    """-> [(1-based line of the `run:` key, the script text)] for every run block."""
    lines = text.splitlines()
    out: list[tuple[int, str]] = []
    i = 0
    while i < len(lines):
        m = RUN_KEY.match(lines[i])
        if not m:
            i += 1
            continue
        rest, start = m.group("rest").strip(), i
        if rest[:1] in ("|", ">"):
            # The key's own indent, counted from the `run` token so a `- run:` item works too.
            key_col = len(lines[i]) - len(lines[i].lstrip()) + (2 if lines[i].lstrip().startswith("-") else 0)
            body = []
            i += 1
            while i < len(lines) and (not lines[i].strip() or
                                      len(lines[i]) - len(lines[i].lstrip()) > key_col):
                body.append(lines[i])
                i += 1
            out.append((start + 1, "\n".join(body)))
        else:
            out.append((start + 1, rest))
            i += 1
    return out


def jobs(text: str) -> dict[str, tuple[str, str]]:
    """-> {job name: (its job-level if condition or "", the job's text)}."""
    lines = text.splitlines()
    try:
        start = next(n for n, line in enumerate(lines) if line.rstrip() == "jobs:")
    except StopIteration:
        return {}
    found: dict[str, tuple[str, str]] = {}
    name, body = None, []
    for line in [*lines[start + 1:], "  __end__:"]:
        m = JOB_HEAD.match(line)
        if m:
            if name:
                text_ = "\n".join(body)
                cond = next((c.group("cond") for c in map(JOB_IF.match, body) if c), "")
                found[name] = (cond, text_)
            name, body = m.group("name"), []
        else:
            body.append(line)
    return found


def rule_expressions(rel: str, text: str) -> list[str]:
    return [f"{rel}:{line}: `${{{{ }}}}` inside a run block - pass the value through env: instead"
            for line, script in run_blocks(text) if "${{" in script]


def rule_publish(rel: str, text: str) -> list[str]:
    problems = []
    for name, (cond, body) in jobs(text).items():
        if any(PUBLISH.search(script) for _, script in run_blocks(body)) and \
                not PUSH_ONLY.search(cond):
            problems.append(f"{rel}: job `{name}` publishes a release but its `if:` does not "
                            f"require github.event_name == 'push' (got {cond or 'no if'})")
    return problems


def step_script(text: str, step_name: str) -> str | None:
    """The run script of the first step with this exact name."""
    lines = text.splitlines()
    for n, line in enumerate(lines):
        if line.strip() == f"- name: {step_name}":
            col = len(line) - len(line.lstrip())
            for later in range(n + 1, len(lines)):
                if lines[later].strip().startswith("- ") and \
                        len(lines[later]) - len(lines[later].lstrip()) <= col:
                    break
                if RUN_KEY.match(lines[later]):
                    tail = "\n".join(lines[later:])
                    blocks = run_blocks(tail)
                    return blocks[0][1] if blocks else None
            return None
    return None


def find_bash() -> str | None:
    bash = shutil.which("bash")
    # On Windows, System32\bash.exe is the WSL launcher, which runs a different filesystem.
    if bash and os.name == "nt" and "system32" in bash.lower():
        git = pathlib.Path(os.environ.get("ProgramFiles", r"C:\Program Files")) / "Git/bin/bash.exe"
        bash = str(git) if git.is_file() else None
    return bash


# (input version, tag name, expected exported version or None for "must refuse")
VERSION_CASES = (
    ("v1.2.3", "", "1.2.3"),
    ("1.24.0", "", "1.24.0"),
    ("", "v2.0.0", "2.0.0"),
    ('1.0.0"; touch pwned; echo "', "", None),
    ("1.0.0$(touch pwned)", "", None),
    ("1.0.0\nV=evil", "", None),
    ("1.0", "", None),
    ("01.0.0", "", None),
    ("v1.0.0-rc1", "", None),
    ("", "v1.0.0;touch pwned", None),
)


def rule_version(script: str, bash: str) -> list[str]:
    problems = []
    for given, tag, want in VERSION_CASES:
        with tempfile.TemporaryDirectory() as td:
            t = pathlib.Path(td)
            out, env_file = t / "output", t / "env"
            out.write_text("", encoding="utf-8")
            env_file.write_text("", encoding="utf-8")
            env = {**os.environ, "INPUT_VERSION": given, "GITHUB_REF_NAME": tag,
                   "GITHUB_OUTPUT": out.as_posix(), "GITHUB_ENV": env_file.as_posix()}
            try:
                r = subprocess.run([bash, "-e", "-o", "pipefail", "-c", script], cwd=str(t),
                                   env=env, capture_output=True, text=True, encoding="utf-8",
                                   errors="replace", timeout=60)
            except (OSError, subprocess.TimeoutExpired) as e:
                problems.append(f"could not run the resolve step: {e}")
                break
            exported = out.read_text(encoding="utf-8") + env_file.read_text(encoding="utf-8")
            label = f"version {given!r} / tag {tag!r}"
            if (t / "pwned").exists():
                problems.append(f"{label}: the payload EXECUTED inside the resolve step")
            if want is None:
                if r.returncode == 0 or exported:
                    problems.append(f"{label}: accepted (exit {r.returncode}, exported "
                                    f"{exported!r}) - it must be refused before export")
            elif r.returncode != 0 or exported != f"version={want}\nV={want}\n":
                problems.append(f"{label}: expected version={want} exported, got exit "
                                f"{r.returncode} and {exported!r}")
    return problems


# ------------------------------------------------------------------ self-test
GOOD_WF = """on: push
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - name: ok
        env:
          V: ${{ inputs.v }}
        run: |
          echo "$V"
  publish:
    if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')
    runs-on: ubuntu-latest
    steps:
      - run: gh release upload "$TAG" out/* --clobber
"""
BAD_EXPR = GOOD_WF.replace('echo "$V"', 'echo "${{ inputs.v }}"')
BAD_PUBLISH = GOOD_WF.replace("github.event_name == 'push' && ", "")
UNCHECKED_RESOLVE = ('V="${INPUT_VERSION:-$GITHUB_REF_NAME}"; V="${V#v}"\n'
                     'echo "version=$V" >> "$GITHUB_OUTPUT"\necho "V=$V" >> "$GITHUB_ENV"\n')


def self_test(bash: str | None) -> list[str]:
    problems = gate_prereq.self_test()
    if rule_expressions("good", GOOD_WF) or rule_publish("good", GOOD_WF):
        problems.append("a clean workflow was flagged")
    if not rule_expressions("bad", BAD_EXPR):
        problems.append("an expression inside a run block was not flagged")
    if not rule_publish("bad", BAD_PUBLISH):
        problems.append("a publish job without the push-only condition was not flagged")
    if bash is not None and not rule_version(UNCHECKED_RESOLVE, bash):
        problems.append("a resolve step that exports any string was accepted")
    return problems


def main() -> int:
    bash = find_bash()
    problems = self_test(bash)
    if problems:
        print("FAIL: check_workflows self-test - this gate cannot be trusted:")
        for p in problems:
            print(f"  {p}")
        return 1
    print("  self-test: the expression, publish and version rules each flag a planted defect")
    if "--self-test" in sys.argv[1:]:
        return 0

    files = sorted(WORKFLOWS.glob("*.yml"))
    if not files:
        print(f"FAIL: no workflow under {WORKFLOWS.relative_to(ROOT)} - nothing was checked")
        return 1
    templates = sorted(TEMPLATES.rglob("*.yml.tmpl"))
    found: list[str] = []
    blocks = 0
    for f in files + templates:
        rel = f.relative_to(ROOT).as_posix()
        try:
            text = f.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as e:
            found.append(f"{rel}: cannot be read as UTF-8 ({e})")
            continue
        blocks += len(run_blocks(text))
        found += rule_expressions(rel, text) + rule_publish(rel, text)

    script = step_script(RELEASE.read_text(encoding="utf-8"), RESOLVE_STEP) \
        if RELEASE.is_file() else None
    if script is None:
        found.append(f"release.yml has no `{RESOLVE_STEP}` step with a run block to test")
    elif bash is None:
        rc = gate_prereq.absent("bash", "the release version step was not executed",
                                "Install Git for Windows, or run this on macOS or Linux.",
                                gate_prereq.required(sys.argv))
        if rc:
            return rc
    else:
        found += [f"release.yml `{RESOLVE_STEP}`: {p}" for p in rule_version(script, bash)]

    for p in found:
        print(f"  FAIL  {p}")
    print(f"\n  {len(files)} workflow(s), {len(templates)} template(s), {blocks} run block(s): "
          f"{len(found)} problem(s).")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
