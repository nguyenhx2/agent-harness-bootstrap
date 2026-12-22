#!/usr/bin/env python3
"""Decide which of eval.yml's jobs a change needs. The scope decision is itself a gate.

The main CI used to run everything on every push: a typo fixed in a README paid for two hook
flavors on three operating systems, every mermaid diagram rendered in headless Chrome, and a
release build of the viewer. This script reads the changed files and turns each expensive job on
only when something it checks changed. The cheap cross-file gates (figures, sections, plugin drift,
release sync) are not scoped at all: they run on every change.

The rules are conservative by construction:
  - a schedule, a manual dispatch or a tag runs EVERYTHING (the nightly and release safety net);
  - so does a diff that cannot be computed (a new branch, a force push past the base, no git);
  - so does a change to the CI itself (.github/, this script, gate_prereq.py);
  - so does any file no rule below recognises. A new top-level folder is unknown until a rule
    names it, and unknown means full, never "nothing to run".

Job flags (written to $GITHUB_OUTPUT as name=true|false):
  guardrails  the guardrail eval, benchmark, integration, port adapter, cross-OS matrix
  mermaid     render every mermaid diagram - only when a changed .md carries a mermaid block
  rust        cargo test and cargo audit for tools/harness-view
  parity      the two graph scanners agree (Rust side + harness-graph.py + fresh scaffolds)
  hooks       shellcheck and PSScriptAnalyzer over the hook scripts

    python scripts/ci_scope.py --base SHA --head SHA [--event push] [--ref refs/heads/main]
    python scripts/ci_scope.py --files README.md tools/harness-view/crates/hv-core/src/scan.rs
    python scripts/ci_scope.py --self-test

In CI the inputs come from the environment (CI_EVENT, CI_REF, CI_BASE, CI_HEAD), never from
template expansion into the script, so a crafted ref name is data.
"""
from __future__ import annotations

import argparse
import fnmatch
import os
import pathlib
import re
import subprocess
import sys
from collections.abc import Callable, Iterable

ROOT = pathlib.Path(__file__).resolve().parent.parent
JOBS = ("guardrails", "mermaid", "rust", "parity", "hooks")
ZERO_SHA = "0" * 40

# A change to any of these re-runs everything: they decide what every other job does.
FULL = (".github/workflows/*", ".github/actions/*", ".github/codeql/*", "scripts/ci_scope.py",
        "scripts/gate_prereq.py")

# pattern -> the jobs a change matching it needs. The FIRST matching rule decides; fnmatch's `*`
# crosses `/`. Order therefore matters: a narrow exception sits above the broad rule it carves out.
RULES: tuple[tuple[str, tuple[str, ...]], ...] = (
    # The skill a harness is scaffolded from: the eval fires payloads at its hooks, and the
    # parity gate scans a fresh scaffold with both scanners.
    ("harness-bootstrap/assets/*", ("guardrails", "parity")),
    ("harness-bootstrap/scripts/*", ("guardrails", "parity")),
    ("shared/*", ("guardrails", "parity")),         # the scaffold engine both skills are built with
    ("harness-bootstrap/*", ()),                    # SKILL.md, README, CHANGELOG: cheap gates
    ("eval/*", ("guardrails", "parity")),           # parity loads the eval's scaffold vars
    ("benchmark/*", ("guardrails",)),
    ("scripts/check_integration.py", ("guardrails",)),
    ("scripts/check_roster.py", ("guardrails",)),
    ("tools/harness-view/*.md", ()),                # the viewer's README, SCHEMA, CHANGELOG
    ("tools/harness-view/*", ("rust", "parity")),
    ("scripts/check_graph_parity.py", ("parity",)),
    ("scripts/package_app.py", ("rust",)),          # packs and starts the built programs there
    ("scripts/check_installer.py", ("rust",)),
    ("scripts/check_mermaid.py", ("mermaid",)),
    ("scripts/check_shell.py", ("hooks",)),
    ("scripts/check_ps.py", ("hooks",)),
    # Known, and covered by the always-on gates job alone.
    ("scripts/*", ()),
    ("spec-builder/*", ()),
    ("plugins/*", ()),                              # generated; build_plugins --check gates it
    (".claude-plugin/*", ()),
    (".agents/*", ()),
    (".claude/*", ()),
    ("docs/*", ()),
    ("site/*", ()),
    ("presentation/*", ()),
    ("video/*", ()),
    ("*.md", ()),
    (".github/*", ()),                              # FUNDING.yml, issue templates
    (".gitignore", ()),
    (".gitattributes", ()),
)
# Added on top of whichever rule decided: a hook script is linted wherever it lives.
ALSO: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("*.sh", ("hooks",)),
    ("*.ps1", ("hooks",)),
)


