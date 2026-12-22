#!/usr/bin/env python3
"""Gate that pipeline gates are absent from every harness that did not turn them on.

They are opt-in per repository, and "off" means absent: no gate file, script, command or workflow,
and no sentence about them anywhere in the harness. The one permitted trace is the switch itself,
dial 9 of `/harness-tune` (two lines, and its two apply rows). This gate scaffolds real harnesses:

  off         each purpose profile, and two harnesses with every other opt-in on, on both hook
              flavors, on GitHub with `pr_cli` (where the question is offered): none of the CI paths exists, and nothing outside the switch
              names the gates, their tools or their flags.
  on          for each combination in ON, compared with the SAME scaffold without the flags: the
              files added are exactly the ones listed there, nothing is missing, and no existing
              file changes - except settings.json with `ci_deploy`, which gains one rule and is
              compared rule by rule. The installed gates.py passes its self-test and `check`, and
              harness-check is clean.
  rendered    the GitHub workflows pass every check_workflows.py rule, hold a read-only token,
              name no secret, have no job for a stack that was not chosen, and `deploy` starts by
              workflow_dispatch and nothing else.
  round trip  on, then the flags removed and `--prune`: byte for byte the harness scaffolded off.
              A gates.json edited by hand is reported CONFLICT and kept.
  refusals    flag sets that cannot work are refused; a gate that cannot fail (DEAD) fails the
              scaffold.
  baseline    (optional, --baseline-assets DIR) the off harness is byte-identical to one
              scaffolded from an assets tree that predates the gates, except the switch and the
              command catalog in harness-check.py. This is the check with no word list.

Stdlib only; none of the stacks' tools is needed. A self-test runs first and proves each detector
fires on a mutated copy of the assets. A DEAD CHECK fails the run.

    python scripts/check_ci_absent.py [--quick] [--baseline-assets DIR]

Exit 0 clean, 1 findings or a dead check.
"""
from __future__ import annotations

import argparse
import json
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

import check_workflows
from check_gh_sync_absent import (  # the same scaffolding helpers, so the two gates agree
    ASSETS, FLAVORS, PROFILES, SCAFFOLD, base_vars, harness_check, text_files)
from check_integration import CI_VARS

# Every other opt-in at once, in two rosters: a sentence inside a file or a block that only ships
# with `tests` or one reviewer leaks just as much, and the bare profiles never render it.
FULL = ("purpose_code", "ui", "db", "db_engineer", "db_seeder", "ai", "tdd", "ddd", "tests", "unit",
        "e2e", "long", "team_pack", "split_review", "merge_gate", "terse", "rtk", "hooks_strict", "gh_sync",
        "gh_sync_ci")
OFF = (*((prof, (prof,)) for prof in PROFILES), ("everything else on", FULL),
       ("solo, mixed purposes", ("purpose_code", "purpose_docs", "tests", "unit",
                                 "deploy_ask", "light", "audit")))
CORE = {".claude/gates.json", ".claude/scripts/gates.py", ".claude/commands/gates.md"}
GITHUB = ".github/workflows/gates.yml"
DEPLOY = ".github/workflows/deploy.yml"
GITLAB = ".gitlab-ci.yml"
CI_PATHS = tuple(sorted(CORE | {GITHUB, DEPLOY, GITLAB}))
STACK_FLAGS = {"ci_ts": "ts", "ci_py": "python", "ci_go": "go", "ci_rust": "rust"}
ALL_FLAGS = ("ci", "ci_github", "ci_gitlab", "ci_deploy", *STACK_FLAGS)
SETTINGS = ".claude/settings.json"
# (name, git platform, flags, files added, the settings.json list that gains a rule)
ON = (
    ("local", "GitHub", ["ci"], CORE, None),
    ("github", "GitHub", ["ci", "ci_github", *STACK_FLAGS], CORE | {GITHUB}, None),
    ("one stack", "GitHub", ["ci", "ci_github", "ci_go"], CORE | {GITHUB}, None),
    ("deploy", "GitHub", ["ci", "ci_github", "ci_py", "ci_deploy"], CORE | {GITHUB, DEPLOY},
     "deny"),
    ("deploy ask", "GitHub", ["ci", "ci_github", "ci_deploy", "deploy_ask"],
     CORE | {GITHUB, DEPLOY}, "ask"),
    ("gitlab", "GitLab", ["ci", "ci_gitlab", *STACK_FLAGS], CORE | {GITLAB}, None),
)
DEPLOY_RULE = "Bash(gh workflow run:*)"
CI_RE = re.compile(
    r"gates\.(?:py|json|yml)|\.claude/gates|(?<![\w/.-])/gates\b|gates[_-]?prove|gitlab-ci|"
    r"gitleaks|semgrep|\bci_(?:github|gitlab|deploy|ts|py|go|rust)\b|`ci`|pipeline (?:and )?gate|"
    r"workflows/deploy|gh workflow run|known-bad fixture|planted (?:defect|fixture)", re.I)
