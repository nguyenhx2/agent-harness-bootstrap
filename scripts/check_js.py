#!/usr/bin/env python3
"""Syntax-check the JavaScript this repo ships inside self-contained HTML pages.

Most of it is inline: the page `graph-html.py` writes, the deck, and the video
page carry their JavaScript in a <script> block. Nothing executes that
JavaScript in CI, so a syntax error ships silently and the only symptom is a
blank canvas - which is exactly what happened when a string literal in ui.html
was broken across real newlines. The whole script died, the page rendered its
chrome, and the graph never appeared.

The viewer's UI is the exception, and the reason this script has two lists. Its
script moved out of `tools/harness-view/crates/hv-cli/src/ui.html` into a real
`tools/harness-view/crates/hv-cli/src/ui.js` (spliced back in by serve.rs) so that GitHub
detects JavaScript and CodeQL analyses the one page that renders scanned
repository text into the DOM. ui.html still has <script> tags after that move,
but they hold only the `/*__VENDOR__*/` and `/*__UI_JS__*/ ` placeholders: a
comment, which parses cleanly forever. Leaving ui.html in SOURCES alone would
therefore have kept printing "ok" while checking nothing - the exact failure
this script exists to prevent - so ui.js is checked by path in JS_SOURCES, and
those entries are REQUIRED: a missing or shrunken one fails the run instead of
warning past it.

This runs `node --check` over every block and every listed file. Locally node is
a soft dependency: when it is missing the check SKIPS loudly and exits 0, so a
contributor without node can still run the rest. A required run - `--require`,
or `CI=true`, which every GitHub Actions job sets - FAILS instead, because there
the skip would be a green tick over a check that never ran (invariant 2). The
policy is the same as `scripts/gate_prereq.py`'s.

It also enforces repository invariant 5 for the viewer: no first-party script of
`tools/harness-view` (every `src/*.js` and the inline blocks of `src/ui.html`)
may contain an HTML sink - an `innerHTML` or `outerHTML` assignment,
`insertAdjacentHTML`, `document.write`, `srcdoc`, `createContextualFragment`,
`setHTML`/`setHTMLUnsafe`, a `DOMParser`, a jQuery-style `.html(value)`, or a
`setAttribute` of an `on...` event handler or of `srcdoc`. The match runs over
the whole file, not line by line, so a sink split across lines is still a sink. The viewer renders another
repository's files, so every node it builds goes through createElement and text
nodes; a sink is how that stops being true without anyone noticing. This part
is pure Python and runs whether or not node is installed. `self_test()` proves
the detector still fires before its verdict is trusted.

    python scripts/check_js.py [--require]

Exit 0 = everything parses (or node is unavailable on an optional run), 1 =
something is broken, a required file went missing, or node is missing on a
required run.
"""
from __future__ import annotations

import contextlib
import io
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent

# Files that carry inline <script> blocks. A Python file is included because
# graph-html.py holds the page as a string template; the same regex finds the
# block either way, which keeps this script from needing to know Python syntax.
SOURCES = [
    "harness-bootstrap/assets/scripts/graph-html.py",
    # The deck is the largest JavaScript blob in the repo and the file most often
    # edited by figure propagation, which reaches into object literals by hand.
    # A broken quote there would ship silently: nothing else parses this file.
    "presentation/index.html",
]

# Pages under video/ carry inline scripts (today the clip page, video/index.html). They
# are globbed rather than listed, because a hand-maintained list only covers the files
# someone remembered to add: a clip page was once written, shipped, and checked green
# while its JavaScript was never parsed at all. A glob cannot forget a new page.
SOURCE_GLOBS = [
    "video/*.html",
]