# The viewer's build and tests read files OUTSIDE tools/harness-view: include_str! compiles
# harness-bootstrap/assets/references/models-and-tools.json into the binary, and a test walks
# ../../harness-bootstrap/assets and ../../.claude as its corpus. A change to any of those can
# break `cargo test` without touching the crate, so they select the rust job. The list is read
# from the Rust sources on every run rather than written here, so it cannot fall behind them.
VIEWER = "tools/harness-view"
RUST_LITERAL = re.compile(r'"((?:\.\./)+[^"\\\n]*)"')
INCLUDE = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"\s*\)')


def rust_sources(root: pathlib.Path = ROOT) -> list[pathlib.Path]:
    # A Cargo workspace since 2.0: each crate under crates/ has its own src/, tests/, build.rs.
    ws = root / VIEWER
    return sorted([*ws.glob("crates/*/src/**/*.rs"), *ws.glob("crates/*/tests/*.rs"),
                   *ws.glob("crates/*/build.rs")])


def crate_dir(src: pathlib.Path, root: pathlib.Path) -> pathlib.Path:
    """The crate a source file belongs to: the nearest folder above it with a Cargo.toml."""
    for p in src.parents:
        if (p / "Cargo.toml").is_file():
            return p
    return root / VIEWER


def _outside(path: pathlib.Path, root: pathlib.Path) -> str | None:
    """`path` as a repo-relative pattern when it exists in the repo but outside the crate."""
    try:
        rel = path.resolve().relative_to(root.resolve()).as_posix()
    except (ValueError, OSError):
        return None
    if rel == VIEWER or rel.startswith(VIEWER + "/") or not path.exists():
        return None
    return rel + "/*" if path.is_dir() else rel


def rust_deps(root: pathlib.Path = ROOT) -> tuple[str, ...]:
    """Repo paths outside the crate that its Rust sources name with a `../` literal.

    A literal is resolved against its own file (how include_str! reads it) and against its crate's
    root (how a CARGO_MANIFEST_DIR join reads it); whichever lands on something that exists counts.
    Literals that resolve to nothing - the path-traversal payloads the tests feed in - drop out.
    """
    found: set[str] = set()
    for src in rust_sources(root):
        try:
            text = src.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        for lit in RUST_LITERAL.findall(text):
            for base in (src.parent, crate_dir(src, root)):
                pat = _outside(base / lit, root)
                if pat:
                    found.add(pat)
    return tuple(sorted(found))


def has_mermaid(rel: str) -> bool:
    """True when the file as it is now carries a mermaid block. A deleted file has none."""
    p = ROOT / rel
    try:
        return "```mermaid" in p.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return False


def classify(files: Iterable[str], forced: str | None = None,
             mermaid: Callable[[str], bool] = has_mermaid,
             deps: tuple[str, ...] | None = None) -> tuple[dict[str, bool], list[str]]:
    """-> ({job: needed}, reasons). `forced` names a reason to run everything regardless."""
    also_rules = (*ALSO, *((d, ("rust",)) for d in (rust_deps() if deps is None else deps)))
    files = sorted({f.replace("\\", "/").removeprefix("./") for f in files if f})
    if forced:
        return {j: True for j in JOBS}, [f"full run: {forced}"]
    if not files:
        return {j: True for j in JOBS}, ["full run: the change set is empty, so nothing narrows "
                                         "it"]
    need = {j: False for j in JOBS}
    reasons: list[str] = []
    for f in files:
        if any(fnmatch.fnmatchcase(f, p) for p in FULL):
            return {j: True for j in JOBS}, [f"full run: {f} changes the CI itself"]
        rule = next((jobs for pat, jobs in RULES if fnmatch.fnmatchcase(f, pat)), None)
        if rule is None:
            return {j: True for j in JOBS}, [f"full run: no rule knows {f}, and unknown means "
                                             f"full"]
        also = [j for pat, jobs in also_rules if fnmatch.fnmatchcase(f, pat) for j in jobs]
        for jobs in (rule, also):
            for j in jobs:
                if not need[j]:
                    reasons.append(f"{j}: {f}")
                need[j] = True
        if f.endswith(".md") and not need["mermaid"] and mermaid(f):
            need["mermaid"] = True
            reasons.append(f"mermaid: {f} carries a mermaid block")
    return need, reasons


