#!/usr/bin/env python3
"""Render every mermaid block in the repo and fail on any that does not draw.

GitHub renders mermaid server-side and shows "Unable to render rich display" when a block does not
parse. That message says nothing about which line is wrong, so the only way to find out is to render
the block yourself. This does that, with the same engine GitHub uses.

Needs node (it runs `npx @mermaid-js/mermaid-cli`). npx is started through node itself, never
through a shell: on Windows `npx` is a .cmd file, and running it used to need `shell=True`, which
put cmd.exe's quoting rules between this script and its arguments. Locally a missing node SKIPS
loudly; with --require, or under CI=true, it fails (scripts/gate_prereq.py).

A clean exit means something was rendered: scanning the repository and finding no mermaid block at
all is a failure, because that is what a broken fence detector looks like from the outside.

    python scripts/check_mermaid.py              # check every .md
    python scripts/check_mermaid.py README.md docs/FLOWS.md
    python scripts/check_mermaid.py --require    # a missing node is a failure
    python scripts/check_mermaid.py --self-test  # prove the detectors and the renderer can fail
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
MERMAID_CLI = "@mermaid-js/mermaid-cli@11.17.0"
# The first render downloads mermaid-cli and a browser driver; later ones take seconds. A hung
# Chrome must still end the run with a message rather than holding the job until GitHub kills it.
RENDER_TIMEOUT = 300


def find_blocks(text: str) -> list[tuple[str, bool]]:
    """Return (source, closing_on_own_line) for every ```mermaid block.

    A closing fence must sit on a line by itself (CommonMark). mermaid-cli does not care - it splits
    on the ``` wherever it is - but GitHub does: a fence glued to the last content line
    (`    class A art` + ```` ``` ````) never closes the block, so GitHub pulls the following prose
    into the diagram and fails to parse it. That exact bug shipped once and rendered fine locally.
    """
    lines = text.splitlines()
    blocks: list[tuple[str, bool]] = []
    i = 0
    while i < len(lines):
        if lines[i].rstrip() == "```mermaid":
            body: list[str] = []
            j, closing_ok = i + 1, False
            while j < len(lines):
                line = lines[j]
                if re.match(r"^\s*```\s*$", line):          # proper closing fence, own line
                    closing_ok = True
                    break
                if line.rstrip().endswith("```"):           # fence glued to content
                    body.append(line.rstrip()[:-3])
                    closing_ok = False
                    break
                body.append(line)
                j += 1
            blocks.append(("\n".join(body), closing_ok))
            i = j + 1
        else:
            i += 1
    return blocks


# A label containing a tag-shaped token - "<name>", "<slug>", "<T>" - is parsed as HTML by the
# renderer. mermaid-cli silently EATS it: the diagram still renders, the text is just gone. GitHub's
# sanitiser is stricter and fails the whole block with "Unable to render rich display", naming
# neither the file nor the line. So this is checked before rendering, because rendering will not
# catch it. <br/> is the one tag a label may legitimately carry.
# The lookahead requires a letter or a slash right after the "<", so mermaid's own bidirectional
# arrows (<-->, <==>, <-.->) are not mistaken for tags.
TAGLIKE = re.compile(r"<(?!br\s*/?>)(?=[A-Za-z/])[^<>\n]{1,30}>")


# One theme for every diagram: who acts has the same colour as in the figures of docs/assets
# (docs/assets/src/README.md). A new colour is added here or nowhere.
THEME = {
    "det": "fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033",    # a script
    "mod": "fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033",    # an AI model
    "hum": "fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033",    # a person
    "gate": "fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033",   # a guard
    "art": "fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033",    # a file
}


def theme(src: str) -> list[str]:
    """The class definitions are the shared ones, and every class a node uses is defined."""
    problems, defined = [], set()
    for n, line in enumerate(src.splitlines(), 1):
        m = re.match(r"\s*classDef\s+(\S+)\s+(.*?)\s*$", line)
        if m:
            defined.add(m[1])
            if THEME.get(m[1]) != m[2]:
                problems.append(f"line {n}: `classDef {m[1]}` is not the shared one. Copy it from "
                                f"THEME in scripts/check_mermaid.py.")
    used = set(re.findall(r"^\s*class\s+[\w,]+\s+(\w+)\s*$", src, re.M)) | set(re.findall(r":::(\w+)", src))
    problems += [f"the class `{c}` is used and never defined, so its nodes have no colour"
                 for c in sorted(used - defined)]
    return problems


def lint(src: str) -> list[str]:
    problems = theme(src)
    for n, line in enumerate(src.splitlines(), 1):
        stripped = line.strip()
        if stripped.startswith(("%%", "classDef", "class ", "style ")):
            continue
        for m in TAGLIKE.finditer(line):
            problems.append(f"line {n}: '{m.group(0)}' is parsed as an HTML tag and the text is "
                            f"dropped. Rewrite the label without angle brackets.")
        # ';' ends a statement in mermaid, so one inside a message truncates the line.
        if ";" in stripped and not stripped.startswith(("classDef", "class ", "style ")):
            if re.match(r"\s*(Note (over|right of|left of)|[\w-]+\s*-?-?>>?)", line):
                problems.append(f"line {n}: ';' ends a mermaid statement. Use a comma or a hyphen.")
    return problems


def npx_command() -> list[str] | None:
    """-> the argv prefix that runs npx without a shell, or None when node is not installed.

    npm ships npx as a JavaScript entry point next to node: <node dir>/node_modules/npm/bin on
    Windows, <prefix>/lib/node_modules/npm/bin elsewhere. Running that file with node is the same
    program the npx wrapper runs, minus the wrapper. On POSIX the `npx` on PATH is itself an
    executable script, so it is the fallback there; on Windows it is a .cmd, which needs cmd.exe,
    so there is no fallback.
    """
    node = shutil.which("node")
    if node is None:
        return None
    base = pathlib.Path(node).resolve().parent
    for cli in (base / "node_modules/npm/bin/npx-cli.js",
                base.parent / "lib/node_modules/npm/bin/npx-cli.js"):
        if cli.is_file():
            return [node, str(cli)]
    npx = shutil.which("npx")
    if npx and os.name != "nt":
        return [npx]
    return None


def render(src: str, npx: list[str]) -> tuple[bool, str]:
    with tempfile.TemporaryDirectory() as td:
        t = pathlib.Path(td)
        mmd, out = t / "d.mmd", t / "d.svg"
        mmd.write_text(src, encoding="utf-8")

        # mermaid-cli drives a headless Chrome through puppeteer. In a container without a user
        # namespace (GitHub Actions, most CI images) Chrome's sandbox cannot start, and it fails
        # with "Failed to launch the browser process: Code: null" - which looks exactly like a
        # broken diagram. Disable the sandbox: the input is our own repo, not untrusted content.
        cfg = t / "puppeteer.json"
        cfg.write_text('{"args": ["--no-sandbox", "--disable-setuid-sandbox"]}', encoding="utf-8")

        try:
            r = subprocess.run(
                [*npx, "-y", MERMAID_CLI, "-i", str(mmd), "-o", str(out), "-q", "-p", str(cfg)],
                capture_output=True, text=True, encoding="utf-8", errors="replace",
                timeout=RENDER_TIMEOUT,
            )
        except subprocess.TimeoutExpired:
            return False, f"mermaid-cli did not finish within {RENDER_TIMEOUT}s"
        except OSError as e:
            return False, f"could not start mermaid-cli: {e}"
        if r.returncode == 0 and out.is_file() and out.stat().st_size > 0:
            return True, ""
        err = (r.stderr or r.stdout).strip().splitlines()
        # keep the lines that actually name the problem
        useful = [l for l in err if any(k in l.lower() for k in
                                        ("error", "expecting", "got '", "parse"))]
        return False, " | ".join(useful[:3]) or "render produced nothing"


# The self-test's fixtures. GLUED closes its fence on the content line, TAG and SEMI each carry one
# lint defect, BROKEN does not parse, and CLEAN is all of them fixed.
CLEAN = "flowchart LR\n  A[start] --> B[end]"
SELF_TEST_MD = (
    "# t\n\n```mermaid\n" + CLEAN + "\n```\n\nprose\n\n"
    "```mermaid\nflowchart LR\n  A --> B```\n\nmore prose\n"
)
TAG = "flowchart LR\n  A[read <name>] --> B"
SEMI = "sequenceDiagram\n  A->>B: one; two"
THEMED = f"flowchart LR\n  A --> B:::det\n  classDef det {THEME['det']}\n  class A det"
BROKEN = "flowchart LR\n  A --> --> B["


def self_test(npx: list[str] | None) -> list[str]:
    """Every detector must be able to go red, and the clean case must stay green."""
    problems = gate_prereq.self_test()
    blocks = find_blocks(SELF_TEST_MD)
    if [ok for _, ok in blocks] != [True, False]:
        problems.append(f"find_blocks: expected one closed and one glued block, got {blocks}")
    if lint(CLEAN):
        problems.append(f"lint flags a clean diagram: {lint(CLEAN)}")
    if not lint(TAG):
        problems.append("lint misses a tag-shaped label, which GitHub refuses to render")
    if not lint(SEMI):
        problems.append("lint misses a ';' inside a message, which truncates the statement")
    if theme(THEMED):
        problems.append(f"theme flags the shared colours: {theme(THEMED)}")
    if not theme(THEMED.replace("#7C3AED", "#2D6A4F")):
        problems.append("theme misses a colour of its own")
    if not theme(THEMED.replace("class A det", "class A mod")) or not theme(THEMED.replace(":::det", ":::mod")):
        problems.append("theme misses a class that is used and not defined")
    if npx is not None:
        ok, err = render(CLEAN, npx)
        if not ok:
            problems.append(f"render fails a valid diagram: {err}")
        ok, _ = render(BROKEN, npx)
        if ok:
            problems.append("render accepts a diagram that does not parse")
    return problems


def main() -> int:
    ap = argparse.ArgumentParser(description="Render every mermaid block in the repo.")
    ap.add_argument("files", nargs="*", help="Markdown files (default: every .md in the repo)")
    ap.add_argument("--require", action="store_true",
                    help="a missing node fails instead of skipping (implied by CI=true)")
    ap.add_argument("--self-test", action="store_true", help="run only the self-test")
    a = ap.parse_args()

    npx = npx_command()
    problems = self_test(npx)
    if problems:
        print("FAIL: check_mermaid self-test - this gate cannot be trusted:")
        for p in problems:
            print(f"  {p}")
        return 1
    print("  self-test: fence, tag, ';' and theme detectors fire"
          + (", the renderer accepts a valid diagram and refuses a broken one" if npx else
             " (renderer not exercised: node is not installed)"))
    if npx is None:
        return gate_prereq.absent(
            "node", "no mermaid diagram was rendered",
            "Install Node.js (it brings npm and npx).", gate_prereq.required(sys.argv))
    if a.self_test:
        return 0

    files = [ROOT / f for f in a.files] if a.files else sorted(ROOT.rglob("*.md"))
    # baseline/ is the superseded skill, vendored only so its byte counts can be recomputed.
    # It is not maintained, so its diagrams are not this repo's problem.
    skip = {".git", "node_modules", ".eval-workdir", "dist", "baseline", "worktrees"}
    files = [f for f in files if not (skip & set(f.relative_to(ROOT).parts))]

    total = failed = 0
    for f in files:
        rel = f.relative_to(ROOT).as_posix() if f.is_relative_to(ROOT) else str(f)
        try:
            text = f.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as e:
            failed += 1
            print(f"  FAIL  {rel}: cannot be read as UTF-8 text ({type(e).__name__}: {e})")
            continue
        for i, (b, closing_ok) in enumerate(find_blocks(text), 1):
            total += 1

            if not closing_ok:
                failed += 1
                print(f"  FAIL  {rel} block {i}: closing ``` is glued to the last line. Put it on "
                      f"its own line, or GitHub will not close the block.")
                continue

            issues = lint(b)
            if issues:
                failed += 1
                print(f"  FAIL  {rel} block {i}:")
                for p in issues:
                    print(f"          {p}")
                continue

            ok, err = render(b, npx)
            if ok:
                print(f"  ok    {rel} block {i}")
            else:
                failed += 1
                print(f"  FAIL  {rel} block {i}: {err}")

    print(f"\n  {total - failed}/{total} mermaid blocks render.")
    if total == 0 and not a.files:
        print("  FAIL  the whole repository yielded no mermaid block. The docs carry dozens, so "
              "the fence detector or the file walk is broken - nothing was checked.")
        return 1
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