# Standalone .js files, checked by path. Each carries a minimum byte count,
# because `node --check` is perfectly happy with an empty file: truncating
# ui.js to nothing would delete the entire viewer UI and still report "ok".
# The floor is the only thing that distinguishes "this parses" from "there is
# nothing left to parse". Raise it only when the file genuinely grows past it;
# never lower it to make a build go green.
#
# Unlike the globs, these are REQUIRED. A path that no longer exists is a
# failure, not a warning: this list is short and hand-written, so a miss means
# either the file moved (and this list must follow) or it was deleted (and the
# page it belonged to is broken).
JS_SOURCES = [
    ("tools/harness-view/crates/hv-cli/src/ui.js", 50_000),
    ("tools/harness-view/crates/hv-cli/src/ui-steps.js", 3_000),
    ("tools/harness-view/crates/hv-cli/src/ui-agent.js", 20_000),
    # The Markdown renderer: scanned repository text into DOM nodes (invariant 5).
    ("tools/harness-view/crates/hv-cli/src/ui-markdown.js", 4_000),
    # The landing page's only script (nav disclosure + progressive touches). Small on
    # purpose; the floor says "the menu logic still exists", not "the file is big".
    ("site/src/main.js", 400),
]

# CodeQL flags this as py/bad-tag-filter, and it is right that a regex cannot parse
# HTML in general. It is not doing that job here: the input is this repository's own
# files, and the output decides which text to hand to `node --check`. A miss means a
# block goes unchecked, which is a weaker linter, not a way in - there is no
# untrusted input and nothing is being sanitised.
#
# The closing tag still tolerates whitespace, because `</script >` is legal HTML and
# would silently truncate a block, and a truncated block reports a syntax error that
# is not in the source.
SCRIPT_RE = re.compile(r"<script\b[^>]*>(.*?)</script\s*>", re.S | re.I)

# The viewer's own scripts, which must hold no HTML sink (invariant 5). Globbed,
# so a new ui-*.js file is covered the day it is added. The vendored libraries
# live in vendor/, not src/, and are not first-party.
SINK_GLOBS = ["tools/harness-view/crates/hv-cli/src/*.js"]
SINK_PAGES = ["tools/harness-view/crates/hv-cli/src/ui.html"]

# Each alternative is a way to turn a string into markup. Code-shaped on purpose:
# `.innerHTML =` and not the bare word, so the many comments that say "never
# reaches innerHTML" do not trip it, while `el.innerHTML += x`, `el["innerHTML"]`
# and `el.outerHTML = x` all do. `==`/`===` comparisons are not assignments.
SINK_RE = re.compile(r"""
      \.\s*(?:inner|outer)HTML\s*\+?=(?!=)
    | \[\s*(?P<q1>['"`])(?:inner|outer)HTML(?P=q1)\s*\]
    | \binsertAdjacentHTML\b
    | \bdocument\s*\.\s*write(?:ln)?\s*\(
    | \.\s*srcdoc\s*=(?!=)
    | \bcreateContextualFragment\b
    | \bsetHTML(?:Unsafe)?\s*\(
    | \bDOMParser\b
    # jQuery and its look-alikes: `.html(value)` writes markup; `.html()` reads it.
    | \.\s*html\s*\(\s*[^\s)]
    # An event-handler attribute is code, and srcdoc is a whole document. A
    # namespaced call carries the namespace first. The name is matched only as a
    # literal: a computed name cannot be read without running the code.
    | \bsetAttribute(?:NS)?\s*\(\s*(?:[^,()]+,\s*)?
      (?P<q2>['"`])\s*(?i:on[a-z][\w-]*|srcdoc)\s*(?P=q2)
""", re.X)

# A line that is only a comment cannot assign anything. Trailing comments are
# NOT stripped: telling a `//` that opens a comment from one inside a string
# needs a lexer, and a sink hidden behind a mis-stripped comment is a false
# green, the one failure this check must not have.
COMMENT_LINE_RE = re.compile(r"^\s*(?://|/\*|\*)")


