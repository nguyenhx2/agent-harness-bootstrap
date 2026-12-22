#!/usr/bin/env python3
"""The workflows must not run a string nobody checked, and only a tag push may publish.

Six rules over .github/workflows/*.yml. Every rule but 3 also covers the workflow templates the harness-bootstrap skill ships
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
  4. A step that may run under PowerShell names its env values as `$env:NAME`. On a Windows
     runner a step with no `shell:` runs in pwsh, where `$NAME` is an unset PowerShell variable:
     v1.24.0's Windows build ran `cargo build --target "$TARGET"` with an empty target and the
     release never published. So a step in a job that can run on Windows, or a step with
     `shell: pwsh|powershell`, must not write `$NAME` for a NAME its env declares, unless the step
     (or the job's or workflow's defaults) sets `shell: bash` or `shell: sh`.
  5. Every remote `uses:` is pinned to a full 40-character commit SHA. A tag or a branch can be
     moved to different code after it was reviewed. A local action (`./...`) needs no pin.
  6. Every workflow states a top-level `permissions:` block, never `write-all`. Without one the
     token gets the repository's default, which on older repositories can write everything.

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


STEP_HEAD = re.compile(r"^(?P<indent>\s*)- ")
ENV_KEY = re.compile(r"^\s+(?P<key>[A-Za-z_][A-Za-z0-9_]*):")
SHELL_KEY = re.compile(r"^\s+shell:\s*(?P<shell>\S+)")


def _block_keys(lines: list[str], head: int) -> set[str]:
    """Keys of the mapping that starts below lines[head] (an `env:` line)."""
    col = len(lines[head]) - len(lines[head].lstrip())
    keys: set[str] = set()
    for line in lines[head + 1:]:
        if line.strip() and len(line) - len(line.lstrip()) <= col:
            break
        m = ENV_KEY.match(line)
        if m and len(line) - len(line.lstrip()) > col:
            keys.add(m.group("key"))
    return keys


def _defaults_shell(text: str) -> str | None:
    """`defaults: run: shell:` in this text (a job's or the workflow's), if any."""
    m = re.search(r"^(\s*)defaults:\s*\n\1\s+run:\s*\n\1\s+\s+shell:\s*(\S+)", text, re.M)
    return m.group(2) if m else None


def rule_shell_env(rel: str, text: str) -> list[str]:
    problems = []
    head = text.split("\njobs:", 1)[0]
    wf_shell = _defaults_shell(head)
    for name, (_cond, body) in jobs(text).items():
        lines = body.splitlines()
        windows = bool(re.search(r"windows", "\n".join(
            l for l in lines if "runs-on" in l or "os:" in l or "windows-" in l), re.I))
        job_shell = _defaults_shell(body) or wf_shell
        job_env = set()
        for n, line in enumerate(lines):
            if re.match(r"^    env:\s*$", line):
                job_env |= _block_keys(lines, n)
        try:
            steps_at = next(n for n, l in enumerate(lines) if l.strip() == "steps:")
        except StopIteration:
            continue
        step_col = None
        starts = []
        for n in range(steps_at + 1, len(lines)):
            m = STEP_HEAD.match(lines[n])
            if m and (step_col is None or len(m.group("indent")) == step_col):
                step_col = len(m.group("indent"))
                starts.append(n)
        for i, start in enumerate(starts):
            step = lines[start:starts[i + 1] if i + 1 < len(starts) else len(lines)]
            shell = next((m.group("shell") for m in map(SHELL_KEY.match, step) if m), None) or job_shell
            if shell in ("bash", "sh"):
                continue
            if not (windows or shell in ("pwsh", "powershell")):
                continue
            env = set(job_env)
            for n, line in enumerate(step):
                if re.match(r"^\s+env:\s*$", line):
                    env |= _block_keys(step, n)
            script = "\n".join(sc for _, sc in run_blocks("\n".join(step)))
            for key in sorted(env):
                if re.search(r"\$\{?" + re.escape(key) + r"\b", script):
                    problems.append(f"{rel}: job `{name}` step {step[0].strip()[:60]!r} reads "
                                    f"`${key}` but may run under PowerShell, where that is an "
                                    f"unset variable - write `$env:{key}`, or set `shell: bash`")
    return problems


USES = re.compile(r"^\s*(?:-\s+)?uses:\s*[\"']?(?P<ref>[^\s\"'#]+)")
PINNED = re.compile(r"@[0-9a-f]{40}$")


def rule_pinned(rel: str, text: str) -> list[str]:
    out = []
    for n, line in enumerate(text.splitlines(), 1):
        m = USES.match(line)
        if m and not m.group("ref").startswith("./") and not PINNED.search(m.group("ref")):
            out.append(f"{rel}:{n}: `{m.group('ref')}` is not pinned to a full commit SHA")
    return out


def rule_permissions(rel: str, text: str) -> list[str]:
    if not re.search(r"(?m)^jobs:\s*$", text):
        return []                       # a GitLab template: no GitHub token to restrict
    out = []
    if not re.search(r"(?m)^permissions:", text):
        out.append(f"{rel}: no top-level `permissions:` block, so the token gets the "
                   "repository's default rights")
    if re.search(r"(?m)^\s*permissions:\s*write-all\b", text):
        out.append(f"{rel}: `permissions: write-all` - name the scopes the job needs")
    return out


def rule_all(rel: str, text: str) -> list[str]:
    """Every rule that reads one workflow's text (3 runs release.yml's own step instead)."""
    return [p for rule in (rule_expressions, rule_publish, rule_shell_env, rule_pinned,
                           rule_permissions) for p in rule(rel, text)]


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
WIN_GOOD = """on: push
jobs:
  binaries:
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest]
    steps:
      - name: Build
        shell: bash
        env:
          TARGET: ${{ matrix.target }}
        run: cargo build --target "$TARGET"
      - name: Check
        shell: pwsh
        env:
          TARGET: ${{ matrix.target }}
        run: Get-Item "out/$($env:TARGET)/x.exe"
"""
WIN_BAD = WIN_GOOD.replace("        shell: bash\n", "", 1)
PWSH_BAD = WIN_GOOD.replace('$($env:TARGET)', '$TARGET')
PIN_GOOD = """on: push
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: ./.github/actions/local
      - uses: actions/checkout@""" + "a" * 40 + """ # v5
"""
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
    if rule_shell_env("good", WIN_GOOD) or rule_shell_env("good", GOOD_WF):
        problems.append("a step that names its env the right way for its shell was flagged")
    if not rule_shell_env("bad", WIN_BAD):
        problems.append("`$TARGET` in a Windows step with no shell was not flagged")
    if not rule_shell_env("bad", PWSH_BAD):
        problems.append("`$TARGET` in a `shell: pwsh` step was not flagged")
    if rule_all("good", PIN_GOOD):
        problems.append("a pinned workflow with a permissions block was flagged")
    if not rule_pinned("bad", PIN_GOOD.replace("a" * 40, "v5")):
        problems.append("an action referenced by tag was not flagged")
    if not rule_permissions("bad", PIN_GOOD.replace("permissions:\n  contents: read\n", "")):
        problems.append("a workflow with no permissions block was not flagged")
    if not rule_permissions("bad", PIN_GOOD.replace("permissions:\n  contents: read",
                                                    "permissions: write-all")):
        problems.append("`permissions: write-all` was not flagged")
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
    print("  self-test: the expression, publish, shell-env, version, pin and permissions rules "
          "each flag a planted defect")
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
        found += rule_all(rel, text)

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
