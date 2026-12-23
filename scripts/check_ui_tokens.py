#!/usr/bin/env python3
"""Hold the app's screens to the scales in ui/common/theme.slint.

A page that writes `font-size: 13px` looks right alone and wrong beside the next
one: that is how the desktop app came to draw text in ten sizes. So outside
`ui/common/` (where the scales and the shared controls live) a `.slint` file may
not write a size of its own for:

    font-size       any literal length           use Theme.text-*
    border-radius   any literal length           use Theme.radius-*
    height          a literal from 24 to 48 px   use Theme.control-height, row-height, header-height
                    (a control's height; a 1 px line or a 10 px dot is a drawing)

What was there before the rule stands in ALLOWED: a file, a rule and a count. The
count must match exactly. One more fails, and one fewer fails too, with the new
number to write down, so the list can only shrink. A file that is not listed has
no allowance.

It also holds every button to the rule of tones (ADR 0014, point 12): one whose
words begin with Delete, Remove or Discard has `tone: "remove"`, one that says
Disable, Turn off or Stop has "off", one that says Enable or Put back has "on".
A tone that is an expression passes when the word is in it.

    python scripts/check_ui_tokens.py [--self-test]

Exit 0 = every size comes from the theme or is listed, 1 = something is not.
Standard library only. `self_test()` runs before every check, so a detector that
stopped matching cannot print ok.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UI = ROOT / "tools" / "harness-view" / "crates" / "hv-app" / "ui"

LENGTH = r"(\d+(?:\.\d+)?)(?:px|pt|phx|rem)\b"
RULES = {
    "font-size": re.compile(r"(?<![\w-])(?:default-)?font-size\s*:([^;{}]*)"),
    "border-radius": re.compile(r"(?<![\w-])border(?:-(?:top|bottom)-(?:left|right))?-radius\s*:([^;{}]*)"),
    "height": re.compile(r"(?<![\w-])height\s*:([^;{}]*)"),
}
CONTROL = (24.0, 48.0)

# (file under ui/, rule): how many are left. Only ever lower these.
ALLOWED: dict[tuple[str, str], int] = {
    ("activity/timeline.slint", "border-radius"): 2,
    ("graph/canvas.slint", "border-radius"): 2,
    ("graph/key.slint", "border-radius"): 1,
    ("graph/key.slint", "font-size"): 8,
    ("graph/key.slint", "height"): 2,
    ("graph/legend.slint", "border-radius"): 2,
    ("graph/legend.slint", "font-size"): 1,
    ("graph/legend.slint", "height"): 1,
    ("graph/toolbar.slint", "font-size"): 1,
    ("graph/toolbar.slint", "height"): 1,
    ("pages/harness.slint", "font-size"): 1,
    ("pages/harness.slint", "height"): 1,
    ("pages/maps.slint", "height"): 1,
    ("parts/detail.slint", "height"): 1,
}


def strip_comments(text: str) -> str:
    """Blank out comments and strings, keeping the line numbers."""
    pattern = re.compile(r'"(?:\\.|[^"\\\n])*"|//[^\n]*|/\*.*?\*/', re.S)
    return pattern.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), text)


def offenders(text: str) -> list[tuple[str, int, str]]:
    """(rule, line, declaration) of every literal size in one file's text."""
    text = strip_comments(text)
    found = []
    for rule, pattern in RULES.items():
        for m in pattern.finditer(text):
            sizes = [float(x) for x in re.findall(LENGTH, m.group(1))]
            if rule == "height":
                # Only a height that is a plain number: `min(420px, ...)` is a layout, not a control.
                plain = re.fullmatch(r"\s*" + LENGTH + r"(?:\s*\*.*)?\s*", m.group(1))
                sizes = [s for s in sizes if plain and CONTROL[0] <= s <= CONTROL[1]]
            else:
                sizes = [s for s in sizes if s != 0]
            if sizes:
                line = text.count("\n", 0, m.start()) + 1
                found.append((rule, line, " ".join(m.group(0).split())))
    return sorted(found, key=lambda f: f[1])


def check(files: dict[str, str], allowed: dict[tuple[str, str], int]) -> list[str]:
    problems = []
    seen: dict[tuple[str, str], list[tuple[int, str]]] = {}
    for name, text in files.items():
        if name.startswith("common/"):
            continue
        for rule, line, what in offenders(text):
            seen.setdefault((name, rule), []).append((line, what))
    for key in sorted(set(seen) | set(allowed)):
        name, rule = key
        have, may = len(seen.get(key, [])), allowed.get(key, 0)
        if have > may:
            problems.append(f"{name}: {have} literal {rule}, {may} allowed; take the size from Theme (ui/common/theme.slint)")
            problems += [f"    line {line}: {what}" for line, what in seen[key]]
        elif have < may:
            problems.append(f"{name}: {have} literal {rule} left, ALLOWED still says {may}; lower it to {have}" + (" (remove the line)" if have == 0 else ""))
    return problems


TONES = {
    "remove": ("Delete", "Remove", "Discard"),
    "off": ("Disable", "Turn off", "Stop", "Never for"),
    "on": ("Enable", "Put back"),
}
# Words that start alike and do something else.
NOT_A_TONE = {"Stop comparing"}
BUTTON = re.compile(r"\b(Btn|ActBtn|RowAction)\s*\{")


