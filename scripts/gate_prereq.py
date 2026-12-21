"""What a gate does when the external tool it shells out to is missing.

Several gates here run a tool that is not Python: node for mermaid, cargo for the scanner parity
check, shellcheck and PSScriptAnalyzer for the hook linters. A contributor without that tool should
still be able to run the rest of the suite, so locally a missing tool is a SKIP - printed loudly,
never silent. In CI the same skip would be a green tick over a check that never ran, which is the
failure .claude/rules/repo-invariants.md section 2 is about. So a run is REQUIRED when the workflow
passes `--require`, or when the environment says it is CI (`CI=true`, which every GitHub Actions
job sets), and there a missing tool fails the gate.

Stdlib only, imported by sibling scripts as `import gate_prereq` (the script's own directory is on
sys.path when it runs).
"""
from __future__ import annotations

import contextlib
import io
import os


def required(argv: list[str]) -> bool:
    """True when a missing prerequisite must fail the gate instead of skipping it."""
    if "--require" in argv:
        return True
    return os.environ.get("CI", "").strip().lower() in ("true", "1", "yes")


def absent(tool: str, consequence: str, install: str, require: bool) -> int:
    """Report a missing tool and return the exit code the gate should use.

    `consequence` completes "so ..." and names what was NOT checked; `install` says how to get it.
    """
    if require:
        print(f"FAIL: {tool} is not available, so {consequence}.")
        print(f"      This run requires it (--require, or CI=true). {install}")
        return 1
    print(f"SKIP: {tool} is not available, so {consequence}.")
    print(f"      {install} CI runs this gate with --require, where a missing {tool} fails.")
    return 0


def self_test() -> list[str]:
    """The policy itself must be able to answer both ways."""
    problems = []
    saved = os.environ.pop("CI", None)
    try:
        if required([]):
            problems.append("required() is true with no flag and no CI variable")
        if not required(["--require"]):
            problems.append("required() ignores --require")
        os.environ["CI"] = "true"
        if not required([]):
            problems.append("required() ignores CI=true")
    finally:
        os.environ.pop("CI", None)
        if saved is not None:
            os.environ["CI"] = saved
    with contextlib.redirect_stdout(io.StringIO()):
        if absent("x", "y", "z", require=True) != 1:
            problems.append("absent() does not fail a required run")
        if absent("x", "y", "z", require=False) != 0:
            problems.append("absent() fails an optional run instead of skipping it")
    return problems