def changed_files(base: str, head: str, event: str = "push",
                  repo: pathlib.Path = ROOT) -> list[str] | None:
    """-> the files changed between base and head, or None when that cannot be computed.

    A pull request is compared from the merge base (three dots): what the branch adds to its
    base. A push is compared tree to tree, before..after (two endpoints): after a force push the
    old tip is not an ancestor of the new one, and a merge-base diff would silently drop every
    path the rewritten commits had touched.
    """
    if not base or not head or base.strip("0") == "":
        return None
    spec = f"{base}...{head}" if event == "pull_request" else f"{base}..{head}"
    try:
        r = subprocess.run(["git", "diff", "--name-only", "--no-renames", spec],
                           cwd=str(repo), capture_output=True, text=True, encoding="utf-8",
                           errors="replace", timeout=120)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if r.returncode != 0:
        return None
    return [line.strip() for line in r.stdout.splitlines() if line.strip()]


# (label, files, jobs that MUST be on, jobs that MUST be off). A row that loses a required job is
# exactly the regression this file can introduce: a change merged without the check it needed.
SELF_TEST = (
    ("docs only", ["README.md", "docs/RELEASING.md", "site/index.html"], (), JOBS),
    ("docs with a diagram", ["docs/FLOWS.md"], ("mermaid",),
     ("guardrails", "rust", "parity", "hooks")),
    ("viewer source", ["tools/harness-view/crates/hv-core/src/scan.rs"], ("rust", "parity"),
     ("guardrails", "mermaid", "hooks")),
    ("viewer docs", ["tools/harness-view/SCHEMA.md"], (), JOBS),
    # A viewer test reads harness-bootstrap/assets as its corpus, so an asset change selects rust.
    ("hook asset", ["harness-bootstrap/assets/claude/hooks/guard-egress.sh"],
     ("guardrails", "parity", "hooks", "rust"), ()),
    # Compiled into the binary by include_str! in agentedit.rs (a Codex review finding).
    ("embedded model list", ["harness-bootstrap/assets/references/models-and-tools.json"],
     ("rust", "guardrails", "parity"), ("hooks",)),
    ("scaffolder", ["harness-bootstrap/scripts/scaffold.py"], ("guardrails", "parity"), ("rust",)),
    ("shared engine", ["shared/scaffold_engine.py"], ("guardrails", "parity"), ("rust",)),
    ("eval", ["eval/guardrail_eval.py"], ("guardrails", "parity"), ("rust",)),
    ("spec-builder", ["spec-builder/scripts/scaffold.py"], (), JOBS),
    ("cheap gate", ["scripts/check_numbers.py"], (), JOBS),
    ("repo hook", [".claude/hooks/guard-pr-merge.sh"], ("hooks", "rust"), ("guardrails",)),
    ("workflow", [".github/workflows/eval.yml"], JOBS, ()),
    ("funding links", [".github/FUNDING.yml"], (), JOBS),
    ("the scope rules", ["scripts/ci_scope.py"], JOBS, ()),
    ("unknown file", ["Makefile"], JOBS, ()),
    ("unknown folder", ["newthing/x.py"], JOBS, ()),
)


def self_test() -> list[str]:
    problems = []
    diagrams = {"docs/FLOWS.md"}
    for label, files, on, off in SELF_TEST:
        need, _ = classify(files, mermaid=lambda f: f in diagrams)
        lost = [j for j in on if not need[j]]
        extra = [j for j in off if need[j]]
        if lost:
            problems.append(f"{label} {files}: needs {lost} but they would be skipped")
        if extra:
            problems.append(f"{label} {files}: runs {extra}, which nothing in it touches")
    for reason in ("schedule", "tag"):
        need, _ = classify(["README.md"], forced=reason)
        if not all(need.values()):
            problems.append(f"a forced full run ({reason}) skipped a job")
    need, _ = classify([])
    if not all(need.values()):
        problems.append("an empty or unknown change set skipped a job instead of running all")
    # Every include_str!/include_bytes! that reaches outside the crate, found by a grep that is
    # independent of rust_deps(), must select the rust job.
    for src in rust_sources():
        try:
            text = src.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        for lit in INCLUDE.findall(text):
            target = (src.parent / lit).resolve()
            try:
                rel = target.relative_to(ROOT.resolve()).as_posix()
            except ValueError:
                continue
            if rel.startswith(VIEWER + "/"):
                continue
            if not classify([rel], mermaid=lambda f: False)[0]["rust"]:
                problems.append(f"{src.relative_to(ROOT).as_posix()} embeds {rel}, but a change "
                                f"to it does not select the rust job")
    if changed_files(ZERO_SHA, "HEAD") is not None:
        problems.append("a new branch (zero base) produced a diff instead of a full run")
    if changed_files("", "HEAD") is not None:
        problems.append("a push with no `before` produced a diff instead of a full run")
    problems += force_push_test()
    return problems


