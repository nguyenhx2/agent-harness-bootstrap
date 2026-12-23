#!/usr/bin/env python3
"""Deterministic scaffolder for harness-bootstrap.

Copies asset files into a target repo, substituting {{VARS}} and resolving
conditional blocks. Never overwrites a file somebody edited unless --force.
What it wrote it knows from .claude/harness.json, the record every run keeps
(scaffold_engine.Record): a file that still matches its entry is UPDATED, one that
does not is a CONFLICT and stays, which is what brownfield reconciliation needs.
Entries listed in the target's
.claude/disabled.json (written by harness-toggle.py) are reported as
DISABLED and skipped, so a re-run never resurrects a toggled-off control.

All or nothing. A run first PLANS every file (destination, bytes, mode) and
VALIDATES the plan - unresolved variables in a path or a body, a destination
outside the target, two entries writing one path, a destination that is a
folder. Any problem refuses the run before a byte is written. A valid plan is
STAGED in a temporary folder inside the target, then APPLIED by renaming each
file into place. Every step is written to a journal in the staging folder
BEFORE it happens, so a failure or a Ctrl-C part-way rolls back what was moved,
and a run that was killed outright leaves the journal behind: the next run
refuses to touch the target until `--recover` has put every file back as it
was. A file that cannot be restored stays in the staging folder, never deleted,
and the run says where.

Stdlib only. No dependencies.

Usage:
    python scaffold.py --target <repo> --vars vars.json [--dry-run] [--force]
    python scaffold.py --target <repo> --vars vars.json --only claude/rules
    python scaffold.py --target <repo> --recover     # undo a run that was interrupted
    python scaffold.py --target <repo> --vars vars.json --prune gh_sync,gh_sync_ci
        # turn flags off in an existing harness (the flags already removed from vars.json):
        # a normal run that also deletes the unedited files only those flags installed

A change of roster (`--prune team_pack`, or `team_pack` / `split_review` added) moves every seat and
every file that names one, or nothing: the plan is tried on a copy first, and when harness-check
would report anything the run prints what to resolve and writes nothing (roster.py).

Pipeline gates (flag `ci`): after the files are written and harness-check passes, the installed
.claude/scripts/gates.py runs `check` (every stack in .claude/gates.json has a CI job) and
`prove --fail-on dead` (each gate passes on the tree and fails with its known-bad fixture planted).
A gate that cannot be made to fail is DEAD and fails the run; a gate whose tool is not installed
here is reported SKIP, and the weekly prove job in CI proves it instead.

vars.json shape:
    {
      "vars":  { "PROJECT_NAME": "acme", "DEFAULT_BRANCH": "main", ... },
      "flags": ["ui", "db", "posix"]
    }
  Purpose profiles are flags too - purpose_code, purpose_research, purpose_strategy,
  purpose_docs - and combine ("flags": ["purpose_code", "purpose_docs", ...]). Naming none
  means purpose_code (see PURPOSE_FLAGS), so a vars.json written before profiles existed
  scaffolds exactly what it always did.

Per-module CLAUDE.md (optional "modules" key in vars.json):
    "modules": [{"path": "src/billing", "owner": "billing-dev",
                 "invariants": "- amounts are integer cents", "commands": "- npm test -- billing"}]
  Each entry renders assets/root/module-CLAUDE.md into <path>/CLAUDE.md - loaded by Claude Code
  only when it reads files there, so module guidance costs nothing in other sessions. An existing
  CLAUDE.md at that path is never overwritten, not even with --force, and a rendered file over
  MODULE_CLAUDE_MAX_LINES fails the run before anything is written.

Template syntax inside asset files:
    {{VAR_NAME}}                       -> substituted from vars
    {{#IF_UI}} ... {{/IF_UI}}          -> kept only if flag "ui" is set
    {{^IF_UI}} ... {{/IF_UI}}          -> kept only if flag "ui" is NOT set

Manifest (assets/manifest.json) entries:
    {"src": "claude/rules/frontend.md", "dest": ".claude/rules/frontend.md",
     "when": ["ui"], "subst": true, "mode": "644"}
  - "when" is an AND over flags; omit for unconditional.
  - "when_any" is an OR over flags.
  - "when_not" skips the entry if ANY listed flag is set (e.g. the split
    merged reviewer carries "when_not": ["split_review"]).
  - "subst": false copies bytes verbatim (use for anything containing literal braces).
  - "teardown": [args] - `--prune` runs `python <dest> <args> --target <repo>` before deleting an
    unedited script, so the runtime state it wrote leaves with it (gh-sync.py: `forget`).
  - "park": {"event", "matcher", "hook", "reason"} ships an OPT-IN hook parked: its file goes to
    .claude/disabled/hooks/ and .claude/disabled.json gains the entry harness-toggle.py would
    have written, so `harness-toggle.py enable hook/<name>` registers it exactly. A harness that
    already runs the hook (its file is in .claude/hooks/) keeps it there, updated in place.

Flag validation: flags are checked against the closed set below and the run
fails (exit 1) on an unknown name, a missing or doubled OS flag, or a
contradictory combination (light with tdd/ddd; tdd/unit/e2e without tests).
HOOK_START, HOOK_EXT and HOOK_END (and HOOK_RUNNER, which older versions used)
are DERIVED from the OS flag (windows -> powershell/ps1, posix -> bash/sh); a
conflicting value in vars.json is an error, not an override - the hook flavor and
its registration must never disagree. With
`mixed_os` (a team on more than one OS) both hook flavors are installed and
every hook is registered through .claude/hooks/launcher.bash, which runs the
.ps1 twin under Git Bash on Windows and the .sh file everywhere else.

PY is the interpreter every generated command, rule and hook message names
(`{{PY}} .claude/scripts/task.py ...`). vars.json may pin it (python3, python or
py -3, optionally with a minor version); otherwise it is DETECTED here by
running each candidate for the OS flag in turn, and the first that is Python 3
wins. On another OS than the flag's (CI, a scaffold for someone else's
machine) nothing can be probed and the flavor's default is used.

Shared engine: the plan/validate/stage/apply/journal/recover code and the template syntax live in
scaffold_engine.py beside this file. That file is GENERATED here from shared/scaffold_engine.py by
scripts/build_plugins.py, and spec-builder/scripts/scaffold.py runs the same one. Edit the source
under shared/, never the copy.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

# The engine both skills share lives in scaffold_engine.py, generated into this folder from
# shared/scaffold_engine.py by scripts/build_plugins.py. It is a sibling file, so the skill stays
# self-contained when installed alone.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from scaffold_engine import (  # noqa: E402,F401  (re-exported: tests and tools reach them here)
    BLOCK_RE, EXEC_BITS, JOURNAL, RECORD, VAR_RE, Planned, Record, ScaffoldError, digest,
    record_key, resolve_blocks, rollback, skill_version, substitute, verbatim_payload, within,
)
import roster  # noqa: E402
import scaffold_engine as _engine  # noqa: E402

SKILL = "harness-bootstrap"
STAGE_PREFIX = ".harness-bootstrap-stage-"


def apply_plan(plan: list[Planned], target: Path) -> None:
    """All or nothing: stage, journal, apply, roll back on failure (see scaffold_engine.py)."""
    _engine.apply_plan(plan, target, STAGE_PREFIX)


def leftover_stages(target: Path) -> list[Path]:
    return _engine.leftover_stages(target, STAGE_PREFIX)


def recover(target: Path) -> int:
    """--recover: roll back every interrupted run found in `target`."""
    return _engine.recover(target, STAGE_PREFIX)


# The closed flag set. Keep in sync with assets/manifest.json's schema comment,
# SKILL.md, and reference/intake.md - the auditors check all four agree.
#
# The target_* flags record which OTHER tools the harness must run in.
# There is deliberately no target_claude: the harness is GENERATED for Claude Code
# and the others are ports of that output, so "Cursor only" is not a state this
# scaffolder can produce. They gate nothing in the manifest on purpose - what they
# buy is persistence. Intake used to ask which tools to port to and throw the
# answer away, so /harness-update's re-port step had nothing to consult and had to
# re-derive it from the tree - which no longer works, because Cursor reads
# .claude/ and CLAUDE.md natively.
KNOWN_FLAGS = {
    "ui", "db", "db_engineer", "db_seeder", "ai", "audit", "tdd", "ddd",
    "light", "unit", "e2e", "tests", "deploy_ask", "long", "solo_review", "split_review", "team_pack",
    "windows", "posix", "terse", "rtk", "hooks_strict", "pr_cli", "target_cursor",
    "target_codex", "target_antigravity", "target_opencode", "purpose_code", "purpose_research", "purpose_strategy", "purpose_docs",
    "merge_gate", "gh_sync", "gh_sync_ci", "mixed_os",
    "ci", "ci_github", "ci_gitlab", "ci_deploy", "ci_ts", "ci_py", "ci_go", "ci_rust",
}

# Purpose profiles. A profile is an ordinary flag, so it gates manifest entries and template blocks
# with no second mechanism, and they combine (`purpose_code` + `purpose_docs`). A vars.json naming
# no profile gets `purpose_code`: every harness scaffolded before profiles existed was a code
# harness, and re-running /harness-update on one must not quietly drop its dev, test and review
# seats.
PURPOSE_FLAGS = ("purpose_code", "purpose_research", "purpose_strategy", "purpose_docs")
# Flags that describe code: a stack, a test suite, a methodology, a code review gate, the merge
# seat. On a repo with no `purpose_code` they would field seats with nothing to work on, so they
# are refused rather than ignored. `ui` is not here: a docs repo can have a brand and a site.
CODE_ONLY = {"db", "db_engineer", "db_seeder", "ai", "tdd", "ddd", "light", "unit", "e2e",
             "tests", "solo_review", "split_review", "merge_gate",
             "ci", "ci_github", "ci_gitlab", "ci_deploy", "ci_ts", "ci_py", "ci_go", "ci_rust"}
# Pipeline gates (`ci`): the CI renderings and the per-stack gate sets need the gates themselves.
CI_PARTS = ("ci_github", "ci_gitlab", "ci_deploy", "ci_ts", "ci_py", "ci_go", "ci_rust")
# Derived, never written in vars.json: `checker` is set whenever a non-code purpose is, because
# every non-code purpose shares the one read-only `checker` seat. Deriving it keeps "is a checker
# fielded" a single question for the manifest and the templates instead of an OR over three flags.
DERIVED_FLAGS = {"checker"}


def effective_flags(flags: set[str]) -> set[str]:
    """-> the flag set the scaffolder acts on: the given flags plus the derived ones."""
    out = set(flags)
    if "mixed_os" in out:
        out |= {"windows", "posix"}          # both hook flavors ship; the launcher picks one
    if not out & set(PURPOSE_FLAGS):
        out.add("purpose_code")
    if out & {"purpose_research", "purpose_strategy", "purpose_docs"}:
        out.add("checker")
    # `split_review` alone decides between the merged `reviewer` and the two separate review seats.
    # The templates ask for the merged one as `solo_review`, so it is derived; written in vars.json
    # it says nothing more.
    out.discard("solo_review")
    if "purpose_code" in out and "split_review" not in out:
        out.add("solo_review")
    return out


# A per-module CLAUDE.md is read whenever a file in that module is, so it is paid for on every
# such read. It carries the owner, the scope, local invariants and local commands - nothing the
# root files already say - and this budget keeps it that small.
MODULE_CLAUDE_MAX_LINES = 40


def module_problems(modules: object) -> list[str]:
    """-> problems with the vars.json "modules" list itself (shape and path safety)."""
    if modules is None:
        return []
    if not isinstance(modules, list):
        return ['"modules" must be a list of {"path", ...} objects']
    out: list[str] = []
    for i, m in enumerate(modules):
        path = str(m.get("path", "")).replace("\\", "/").strip("/") if isinstance(m, dict) else ""
        if not path:
            out.append(f"modules[{i}] needs a non-empty \"path\"")
        elif path.startswith(("/", "~")) or ":" in path or ".." in path.split("/") \
                or path.split("/")[0] in (".claude", ".git", "docs"):
            out.append(f"modules[{i}].path `{path}` must be a relative module path inside the repo, "
                       "outside .claude/, .git/ and docs/")
    return out


def render_module_claude(template: str, module: dict, flags: set[str]) -> str:
    path = str(module["path"]).replace("\\", "/").strip("/")
    values = {
        "MODULE_NAME": str(module.get("name") or path.rsplit("/", 1)[-1]),
        "MODULE_PATH": path + "/",
        "MODULE_OWNER": str(module.get("owner") or "main session"),  # no dev seat by default
        "MODULE_INVARIANTS": str(module.get("invariants") or "- None recorded yet. Add one when a "
                                 "rule holds here and nowhere else."),
        "MODULE_COMMANDS": str(module.get("commands") or "- The root commands apply unchanged."),
    }
    body, _ = substitute(resolve_blocks(template, flags), values, "module-CLAUDE.md")
    return body


# OS flag -> the derived hook runner/extension vars. The flavor of the shipped
# hook files and the commands registered in settings.json must never disagree;
# deriving both from one flag makes the mismatch unrepresentable.
#
# A registration is {{HOOK_START}}.claude/hooks/<name>.{{HOOK_EXT}}{{HOOK_END}}, JSON-escaped here
# because it lands inside a JSON string. Claude Code runs a hook in the session's CURRENT directory,
# so the path starts from CLAUDE_PROJECT_DIR; a relative one is "not found" once the session has
# moved into a subfolder. The bash form reads the exported variable and falls back to the current
# directory when a tool does not set it. The Windows form is the exact placeholder the hooks
# reference gives, which works in both shells that may run it: Git Bash expands it, and without Git
# Bash Claude Code rewrites it to PowerShell's ${env:...}. A `:-.` fallback would break the second.
# HOOK_RUNNER is no longer used by a template of this version. It stays derived because vars.json
# files hold it and an older version's templates are rendered with it to recognise unedited files.
OS_DERIVED = {
    "windows": {
        "HOOK_RUNNER": "powershell -NoProfile -ExecutionPolicy Bypass -File",
        "HOOK_START": r'powershell -NoProfile -ExecutionPolicy Bypass -File \"${CLAUDE_PROJECT_DIR}/',
        "HOOK_EXT": "ps1",
        "HOOK_END": r'\"',
    },
    "posix": {
        "HOOK_RUNNER": "bash",
        "HOOK_START": r'bash \"${CLAUDE_PROJECT_DIR:-.}/',
        "HOOK_EXT": "sh",
        "HOOK_END": r'\"',
    },
    # Both flavors are installed and every registration names the .sh file through the launcher,
    # so one settings.json serves the whole team. The launcher is `.bash`, not `.sh`: every
    # scanner takes the first `hooks/<name>.sh` in a command as the hook's name.
    "mixed_os": {
        "HOOK_RUNNER": "bash .claude/hooks/launcher.bash",
        "HOOK_START": r'bash \"${CLAUDE_PROJECT_DIR:-.}/.claude/hooks/launcher.bash\" ',
        "HOOK_EXT": "sh",
        "HOOK_END": "",
    },
}

# The interpreter the generated text names. Candidates in the order they are tried, per OS flag.
# Windows: `python` when it really runs (the Microsoft Store alias does not, so it is skipped),
# then the py launcher, which python.org installs even when "Add to PATH" was left unticked.
# macOS and Debian ship no `python`, so posix tries `python3` first.
PY_CANDIDATES = {"windows": ("python", "py -3", "python3"), "posix": ("python3", "python")}
PY_DEFAULT = {"windows": "python", "posix": "python3"}
PY_PATTERN = re.compile(r"^(?:python(?:3(?:\.\d+)?)?|py -3(?:\.\d+)?)$")
PY_PROBE = "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)"


def py_runs(cmd: str) -> bool:
    """True when `cmd` (one word, or `py -3`) starts a Python 3.8 or newer on this machine."""
    argv = cmd.split()
    exe = shutil.which(argv[0])
    if exe is None:
        return False
    try:
        r = subprocess.run([exe, *argv[1:], "-c", PY_PROBE], capture_output=True, timeout=30)
    except (OSError, subprocess.SubprocessError):
        return False
    return r.returncode == 0


def resolve_py(supplied: object, os_flag: str) -> tuple[str, str]:
    """-> (interpreter, how it was chosen). Raises ScaffoldError on an unusable pinned value."""
    if supplied is not None:
        value = str(supplied).strip()
        if not PY_PATTERN.match(value):
            raise ScaffoldError(f"vars.json sets PY={supplied!r}; use python3, python or py -3 "
                                "(a minor version may follow, e.g. python3.12 or py -3.12)")
        return value, "pinned in vars.json"
    here = "windows" if os.name == "nt" else "posix"
    if here != os_flag:
        return PY_DEFAULT[os_flag], (f"the {os_flag} default: this machine is not {os_flag}, so "
                                     "nothing was probed")
    for cand in PY_CANDIDATES[os_flag]:
        if py_runs(cand):
            return cand, "detected: the first candidate that runs Python 3 here"
    return PY_DEFAULT[os_flag], (f"the {os_flag} default: none of "
                                 f"{', '.join(PY_CANDIDATES[os_flag])} ran Python 3 here")


def validate_flags(raw: set[str]) -> list[str]:
    """-> list of human-readable problems; empty means the flag set is sane.

    `raw` is the set as written in vars.json. Derived flags are computed here, so a check that
    depends on the default purpose sees it, and a derived flag written by hand is refused.
    """
    problems: list[str] = []
    written = sorted(raw & DERIVED_FLAGS)
    if written:
        problems.append(f"{', '.join(written)} is derived (from the purpose flags) and must not "
                        "be written in vars.json.")
    flags = effective_flags(raw - DERIVED_FLAGS)
    unknown = sorted(flags - KNOWN_FLAGS - DERIVED_FLAGS)
    if unknown:
        problems.append(
            f"unknown flag(s): {', '.join(unknown)}. "
            f"Valid flags: {', '.join(sorted(KNOWN_FLAGS))}")
    os_flags = raw & {"windows", "posix"}      # as written: mixed_os derives the second one
    if len(os_flags) != 1:
        problems.append(
            "exactly one of 'windows' or 'posix' is required "
            f"(got: {', '.join(sorted(os_flags)) or 'neither'}). "
            "Without it the hooks never register and every guardrail is dead.")
    if "light" in flags and (flags & {"tdd", "ddd"}):
        problems.append("'light' contradicts 'tdd'/'ddd': lightweight means no "
                        "methodology rule. Drop one side.")
    for f in ("tdd", "unit", "e2e"):
        if f in flags and "tests" not in flags:
            problems.append(f"'{f}' requires 'tests' (tests is the derived "
                            "master switch; intake sets it whenever unit or "
                            "e2e is chosen).")
    if "purpose_code" not in flags:
        stray = sorted(flags & CODE_ONLY)
        if stray:
            problems.append(f"{', '.join(stray)} describe code, but the purpose set "
                            f"({', '.join(sorted(flags & set(PURPOSE_FLAGS)))}) has no "
                            "'purpose_code'. Add 'purpose_code' for a mixed repo, or drop them.")
    if "merge_gate" in flags and "team_pack" not in flags:
        problems.append("'merge_gate' requires 'team_pack': merge-manager is a seat of the opt-in "
                        "team pack. Add 'team_pack', or drop 'merge_gate' - without the seat the "
                        "user merges. Moving an older harness to the lean roster: remove it from "
                        "vars.json and run with --prune team_pack,merge_gate.")
    if "gh_sync" in flags and "pr_cli" not in flags:
        problems.append("'gh_sync' requires 'pr_cli': GitHub Projects sync is offered only on "
                        "GitHub with gh installed and authenticated.")
    if "gh_sync_ci" in flags and "gh_sync" not in flags:
        problems.append("'gh_sync_ci' requires 'gh_sync'.")
    stray = [f for f in CI_PARTS if f in flags and "ci" not in flags]
    if stray:
        problems.append(f"{', '.join(stray)} require 'ci' (the pipeline gates they render or "
                        "extend).")
    if {"ci_github", "ci_gitlab"} <= flags:
        problems.append("'ci_github' and 'ci_gitlab' are exclusive: the gates are rendered for "
                        "the one platform the repository is on.")
    if "ci_deploy" in flags and "ci_github" not in flags:
        problems.append("'ci_deploy' requires 'ci_github': the manual deploy workflow is a "
                        "GitHub Actions workflow_dispatch job.")
    return problems


# A command variable the intake left unset ("none", "none (manual)", "-", "n/a", or empty).
# settings.json lists each command as Bash(<cmd>:*), so an unset one rendered as Bash(none:*) in
# the allow and deny lists: a rule for a command that does not exist, which reads as configured.
UNSET_CMD = re.compile(r"^\s*(?:|-|n/?a|none(?:\b.*)?)\s*$", re.I)
BASH_RULE = re.compile(r"^Bash\((?P<cmd>.*?)(?::\*)?\)$")


def drop_unset_commands(body: str) -> str:
    """-> settings.json text without the permission rules whose command is unset."""
    try:
        data = json.loads(body)
    except json.JSONDecodeError:
        return body  # an invalid file is reported by the hook-registration check, not here
    perms = data.get("permissions")
    if not isinstance(perms, dict):
        return body
    dropped = False
    for key in ("allow", "deny", "ask"):
        rules = perms.get(key)
        if not isinstance(rules, list):
            continue
        kept = [r for r in rules if not (isinstance(r, str) and (m := BASH_RULE.match(r))
                                         and UNSET_CMD.match(m.group("cmd")))]
        dropped |= len(kept) != len(rules)
        perms[key] = kept
    return json.dumps(data, indent=2, ensure_ascii=False) + "\n" if dropped else body


def wanted(entry: dict, flags: set[str]) -> bool:
    need_all = entry.get("when") or []
    need_any = entry.get("when_any") or []
    need_none = entry.get("when_not") or []
    if need_all and not set(need_all).issubset(flags):
        return False
    if need_any and not (set(need_any) & flags):
        return False
    if need_none and (set(need_none) & flags):
        return False
    return True


def finish(dest_rel: str, body: str) -> str:
    """The one rendering step that is not template syntax."""
    return drop_unset_commands(body) if dest_rel == ".claude/settings.json" else body


def render_payload(entry: dict, assets: Path, flags: set[str], variables: dict,
                   dest_rel: str) -> tuple[bytes, set[str]]:
    """-> (the bytes the scaffolder writes for `entry` under `flags`, the variables it lacks)."""
    src = assets / entry["src"]
    if not src.is_file():
        raise ScaffoldError(f"manifest points at a missing asset: {src}")
    if not entry.get("subst", True):
        return verbatim_payload(src), set()
    try:
        raw = src.read_text(encoding="utf-8")
    except UnicodeDecodeError as e:
        raise ScaffoldError(f"asset {entry['src']} is not UTF-8 text ({e.reason} at byte "
                            f"{e.start}); mark it \"subst\": false to copy it verbatim")
    body, missing = substitute(resolve_blocks(raw, flags), variables, entry["src"])
    return (body if missing else finish(dest_rel, body)).encode("utf-8"), missing


# Files an earlier version installed that this one no longer ships: path -> why. The scaffolder
# never deletes them: the user may have edited the file, and commands or hooks they edited may
# still call it. Each run reports what is left and who still names it.
RETIRED = {
    ".claude/scripts/harness-graph.py":
        "`harness-view scan` is now the only writer of .claude/state/harness-graph.json, and no "
        "shipped file reads that graph",
}
# Where a mention of a retired file can live: what the AI tools load as instructions or run.
RETIRED_SEARCH = (".claude", ".cursor", ".codex", "AGENTS.md", "CLAUDE.md")


def retired_report(target: Path) -> list[str]:
    """-> the lines telling the user what a retired file left behind ([] when nothing did)."""
    out: list[str] = []
    for rel, why in RETIRED.items():
        stem = rel.rsplit("/", 1)[-1].rsplit(".", 1)[0]
        users: list[str] = []
        for top in RETIRED_SEARCH:
            base = target / top
            files = [base] if base.is_file() else sorted(base.rglob("*")) if base.is_dir() else []
            for f in files:
                name = f.relative_to(target).as_posix()
                # state/ is run history and derived files, worktrees/ holds other checkouts, and
                # references/ is data harness-view reads (its graph-write operation names the
                # graph file it writes).
                if name == rel or name.startswith((".claude/state/", ".claude/worktrees/",
                                                   ".claude/references/")):
                    continue
                if f.is_file() and stem.encode() in f.read_bytes():
                    users.append(name)
        present = (target / rel).is_file()
        if not present and not users:
            continue
        out.append(f"  {rel}: {'still here' if present else 'already deleted'} - {why}.")
        if users:
            out.append(f"    still named by: {', '.join(users)}")
            out.append("    Merge the new version of each (see CONFLICT above), or drop the lines.")
        if present:
            out.append("    Nothing was deleted. Delete it, and any .claude/state/harness-graph.json "
                       "you do not use with harness-view, once nothing names it.")
    return out


def pruned_flags(given: str, written: set[str]) -> set[str]:
    """-> the flags --prune names. Raises when one is unknown or still in vars.json."""
    listed = {f.strip().lower() for f in given.split(",") if f.strip()}
    unknown = sorted(listed - KNOWN_FLAGS)
    if unknown:
        raise ScaffoldError(f"--prune names unknown flag(s): {', '.join(unknown)}")
    still = sorted(listed & written)
    if still:
        raise ScaffoldError(f"{', '.join(still)} still set in vars.json; remove the flag(s) first, "
                            "then prune what they installed.")
    return listed


def teardown(entry: dict, dest: Path, target: Path, dry_run: bool) -> bool:
    """Before a script goes, let it remove the runtime state it wrote. -> whether it could."""
    r = subprocess.run([sys.executable, str(dest), *entry["teardown"], "--target", str(target)]
                       + (["--dry-run"] if dry_run else []),
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    for line in (r.stdout + r.stderr).splitlines():
        print(f"  {dest.name}: {line.strip()}")
    return r.returncode == 0


def values_hint(was: dict[str, str], now: dict, files: set[str]) -> str:
    """What to do about files that differ from the old release's text only in a value."""
    if not files:
        return ""
    def say(v: str) -> str:
        return f"a block of {len(v.splitlines())} lines" if "\n" in v else f"`{v}`"
    return "\n".join(
        ["  Nobody needs to have edited these files. They are what the earlier release wrote, with",
         "  other values than vars.json holds now:"]
        + [f"    {k}: {say(v)} in the files, {say(str(now.get(k, '')))} in vars.json"
           for k, v in sorted(was.items())]
        + [f"    in {f}" for f in sorted(files)]
        + ["  If you changed vars.json since the last run: put the old values back, run once so the",
           "  files get a record, then change them and run again. If you changed the files by hand,",
           "  change vars.json to match. Delete none of them for this."])


