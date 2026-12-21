#!/usr/bin/env python3
"""Gate that GitHub Projects sync is absent from every harness that did not turn it on.

Sync is opt-in per repository, and "off" means absent: no script, command, workflow, config, map
or outbox, and no word about sync in any file a session loads. The one permitted trace is the
switch itself, dial 8 of `/harness-tune` (the dial line and the two apply rows). This gate
scaffolds real harnesses and asserts exactly that:

  off        for each purpose profile on both hook flavors, scaffolded WITH `pr_cli` on GitHub
             (the setup sync would be offered in): none of the sync paths exists; the sync
             strings occur in one file only, harness-tune.md, and only on the dial and its two
             apply rows, never naming the CI secret (the one name in harness-check.py's command
             catalog excepted); the always-loaded files carry none of them;
             and `task.py new / move / log / checkpoint / resume` leaves no sync state and prints
             no line about sync or GitHub.
  on         with `gh_sync`: the script and the command exist, the workflow does not; with
             `gh_sync_ci` too, the workflow exists, has no placeholder left, and names the secret
             exactly three times (two env lines and the error message). Always-loaded files are
             clean in this state too. The installed `gh-sync.py --self-test` passes against the
             installed `task.py`, and `harness-check.py --stage scaffold` is clean.
  round trip  scaffold on, remove the flags, `scaffold.py --prune gh_sync,gh_sync_ci`: the tree
             is byte for byte the harness scaffolded off. A hand-edited `board-sync.md` is
             reported CONFLICT and left in place.
  baseline   (optional, --baseline-assets DIR) the off rendering of /task-resume,
             /review-changes and /board-audit is byte-identical to the rendering of the same
             commands from an assets tree that predates sync.

Stdlib only. A self-test runs first on a copy of the assets and proves each detector fires: a sync
string outside a block in a rule (off and always-loaded), a dropped `when` in the manifest
(paths), a fourth mention of the secret in the workflow (on), a block left open in a command
(baseline and off). A DEAD CHECK fails the run.

    python scripts/check_gh_sync_absent.py [--quick] [--baseline-assets DIR]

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

ROOT = pathlib.Path(__file__).resolve().parent.parent
SKILL = ROOT / "harness-bootstrap"
ASSETS = SKILL / "assets"
SCAFFOLD = SKILL / "scripts" / "scaffold.py"

PROFILES = ("purpose_code", "purpose_research", "purpose_strategy", "purpose_docs")
FLAVORS = ("posix", "windows")
SYNC_FLAGS = ("gh_sync", "gh_sync_ci")
SYNC_PATHS = (".claude/scripts/gh-sync.py", ".claude/commands/board-sync.md",
              ".claude/gh-sync.json", ".github/workflows/board-sync.yml",
              "docs/tasks/.github-map.json", ".claude/state/gh-outbox.jsonl")
SYNC_RE = re.compile(r"gh-sync|gh_sync|board-sync|PROJECT_TOKEN|github-map|gh-outbox|"
                     r"GitHub Project|harness-sync")
SECRET = "PROJECT_TOKEN"
TUNE = ".claude/commands/harness-tune.md"
DIAL = "8. **GitHub Projects sync**"
ROWS = ("| sync on", "| sync off")
# harness-check.py keeps the catalog of every command the skill can ship, so it can tell a missing
# command from a misspelt one. A name in that list is not text a session reads.
CATALOG = (".claude/scripts/harness-check.py", '"board-sync",')
WATCHED = (".claude/commands/task-resume.md", ".claude/commands/review-changes.md",
           ".claude/commands/board-audit.md")
OUTPUT_RE = re.compile(r"sync|GitHub", re.I)


def base_vars() -> dict:
    sys.path.insert(0, str(ROOT / "eval"))
    import guardrail_eval as G  # stdlib-only; the same vars the eval and the CI matrix use
    v = json.loads(json.dumps(G.VARS))
    v["vars"].update({"GIT_PLATFORM": "GitHub", "PR_CLI": "gh pr", "CI_STATUS_CMD": "gh pr checks",
                      "GH_SYNC_REPO": "example-user/example-repo",
                      "REPO_DIR_LIST": "repos/app", "WORKSPACE_ROOT": "."})
    return v


def scaffold(assets: pathlib.Path, target: pathlib.Path, flags: list[str], flavor: str,
             extra: tuple[str, ...] = ()) -> tuple[int, str]:
    v = base_vars()
    v["flags"] = [flavor, "pr_cli", *flags]
    v["vars"]["HOOK_RUNNER"] = ("bash" if flavor == "posix"
                                else "powershell -NoProfile -ExecutionPolicy Bypass -File")
    v["vars"]["HOOK_EXT"] = "sh" if flavor == "posix" else "ps1"
    target.parent.mkdir(parents=True, exist_ok=True)
    vf = target.parent / f"{target.name}.vars.json"
    vf.write_text(json.dumps(v), encoding="utf-8")
    r = subprocess.run([sys.executable, str(SCAFFOLD), "--target", str(target), "--vars", str(vf),
                        "--assets", str(assets), *extra],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    return r.returncode, r.stdout + r.stderr


def text_files(target: pathlib.Path) -> dict[str, str]:
    out = {}
    for p in sorted(target.rglob("*")):
        if not p.is_file() or ".git" in p.relative_to(target).parts:
            continue
        try:
            out[p.relative_to(target).as_posix()] = p.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
    return out


def always_loaded(rel: str) -> bool:
    return (rel in ("AGENTS.md", "CLAUDE.md", ".claude/settings.json", ".claude/.gitignore")
            or rel.startswith((".claude/rules/", ".claude/hooks/")))


# ------------------------------------------------------------------------------ detectors
def paths_absent(target: pathlib.Path, paths=SYNC_PATHS) -> list[str]:
    return [f"`{p}` exists" for p in paths if (target / p).exists()]


def strings_only_on_the_switch(files: dict[str, str]) -> list[str]:
    out = []
    for rel, text in files.items():
        hits = [(i + 1, line) for i, line in enumerate(text.splitlines())
                if SYNC_RE.search(line.replace(CATALOG[1], "") if rel == CATALOG[0] else line)]
        if not hits:
            continue
        if rel != TUNE:
            out += [f"{rel}:{n} names sync: {line.strip()[:100]}" for n, line in hits]
            continue
        lines = text.splitlines()
        dial = next((i for i, line in enumerate(lines) if line.startswith(DIAL)), None)
        allowed = {i + 1 for i, line in enumerate(lines) if line.startswith(ROWS)}
        if dial is not None:
            allowed |= {dial + 1, dial + 2}
        for n, line in hits:
            if n not in allowed:
                out.append(f"{rel}:{n} names sync outside dial 8 and its apply rows: "
                           f"{line.strip()[:100]}")
            if SECRET in line:
                out.append(f"{rel}:{n} names the CI secret; the switch must not")
        if dial is None:
            out.append(f"{rel}: dial 8 (`{DIAL}`) is missing - sync can not be turned on")
        if sum(line.startswith(ROWS) for line in lines) != 2:
            out.append(f"{rel}: expected the two apply rows `| sync on` and `| sync off`")
    if TUNE not in files:
        out.append(f"{TUNE} is missing")
    return out


def loaded_files_clean(files: dict[str, str]) -> list[str]:
    return [f"{rel}:{i + 1} is always loaded and names sync: {line.strip()[:100]}"
            for rel, text in files.items() if always_loaded(rel)
            for i, line in enumerate(text.splitlines()) if SYNC_RE.search(line)]


def task_cli_quiet(target: pathlib.Path) -> list[str]:
    tp = target / ".claude" / "scripts" / "task.py"
    if not tp.is_file():
        return []  # the profile ships no task CLI
    state = target / ".claude" / "state"
    before = {p.name for p in state.iterdir()} if state.is_dir() else set()
    steps = [["new", "Check the absent state", "--owner", "main", "--requested-by", "gate",
              "--criterion", "it runs", "--criterion", "it stays quiet"],
             ["move", "TASK-001", "Active"],
             ["log", "TASK-001", "ran", "ok"], ["checkpoint", "TASK-001", "--next", "finish"],
             ["resume", "TASK-001"]]
    out = []
    for argv in steps:
        r = subprocess.run([sys.executable, str(tp), "--target", str(target), *argv],
                           capture_output=True, text=True, encoding="utf-8", errors="replace")
        if r.returncode != 0:
            out.append(f"task.py {argv[0]} exited {r.returncode}: {(r.stderr or r.stdout)[-200:]}")
        for line in (r.stdout + r.stderr).splitlines():
            if OUTPUT_RE.search(line):
                out.append(f"task.py {argv[0]} printed: {line.strip()[:120]}")
    after = {p.name for p in state.iterdir()} if state.is_dir() else set()
    out += [f"task.py left .claude/state/{n}" for n in sorted(after - before)
            if re.search(r"gh|sync|outbox", n, re.I)]
    return out


def workflow_shape(target: pathlib.Path) -> list[str]:
    wf = target / ".github" / "workflows" / "board-sync.yml"
    if not wf.is_file():
        return ["the workflow is missing with gh_sync_ci"]
    text = wf.read_text(encoding="utf-8")
    out = []
    if "{{" in text and re.search(r"\{\{[A-Z0-9_#/]", text):
        out.append("the workflow keeps an unrendered placeholder")
    if text.count(SECRET) != 3:
        out.append(f"the workflow names {SECRET} {text.count(SECRET)} times; expected 3 "
                   "(two env lines and the error message)")
    for key in ("name:", "on:", "jobs:", "permissions:"):
        if not re.search(rf"(?m)^{key}", text):
            out.append(f"the workflow has no top-level `{key}`")
    if re.search(r"git push[^\n]*\b(main|master)\b", text):
        out.append("the workflow pushes to the default branch")
    return out


def installed_selftest(target: pathlib.Path) -> list[str]:
    r = subprocess.run([sys.executable, str(target / ".claude" / "scripts" / "gh-sync.py"),
                        "--self-test"], cwd=target, capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=600)
    return [] if r.returncode == 0 else [f"installed gh-sync.py --self-test exited "
                                         f"{r.returncode}: {(r.stdout + r.stderr)[-300:]}"]


def harness_check(target: pathlib.Path) -> list[str]:
    r = subprocess.run([sys.executable, str(target / ".claude" / "scripts" / "harness-check.py"),
                        "--target", str(target), "--json", "--stage", "scaffold"],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    try:
        found = json.loads(r.stdout)["findings"]
    except (ValueError, KeyError):
        return [f"harness-check.py gave no JSON (exit {r.returncode})"]
    return [f"harness-check {f['check']} {f['file']}:{f['line']} {f['message']}" for f in found]


def same_tree(a: pathlib.Path, b: pathlib.Path) -> list[str]:
    def files(root):
        return {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob("*")
                if p.is_file() and ".scaffold" not in p.name}
    fa, fb = files(a), files(b)
    out = [f"after prune `{r}` remains, a fresh off scaffold has no such file"
           for r in sorted(fa.keys() - fb.keys())]
    out += [f"after prune `{r}` is missing" for r in sorted(fb.keys() - fa.keys())]
    out += [f"after prune `{r}` differs from the fresh off scaffold"
            for r in sorted(fa.keys() & fb.keys()) if fa[r] != fb[r]]
    return out


def baseline(assets: pathlib.Path, old: pathlib.Path, work: pathlib.Path) -> list[str]:
    out = []
    for flavor in FLAVORS:
        new_t, old_t = work / f"base-new-{flavor}", work / f"base-old-{flavor}"
        for a, t in ((assets, new_t), (old, old_t)):
            rc, log = scaffold(a, t, ["purpose_code"], flavor)
            if rc not in (0, 1):
                return [f"baseline scaffold from {a} exited {rc}: {log[-200:]}"]
        for rel in WATCHED:
            if (new_t / rel).read_bytes() != (old_t / rel).read_bytes():
                out.append(f"{rel} ({flavor}) renders differently with sync off than before "
                           "sync existed")
    return out


# ------------------------------------------------------------------------------ the run
def run(assets: pathlib.Path, work: pathlib.Path, quick: bool, full: bool = True) -> list[str]:
    out: list[str] = []
    profiles = PROFILES[:1] if quick else PROFILES
    flavors = FLAVORS[:1] if quick else FLAVORS
    for prof in profiles:
        for flavor in flavors:
            label = f"{prof}/{flavor}"
            off = work / f"off-{prof}-{flavor}"
            rc, log = scaffold(assets, off, [prof], flavor)
            if rc not in (0, 1) or not (off / ".claude").is_dir():
                out.append(f"[off {label}] scaffold exited {rc}: {log[-300:]}")
                continue
            files = text_files(off)
            out += [f"[off {label}] {m}" for m in paths_absent(off)]
            out += [f"[off {label}] {m}" for m in strings_only_on_the_switch(files)]
            out += [f"[off {label}] {m}" for m in loaded_files_clean(files)]
            out += [f"[off {label}] {m}" for m in task_cli_quiet(off)]
    flavor = FLAVORS[0]
    one = work / "on-gh_sync"
    rc, log = scaffold(assets, one, ["purpose_code", "gh_sync"], flavor)
    if rc not in (0, 1):
        return out + [f"[on gh_sync] scaffold exited {rc}: {log[-300:]}"]
    out += [f"[on gh_sync] {m}" for m in paths_absent(one, (".github/workflows/board-sync.yml",))]
    out += [f"[on gh_sync] `{p}` is missing" for p in SYNC_PATHS[:2] if not (one / p).is_file()]
    both = work / "on-both"
    rc, log = scaffold(assets, both, ["purpose_code", *SYNC_FLAGS], flavor)
    if rc not in (0, 1):
        return out + [f"[on both] scaffold exited {rc}: {log[-300:]}"]
    out += [f"[on both] {m}" for m in workflow_shape(both)]
    out += [f"[on both] {m}" for m in loaded_files_clean(text_files(both))]
    if full:
        out += [f"[on both] {m}" for m in harness_check(both)]
        out += [f"[on both] {m}" for m in installed_selftest(both)]
    # round trip: on -> off with --prune, then compare with a fresh off scaffold
    rc, log = scaffold(assets, both, ["purpose_code"], flavor, ("--prune", ",".join(SYNC_FLAGS)))
    if rc != 0:
        out.append(f"[round trip] --prune exited {rc}: {log[-300:]}")
    fresh = work / "off-fresh"
    scaffold(assets, fresh, ["purpose_code"], flavor)
    out += [f"[round trip] {m}" for m in same_tree(both, fresh)]
    edited = work / "on-edited"
    scaffold(assets, edited, ["purpose_code", *SYNC_FLAGS], flavor)
    cmd = edited / ".claude" / "commands" / "board-sync.md"
    cmd.write_text(cmd.read_text(encoding="utf-8") + "\nA line the user added.\n",
                   encoding="utf-8", newline="\n")
    rc, log = scaffold(assets, edited, ["purpose_code"], flavor, ("--prune", ",".join(SYNC_FLAGS)))
    if "CONFLICT" not in log or "board-sync.md" not in log or not cmd.is_file():
        out.append("[round trip] a hand-edited board-sync.md was not reported CONFLICT and kept")
    return out


# ------------------------------------------------------------------------------ self-test
def self_test(work: pathlib.Path) -> list[str]:
    """-> the detectors that did NOT fire on their mutant (empty = every one fired)."""
    dead = []

    def mutant(name: str, change) -> pathlib.Path:
        a = work / f"mut-{name}"
        shutil.copytree(ASSETS, a)
        change(a)
        return a

    def append(rel: str, text: str):
        def change(a):
            p = a / rel
            p.write_text(p.read_text(encoding="utf-8") + text, encoding="utf-8", newline="\n")
        return change

    a = mutant("rule", append("claude/rules/task-tracking.md", "\nSee gh-sync for the mirror.\n"))
    t = work / "st-rule"
    scaffold(a, t, ["purpose_code"], "posix")
    files = text_files(t)
    if not strings_only_on_the_switch(files):
        dead.append("a sync string in an always-loaded rule did not fail the one-file check")
    if not loaded_files_clean(files):
        dead.append("a sync string in an always-loaded rule did not fail the loaded-files check")

    def drop_when(a):
        p = a / "manifest.json"
        m = json.loads(p.read_text(encoding="utf-8"))
        for e in m["files"]:
            if e["src"] == "scripts/gh-sync.py":
                e.pop("when", None)
        p.write_text(json.dumps(m, indent=2), encoding="utf-8", newline="\n")
    t = work / "st-when"
    scaffold(mutant("when", drop_when), t, ["purpose_code"], "posix")
    if not paths_absent(t):
        dead.append("a manifest entry without `when` did not fail the paths check")

    def leak_secret(a):
        p = a / "ci" / "github" / "board-sync.yml.tmpl"
        p.write_text(p.read_text(encoding="utf-8") + "# PROJECT_TOKEN\n", encoding="utf-8",
                     newline="\n")
    t = work / "st-secret"
    scaffold(mutant("secret", leak_secret), t, ["purpose_code", *SYNC_FLAGS], "posix")
    if not workflow_shape(t):
        dead.append("a fourth mention of the secret did not fail the workflow check")

    def open_block(a):
        p = a / "claude" / "commands" / "task-resume.md"
        p.write_text(p.read_text(encoding="utf-8") + "\nRun gh-sync status.\n", encoding="utf-8",
                     newline="\n")
    m = mutant("open", open_block)
    t = work / "st-open"
    scaffold(m, t, ["purpose_code"], "posix")
    if not strings_only_on_the_switch(text_files(t)):
        dead.append("an ungated sync line in /task-resume did not fail the one-file check")
    if not baseline(m, ASSETS, work / "st-base"):
        dead.append("a changed /task-resume did not fail the baseline comparison")

    t = work / "st-task"
    scaffold(ASSETS, t, ["purpose_code"], "posix")
    tp = t / ".claude" / "scripts" / "task.py"
    head = "def main(argv: list[str] | None = None) -> int:\n"
    tp.write_text(tp.read_text(encoding="utf-8").replace(
        head, head + '    print("queued for GitHub sync")\n', 1), encoding="utf-8", newline="\n")
    if not task_cli_quiet(t):
        dead.append("task.py printing about sync did not fail the task-CLI check")

    t = work / "st-prune"
    scaffold(ASSETS, t, ["purpose_code", *SYNC_FLAGS], "posix")
    fresh = work / "st-prune-fresh"
    scaffold(ASSETS, fresh, ["purpose_code"], "posix")
    if not same_tree(t, fresh):
        dead.append("an on scaffold compared with an off one did not fail the round-trip check")
    return dead


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--quick", action="store_true", help="one profile on one flavor")
    ap.add_argument("--baseline-assets", type=pathlib.Path, default=None,
                    help="an assets tree from before sync, for the byte-identical comparison")
    args = ap.parse_args()
    work = pathlib.Path(tempfile.mkdtemp(prefix="check-gh-sync-absent-"))
    try:
        dead = self_test(work / "self")
        if dead:
            print("DEAD CHECK - check_gh_sync_absent cannot be trusted:")
            for d in dead:
                print(f"  {d}")
            return 1
        print("self-test: ok - every detector fires on its mutant")
        found = run(ASSETS, work / "run", args.quick)
        if args.baseline_assets:
            found += [f"[baseline] {m}" for m in
                      baseline(ASSETS, args.baseline_assets.resolve(), work / "base")]
    finally:
        shutil.rmtree(work, ignore_errors=True)
    for f in found:
        print(f"  FAIL  {f}")
    n = len(PROFILES[:1] if args.quick else PROFILES) * len(FLAVORS[:1] if args.quick else FLAVORS)
    print(f"gh-sync absent: {n} off harness(es), 2 on, 1 round trip - "
          + ("clean" if not found else f"{len(found)} finding(s)"))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