TUNE = ".claude/commands/harness-tune.md"
DIAL = "9. **Pipeline and gates**"
ROWS = ("| gates on", "| gates off")
# Lines that name the same tools for another purpose: the reviewer's list of scanners, the
# infrastructure paths verify-plan.py classifies, and the path glob that loads ci.md for whatever
# pipeline file the repository already has.
PREDATES = {".claude/review/security-review.md": ("| Semgrep |", "| Gitleaks / TruffleHog |"),
            # The lean roster's own rule, rules/ci.md, is not the pipeline gates.
            ".claude/commands/harness-toggle.md": ("- **SOFT**",),
            ".claude/rules/ci.md": ('- ".gitlab-ci.yml"',),
            ".claude/scripts/verify-plan.py": ('r"\\.gitlab-ci\\.yml|azure-pipelines',)}
CATALOG = ".claude/scripts/harness-check.py"   # lists every command the skill can ship


def scaffold(assets: pathlib.Path, target: pathlib.Path, flags: list[str], flavor: str = "posix",
             platform: str = "GitHub", extra: tuple[str, ...] = ()) -> tuple[int, str]:
    v = base_vars()
    v["vars"].update(CI_VARS)
    v["vars"]["GIT_PLATFORM"] = platform
    for derived in ("HOOK_RUNNER", "HOOK_EXT"):
        v["vars"].pop(derived, None)
    v["flags"] = [flavor, "pr_cli", *flags]
    target.parent.mkdir(parents=True, exist_ok=True)
    vf = target.parent / f"{target.name}.vars.json"
    vf.write_text(json.dumps(v), encoding="utf-8")
    r = subprocess.run([sys.executable, str(SCAFFOLD), "--target", str(target), "--vars", str(vf),
                        "--assets", str(assets), *extra],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    return r.returncode, r.stdout + r.stderr


def parallel(work_items, fn) -> list:
    """fn over the items, four scaffolds at a time, results in the items' order."""
    with ThreadPoolExecutor(4) as pool:
        return list(pool.map(fn, work_items))


def tree(root: pathlib.Path) -> dict[str, bytes]:
    # .claude/harness.json lists the flags and every file, so it differs whenever they do.
    return {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob("*")
            if p.is_file() and p.name != "harness.json"}


# ------------------------------------------------------------------------------ detectors
def paths_absent(target: pathlib.Path) -> list[str]:
    return [f"`{p}` exists" for p in CI_PATHS if (target / p).exists()]


def only_the_switch(files: dict[str, str]) -> list[str]:
    out = []
    for rel, text in files.items():
        lines = text.splitlines()
        allowed: set[int] = set()
        if rel == TUNE:
            dial = next((i for i, ln in enumerate(lines) if ln.startswith(DIAL)), None)
            rows = [i for i, ln in enumerate(lines) if ln.startswith(ROWS)]
            if dial is None or len(rows) != len(ROWS):
                out.append(f"{rel}: the switch (dial 9 and its two apply rows) is incomplete, so "
                           "the gates can not be turned on")
            allowed = {*rows, *(() if dial is None else (dial, dial + 1))}
        out += [f"{rel}:{i + 1} names the pipeline gates: {ln.strip()[:100]}"
                for i, ln in enumerate(lines) if i not in allowed and CI_RE.search(ln)
                and not ln.strip().startswith(PREDATES.get(rel, ("\0",)))]
    if TUNE not in files:
        out.append(f"{TUNE} is missing")
    return out


def rules_of(raw: bytes) -> tuple[dict, dict[str, list]]:
    data = json.loads(raw)
    return data, {k: list(data["permissions"].get(k, [])) for k in ("allow", "deny", "ask")}


def exact_diff(off: dict[str, bytes], on: dict[str, bytes], added: set[str],
               rule_in: str | None) -> list[str]:
    """The on tree is the off tree plus `added`, and at most one rule in settings.json."""
    new, gone = set(on) - set(off), set(off) - set(on)
    out = [f"`{p}` was added but is not one of the CI files" for p in sorted(new - added)]
    out += [f"`{p}` was not installed" for p in sorted(added - new)]
    out += [f"`{p}` disappeared" for p in sorted(gone)]
    changed = {p for p in set(off) & set(on) if off[p] != on[p]}
    if rule_in:
        if SETTINGS not in changed:
            out.append(f"ci_deploy added no `{DEPLOY_RULE}` rule: the agent could start a deploy")
        else:
            changed.discard(SETTINGS)
            a, ra = rules_of(off[SETTINGS])
            b, rb = rules_of(on[SETTINGS])
            if rb[rule_in].count(DEPLOY_RULE) != 1:
                out.append(f"settings.json `{rule_in}` has no `{DEPLOY_RULE}`")
            rb[rule_in] = [r for r in rb[rule_in] if r != DEPLOY_RULE]
            a.pop("permissions"), b.pop("permissions")
            if (a, ra) != (b, rb):
                out.append("settings.json changed by more than the one deploy rule")
    return out + [f"`{p}` changed; only the CI files may differ" for p in sorted(changed)]


def github_workflow(rel: str, text: str, stacks: set[str]) -> list[str]:
    out = check_workflows.rule_all(rel, text)
    if re.search(r"\{\{[A-Z0-9_#^/]", text):
        out.append(f"{rel}: an unrendered placeholder is left")
    if re.search(r"\bsecrets\s*[.\[]", text):
        out.append(f"{rel}: names a secret")
    m = re.search(r"(?m)^permissions:\n((?:  .*\n)+)", text)
    if len(re.findall(r"(?m)^\s*permissions:", text)) != 1 or not m \
            or m.group(1).split() != ["contents:", "read"]:
        out.append(f"{rel}: the token must hold `contents: read` and nothing else")
    m = re.search(r"(?ms)^on:\n(.*?)^\S", text)
    events = set(re.findall(r"(?m)^  (\w+):", m.group(1))) if m else set()
    want = ({"workflow_dispatch"} if rel == DEPLOY
            else {"push", "pull_request", "schedule", "workflow_dispatch"})
    if events != want:
        out.append(f"{rel}: starts on {sorted(events)}, expected {sorted(want)}")
    if rel == DEPLOY:
        if not re.search(r"(?m)^    environment: production$", text):
            out.append(f"{rel}: not behind the production environment")
        return out
    ran = set(re.findall(r"--stack (\w+)", text))
    if ran != stacks | {"any"}:
        out.append(f"{rel}: runs stacks {sorted(ran)}, chosen {sorted(stacks | {'any'})}")
    return out


def gitlab_pipeline(text: str, stacks: set[str]) -> list[str]:
    out = []
    if re.search(r"\{\{[A-Z0-9_#^/]", text):
        out.append(f"{GITLAB}: an unrendered placeholder is left")
    ran = set(re.findall(r'GATES_STACK: "(\w+)"', text))
    if ran != stacks | {"any"}:
        out.append(f"{GITLAB}: runs stacks {sorted(ran)}, chosen {sorted(stacks | {'any'})}")
    if "\t" in text:
        out.append(f"{GITLAB}: a tab, which YAML refuses")
    return out


def installed(target: pathlib.Path) -> list[str]:
    out = []
    for args in (["--self-test"], ["check"]):
        r = subprocess.run([sys.executable, str(target / ".claude/scripts/gates.py"), *args],
                           capture_output=True, text=True, encoding="utf-8", errors="replace")
        if r.returncode:
            out.append(f"installed gates.py {args[0]} exited {r.returncode}: "
                       f"{(r.stdout + r.stderr)[-300:]}")
    return out


REFUSED = (
    (["ci_ts"], "GitHub", "require 'ci'"),
    (["ci", "ci_github", "ci_gitlab"], "GitHub", "exclusive"),
    (["ci", "ci_deploy"], "GitHub", "requires 'ci_github'"),
    (["ci", "ci_github"], "GitLab", "GIT_PLATFORM"),
    (["ci", "ci_gitlab"], "GitHub", "GIT_PLATFORM"),
    (["purpose_docs", "ci"], "GitHub", "describe code"),
)


def refusals(assets: pathlib.Path, work: pathlib.Path) -> list[str]:
    out = []
    for i, (flags, platform, why) in enumerate(REFUSED):
        t = work / f"refused-{i}"
        rc, log = scaffold(assets, t, flags, platform=platform)
        if rc == 0 or why not in log or (t / ".claude").exists():
            out.append(f"flags {flags} on {platform} were not refused (exit {rc})")
    return out


def with_dead_gate(assets: pathlib.Path) -> None:
    """Swap the secret scan for a command that always passes and is always installed."""
    p = assets / "ci" / "gates.json"
    text = p.read_text(encoding="utf-8")
    cmd = re.search(r'"cmd": (\["gitleaks".*?\]),', text)
    p.write_text(text.replace(cmd.group(1), json.dumps([sys.executable, "-c", "pass"])),
                 encoding="utf-8", newline="\n")


def dead_gate_stops_the_scaffold(work: pathlib.Path) -> list[str]:
    a = work / "assets-dead"
    shutil.copytree(ASSETS, a)
    with_dead_gate(a)
    rc, log = scaffold(a, work / "dead", ["ci"])
    if rc == 0 or not re.search(r"DEAD\s+secret-scan", log):
        return [f"a gate that can not fail did not stop the scaffold (exit {rc})"]
    return []


def round_trip(assets: pathlib.Path, work: pathlib.Path) -> list[str]:
    out = []
    flags = ["ci", "ci_github", "ci_deploy", *STACK_FLAGS]
    prune = ("--prune", ",".join(flags))
    t, fresh = work / "trip", work / "trip-off"
    scaffold(assets, t, flags)
    scaffold(assets, fresh, [])
    if tree(t) == tree(fresh):
        return ["the round trip started from an off harness"]
    rc, log = scaffold(assets, t, [], extra=prune)
    if rc:
        out.append(f"--prune exited {rc}: {log[-300:]}")
    out += [f"after --prune: {m}" for m in exact_diff(tree(fresh), tree(t), set(), None)]
    t = work / "trip-edited"
    scaffold(assets, t, flags)
    cfg = t / ".claude" / "gates.json"
    cfg.write_text(cfg.read_text(encoding="utf-8") + "\n", encoding="utf-8", newline="\n")
    rc, log = scaffold(assets, t, [], extra=prune)
    if not cfg.is_file() or not re.search(r"^CONFLICT[^\n]*\n(?:  .*\n)*  \.claude/gates\.json ", log, re.M):
        out.append("a hand-edited gates.json was not reported CONFLICT and kept")
    return out


def baseline(assets: pathlib.Path, old: pathlib.Path, work: pathlib.Path) -> list[str]:
    def one(row) -> list[str]:
        prof, flags, flavor = row
        trees = []
        for name, a in (("new", assets), ("old", old)):
            t = work / f"base-{name}-{prof}-{flavor}"
            rc, log = scaffold(a, t, list(flags), flavor)
            if rc or not (t / ".claude").is_dir():
                return [f"baseline scaffold from {a} exited {rc}: {log[-200:]}"]
            trees.append({k: v for k, v in tree(t).items() if k not in (TUNE, CATALOG)})
        return [f"[{prof}/{flavor}] against the baseline: {m}"
                for m in exact_diff(trees[1], trees[0], set(), None)]
    return sum(parallel([(p, f, fl) for p, f in OFF for fl in FLAVORS], one), [])


# ------------------------------------------------------------------------------ the run
def check_on(assets: pathlib.Path, work: pathlib.Path) -> list[str]:
    def one(row) -> list[str]:
        name, platform, flags, added, rule_in = row
        t, off = work / f"on-{name}", work / f"on-{name}-off"
        rc, log = scaffold(assets, t, flags, platform=platform)
        if rc:
            return [f"[on {name}] scaffold exited {rc}: {log[-400:]}"]
        scaffold(assets, off, [f for f in flags if f not in ALL_FLAGS], platform=platform)
        found = exact_diff(tree(off), tree(t), set(added), rule_in)
        stacks = {STACK_FLAGS[f] for f in flags if f in STACK_FLAGS}
        have = {g["stack"] for g in
                json.loads((t / ".claude/gates.json").read_text(encoding="utf-8"))["gates"]}
        if have != stacks | {"any"}:
            found.append(f"gates.json holds stacks {sorted(have)}, chosen {sorted(stacks)}")
        for rel in (GITHUB, DEPLOY):
            if (t / rel).is_file():
                found += github_workflow(rel, (t / rel).read_text(encoding="utf-8"), stacks)
        if (t / GITLAB).is_file():
            found += gitlab_pipeline((t / GITLAB).read_text(encoding="utf-8"), stacks)
        found += installed(t) + harness_check(t)
        return [f"[on {name}] {m}" for m in found]
    return sum(parallel(ON, one), [])


def check_off(assets: pathlib.Path, work: pathlib.Path, quick: bool) -> list[str]:
    def one(row) -> list[str]:
        prof, flags, flavor = row
        t = work / f"off-{prof}-{flavor}"
        rc, log = scaffold(assets, t, list(flags), flavor)
        if rc or not (t / ".claude").is_dir():
            return [f"[off {prof}/{flavor}] scaffold exited {rc}: {log[-300:]}"]
        return [f"[off {prof}/{flavor}] {m}"
                for m in paths_absent(t) + only_the_switch(text_files(t))]
    rows = [(prof, flags, flavor) for prof, flags in (OFF[4:] if quick else OFF)
            for flavor in (FLAVORS[:1] if quick else FLAVORS)]
    return sum(parallel(rows, one), [])


# ------------------------------------------------------------------------------ self-test
def self_test(work: pathlib.Path) -> list[str]:
    """-> the detectors that did NOT fire on their mutant (empty = every one fired)."""
    dead: list[str] = []

    def off_of(change) -> pathlib.Path:
        d = pathlib.Path(tempfile.mkdtemp(dir=work))
        a, t = d / "assets", d / "off"
        shutil.copytree(ASSETS, a)
        change(a)
        rc, log = scaffold(a, t, list(FULL))
        if not (t / ".claude").is_dir():  # refused flags write nothing: no mutant to look at
            raise RuntimeError(f"the self-test scaffold exited {rc}: {log[-300:]}")
        return t

    def append(rel: str, line: str):
        def change(a: pathlib.Path) -> None:
            p = a / rel
            p.write_text(p.read_text(encoding="utf-8") + f"\n{line}\n", encoding="utf-8",
                         newline="\n")
        return change

    def ungate(src: str):
        def change(a: pathlib.Path) -> None:
            p = a / "manifest.json"
            m = json.loads(p.read_text(encoding="utf-8"))
            hits = [e for e in m["files"] if e["src"] == src]
            for e in hits:
                e.pop("when")
            p.write_text(json.dumps(m), encoding="utf-8")
        return change

    work.mkdir(parents=True, exist_ok=True)
    clean = off_of(lambda a: None)
    if paths_absent(clean) or only_the_switch(text_files(clean)):
        dead.append("an untouched off scaffold was flagged")
    # one CI file leaks: each of them, one at a time
    m = json.loads((ASSETS / "manifest.json").read_text(encoding="utf-8"))["files"]
    sources = {e["dest"]: e["src"] for e in m if e["dest"] in CI_PATHS}
    if set(sources) != set(CI_PATHS):
        dead.append(f"the manifest no longer installs {sorted(set(CI_PATHS) - set(sources))}")
    leaks = sorted(sources.items())
    for (dest, _), t in zip(leaks, parallel(leaks, lambda e: off_of(ungate(e[1])))):
        if f"`{dest}` exists" not in paths_absent(t):
            dead.append(f"`{dest}` leaking into an off harness was not flagged")
    # one sentence leaks
    lines = (
        ("root/AGENTS.md", "Before a push, run the pipeline gates."),
        ("claude/rules/testing.md", "A gate is trusted once it fails on a planted defect."),
        ("claude/commands/test.md", "Then run `/gates`."),
        ("claude/commands/harness-tune.md", "The secret scan is gitleaks."))
    for (rel, line), t in zip(lines, parallel(lines, lambda e: off_of(append(*e)))):
        if len(only_the_switch(text_files(t))) != 1:
            dead.append(f"a sentence added to {rel} was not flagged: {line}")
    files = text_files(clean)
    if not only_the_switch({**files, TUNE: files[TUNE].replace(DIAL, "9. **Other**")}):
        dead.append("a harness-tune with no switch was not flagged")

    # the exact diff
    base = tree(clean)
    raw = json.loads(base[SETTINGS])
    raw["permissions"]["deny"].append(DEPLOY_RULE)
    deny = json.dumps(raw).encode()
    raw["permissions"]["allow"].append("Bash(x)")
    more = json.dumps(raw).encode()
    for label, on, added, rule_in, fires in (
            ("identical trees", base, set(), None, False),
            ("an extra file", {**base, "x": b""}, set(), None, True),
            ("a listed file", {**base, "x": b""}, {"x"}, None, False),
            ("a file not installed", base, {"x"}, None, True),
            ("a changed file", {**base, "AGENTS.md": b"y"}, set(), None, True),
            ("a removed file", {k: v for k, v in base.items() if k != "AGENTS.md"}, set(), None,
             True),
            ("the deploy rule", {**base, SETTINGS: deny}, set(), "deny", False),
            ("no deploy rule", base, set(), "deny", True),
            ("a second settings change", {**base, SETTINGS: more}, set(), "deny", True)):
        if bool(exact_diff(base, on, added, rule_in)) != fires:
            dead.append(f"exact diff: {label} was {'not flagged' if fires else 'flagged'}")

    # the rendered workflows
    t = work / "wf"
    scaffold(ASSETS, t, ["ci", "ci_github", "ci_deploy", "ci_go"])
    gates, deploy = ((t / p).read_text(encoding="utf-8") for p in (GITHUB, DEPLOY))
    if github_workflow(GITHUB, gates, {"go"}) or github_workflow(DEPLOY, deploy, set()):
        dead.append("an untouched workflow was flagged")
    for label, rel, text, old, new in (
            ("an expression in a run block", GITHUB, gates, '"$EVENT" = "schedule"',
             '"${{ github.event_name }}" = "schedule"'),
            ("an action by tag", GITHUB, gates, "@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09", "@v5"),
            ("a write scope", GITHUB, gates, "  contents: read\n",
             "  contents: read\n  issues: write\n"),
            ("a secret", GITHUB, gates, "EVENT: ${{ github.event_name }}",
             "EVENT: ${{ secrets.TOKEN }}"),
            ("a stack that lost its job", GITHUB, gates, "--stack go", "--stack any"),
            ("pull_request_target", GITHUB, gates, "  pull_request:", "  pull_request_target:"),
            ("no weekly prove", GITHUB, gates, '  schedule:\n    - cron: "23 4 * * 1"\n', ""),
            ("a deploy on push", DEPLOY, deploy, "  workflow_dispatch:", "  push:"),
            ("a deploy with no environment", DEPLOY, deploy, "    environment: production\n", "")):
        if old not in text:
            dead.append(f"workflow mutant `{label}`: its anchor is gone from the template")
        elif not github_workflow(rel, text.replace(old, new),
                                 {"go"} if rel == GITHUB else set()):
            dead.append(f"workflow mutant `{label}` was not flagged")

    # the word-list-free comparison
    leak = work / "assets-leak"
    shutil.copytree(ASSETS, leak)
    append("claude/rules/testing.md", "A sentence with none of the listed words.")(leak)
    if not baseline(leak, ASSETS, work / "base"):
        dead.append("a leaked sentence was not flagged by the baseline comparison")
    return dead


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--quick", action="store_true", help="off: the two widest harnesses on one flavor")
    ap.add_argument("--baseline-assets", type=pathlib.Path, default=None,
                    help="an assets tree from before the gates, for the byte-identical comparison")
    args = ap.parse_args()
    work = pathlib.Path(tempfile.mkdtemp(prefix="check-ci-absent-"))
    try:
        dead = self_test(work / "self")
        if dead:
            print("DEAD CHECK - check_ci_absent cannot be trusted:")
            for d in dead:
                print(f"  {d}")
            return 1
        print("self-test: ok - every detector fires on its mutant")
        run = work / "run"
        found = check_off(ASSETS, run, args.quick) + check_on(ASSETS, run)
        found += [f"[round trip] {m}" for m in round_trip(ASSETS, run)]
        found += [f"[refusals] {m}" for m in refusals(ASSETS, run)]
        found += [f"[dead gate] {m}" for m in dead_gate_stops_the_scaffold(run)]
        if args.baseline_assets:
            found += baseline(ASSETS, args.baseline_assets.resolve(), work / "base")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    for f in found:
        print(f"  FAIL  {f}")
    offs = len(OFF[4:]) if args.quick else len(OFF) * len(FLAVORS)
    print(f"ci absent: {offs} off harness(es), {len(ON)} on, 1 round trip, {len(REFUSED)} "
          "refusals, 1 dead gate" + (", baseline compared" if args.baseline_assets else "") + " - "
          + ("clean" if not found else f"{len(found)} finding(s)"))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