def refuse_move(found: list, rows: list[str], leaving: list[str], edited: dict[str, str],
                command: str, recorded: bool, hint: str) -> None:
    """The plan would not end in a harness that hangs together: say what to resolve, in order."""
    print("\nNOTHING CHANGED. This move would leave a harness whose parts do not agree. Resolve "
          "these, then run the same command again:")
    if hint:
        print(f"\n  First, before anything below:\n{hint}")
    if rows:
        print("\n  Rows in vars.json (ROUTING_TABLE / AGENT_ROSTER_TABLE) that name a seat the new "
              "roster does not have. Name who does the work now:")
        for row in rows:
            print(f"    {row}")
        if not recorded:
            print(f"    First run `{command}` once as vars.json is now, so the files get a record; "
                  "after that a changed row is not taken for your edit.")
    if leaving:
        print("\n  Files you edited that the new roster does not have. Copy what you added to where "
              "it belongs (reference/roster.md, \"Where a folded seat's work went\"), then delete each:")
        for rel in sorted(leaving):
            print(f"    git rm {rel}")
    named = {f.file for f in found}
    for rel in sorted(edited.keys() & named):
        print(f"\n  {rel} differs from what the scaffolder wrote, so it was not replaced. Change "
              "these lines by hand:")
        for f in found:
            if f.file == rel:
                print(f"    {rel}:{f.line or 1} {f.message}")
        print(f"    or take the shipped text:  {command} --only {edited[rel]} --force")
    rest = [f for f in found if f.file not in edited and f.file not in leaving]
    if rest:
        print("\n  What harness-check would report as well:")
        for f in rest:
            where = (" (the ROUTING_TABLE of vars.json, which that file is written from)"
                     if f.check == "routing" and f.file == "AGENTS.md" else "")
            print(f"    {f.file or '-'}:{f.line or 1} {f.message} - {f.fix}{where}")