def html_sinks(js: str) -> list[tuple[int, str]]:
    """-> [(1-based line, the line)] for every line of `js` where an HTML sink starts.

    Comment-only lines are blanked (not removed, so line numbers hold), and the
    pattern runs over the whole text: `\\s` spans newlines, so `el.innerHTML`
    on one line and `= html` on the next is caught. Scanning line by line missed
    exactly that shape.
    """
    lines = js.split("\n")
    kept = "\n".join("" if COMMENT_LINE_RE.match(line) else line for line in lines)
    out: dict[int, str] = {}
    for m in SINK_RE.finditer(kept):
        n = kept.count("\n", 0, m.start()) + 1
        out.setdefault(n, lines[n - 1].strip())
    return sorted(out.items())


def prereq_required(argv: list[str]) -> bool:
    """True when a missing node must fail the run instead of skipping it.

    The same policy as `scripts/gate_prereq.py`'s `required()`: `--require`, or
    the environment saying it is CI.
    """
    if "--require" in argv:
        return True
    return os.environ.get("CI", "").strip().lower() in ("true", "1", "yes")


def prereq_absent(tool: str, consequence: str, install: str, require: bool) -> int:
    """Report a missing tool and return the exit code: 1 when required, else 0.

    The same wording and codes as `scripts/gate_prereq.py`'s `absent()`.
    """
    if require:
        print(f"FAIL: {tool} is not available, so {consequence}.")
        print(f"      This run requires it (--require, or CI=true). {install}")
        return 1
    print(f"SKIP: {tool} is not available, so {consequence}.")
    print(f"      {install} CI runs this gate with --require, where a missing {tool} fails.")
    return 0


def self_test() -> list[str]:
    """Prove the sink detector can still fire, and still lets clean code through.

    A detector that matches nothing looks exactly like a viewer with no sinks: it
    prints ok and exits 0. Every shape below must be caught, and every line in
    `clean` must not be, or the gate is reporting on nothing.
    """
    sinks = [
        'body.innerHTML = window.DOMPurify.sanitize(html);',
        'el.innerHTML += "<b>" + name + "</b>";',
        'box . innerHTML=x',
        'node.outerHTML = s;',
        'el["innerHTML"] = s;',
        "el['outerHTML'] = s;",
        'host.insertAdjacentHTML("beforeend", s);',
        'document.write(s);',
        'document.writeln(s);',
        'frame.srcdoc = s;',
        'range.createContextualFragment(s);',
        'el.setHTML(s);',
        'el.setHTMLUnsafe(s);',
        'const d = new DOMParser().parseFromString(s, "text/html");',
        '$(box).html(s);',
        'jq.html (  "<b>" + s);',
        'el.setAttribute("onclick", s);',
        "el.setAttribute('ONLOAD', s);",
        'el.setAttribute(`onerror`, s);',
        'el.setAttributeNS(null, "onmouseover", s);',
        'frame.setAttribute("srcdoc", s);',
        # split across lines: the line-by-line scan missed every one of these
        'el.innerHTML\n    = s;',
        'el\n  .innerHTML = s;',
        'el.\n  outerHTML\n  += s;',
        'el[\n  "innerHTML"\n] = s;',
        'el.innerHTML\n// a comment line between\n  = s;',
        'el.setAttribute(\n  "onclick",\n  s);',
        'frame\n  .srcdoc = s;',
    ]
    clean = [
        '// body.innerHTML = never; a comment cannot assign',
        '  /* el.innerHTML = s */',
        '   * box.innerHTML = s',
        'if (el.innerHTML === "") return;',
        'const said = "never reaches innerHTML";',
        'node.textContent = s;',
        'el.setAttribute("title", s);',
        'el.setAttribute("data-on", s);',
        'el.setAttribute(name, s);',
        'const html = $(box).html();',
        'const t = toHtml(s);',
        'label.htmlFor = id;',
        'if (el.innerHTML\n    === "") return;',
        'node.textContent\n  = s;',
    ]
    problems = []
    for line in sinks:
        if not html_sinks(line):
            problems.append(f"self-test: the sink detector missed `{line!r}`")
    for line in clean:
        if html_sinks(line):
            problems.append(f"self-test: the sink detector flagged clean code `{line!r}`")
    # A hit is reported on the line where it starts, so the report points at it.
    if html_sinks("a();\nb();\nel.innerHTML\n  = s;") != [(3, "el.innerHTML")]:
        problems.append("self-test: a multi-line sink is reported on the wrong line")
    # The missing-node policy must answer both ways, or CI goes green unchecked.
    saved = os.environ.pop("CI", None)
    try:
        if prereq_required([]):
            problems.append("self-test: a run with no flag and no CI variable is required")
        if not prereq_required(["--require"]):
            problems.append("self-test: --require does not make the run required")
        os.environ["CI"] = "true"
        if not prereq_required([]):
            problems.append("self-test: CI=true does not make the run required")
    finally:
        os.environ.pop("CI", None)
        if saved is not None:
            os.environ["CI"] = saved
    with contextlib.redirect_stdout(io.StringIO()):
        if prereq_absent("x", "y", "z", require=True) != 1:
            problems.append("self-test: a required run without node does not fail")
        if prereq_absent("x", "y", "z", require=False) != 0:
            problems.append("self-test: an optional run without node fails instead of skipping")
    return problems