def block(text: str, start: int) -> str:
    """The body of the element whose `{` is just before `start`."""
    depth, quoted, i = 1, False, start
    while i < len(text) and depth:
        c = text[i]
        if c == "\\" and quoted:
            i += 1
        elif c == '"':
            quoted = not quoted
        elif not quoted:
            depth += (c == "{") - (c == "}")
        i += 1
    return text[start:i]


def untoned(text: str) -> list[tuple[int, str, str]]:
    """(line, words, the tone it needs) of every button that lacks its tone."""
    text = re.sub(r"//[^\n]*", "", text)
    found = []
    for m in BUTTON.finditer(text):
        body = block(text, m.end())
        says = re.search(r"(?:^|[\s;{])(?:text|label):([^;]*);", body)
        if not says:
            continue
        tone = re.search(r"(?:^|[\s;{])tone:([^;]*);", body)
        for words in re.findall(r'"((?:[^"\\]|\\.)*)"', says.group(1)):
            for need, starts in TONES.items():
                if words in NOT_A_TONE or not re.match(rf"(?:{'|'.join(starts)})\b", words):
                    continue
                act = {"off": "switch-off", "on": "switch-on"}.get(need)
                if not tone or not (f'"{need}"' in tone.group(1) or act and f'"{act}"' in tone.group(1)):
                    found.append((text.count("\n", 0, m.start()) + 1, words, need))
    return found


def self_test() -> list[str]:
    bad = []
    for words, need in (("Delete them for good...", "remove"), ("Turn off", "off"), ("Put back", "on")):
        bare = 'Btn { text: @tr("%s"); }' % words
        if [n for _, _, n in untoned(bare)] != [need]:
            bad.append(f"a button that says {words} without a tone passes")
        if untoned('Btn { tone: "%s"; text: @tr("%s"); clicked => { x(); } }' % (need, words)):
            bad.append(f"a button that says {words} with its tone is reported")
        if not untoned('Btn { tone: "wrong"; text: @tr("%s"); }' % words):
            bad.append(f"a button that says {words} with another tone passes")
    if untoned('Btn { text: @tr("Save"); } ActBtn { text: @tr("Stop comparing"); }'):
        bad.append("a neutral button is reported")
    planted = {
        "a font size": ("Text { font-size: 13px; }", "font-size"),
        "a font size in a choice": ("Text { font-size: small ? 11px : Theme.text-body; }", "font-size"),
        "a scaled font size": ("Text { font-size: 10px * root.zoom; }", "font-size"),
        "a radius": ("Rectangle { border-radius: 6px; }", "border-radius"),
        "one corner": ("Rectangle { border-top-left-radius: 3px; }", "border-radius"),
        "a control height": ("Rectangle { height: 28px; }", "height"),
    }
    for what, (text, rule) in planted.items():
        if [r for r, _, _ in offenders(text)] != [rule]:
            bad.append(f"{what} is not reported")
        if not check({"pages/x.slint": text}, {}):
            bad.append(f"{what} in a page passes")
    clean = """
        // font-size: 13px in a comment
        Text { text: "height: 30px"; font-size: Theme.text-body; }
        Rectangle { height: 1px; min-height: 30px; preferred-height: 30px; border-radius: 0px; }
        Rectangle { height: min(40px, parent.height); border-radius: self.height / 2; }
    """
    if offenders(clean):
        bad.append(f"reported in a clean file: {offenders(clean)}")
    one = "Text { font-size: 13px; }"
    if check({"common/x.slint": one}, {}):
        bad.append("ui/common is not exempt")
    if check({"pages/x.slint": one}, {("pages/x.slint", "font-size"): 1}):
        bad.append("a listed offender is reported")
    if not check({"pages/x.slint": one}, {("pages/x.slint", "font-size"): 2}):
        bad.append("the list does not have to shrink")
    if not check({}, {("pages/gone.slint", "font-size"): 1}):
        bad.append("an entry for a file that is gone stays")
    return bad


def main() -> int:
    bad = self_test()
    if bad:
        print("check_ui_tokens: the detector itself is broken:")
        print("\n".join(f"  {b}" for b in bad))
        return 1
    if "--self-test" in sys.argv[1:]:
        print("check_ui_tokens --self-test: ok, planted sizes reported and a clean file is not")
        return 0
    files = {p.relative_to(UI).as_posix(): p.read_text(encoding="utf-8") for p in sorted(UI.rglob("*.slint"))}
    outside = [n for n in files if not n.startswith("common/")]
    if len(outside) < 20:
        print(f"check_ui_tokens: only {len(outside)} screens under {UI}; the folder moved?")
        return 1
    toneless = [f"{n}:{line}: \"{words}\" needs tone: \"{need}\"" for n, text in files.items() for line, words, need in untoned(text)]
    if toneless:
        print("check_ui_tokens: buttons without the tone of what they do (ADR 0014, point 12):")
        print("\n".join(f"  {t}" for t in toneless))
        return 1
    problems = check(files, ALLOWED)
    if problems:
        print("check_ui_tokens: sizes that are not from the theme:")
        print("\n".join(f"  {p}" for p in problems))
        return 1
    print(f"check_ui_tokens: ok, {len(outside)} files, {sum(ALLOWED.values())} older literals still listed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