def main() -> int:
    ap = argparse.ArgumentParser(description="Scaffold an agent harness into a repo.")
    ap.add_argument("--target", required=True, type=Path, help="repo root to write into")
    ap.add_argument("--vars", type=Path, help="path to vars.json (required unless --recover)")
    ap.add_argument("--assets", type=Path, default=None, help="assets dir (default: ../assets)")
    ap.add_argument("--only", default=None, help="only process entries whose src starts with this")
    ap.add_argument("--dry-run", action="store_true", help="report actions, write nothing")
    ap.add_argument("--force", action="store_true", help="overwrite CONFLICT files")
    ap.add_argument("--recover", action="store_true",
                    help="undo a run that was interrupted part-way, then exit")
    ap.add_argument("--prune", default=None, metavar="FLAG[,FLAG]",
                    help="remove what these flags installed (already removed from vars.json)")
    args = ap.parse_args()
    if args.recover:
        return recover(args.target.resolve())
    if args.vars is None:
        ap.error("--vars is required (unless --recover)")
    interrupted = [p for p in leftover_stages(args.target.resolve()) if (p / JOURNAL).is_file()]
    if interrupted:
        print(f"FAIL: an earlier run was interrupted part-way and left {len(interrupted)} "
              f"journal(s) in {args.target}: {', '.join(p.name for p in interrupted)}. Nothing "
              f"was written. Run `scaffold.py --target {args.target} --recover` to put every "
              f"file back as it was before that run, then run this again.", file=sys.stderr)
        return 1

    assets = (args.assets or Path(__file__).resolve().parent.parent / "assets").resolve()
    manifest_path = assets / "manifest.json"
    if not manifest_path.is_file():
        raise ScaffoldError(f"manifest not found: {manifest_path}")

    try:
        cfg = json.loads(args.vars.read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise ScaffoldError(f"vars file not found: {args.vars}")
    except UnicodeDecodeError as e:
        raise ScaffoldError(f"{args.vars} is not UTF-8 text ({e.reason} at byte {e.start})")
    except json.JSONDecodeError as e:
        raise ScaffoldError(f"{args.vars} is not valid JSON: {e}")
    if not isinstance(cfg, dict):
        raise ScaffoldError(f"{args.vars} must be a JSON object with \"vars\" and \"flags\"")
    variables = cfg.get("vars", {})
    raw = cfg.get("flags", [])
    if not isinstance(variables, dict):
        raise ScaffoldError(f'{args.vars}: "vars" must be an object of NAME -> value')
    if not isinstance(raw, list) or not all(isinstance(f, str) for f in raw):
        raise ScaffoldError(f'{args.vars}: "flags" must be a list of strings')
    raw_flags: set[str] = {f.lower() for f in raw}
    target = args.target.resolve()
    record = Record(target, SKILL, skill_version(assets))
    if record.refusal():
        print(record.refusal(), file=sys.stderr)
        return 1
    if record.unreadable:
        print(f"WARNING: {record.note()}")
    # The roster the harness was built with. A roster flag it has and vars.json lacks is kept:
    # seats leave only with --prune.
    given = set(raw_flags)
    pruning = pruned_flags(args.prune or "", given)
    before = roster.previous_roster(target, record.flags)
    if "team_pack" in pruning:           # lean is one reviewer and no merge seat, unless
        pruning |= (before or set()) - given                             # vars.json asks
    kept_roster = (before or set()) - given - pruning
    raw_flags = (given | kept_roster) - {"solo_review"}
    moving = before is not None and before != raw_flags & roster.ROSTER_FLAGS

    problems = validate_flags(raw_flags)
    if problems:
        print("FAIL: invalid flag set in vars.json:", file=sys.stderr)
        for p in problems:
            print(f"  - {p}", file=sys.stderr)
        return 1
    flags: set[str] = effective_flags(raw_flags)

    # HOOK_* are derived from the OS flag (see docstring). The flag as written:
    # mixed_os adds the other one to `flags`, and the registration then goes through the launcher.
    if "solo_review" in given:
        print("Note: `solo_review` does nothing since 2.0 and can go: one merged reviewer is the "
              "default, and `split_review` asks for two.")
    if kept_roster:
        names = ", ".join(f"`{f}`" for f in sorted(kept_roster))
        prune_arg = ("team_pack" if "team_pack" in kept_roster else ",".join(sorted(kept_roster)))
        if "merge_gate" in given:
            prune_arg += ",merge_gate"
        print(f"Roster kept: this harness was built with {names}, which vars.json does not say, so "
              f"this run treats it as set and changes no seat. Add {names} to its flags to record "
              "that. To move to the lean roster (one reviewer) instead, "
              + ("remove `merge_gate` from vars.json and " if "merge_gate" in given else "")
              + f"run again with `--prune {prune_arg}`.")
    os_flag = "windows" if "windows" in raw_flags else "posix"
    runner_flag = "mixed_os" if "mixed_os" in flags else os_flag
    for key, derived in OS_DERIVED[runner_flag].items():
        supplied = variables.get(key)
        if supplied is not None and supplied != derived:
            print(f"FAIL: vars.json sets {key}={supplied!r} but flag "
                  f"'{runner_flag}' requires {derived!r}. Remove the var or fix "
                  "the flag - a mismatched hook flavor never fires.",
                  file=sys.stderr)
            return 1
        variables[key] = derived
    variables["PY"], py_how = resolve_py(variables.get("PY"), os_flag)
    print(f"Interpreter: {variables['PY']} ({py_how}). Every generated command names it; pin it "
          f"with \"PY\": \"{variables['PY']}\" in vars.json so an update renders the same.")

    try:
        manifest: list[dict] = json.loads(manifest_path.read_text(encoding="utf-8"))["files"]
    except (ValueError, KeyError, TypeError) as e:
        raise ScaffoldError(f"{manifest_path} is not a valid manifest: {type(e).__name__}: {e}")

    if "gh_sync" in flags and variables.get("GIT_PLATFORM", "GitHub") != "GitHub":
        print(f"FAIL: 'gh_sync' mirrors the board to GitHub Projects, but GIT_PLATFORM is "
              f"{variables.get('GIT_PLATFORM')!r}.", file=sys.stderr)
        return 1
    for flag, platform in (("ci_github", "GitHub"), ("ci_gitlab", "GitLab")):
        if flag in flags and variables.get("GIT_PLATFORM") != platform:
            print(f"FAIL: '{flag}' renders the gates for {platform}, but GIT_PLATFORM is "
                  f"{variables.get('GIT_PLATFORM')!r}.", file=sys.stderr)
            return 1
    if "ci_deploy" in flags and UNSET_CMD.match(str(variables.get("DEPLOY_CMD", ""))):
        print("FAIL: 'ci_deploy' renders a manual deploy workflow, but DEPLOY_CMD is unset "
              f"({variables.get('DEPLOY_CMD')!r}).", file=sys.stderr)
        return 1
    # What the harness on disk was installed under, and who may be on the roster after this run.
    on = effective_flags((raw_flags - roster.ROSTER_FLAGS) | (before or set()) | pruning)
    old_flags = (effective_flags(record.flags - DERIVED_FLAGS) if record.flags is not None
                 else on if before is not None else set())

    def leaves(entry: dict) -> bool:
        """Did a flag this run turns off, or a roster it moves away from, install this entry?"""
        return (bool(args.prune) or moving) and wanted(entry, on) and not wanted(entry, flags)

    shipped = {Path(e["src"]).stem: e for e in manifest if e["src"].startswith("claude/agents/")}
    have = roster.seat_files(target)
    active = roster.seat_files(target, parked=False)

    def no_entry(seat: str) -> bool:
        """Did an earlier run find this seat gone? (Only a full run's record can say.)"""
        return record.flags is not None and record_key(shipped[seat]["dest"]) not in record.files

    # A seat that was already on this roster and is not there was retired by the team. With no
    # active seat at all the folder was lost: what was there last comes back, and a review seat in
    # any case, because a harness must not lose its gate that way.
    retired_seats = {s for s, e in shipped.items() if wanted(e, flags) and wanted(e, old_flags)
                     and s not in have and args.only != e["src"] and (active or no_entry(s))}
    if not active and not any(s in have or wanted(e, flags) and s not in retired_seats
                              for s, e in shipped.items() if s in roster.REVIEW_SEATS):
        retired_seats -= set(roster.REVIEW_SEATS)
    absent = {s for s, e in shipped.items()
              if s in retired_seats or not wanted(e, flags) and (s not in have or leaves(e))}
    gate = tuple(s for s in roster.REVIEW_SEATS if s not in absent)
    as_given = dict(variables)
    table_rows: list[str] = []
    for key, fit in (("AGENT_ROSTER_TABLE", roster.roster_table),
                     ("ROUTING_TABLE", roster.routing_table)):
        if key in variables:
            text = str(variables[key])
            variables[key], unclear = fit(text, absent, gate)
            table_rows += unclear
            if variables[key] != text:
                print(f"{key}: rows that name a seat this roster does not have were rewritten "
                      "for the generated files (vars.json is unchanged).")

    known: dict[str, set[str]] | None = None

    def ours(entry: dict, rel: str, data: bytes) -> bool:
        """Is `data` what a scaffolder wrote? By the record; for a file it has no entry for, by
        rendering what the last 1.x release, or this one under the flags before, would write."""
        nonlocal known
        wrote = record.wrote(rel, data)
        if wrote is not None:
            return wrote
        if known is None:
            known = roster.baseline_digests(assets, given | pruning | (before or set()),
                                            as_given, target, wanted,
                                            finish)
        sha = digest(data)
        return sha in known.get(record_key(rel), ()) or (
            wanted(entry, on) and sha == digest(
                render_payload(entry, assets, on, as_given, rel)[0]))

    # harness-toggle.py quarantines items and lists them here; a re-run must
    # not resurrect them. The `from` paths are dest-relative by contract.
    # Only toggleable kinds inside their own directories are honored: this file
    # is committed, so a hostile or corrupted entry naming settings.json or a
    # root file must never silently withhold that asset from a scaffold.
    TOGGLE_PREFIX = {"rule": ".claude/rules/", "command": ".claude/commands/",
                     "hook": ".claude/hooks/", "agent": ".claude/agents/"}
    disabled_dests: set[str] = set()
    dj = target / ".claude" / "disabled.json"
    if dj.is_file():
        try:
            for e in json.loads(dj.read_text(encoding="utf-8")).get("disabled", []):
                if not (isinstance(e, dict) and e.get("from")):
                    continue
                frm = str(e["from"]).replace("\\", "/")
                kind = e.get("kind")
                prefix = TOGGLE_PREFIX.get(kind)
                if (prefix is None or not frm.startswith(prefix)
                        or ".." in frm or "/" in frm[len(prefix):]):
                    print(f"  [warn] disabled.json entry ignored (kind "
                          f"`{kind}`, from `{frm}`): only rules, commands, "
                          "hooks and seats inside their own .claude/ directories "
                          "can be disabled.", file=sys.stderr)
                    continue
                disabled_dests.add(frm)
                stem = frm.rsplit("/", 1)[-1].rsplit(".", 1)[0]
                if kind == "hook":  # both flavors of the seat
                    base = frm.rsplit("/", 1)[0]
                    disabled_dests.update({f"{base}/{stem}.sh", f"{base}/{stem}.ps1"})
        except (json.JSONDecodeError, TypeError):
            # Treating a corrupt quarantine ledger as empty would resurrect
            # every disabled control on this run. Fail loudly instead.
            print(f"FAIL: {dj} is unreadable - fix or delete it before "
                  "re-running (a corrupt ledger must not resurrect disabled "
                  "controls).", file=sys.stderr)
            return 1

    # ---- plan: every file, its bytes and its destination, before anything is written ----
    plan: list[Planned] = []
    plan_problems: list[str] = []
    claimed: dict[str, str] = {}

    def claim(dest: Path, dest_rel: str, owner: str) -> bool:
        """False (and a recorded problem) when `dest` escapes the target or is already taken."""
        if not within(dest, target):
            plan_problems.append(f"{owner}: destination `{dest_rel}` resolves outside the "
                                 f"target {target}")
            return False
        key = os.path.normcase(str(dest.resolve()))
        if key in claimed:
            plan_problems.append(f"{owner} and {claimed[key]} both write `{dest_rel}`")
            return False
        claimed[key] = owner
        if dest.is_dir():
            plan_problems.append(f"`{dest_rel}` is a directory in the target, so {owner} cannot "
                                 f"be written there")
            return False
        return True

    parked: list[str] = []
    park_entries: list[dict] = []
    # Every hook this version ships, installed by these flags or not (root_registrations).
    shipped_hooks = {Path(e["dest"]).stem for e in manifest
                     if e["dest"].startswith((".claude/hooks/", ".claude/disabled/hooks/"))
                     and e["dest"].endswith((".sh", ".ps1")) and "/lib/" not in e["dest"]}
    added: list[str] = []
    restored: list[str] = []            # written before, deleted since
    updated: list[str] = []
    removed: list[str] = []
    yours: list[str] = []
    left_behind: dict[str, str] = {}
    unparked: set[str] = set()          # parked files that go, with their ledger entry
    stays_parked: set[str] = set()      # parked and edited: it stays where it is
    undecided: dict[str, bytes] = {}    # every conflict, as it is on disk
    leaving: list[str] = []             # edited, and the flags no longer install it
    edited: dict[str, str] = {}         # every other conflict -> its asset
    torn_down: list[tuple[dict, Path]] = []
    kept: list[str] = []
    conflicts: list[str] = []
    merged: list[str] = []
    skipped: list[str] = []
    disabled_skips: list[str] = []
    all_missing: dict[str, set[str]] = {}

    for entry in manifest:
        src_rel = entry["src"]
        if args.only and not src_rel.startswith(args.only):
            continue
        if not wanted(entry, flags):
            skipped.append(src_rel)
            rel, missing = substitute(entry["dest"], variables, src_rel)
            dest = target / rel
            parked_at = target / rel.replace(".claude/", ".claude/disabled/", 1)
            if not missing and not dest.is_file() and rel in disabled_dests and leaves(entry):
                dest = parked_at
            if missing or not within(dest, target) or not dest.is_file():
                continue
            if not leaves(entry):
                if record.wrote(rel, dest.read_bytes()):
                    left_behind[rel] = ",".join(sorted(set(entry.get("when") or ()) - flags))
                continue
            if dest.is_symlink() or not ours(entry, rel, dest.read_bytes()):
                leaving.append(rel)
                if dest == parked_at:            # out of use, so it stands in nobody's way
                    stays_parked.add(rel)
                conflicts.append(rel)
                undecided[rel] = dest.read_bytes()
                continue
            else:
                plan.append(Planned(rel, dest, None, False))
                removed.append(rel + (" (parked)" if dest == parked_at else ""))
                if dest == parked_at:
                    unparked.add(rel)
                if entry.get("teardown"):
                    torn_down.append((entry, dest))
            record.drop(rel)
            continue
        if src_rel.startswith("claude/agents/") and Path(src_rel).stem in retired_seats:
            record.drop(entry["dest"])
            continue

        # The destination may be parameterised, and a placeholder left in a PATH is the same
        # failure as one left in a body: it used to be discarded here and written as a file
        # literally named {{VAR}}.
        dest_rel, dest_missing = substitute(entry["dest"], variables, src_rel)
        if dest_missing:
            all_missing.setdefault(src_rel, set()).update(dest_missing)
        if entry.get("park"):
            fname = dest_rel.replace("\\", "/").rsplit("/", 1)[-1]
            active_rel = f".claude/hooks/{fname}"
            if (target / active_rel).exists():
                dest_rel = active_rel   # already enabled, or installed before it was opt-in
            elif active_rel not in disabled_dests and not any(
                    e["name"] == fname.rsplit(".", 1)[0] for e in park_entries):
                # One ledger entry per hook, not per flavor: with mixed_os both files are parked
                # and harness-toggle moves both back by name.
                park_entries.append(park_entry(entry["park"], fname, variables, src_rel,
                                               rendered_settings(assets, flags, variables)))
        if dest_rel.replace("\\", "/") in disabled_dests:
            disabled_skips.append(dest_rel)
            continue
        dest = target / dest_rel
        if not claim(dest, dest_rel, src_rel):
            continue

        dest_rel = dest_rel.replace("\\", "/")
        payload, missing = render_payload(entry, assets, flags, variables, dest_rel)
        if missing:
            all_missing.setdefault(src_rel, set()).update(missing)

        if dest.exists():
            existing = dest.read_bytes()
            if digest(existing) == digest(payload):
                kept.append(dest_rel)
                record.put(dest_rel, payload)
                continue
            # A link is the user's arrangement: replacing it would undo that, writing through it
            # would change a file nobody named.
            mine = not dest.is_symlink() and ours(entry, dest_rel, existing)
            if not mine and not args.force:
                if dest_rel == ".claude/settings.json":
                    # A settings.json the user edited is never replaced, but a hook this version
                    # ships must still get registered, or /harness-update installs a hook nothing
                    # calls. Registrations are ADDED; nothing the user wrote is changed or removed.
                    stems = {d.rsplit("/", 1)[-1].rsplit(".", 1)[0] for d in disabled_dests
                             if d.startswith(".claude/hooks/")}
                    # A registration an older version wrote with a relative path fails outside the
                    # project root, and the merge counts it as present, so it is repaired first.
                    new_bytes, rooted = root_registrations(existing, shipped_hooks)
                    if rooted:
                        merged.append(f"{dest_rel}: {rooted_note(rooted)}")
                    result = merge_hook_registrations(new_bytes, payload, stems)
                    if result is not None:
                        new_bytes, added_regs = result
                        merged.append(f"{dest_rel}: registered {', '.join(added_regs)}")
                    if new_bytes != existing:
                        plan.append(Planned(dest_rel, dest, new_bytes, False))
                if record.wrote(dest_rel, payload):
                    yours.append(dest_rel)      # edited, and nothing new was shipped since
                else:
                    conflicts.append(dest_rel)
                    edited[dest_rel] = src_rel
                    undecided[dest_rel] = existing
                continue
            (updated if mine else conflicts).append(dest_rel)
            plan.append(Planned(dest_rel, dest, payload, bool(entry.get("exec"))))
            record.put(dest_rel, payload)
            continue

        (added if record.wrote(dest_rel, b"") is None else restored).append(dest_rel)
        record.put(dest_rel, payload)
        plan.append(Planned(dest_rel, dest, payload, bool(entry.get("exec"))))

    # ---- opt-in hooks: the ledger entry harness-toggle.py enables them from ----
    # A parked hook keeps its registration in the ledger, and `enable` writes that back word for
    # word, so an old relative one is repaired there too.
    ledger_bytes, ledger_rooted = (root_registrations(dj.read_bytes(), shipped_hooks)
                                   if dj.is_file() and not args.only else (b"", []))
    if ledger_rooted:
        merged.append(f".claude/disabled.json: {rooted_note(ledger_rooted)}")
    if park_entries or unparked or ledger_rooted:
        ledger = json.loads((ledger_bytes or dj.read_bytes()).decode("utf-8")) if dj.is_file() else {}
        entries = [e for e in ledger.get("disabled", []) if isinstance(e, dict)
                   and str(e.get("from")).replace("\\", "/") not in unparked]
        have = {(e.get("kind"), e.get("name")) for e in entries}
        new = [e for e in park_entries if (e["kind"], e["name"]) not in have]
        if new or unparked or ledger_rooted:
            entries = sorted(entries + new, key=lambda e: (str(e.get("kind")), str(e.get("name"))))
            body = json.dumps({"disabled": entries, "version": 1}, indent=2, sort_keys=True) + "\n"
            # Planned like every other file: staged and applied in the same transaction, so a
            # failed run never leaves a ledger entry for a hook file that was not written.
            if claim(dj, ".claude/disabled.json", "parked hooks"):
                plan.append(Planned(".claude/disabled.json", dj, body.encode("utf-8"), False))
                parked += [f"hook/{e['name']}" for e in new]

    # ---- per-module CLAUDE.md ------------------------------------------------
    module_list = cfg.get("modules")
    problems = module_problems(module_list)
    module_written: list[str] = []
    module_kept: list[str] = []
    template_path = assets / "root" / "module-CLAUDE.md"
    if module_list and not problems and template_path.is_file() and not args.only:
        template = template_path.read_text(encoding="utf-8")
        for m in module_list:
            rel = str(m["path"]).replace("\\", "/").strip("/") + "/CLAUDE.md"
            dest = target / rel
            if not claim(dest, rel, f"modules[{rel}]"):
                continue
            if dest.exists():
                module_kept.append(rel)  # never overwritten: it may be the team's own
                continue
            body = render_module_claude(template, m, flags)
            n = len(body.splitlines())
            if n > MODULE_CLAUDE_MAX_LINES:
                problems.append(f"{rel} renders to {n} lines, over the {MODULE_CLAUDE_MAX_LINES}-"
                                "line budget - move detail into a path-scoped rule")
                continue
            plan.append(Planned(rel, dest, body.encode("utf-8"), False))
            module_written.append(rel)
            added.append(rel)
    if problems:
        print("FAIL: per-module CLAUDE.md:", file=sys.stderr)
        for line in problems:
            print(f"  - {line}", file=sys.stderr)
        print("Nothing was written.", file=sys.stderr)
        return 1

    # ---- files nobody edited, written from other values than vars.json holds now ----
    same: set[str] = set()
    hint = ""
    unknown = {k: v for k, v in undecided.items() if record.wrote(k, b"") is None}
    if unknown and not args.force:
        was, same = roster.other_values(assets, given | pruning | (before or set()), as_given,
                                        target, wanted, finish, unknown)
        hint = values_hint(was, as_given, same)
    doubt = ""
    if set(unknown) - same and before is not None and not args.force and not record.unreadable:
        doubt = (f"{'Other' if same else 'These'} files with no record may differ only because "
                 "a value in vars.json was changed. If so, run once with the old vars.json, then "
                 "change it.")

    # ---- a change of roster: try the plan on a copy before touching the harness ----
    if moving and not all_missing and not plan_problems:
        shown = " ".join(f'"{a}"' if " " in a else a for a in (
            variables["PY"], sys.argv[0], "--target", str(args.target), "--vars", str(args.vars))
            ).replace('"py -3"', "py -3")
        found = sorted(roster.findings_after(plan, target, assets),
                       key=lambda f: (f.file or "", f.line or 0))
        if table_rows or found:
            refuse_move([f for f in found if f.file not in same], table_rows,
                        [r for r in leaving if r not in same | stays_parked],
                        {k: v for k, v in edited.items() if k not in same}, shown,
                        record.flags is not None, "\n".join(x for x in (hint, doubt and f"  {doubt}") if x))
            return 1

    # ---- report -------------------------------------------------------------
    def show(label: str, items: list[str]) -> None:
        if not items:
            return
        print(f"\n{label} ({len(items)}):")
        for i in sorted(items):
            print(f"  {i}")

    verb = "WOULD ADD" if args.dry_run else "ADDED"
    show(verb, added)
    show(("WOULD RESTORE" if args.dry_run else "RESTORED")
         + " (it was deleted; to keep a rule, command or hook off, use harness-toggle.py)", restored)
    show(("WOULD UPDATE" if args.dry_run else "UPDATED")
         + " (still as the scaffolder wrote it, so nothing of yours was in it)", updated)
    show("WOULD REMOVE" if args.dry_run else "REMOVED (unedited; the flags no longer install it)",
         removed)
    show("KEPT (already identical)", kept)
    show("YOURS (edited since it was written, and nothing new to merge)", yours)
    show("MODULE CLAUDE.md KEPT (exists - never overwritten)", module_kept)
    def why(rel: str) -> str:
        if rel in leaving:
            return f"{rel}  - edited, and these flags do not install it: kept"
        if record.wrote(rel, b"") is None:
            return f"{rel}  - no record of what was written here, so it may be edited"
        return f"{rel}  - edited since it was written"
    if args.force:
        show("OVERWRITTEN (--force)", [c for c in conflicts if c not in leaving])
        show("CONFLICT (not deleted)", [why(c) for c in leaving])
    else:
        show("CONFLICT (exists and differs - not written)", [why(c) for c in conflicts])
    show("SEATS LEFT OUT (this harness had dropped them; add one back with --only <asset>)",
         [f"{s}  - {shipped[s]['src']}" for s in retired_seats if not args.only])
    show("LEFT BEHIND (unedited, and these flags no longer install it)",
         [f"{rel}" + (f"  - remove it with --prune {f}" if f else "")
          for rel, f in left_behind.items()])
    show("DISABLED (respected - listed in .claude/disabled.json, not re-added)",
         disabled_skips)
    show("PARKED (opt-in, off until `harness-toggle.py enable` - recorded in .claude/disabled.json)",
         parked)
    show("WOULD MERGE" if args.dry_run else "MERGED (hook registrations added or repaired, nothing removed)",
         merged)
    if skipped:
        print(f"\nSKIPPED by flags ({len(skipped)}): {', '.join(sorted(skipped)[:8])}"
              f"{' ...' if len(skipped) > 8 else ''}")

    if all_missing:
        print("\nUNRESOLVED VARIABLES - placeholders were left in place:")
        for src_rel, keys in sorted(all_missing.items()):
            print(f"  {src_rel}: {', '.join(sorted(keys))}")

    print(
        f"\nSummary: {len(added) + len(restored)} written, {len(updated)} updated, {len(removed)} removed, "
        f"{len(kept) + len(yours)} kept, "
        f"{len(conflicts)} conflict, {len(skipped)} skipped by flags"
        + (f", {len(disabled_skips)} disabled (respected)." if disabled_skips
           else ".")
    )

    if hint:
        print(f"\nOTHER VALUES ({len(same)} of the conflicts):\n{hint}")
    if doubt and record.flags is None:
        print(f"\n{doubt}")
    if conflicts and not args.force:
        print(
            "\nCONFLICTS are not an error. Brownfield rule: reconcile them by hand\n"
            "(keep-adapt-add-flag) - never clobber content the user wrote. Re-run with\n"
            "--force only for files you have decided to replace."
        )
    if plan_problems:
        print("\nFAIL: the plan is invalid, so nothing was written:", file=sys.stderr)
        for line in plan_problems:
            print(f"  {line}", file=sys.stderr)
        return 1
    if all_missing:
        print("\nFAIL: unresolved variables. Add them to vars.json and re-run.")
        print("Nothing was written: the target is untouched, so a failed run cannot leave a "
              "half-built harness or a settings.json with a raw placeholder in it.")
        return 1

    for entry, dest in torn_down:
        if not teardown(entry, dest, target, args.dry_run):
            print(f"\nFAIL: {dest.name} could not remove its own state (above), so nothing "
                  "else was changed. Fix that and run this again.")
            return 1

    # ---- the record goes in with the files it describes: one transaction ----
    # A partial run says nothing about the flags the rest of the harness was installed under.
    recorded = record.planned(record.flags if args.only else raw_flags)
    if recorded:
        plan.append(recorded)

    # ---- stage and apply: all of it, or (after a rollback) none of it ----
    if not args.dry_run:
        try:
            apply_plan(plan, target)
        except OSError as e:
            print(f"FAIL: could not write the harness ({type(e).__name__}: {e}). Every file "
                  f"this run had moved into place was rolled back.", file=sys.stderr)
            return 2
        for f in plan:
            if f.payload is None:
                roster.drop_empty_dirs(f.dest, target)

    # After the apply, so a file this run replaced is not named for what it used to say.
    retired = retired_report(target)
    if retired:
        print("\nRETIRED (no longer shipped):\n" + "\n".join(retired))

    # Spawn-boundary invariant: exactly one seat (the orchestrator) may hold the Agent tool.
    # A second Agent-holding seat is a second uncontrolled dispatch point - the exact escape the
    # guard-agent-spawn hook and the roster design exist to prevent. Checked here because a hand
    # edit to a roster file would otherwise ship silently.
    agents_dir = args.target / ".claude" / "agents"
    if agents_dir.is_dir():
        spawners = []
        for f in sorted(agents_dir.glob("*.md")):
            head = f.read_text(encoding="utf-8", errors="replace")[:4000]
            if holds_agent(tools_value(head)):
                spawners.append(f.stem)
        if len(spawners) > 1:
            print(f"\nFAIL: {len(spawners)} agents hold the Agent tool: {', '.join(spawners)}.")
            print("Only the orchestrator may spawn. Remove Agent from the others' tools: line.")
            return 1
    # Wiring invariant. Three separate defects shipped with the same shape: a control that is
    # INSTALLED but not WIRED. A Cursor adapter that pointed at the wrong hook flavor, a task
    # board directory no hook could find, and an audit-mode hook nothing registered. Each was
    # invisible because every test asked "is the control present", never "is it connected".
    problems = wiring_problems(args.target)
    if problems:
        print("\nFAIL: controls are installed but not wired:")
        for line in problems:
            print(f"  {line}")
        print("An unwired control looks like protection and provides none.")
        return 1
    # Integration check: every link between the parts resolves - seats named by commands and
    # tables, cited rules, hook registrations, tiers, skills, tools, purpose. Same script the
    # harness ships as .claude/scripts/harness-check.py, run from the skill's own copy.
    checker = assets / "scripts" / "harness-check.py"
    if not args.dry_run and not args.only and checker.is_file():
        import subprocess as _sp
        r = _sp.run([sys.executable, str(checker), "--target", str(target), "--stage", "scaffold"],
                    capture_output=True, text=True, encoding="utf-8", errors="replace")
        lines = r.stdout.strip().splitlines()
        if not r.returncode:    # clean: the last line, with each warning and its fix above it
            keep, shown = False, []
            for line in lines[1:-1]:
                if not line.startswith("     "):
                    keep = line.startswith("  warn")
                if keep:
                    shown.append(line)
            lines = [*shown, *lines[-1:]]
        print("\n" + "\n".join(lines))
        if r.returncode:
            print("\nFAIL: harness-check found links that do not resolve (file:line and the fix "
                  "are above). The files are written; fix the links before relying on them.")
            return 1
    if "ci" in flags and not args.dry_run and not args.only and not args.prune:
        return prove_gates(target)
    return 0


def prove_gates(target: Path) -> int:
    """Invariant 2 exported: a gate is not installed until it has been seen to fail. Runs the
    installed gates.py, so this is exactly what the repository will run later."""
    gates = target / ".claude" / "scripts" / "gates.py"
    if not gates.is_file():
        print("\nFAIL: 'ci' is set but .claude/scripts/gates.py was not written (kept as a "
              "conflict, or disabled); the gates cannot be proven.")
        return 1
    print("\nPipeline gates: checking .claude/gates.json, then proving each gate fails on its "
          "planted fixture (every gate runs twice).")
    for verb in (["check"], ["prove", "--fail-on", "dead"]):
        r = subprocess.run([sys.executable, str(gates), *verb, "--target", str(target)],
                           capture_output=True, text=True, encoding="utf-8", errors="replace")
        print((r.stdout + r.stderr).rstrip())
        if r.returncode:
            print(f"\nFAIL: `gates.py {verb[0]}` failed. A DEAD gate passes whatever the code "
                  "does; fix its command, directory or plant path in .claude/gates.json and run "
                  f"`gates.py {' '.join(verb)}` again. The files are written.")
            return 1
    return 0


def tools_value(head: str) -> str:
    """The `tools:` frontmatter value, inline or YAML block form, as one flat string.

    `tools: Read, Agent` and a block list of `- Agent` are both valid frontmatter, and reading
    only the inline form let a second Agent-holding seat ship undetected.
    """
    m = re.search(r"^tools:[ \t]*(.*)$", head, re.MULTILINE)
    if not m:
        return ""
    value = m.group(1).strip()
    if value:
        return value
    out = []
    for line in head[m.end():].splitlines():
        if not line.strip():
            continue
        if re.match(r"^[ \t]+-[ \t]*(.+)$", line):
            out.append(re.match(r"^[ \t]+-[ \t]*(.+)$", line).group(1).strip())
            continue
        break
    return ", ".join(out)


def _hook_stems(groups: object) -> set[str]:
    """Hook script stems named anywhere in one event's list of matcher groups."""
    out: set[str] = set()
    for g in groups if isinstance(groups, list) else []:
        for h in (g.get("hooks") if isinstance(g, dict) else None) or []:
            cmd = h.get("command", "") if isinstance(h, dict) else ""
            out.update(re.findall(r"hooks/([A-Za-z0-9_-]+)\.(?:sh|ps1)", str(cmd)))
    return out


# The three commands versions before 2.0.2 registered a shipped hook with, and nothing else: a
# command the user wrote or changed is not one of them, and harness-check warns about it instead.
_RELATIVE_REGISTRATION = re.compile(
    r'(?P<key>"command"\s*:\s*)"(?:'
    r"bash (?P<launcher>\.claude/hooks/launcher\.bash) \.claude/hooks/(?P<mixed>[A-Za-z0-9_-]+)\.sh|"
    r"bash \.claude/hooks/(?P<posix>[A-Za-z0-9_-]+)\.sh|"
    r"powershell -NoProfile -ExecutionPolicy Bypass -File "
    r'\.claude/hooks/(?P<windows>[A-Za-z0-9_-]+)\.ps1)"')


def root_registrations(data: bytes, shipped: set[str]) -> tuple[bytes, list[str]]:
    """-> (the same JSON text with each shipped hook's old relative command replaced by the form this
    version writes, the hooks changed). Text, not parsed JSON, so every other byte stays: order,
    indentation and whatever else the user wrote. A second run finds nothing to change."""
    names: list[str] = []

    def repl(m: re.Match[str]) -> str:
        flavor = next(f for f in ("mixed", "posix", "windows") if m.group(f))
        name = m.group(flavor)
        if name not in shipped:
            return m.group(0)
        if name not in names:
            names.append(name)
        d = OS_DERIVED["mixed_os" if flavor == "mixed" else flavor]
        return (f'{m.group("key")}"{d["HOOK_START"]}.claude/hooks/{name}.{d["HOOK_EXT"]}'
                f'{d["HOOK_END"]}"')

    try:
        text = data.decode("utf-8")
        json.loads(text.lstrip("\ufeff"))
    except ValueError:      # unreadable or not JSON: left alone, and reported by the wiring check
        return data, []
    out = _RELATIVE_REGISTRATION.sub(repl, text)
    return (out.encode("utf-8"), names) if names else (data, [])


def rooted_note(names: list[str]) -> str:
    return ("now starts from the project root, so it also runs from a subfolder: "
            + ", ".join(sorted(names)))


def merge_hook_registrations(existing: bytes, payload: bytes,
                             disabled: set[str]) -> tuple[bytes, list[str]] | None:
    """-> (merged settings.json, the registrations added), or None when there is nothing to add.

    Adds each hook the rendered asset registers and the installed file does not, keyed by
    (event, hook script): a hook the user registered under a different matcher, runner or timeout
    counts as present and is left exactly as they wrote it. Nothing is removed or reordered, a hook
    quarantined in disabled.json is never re-registered, and a second run finds nothing to add -
    so this is safe to run on every update. An unparseable file on either side is left alone.
    """
    try:
        cur = json.loads(existing.decode("utf-8"))
        new = json.loads(payload.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        return None
    if not isinstance(cur, dict) or not isinstance(new, dict):
        return None
    new_hooks = new.get("hooks")
    if not isinstance(new_hooks, dict):
        return None
    cur_hooks = cur.setdefault("hooks", {})
    if not isinstance(cur_hooks, dict):
        return None
    added: list[str] = []
    for event, groups in new_hooks.items():
        have = _hook_stems(cur_hooks.get(event))
        for g in groups if isinstance(groups, list) else []:
            if not isinstance(g, dict):
                continue
            missing = []
            for h in g.get("hooks") or []:
                stems = _hook_stems([{"hooks": [h]}])
                if stems and not stems & (have | disabled):
                    missing.append(h)
                    have |= stems
            if not missing:
                continue
            target_groups = cur_hooks.setdefault(event, [])
            if not isinstance(target_groups, list):
                continue
            same = next((x for x in target_groups if isinstance(x, dict)
                         and x.get("matcher") == g.get("matcher")
                         and isinstance(x.get("hooks"), list)), None)
            if same is None:
                same = {k: v for k, v in g.items() if k != "hooks"}
                same["hooks"] = []
                target_groups.append(same)
            same["hooks"].extend(missing)
            added += [f"{event}:{s}" for h in missing for s in sorted(_hook_stems([{"hooks": [h]}]))]
    if not added:
        return None
    nl = "\r\n" if b"\r\n" in existing else "\n"
    text = json.dumps(cur, indent=2, ensure_ascii=False) + "\n"
    return text.replace("\n", nl).encode("utf-8"), added


def rendered_settings(assets: Path, flags: set[str], variables: dict[str, str]) -> dict:
    """-> the settings.json this scaffold renders, parsed ({} when it does not parse)."""
    src = assets / "claude" / "settings.json"
    try:
        body, _ = substitute(resolve_blocks(src.read_text(encoding="utf-8"), flags), variables,
                             "claude/settings.json")
        data = json.loads(body)
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def park_entry(park: dict, fname: str, variables: dict[str, str], src_rel: str,
               settings: dict) -> dict:
    """-> the .claude/disabled.json entry harness-toggle.py would have written on disabling this
    hook, so `enable` restores its registration exactly (harness-toggle.restore_registration):
    appended to the group with its matcher, or a new group after the last."""
    hook = json.loads(substitute(json.dumps(park["hook"]), variables, src_rel)[0])
    groups = (settings.get("hooks") or {}).get(park["event"]) or []
    gi = next((i for i, g in enumerate(groups) if isinstance(g, dict)
               and g.get("matcher", "*") == park["matcher"]), len(groups))
    hi = len(groups[gi].get("hooks") or []) if gi < len(groups) else 0
    return {"kind": "hook", "name": fname.rsplit(".", 1)[0], "from": f".claude/hooks/{fname}",
            "reason": park.get("reason", ""),
            "registration": [{"event": park["event"], "matcher": park["matcher"],
                              "group_index": gi, "hook_index": hi, "hook": hook}]}


def holds_agent(tools: str) -> bool:
    """True when a tools value grants Agent, bare or in the `Agent(a, b)` allowlist form."""
    return bool(re.search(r"(^|[,\s\[\"\'])Agent([,\s\]\"\'(]|$)", tools))


def wiring_problems(target: Path) -> list[str]:
    """-> human-readable problems where an installed control is not connected to anything."""
    import json as _json
    out: list[str] = []
    claude = target / ".claude"
    hooks_dir = claude / "hooks"
    settings = claude / "settings.json"

    if hooks_dir.is_dir() and settings.is_file():
        try:
            blob = settings.read_text(encoding="utf-8", errors="replace")
            _json.loads(blob)
        except (OSError, ValueError):
            out.append("settings.json is not valid JSON, so no hook is registered at all")
            blob = ""
        if blob:
            installed = {f.stem for f in hooks_dir.iterdir()
                         if f.suffix in (".sh", ".ps1") and f.is_file()}
            for name in sorted(installed):
                if f"hooks/{name}." not in blob:
                    out.append(f"hook {name} is installed but never registered in settings.json")

    # Directories the shipped guards key off. guard-agent-spawn refuses a write dispatch when the
    # board is absent, which is only safe because the board is always created.
    for rel in ("docs/tasks/active", "docs/tasks/pending"):
        if not (target / rel).is_dir():
            out.append(f"{rel}/ is missing, and a shipped hook keys off it")
    # Seat wiring is checked by harness-check, which runs at the end of every scaffold.
    return out


# The seat checks - tools, maxTurns, model and effort, the single spawner, read-only review seats,
# memory on a review seat, the tier table, cited rules and named seats - live in ONE place:
# assets/scripts/harness-check.py, which the harness also ships. This wrapper asks it for exactly
# those checks, so the scaffold and the shipped checker can never disagree about a seat.
SEAT_CHECKS = {"seat-frontmatter", "review-readonly", "tier-table", "cite-missing", "agent-ref"}


def seat_problems(target: Path) -> list[str]:
    """-> the seat findings harness-check reports for `target`, one line each (file:line message)."""
    import importlib.util as _ilu
    checker = Path(__file__).resolve().parent.parent / "assets" / "scripts" / "harness-check.py"
    spec = _ilu.spec_from_file_location("_harness_check", checker)
    if spec is None or spec.loader is None:
        return [f"harness-check not found at {checker} - the seat checks cannot run"]
    hc = _ilu.module_from_spec(spec)
    spec.loader.exec_module(hc)
    return [f"{f.file}:{f.line} {f.message}" for f in hc.run(Path(target), "scaffold")
            if f.check in SEAT_CHECKS]


def cli() -> int:
    """main() with one-line errors: an agent reads stderr, and a traceback is noise to it."""
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        return main()
    except KeyboardInterrupt:
        return 130
    except (ScaffoldError, OSError, ValueError) as e:
        print(f"error: {' '.join(str(e).split())}", file=sys.stderr)
        return 2
    except Exception as e:  # noqa: BLE001 - reported in one line; the traceback is opt-in
        if os.environ.get("HARNESS_BOOTSTRAP_DEBUG"):
            raise
        print(f"error: unexpected {type(e).__name__}: {' '.join(str(e).split())} "
              f"(set HARNESS_BOOTSTRAP_DEBUG=1 for the traceback)", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(cli())