def force_push_test() -> list[str]:
    """A force push replaced commit B (touching b.txt) with C (touching c.txt) on top of A.

    before=B, after=C: the push diff must name BOTH files, because b.txt changed back. A
    merge-base diff names only c.txt. Built in a throwaway repository; skipped without git.
    """
    import shutil
    import tempfile
    if shutil.which("git") is None:
        return []
    with tempfile.TemporaryDirectory() as td:
        repo = pathlib.Path(td)

        def git(*args: str) -> str:
            r = subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c",
                                "commit.gpgsign=false", *args], cwd=str(repo),
                               capture_output=True, text=True, encoding="utf-8", timeout=60)
            if r.returncode != 0:
                raise RuntimeError(r.stderr.strip())
            return r.stdout.strip()

        try:
            git("init", "-q")
            (repo / "a.txt").write_text("a\n", encoding="utf-8")
            git("add", "a.txt")
            git("commit", "-q", "-m", "A")
            a = git("rev-parse", "HEAD")
            (repo / "b.txt").write_text("b\n", encoding="utf-8")
            git("add", "b.txt")
            git("commit", "-q", "-m", "B")
            b = git("rev-parse", "HEAD")
            git("reset", "-q", "--hard", a)
            (repo / "c.txt").write_text("c\n", encoding="utf-8")
            git("add", "c.txt")
            git("commit", "-q", "-m", "C")
            c = git("rev-parse", "HEAD")
        except (RuntimeError, OSError, subprocess.TimeoutExpired) as e:
            return [f"could not build the force-push fixture: {e}"]
        problems = []
        push = changed_files(b, c, "push", repo)
        if sorted(push or []) != ["b.txt", "c.txt"]:
            problems.append(f"a force push from B to C reported {push}, expected b.txt and c.txt "
                            f"- a path the rewrite removed would skip its checks")
        pr = changed_files(a, c, "pull_request", repo)
        if pr != ["c.txt"]:
            problems.append(f"a pull request from A to C reported {pr}, expected only c.txt")
        return problems


def main() -> int:
    ap = argparse.ArgumentParser(description="Which eval.yml jobs does this change need?")
    ap.add_argument("--files", nargs="*", help="classify these paths instead of a git diff")
    ap.add_argument("--base", default=os.environ.get("CI_BASE", ""))
    ap.add_argument("--head", default=os.environ.get("CI_HEAD", ""))
    ap.add_argument("--event", default=os.environ.get("CI_EVENT", ""))
    ap.add_argument("--ref", default=os.environ.get("CI_REF", ""))
    ap.add_argument("--github-output", default=os.environ.get("GITHUB_OUTPUT", ""),
                    help="append name=value lines here (default: $GITHUB_OUTPUT)")
    ap.add_argument("--self-test", action="store_true", help="run only the self-test")
    a = ap.parse_args()

    problems = self_test()
    if problems:
        print("FAIL: ci_scope self-test - a change could skip a check it needs:")
        for p in problems:
            print(f"  {p}")
        return 1
    print(f"  self-test: {len(SELF_TEST)} change sets each select exactly the jobs they need")
    if a.self_test:
        return 0

    forced = None
    files: list[str] = []
    if a.files is not None:
        files = a.files
    elif a.event in ("schedule", "workflow_dispatch"):
        forced = f"{a.event} event"
    elif a.ref.startswith("refs/tags/"):
        forced = f"tag {a.ref[len('refs/tags/'):]}"
    else:
        got = changed_files(a.base, a.head, a.event)
        if got is None:
            forced = (f"no diff between {a.base[:12] or '?'} and {a.head[:12] or '?'} could be "
                      f"computed")
        else:
            files = got
            print(f"  {len(files)} changed file(s) between {a.base[:12]} and {a.head[:12]}")

    need, reasons = classify(files, forced)
    for r in reasons:
        print(f"  {r}")
    print("  jobs: " + ", ".join(f"{j}={'on' if v else 'off'}" for j, v in need.items()))
    if a.github_output:
        try:
            with open(a.github_output, "a", encoding="utf-8", newline="\n") as f:
                for j, v in need.items():
                    f.write(f"{j}={'true' if v else 'false'}\n")
        except OSError as e:
            print(f"error: cannot write {a.github_output}: {e}", file=sys.stderr)
            return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