def check_sinks() -> tuple[int, int]:
    """-> (problems, files checked). Prints one line per file."""
    dead = self_test()
    for d in dead:
        print(f"  FAIL  {d}")
    problems = len(dead)
    files = []
    for pattern in SINK_GLOBS:
        files.extend(sorted(ROOT.glob(pattern)))
    if not files:
        print(f"  FAIL  no first-party viewer script matched {SINK_GLOBS} - the sink check "
              f"would be checking nothing")
        return problems + 1, 0
    checked = 0
    for path in files:
        rel = path.relative_to(ROOT).as_posix()
        found = html_sinks(path.read_text(encoding="utf-8", errors="replace"))
        checked += 1
        if found:
            problems += len(found)
            print(f"  FAIL  {rel} holds {len(found)} HTML sink(s) - build nodes with "
                  f"createElement and textContent instead (invariant 5)")
            for n, line in found:
                print(f"        line {n}: {line}")
        else:
            print(f"  ok    {rel} has no HTML sink")
    for rel in SINK_PAGES:
        path = ROOT / rel
        if not path.is_file():
            problems += 1
            print(f"  FAIL  {rel} is missing - it is a required file, not an optional one")
            continue
        checked += 1
        hits = []
        for line, js in blocks(path):
            hits.extend((line + n - 1, text) for n, text in html_sinks(js))
        if hits:
            problems += len(hits)
            print(f"  FAIL  {rel} holds {len(hits)} HTML sink(s) in an inline script (invariant 5)")
            for n, line in hits:
                print(f"        line {n}: {line}")
        else:
            print(f"  ok    {rel} inline scripts have no HTML sink")
    return problems, checked


def blocks(path: pathlib.Path) -> list[tuple[int, str]]:
    """-> [(1-based line where the block starts, javascript)]."""
    text = path.read_text(encoding="utf-8", errors="replace")
    out = []
    for m in SCRIPT_RE.finditer(text):
        body = m.group(1)
        if not body.strip():
            continue
        out.append((text[: m.start(1)].count("\n") + 1, body))
    return out


def parses(node: str, js: str) -> tuple[bool, str]:
    """-> (does node accept this as a script, node's complaint if not)."""
    # A template still carrying {{PLACEHOLDER}} or a Python %-format slot
    # is not valid JS on its own; those are substituted before the page
    # is written, so check what will actually run by blanking them.
    js_checked = re.sub(r"\{\{[A-Z0-9_]+\}\}", "null", js)
    with tempfile.NamedTemporaryFile(
        "w", suffix=".js", delete=False, encoding="utf-8"
    ) as fh:
        fh.write(js_checked)
        tmp = fh.name
    try:
        pr = subprocess.run(
            [node, "--check", tmp], capture_output=True, text=True, encoding="utf-8"
        )
    finally:
        pathlib.Path(tmp).unlink(missing_ok=True)
    if pr.returncode == 0:
        return True, ""
    detail = (pr.stderr or pr.stdout or "").strip().splitlines()
    return False, "\n        ".join(d for d in detail[:6])


