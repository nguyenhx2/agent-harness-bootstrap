#!/usr/bin/env python3
"""Write the GitHub release body for a version, from the CHANGELOGs and never by hand.

Two styles:

    concise    (default) the `## vX.Y.Z` section of the root CHANGELOG.md: what a user notices, in
               plain words, about one screen. The update dialog of harness-view shows this text
    detailed   the `## [X.Y.Z]` sections of both skills and the tool, one block each. Only when the
               owner asks for it

Under either comes the same table, "Which file do I need?", and one link to the changelogs. The line
NOTES_END separates the two: the page hides it, and the app shows only what is above it.

The concise section is checked (`problems`), so it stays short: length, words and code per bullet,
and none of the things only a developer of this project knows. A section that fails is not
published. `--check` runs that on the newest section, on every push.

    py -3.13 scripts/release_notes.py 2.0.0                       # -> stdout
    py -3.13 scripts/release_notes.py 2.0.0 --style detailed -o notes.md
    py -3.13 scripts/release_notes.py --check                     # self-test, then the newest section
"""
from __future__ import annotations

import argparse
import pathlib
import re
import sys

from release_files import APPS, BUNDLE, INSTALLER, SUMS

ROOT = pathlib.Path(__file__).resolve().parent.parent
SKILLS = ("harness-bootstrap", "spec-builder")
# (heading, path to CHANGELOG.md) for the shipped tools
TOOLS = (("harness-view", pathlib.Path("tools") / "harness-view"),)
REPO = "https://github.com/nguyenhx2/agent-harness-bootstrap"
# hv-core's view/about.rs looks for this exact line, in every published 2.x copy: never change it.
NOTES_END = "<!-- end of notes -->"

# ---------------------------------------------------------------- the concise style
HEADINGS = ("Before you update", "Added", "Changed", "Fixed", "Removed")
MAX_WORDS, MAX_SUMMARY_WORDS, MAX_BULLET_WORDS = 380, 50, 40
MAX_BULLETS, MAX_CODE = 6, 2
# Never in a concise section: (what, pattern, whether it may stand in a code span to be typed).
FORBIDDEN = (
    ("bold text (the app shows the notes as plain text)", re.compile(r"\*\*|__"), False),
    ("a link (the page adds one to the changelogs)", re.compile(r"\]\(|https?://"), False),
    ("a table", re.compile(r"^\s*\|", re.M), False),
    ("an em dash", re.compile("\u2014"), False),
    ("an issue number", re.compile(r"#\d+"), False),
    ("a rule id", re.compile(r"\b[A-Z]{2,5}-\d+\b"), False),
    ("a flag", re.compile(r"(?<![\w-])--[a-z]"), False),
    ("a file name", re.compile(r"[\w-]\.(?:py|rs|slint|sh|ps1|js|json|jsonl|md|toml|ya?ml)\b"), True),
    ("a code name", re.compile(r"\b\w+_\w+\b"), True),
)


def concise_section(version: str | None = None, root: pathlib.Path = ROOT) -> str | None:
    """The body of `## vX.Y.Z` in the root CHANGELOG.md; the newest section without a version."""
    f = root / "CHANGELOG.md"
    want = re.escape(version) if version else r"\d+\.\d+\.\d+"
    m = re.search(rf"^## v{want}[ \t]*\n(.*?)(?=^## |\Z)",
                  f.read_text(encoding="utf-8") if f.is_file() else "", re.M | re.S)
    return m.group(1).strip() if m else None


def words(text: str) -> int:
    return len(text.split())


def sentences(text: str) -> int:
    return len(re.findall(r"[.!?](?=\s|$)", re.sub(r"`[^`]*`", "x", text)))


def problems(text: str) -> list[str]:
    """Why a concise section is not one: too long, or written for the people who built it."""
    out = []
    if words(text) > MAX_WORDS:
        out.append(f"{words(text)} words; at most {MAX_WORDS}, about one screen")
    summary, *blocks = re.split(r"^### +", text, flags=re.M)
    if not 1 <= sentences(summary) <= 2 or words(summary) > MAX_SUMMARY_WORDS:
        out.append(f"start with a summary of one or two sentences, at most {MAX_SUMMARY_WORDS} words")
    names = [b.split("\n", 1)[0].strip() for b in blocks]
    if not names or names != [h for h in HEADINGS if h in names]:
        out.append(f"headings are {names}; use these, in this order: {', '.join(HEADINGS)}")
    for name, block in zip(names, blocks):
        first, *items = re.split(r"^- ", block.partition("\n")[2], flags=re.M)
        if first.strip() or not items:
            out.append(f"{name}: write bullets, one per change")
        if len(items) > MAX_BULLETS:
            out.append(f"{name}: {len(items)} bullets; at most {MAX_BULLETS}")
        for item in items:
            item = " ".join(item.split())
            start = " ".join(item.split()[:6])
            if words(item) > MAX_BULLET_WORDS:
                out.append(f"{name}, '{start} ...': {words(item)} words; at most {MAX_BULLET_WORDS}")
            if not 1 <= sentences(item) <= 2:
                out.append(f"{name}, '{start} ...': one sentence, and one more for what to do")
            if item.count("`") // 2 > MAX_CODE:
                out.append(f"{name}, '{start} ...': over {MAX_CODE} code spans; only what the user types")
    prose = re.sub(r"`[^`\n]*`", " ", text)
    for what, pattern, typed in FORBIDDEN:
        if m := pattern.search(prose if typed else text):
            line = text.count("\n", 0, max(text.find(m.group()), 0)) + 1
            out.append(f"line {line}: {what}: {m.group().strip()!r}")
    return out


def downloads(version: str, run_url: str = "") -> str:
    """The end of every release body: which file is yours, and where the details are."""
    page, tree = f"{REPO}/releases/download/v{version}", f"{REPO}/blob/v{version}"
    win, arm, intel, linux = APPS.values()

    def link(name: str) -> str:
        return f"[{name}]({page}/{name})"

    tail = f"[Everything that changed]({tree}/CHANGELOG.md)"
    if run_url:
        tail += f" - [Test results of this release]({run_url})"
    return f"""## Which file do I need?

| You have | Download |
|---|---|
| Windows (64-bit Intel or AMD) | {link(INSTALLER)}, the installer |
| Windows, portable: nothing to install | {link(win)} |
| Mac with Apple silicon (M1 or later) | {link(arm)} |
| Mac with an Intel processor | {link(intel)} |
| Linux (64-bit Intel or AMD) | {link(linux)} |
| Claude Code, for the two skills only | {link(BUNDLE)}, unzipped into `~/.claude/skills/` |

A portable copy needs no installation: unpack it and start `harness-view-app`. It keeps its settings in its own folder.

Windows and macOS warn at the first start, because the programs are not code-signed: [what to do]({tree}/tools/harness-view/README.md#the-first-start-windows-and-macos-warn).

You can ignore the other files: each skill alone, checksums (`{SUMS}`), and what the app reads to update itself.

{tail}
"""


# ---------------------------------------------------------------- the detailed style
def section(changelog: pathlib.Path, version: str) -> str | None:
    """The body of a skill's `## [version] - DATE` entry, or None if the file or entry is missing."""
    if not changelog.is_file():
        return None
    text = changelog.read_text(encoding="utf-8")
    pat = re.compile(rf"^##\s*\[{re.escape(version)}\][^\n]*\n(.*?)(?=^##\s*\[|\Z)", re.M | re.S)
    m = pat.search(text)
    return m.group(1).strip() if m else None


def detailed(version: str) -> str | None:
    """The sections of the skills and the tool, or None when none has an entry for this version."""
    parts = []
    for skill in SKILLS:
        body = section(ROOT / skill / "CHANGELOG.md", version)
        if body is None:
            continue
        # The skill name becomes an H3 below, so its own Added/Changed/Fixed headings have to
        # drop a level or they render as siblings of the skill name instead of children of it.
        body = re.sub(r"^###\s", "#### ", body, flags=re.M)
        parts.append(f"### `{skill}`\n\n{body}")

    tool_parts = []
    for name, rel in TOOLS:
        body = section(ROOT / rel / "CHANGELOG.md", version)
        if body is None:
            continue
        body = re.sub(r"^###\s", "#### ", body, flags=re.M)
        tool_parts.append(f"### `{name}`\n\n{body}")

    if not parts and not tool_parts:
        return None

    out = "\n\n---\n\n".join(parts)
    if tool_parts:
        # Called out separately because the tools ship as platform binaries on this
        # same release while the skills ship as zips: different things to download.
        head = "## Tools\n\nDownloadable builds for Windows, macOS and Linux are attached to this release."
        joined = "\n\n---\n\n".join(tool_parts)
        out = (out + "\n\n---\n\n" if out else "") + f"{head}\n\n{joined}"
    return out