def main(argv: list[str]) -> int:
    require = prereq_required(argv)
    # The sink check first, and regardless of node: it is pure Python, and a
    # missing optional tool must not switch off a security invariant.
    sink_problems, sink_files = check_sinks()
    if sink_problems:
        print(f"\n  {sink_problems} HTML sink problem(s) across {sink_files} viewer file(s).")

    node = shutil.which("node")
    if node is None:
        code = prereq_absent(
            "node", "the embedded JavaScript was NOT syntax-checked",
            "Install Node.js to enable this gate.", require)
        return 1 if sink_problems else code

    problems = 0
    checked = 0

    # Standalone files first: these are the required ones, and a report that
    # starts with them makes it obvious at a glance whether ui.js was covered.
    for rel, floor in JS_SOURCES:
        path = ROOT / rel
        if not path.is_file():
            problems += 1
            print(f"  FAIL  {rel} is missing - it is a required file, not an optional one")
            continue
        raw = path.read_bytes()
        js = path.read_text(encoding="utf-8", errors="replace")
        size = len(js.encode("utf-8"))
        checked += 1
        # A control byte other than tab/newline/carriage-return makes git, grep and
        # every editor treat the file as binary. ui-agent.js shipped with two literal
        # NULs used as a join separator: `node --check` was happy, the editor showed
        # a blank, and `grep -n innerHTML` answered "Binary file matches" instead of
        # listing lines - which is exactly how a review invariant enforced by grep
        # stops being enforced. A backslash-u-0000 escape carries the same value in text.
        stray = sorted({b for b in raw if b < 0x20 and b not in (0x09, 0x0A, 0x0D)})
        if stray:
            problems += 1
            print(f"  FAIL  {rel} holds raw control byte(s) "
                  f"{', '.join(f'0x{b:02x}' for b in stray)} - write them as escapes, "
                  f"or grep and git will treat this source as binary")
            continue
        if size < floor:
            problems += 1
            print(f"  FAIL  {rel} is {size} bytes, below its {floor}-byte floor - "
                  f"it has been truncated or emptied")
            continue
        ok, msg = parses(node, js)
        if ok:
            print(f"  ok    {rel} parses ({size} bytes)")
        else:
            problems += 1
            print(f"  FAIL  {rel} does not parse")
            print(f"        {msg}")

    targets = list(SOURCES)
    for pattern in SOURCE_GLOBS:
        targets.extend(sorted(p.relative_to(ROOT).as_posix()
                              for p in ROOT.glob(pattern)))
    for rel in targets:
        path = ROOT / rel
        if not path.is_file():
            print(f"  [warn] {rel} is missing - skipped")
            continue
        found = blocks(path)
        if not found:
            print(f"  [warn] {rel} has no <script> block - skipped")
            continue
        for line, js in found:
            checked += 1
            ok, msg = parses(node, js)
            if ok:
                print(f"  ok    {rel}: <script> at line {line} parses")
            else:
                problems += 1
                # node reports temp-file line numbers; offset them back to the source
                print(f"  FAIL  {rel}: <script> starting at line {line} does not parse")
                print(f"        (line N below is N + {line - 1} in {rel})")
                print(f"        {msg}")

    if problems:
        print(f"\n  {problems} of {checked} script(s) failed to parse.")
        return 1
    if sink_problems:
        return 1
    print(f"\n  {checked} script(s) parse cleanly "
          f"({len(JS_SOURCES)} standalone file(s), {checked - len(JS_SOURCES)} embedded block(s)).")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