# ------------------------------------------------------------------ self-test
GOOD = """The tool is easier to start. One thing moved, so read the first list.

### Before you update

- The old command is gone. Use `tool start` instead.

### Fixed

- Closing the window lost the last change.
"""
# (what is wrong, text to replace, its replacement, a phrase the report must hold)
DEFECTS = (
    ("no summary", GOOD.split("\n", 1)[0], "", "start with a summary"),
    ("a summary of three sentences", "One thing", "It is new. One thing", "start with a summary"),
    ("a long section", "- Closing", "- Works.\n" * 200 + "- Closing", "about one screen"),
    ("too many bullets", "- Closing", "- Works.\n" * MAX_BULLETS + "- Closing", "bullets; at most"),
    ("a long bullet", "the last change", "the last change " + "and more " * 20, "words; at most 40"),
    ("a bullet of three sentences", "last change.", "last change. It is fixed. Really.", "one more for"),
    ("a paragraph under a heading", "- Closing", "Closing", "write bullets"),
    ("many code spans", "last change", "`a` `b` `c`", "code spans"),
    ("another heading", "### Fixed", "### Internals", "headings are"),
    ("breaking changes last", "### Before you update", "### Removed", "headings are"),
    ("bold text", "Closing", "**Closing**", "bold text"),
    ("a link", "the window", "[the window](x)", "a link"),
    ("a table", "- Closing", "| a |\n- Closing", "a table"),
    ("an em dash", "the window", "the window \u2014", "an em dash"),
    ("an issue number", "change.", "change (#96).", "an issue number"),
    ("a rule id", "the last", "the SAF-13", "a rule id"),
    ("a flag", "`tool start`", "`tool start --now`", "a flag"),
    ("a file name in prose", "the window", "window.rs", "a file name"),
    ("a code name in prose", "the window", "the team_pack", "a code name"),
)


def self_test() -> list[str]:
    out = [f"a good section was refused: {p}" for p in problems(GOOD)]
    for label, old, new, phrase in DEFECTS:
        if old not in GOOD:
            out.append(f"cannot plant {label}")
        elif not any(phrase in p for p in problems(GOOD.replace(old, new, 1))):
            out.append(f"{label} was not reported")
    rust = (ROOT / "tools/harness-view/crates/hv-core/src/view/about.rs").read_text(encoding="utf-8")
    if f'NOTES_END: &str = "{NOTES_END}";' not in rust:
        out.append("view/about.rs does not cut the notes at NOTES_END: the app would show the table")
    return out


def build(version: str, style: str = "concise", run_url: str = "") -> tuple[str | None, list[str]]:
    """(the release body or None when no CHANGELOG has this version, why it must not be published)."""
    notes = concise_section(version) if style == "concise" else detailed(version)
    if notes is None:
        return None, []
    return (f"{notes}\n\n{NOTES_END}\n\n{downloads(version, run_url)}",
            problems(notes) if style == "concise" else [])


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("version", nargs="?", help="semver, with or without a leading v")
    ap.add_argument("--style", choices=("concise", "detailed"), default="concise")
    ap.add_argument("--run-url", default="", help="the workflow run whose results the page links to")
    ap.add_argument("-o", "--out", help="write the notes to this file instead of stdout")
    ap.add_argument("--check", action="store_true",
                    help="check the concise section of VERSION, or the newest one, and write nothing")
    args = ap.parse_args()
    # Windows consoles default to a non-UTF-8 code page.
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")

    if dead := self_test():
        print("FAIL: release_notes self-test - the check of the notes cannot be trusted:",
              *dead, sep="\n  ", file=sys.stderr)
        return 1
    version = (args.version or "").lstrip("vV")
    if args.check:
        text = concise_section(version or None)
        found = problems(text) if text else ["CHANGELOG.md has no such `## vX.Y.Z` section"]
        print(f"  self-test: {len(DEFECTS)} planted defects are reported")
        print("\n".join(f"  FAIL  CHANGELOG.md, {p}" for p in found) if found else
              f"  the release notes are concise: {words(text or '')} words")
        return 1 if found else 0
    if not version:
        ap.error("which version?")

    notes, found = build(version, args.style, args.run_url)
    if notes is None or found:
        # Publishing a release whose body is a placeholder is exactly the failure this script
        # replaced - fail loudly instead, so CI stops before `gh release create`.
        where = (f"`## v{version}` in CHANGELOG.md" if args.style == "concise" else
                 f"`## [{version}] - YYYY-MM-DD` in the CHANGELOG.md of a skill or the tool")
        print(f"ERROR: {'the section is not concise' if found else 'no entry'}: {where}",
              *found, sep="\n  ", file=sys.stderr)
        return 1
    if args.out:
        pathlib.Path(args.out).write_text(notes, encoding="utf-8", newline="\n")
        print(f"notes -> {args.out}")
    else:
        sys.stdout.write(notes)
    return 0


if __name__ == "__main__":
    sys.exit(main())
