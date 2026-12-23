#!/usr/bin/env python3
"""Structural checks on the SVG figures this repo embeds in its READMEs and pages.

A figure fails differently from code: it renders as a blank box, or as a box with
the wrong story in it, and nothing errors. Three failures have actually shipped
here, and each one is a check below:

  1. A figure whose text only appeared once its animation ran shipped EMPTY,
     because GitHub renders README images in an `img` context that never starts
     the animation clock. So: no SMIL, and no element may be born invisible.
  2. A figure referenced a font and an image over the network. In the same `img`
     context those never load. So: no external URLs.
  3. A box was drawn with no edge into it - "Code with Graph" sat orphaned in the
     overview for a whole release. So: every labelled box in a flow figure must
     be touched by at least one path. That one needs geometry, not a regex, and
     is checked here for the overview figures only.

The vendor logos Harness View compiles in are downloads, not figures. For them the
question is different: drawing elements only, nothing that runs or reaches
outside the file, and the bytes SOURCES.md recorded when they were read.

Exit 0 = every figure and logo is sound, 1 = at least one problem, printed with its file.

    python scripts/check_svg.py
"""
from __future__ import annotations

import hashlib
import pathlib
import re
import sys
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "docs" / "assets"

LOGOS = ROOT / "tools" / "harness-view" / "crates" / "hv-app" / "ui" / "logos"

SVG_NS = "{http://www.w3.org/2000/svg}"

# Everything a logo may be made of. An allow list: a script, an image, a link, a
# foreignObject or a style sheet is refused without being named.
LOGO_ELEMENTS = {"svg", "title", "g", "defs", "path", "polygon", "rect", "circle", "ellipse",
                 "linearGradient", "radialGradient", "stop", "clipPath", "mask", "filter",
                 "feFlood", "feBlend", "feGaussianBlur"}

# SMIL animation elements. A CSS animation can be switched off by a media query;
# these cannot, so a reduced-motion reader would still get movement.
SMIL = ("animate", "animateMotion", "animateTransform", "set", "mpath")

# Anything that would reach the network at render time.
EXTERNAL = re.compile(r"""(?:href|src|xlink:href)\s*=\s*["']\s*(https?:)?//""", re.I)
IMPORT = re.compile(r"@import|url\(\s*['\"]?https?:", re.I)


# A document type declaration in one of these figures. Refused before parsing.
#
# A scanner flagged this file for parsing SVG with the stdlib and asked for
# `defusedxml`. Measured rather than assumed: stdlib ElementTree REFUSES an
# external entity outright ("undefined entity"), so the file-disclosure XXE the
# report described is not reachable. What it does do is expand INTERNAL entities,
# which is the billion-laughs shape. Refusing the DOCTYPE closes that and says
# something stronger than a parser setting would - a figure this repo ships has
# no business carrying a DTD at all - while keeping every gate runnable straight
# from a clone, which CONTRIBUTING promises and no workflow here installs for.
DOCTYPE = re.compile(rb"<!DOCTYPE", re.I)


def parse(path: pathlib.Path) -> ET.Element | None:
    if DOCTYPE.search(path.read_bytes()):
        print(f"  FAIL  {path.name}: carries a DOCTYPE - a shipped figure must not "
              f"declare entities")
        return None
    try:
        return ET.parse(path).getroot()
    except ET.ParseError as e:
        print(f"  FAIL  {path.name}: not well-formed XML - {e}")
        return None


def check(path: pathlib.Path, drawn: bool = False) -> list[str]:
    """`drawn`: a diagram with a draw.io source; the banners may embed a photograph, a diagram not."""
    problems: list[str] = []
    text = path.read_text(encoding="utf-8")
    root = parse(path)
    if root is None:
        return [f"{path.name}: unparseable"]

    for el in root.iter():
        tag = el.tag.replace(SVG_NS, "")
        if tag in SMIL:
            problems.append(f"{path.name}: uses SMIL <{tag}>, which no media query can disable")
        if tag == "script":
            problems.append(f"{path.name}: contains a <script>, which never runs in an img context")
        if drawn and tag in ("image", "foreignObject"):
            problems.append(f"{path.name}: contains <{tag}>. An icon is drawn inline "
                            f"(scripts/drawio_clean.py), and text is <text>")

    if EXTERNAL.search(text) or IMPORT.search(text):
        problems.append(f"{path.name}: references an external URL, which will not load in an "
                        f"img context")

    # An element whose resting opacity is 0 is invisible until something animates
    # it, and in the img context nothing ever will. The lookbehind matters: a
    # gradient's `stop-opacity="0"` is a colour reaching transparency, not a
    # hidden element, and matching it made this check cry wolf on its first run.
    for m in re.finditer(r'(?<![-\w])opacity\s*=\s*["\']0["\']', text):
        line = text[: m.start()].count("\n") + 1
        problems.append(f"{path.name}:{line}: an element rests at opacity 0, so it is invisible "
                        f"wherever the animation clock does not run")

    # Accessibility. Two different requirements, and conflating them made this
    # check demand a paragraph of prose from a logo on its first run.
    #
    # A NAME is required of every figure, but <title> and aria-label are equally
    # valid ways to give one - the branding marks use aria-label and are correct.
    named = root.find(f"{SVG_NS}title") is not None or root.get("aria-label")
    if not named:
        problems.append(f"{path.name}: has no accessible name (<title> or aria-label)")

    # A DESCRIPTION is only owed by a figure that carries information a name
    # cannot: a diagram with many labels says something, a logo
    # does not. The text count is the proxy, and it is deliberately generous.
    labels = sum(1 for _ in root.iter(f"{SVG_NS}text"))
    if labels >= 8 and root.find(f"{SVG_NS}desc") is None:
        problems.append(f"{path.name}: carries {labels} labels but no <desc> - a reader who "
                        f"cannot see it gets none of them, and the alt text in one README "
                        f"cannot serve the other language's README")

    return problems


# The overview figures whose boxes form a flow, by file-name prefix (the .ja
# variants included). Only these get the orphan-box check.
FLOW_FIGURES = ("harness-overview", "task-flow")


def orphan_boxes(path: pathlib.Path) -> list[str]:
    """Every labelled box must be touched by at least one path endpoint.

    Checked only for the overview figures, where the boxes are a flow. A rect that
    no path reaches is a claim the picture forgot to connect, and it is invisible
    to every other check in this repo: "Code with Graph" shipped that way.
    """
    text = path.read_text(encoding="utf-8")
    root = parse(path)
    if root is None:
        return []

    rects = []
    for el in root.iter(f"{SVG_NS}rect"):
        try:
            x, y = float(el.get("x", "nan")), float(el.get("y", "nan"))
            w, h = float(el.get("width", "nan")), float(el.get("height", "nan"))
        except ValueError:
            continue
        rects.append((x, y, w, h))

    # A container big enough to be scenery is not a grouping. The page background
    # and the harness frame both enclose almost everything on the canvas, and
    # treating them as parents exempted every box in the figure from this check -
    # which is how the first version of it reported "sound" on a figure whose
    # Code with Graph arrow had been deleted. Green and useless is worse than
    # absent, so the threshold is explicit: a quarter of the canvas.
    try:
        vb = [float(n) for n in re.split(r"[ ,]+", (root.get("viewBox") or "").strip())]
        canvas = vb[2] * vb[3] if len(vb) == 4 else 0.0
    except ValueError:
        canvas = 0.0
    parent_max = canvas * 0.25

    def inside(a: tuple[float, float, float, float],
               b: tuple[float, float, float, float]) -> bool:
        ax, ay, aw, ah = a
        bx, by, bw, bh = b
        if parent_max and (bw * bh) > parent_max:
            return False   # scenery, not a grouping
        return (bx <= ax and by <= ay and bx + bw >= ax + aw and by + bh >= ay + ah
                and (bw * bh) > (aw * ah))

    boxes = []
    for r in rects:
        x, y, w, h = r
        # Skip the page background, the outer frames, and the thin colour bars.
        if w > 700 or w < 40 or h < 30:
            continue
        # A box drawn INSIDE a panel is a detail of that panel, not a node in the
        # flow: the viewer band's four function chips sit inside the band, and the
        # band is what the arrow reaches. Requiring an arrow into each chip would
        # force meaningless lines into the picture.
        if any(inside(r, other) for other in rects if other != r):
            continue
        boxes.append(r)

    # Endpoints of every path: the first and last coordinate pair in the `d`.
    pts: list[tuple[float, float]] = []
    for el in root.iter(f"{SVG_NS}path"):
        d = el.get("d", "")
        nums = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", d)]
        if len(nums) >= 2:
            pts.append((nums[0], nums[1]))
            pts.append((nums[-2], nums[-1]))

    pad = 34.0  # an arrow that stops just short of a box still counts as reaching it
    problems = []
    for (x, y, w, h) in boxes:
        if not any(x - pad <= px <= x + w + pad and y - pad <= py <= y + h + pad
                   for px, py in pts):
            problems.append(f"{path.name}: the box at ({x:g},{y:g}) {w:g}x{h:g} has no path "
                            f"reaching it - it is drawn but not connected to anything")
    return problems


def check_logo(path: pathlib.Path, sources: str) -> list[str]:
    """A downloaded logo is inert and is the file SOURCES.md describes."""
    root = parse(path)
    if root is None:
        return [f"{path.name}: unparseable"]
    problems = []
    for el in root.iter():
        tag = el.tag.replace(SVG_NS, "")
        if tag not in LOGO_ELEMENTS:
            problems.append(f"{path.name}: <{tag}> is not a shape or a gradient")
        for name, value in el.attrib.items():
            local = name.rsplit("}", 1)[-1].lower()
            if local.startswith("on"):
                problems.append(f"{path.name}: event attribute {local} on <{tag}>")
            if local in ("href", "src"):
                problems.append(f"{path.name}: <{tag}> refers to {value[:60]!r}")
            urls = re.findall(r"url\(\s*['\"]?([^)'\"]*)", value, re.I)
            if any(not u.startswith("#") for u in urls) or re.search(r"@import|data:|javascript:", value, re.I):
                problems.append(f"{path.name}: {local} on <{tag}> reaches outside the file")
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    row = re.search(rf"^\| {re.escape(path.name)} \|.*$", sources, re.M)
    if not row or digest not in row.group(0):
        problems.append(f"{path.name}: SOURCES.md has no line with this file's SHA-256 ({digest})")
    return problems


def self_test_logos() -> list[str]:
    """Each refusal of check_logo, seen to fire, and a plain logo seen to pass."""
    import tempfile

    head = '<svg xmlns="http://www.w3.org/2000/svg" xmlns:x="http://www.w3.org/1999/xlink">'
    good = '<defs><linearGradient id="a"><stop offset="0"/></linearGradient></defs><path fill="url(#a)" d="M0 0h1v1z"/>'
    cases = [
        ("plain logo", good, True),
        ("script", "<script>alert(1)</script>", False),
        ("image", '<image width="1" height="1"/>', False),
        ("event attribute", '<path onload="alert(1)" d="M0 0"/>', False),
        ("link", '<g x:href="https://example.com/a.svg"/>', False),
        ("external paint", '<path fill="url(https://example.com/a.svg#p)" d="M0 0"/>', False),
    ]
    problems = []
    with tempfile.TemporaryDirectory() as tmp:
        for name, body, want_clean in [*cases, ("changed bytes", good, False)]:
            f = pathlib.Path(tmp) / "tool-x.svg"
            f.write_text(head + body + "</svg>", encoding="utf-8")
            digest = hashlib.sha256(f.read_bytes()).hexdigest()
            if name == "changed bytes":
                digest = "0" * 64
            if (not check_logo(f, f"| tool-x.svg | {digest} |")) != want_clean:
                problems.append(f"self-test: the logo check does not tell the {name} fixture apart")
    return problems


def self_test() -> list[str]:
    """Prove the orphan detector can still fire.

    A detector that matches nothing looks exactly like a figure with no problems:
    it prints ok and exits 0. This one WAS that, for its whole first hour - the
    harness frame counted as a parent, so every box inside it was exempt and a
    deliberately deleted arrow went unnoticed. The fixture below is the minimum
    that distinguishes the two states.
    """
    import tempfile

    fixture = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300">
  <title>t</title><desc>d</desc>
  <rect x="0" y="0" width="400" height="300" fill="#000"/>
  <rect x="10" y="10" width="380" height="280" fill="none"/>
  <rect x="40" y="60" width="100" height="40"/>
  <rect x="240" y="60" width="100" height="40"/>
  <path d="M140,80 L238,80"/>
  {orphan}
</svg>"""
    cases = [
        # An unreachable box must be reported, even though it sits inside a frame
        # that spans most of the canvas.
        ("connected", fixture.format(orphan='<rect x="40" y="200" width="100" height="40"/>'
                                            '<path d="M90,102 L90,198"/>'), 0),
        ("orphaned",  fixture.format(orphan='<rect x="40" y="200" width="100" height="40"/>'), 1),
    ]
    problems = []
    for name, body, want in cases:
        with tempfile.NamedTemporaryFile("w", suffix=".svg", delete=False,
                                         encoding="utf-8") as fh:
            fh.write(body)
            tmp = pathlib.Path(fh.name)
        try:
            got = len(orphan_boxes(tmp))
        finally:
            tmp.unlink(missing_ok=True)
        if (got > 0) != bool(want):
            problems.append(f"self-test: the {name} fixture reported {got} orphan(s); the "
                            f"detector cannot tell a connected box from an unconnected one")

    # The DOCTYPE refusal, both ways round: it must reject a figure that declares
    # entities, and must NOT reject the ordinary figures this repo actually ships.
    entity_cases = [
        ("external entity",
         '<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY x SYSTEM "file:///etc/passwd">]>'
         '<svg xmlns="http://www.w3.org/2000/svg"><text>&x;</text></svg>', False),
        ("entity expansion",
         '<?xml version="1.0"?><!DOCTYPE l [<!ENTITY a "aa"><!ENTITY b "&a;&a;&a;&a;">]>'
         '<svg xmlns="http://www.w3.org/2000/svg"><text>&b;</text></svg>', False),
        ("plain figure",
         '<svg xmlns="http://www.w3.org/2000/svg"><title>t</title></svg>', True),
    ]
    for name, body, want_parsed in entity_cases:
        with tempfile.NamedTemporaryFile("w", suffix=".svg", delete=False,
                                         encoding="utf-8") as fh:
            fh.write(body)
            tmp = pathlib.Path(fh.name)
        try:
            parsed = parse(tmp) is not None
        finally:
            tmp.unlink(missing_ok=True)
        if parsed != want_parsed:
            problems.append(
                f"self-test: the {name} fixture was "
                f"{'accepted' if parsed else 'refused'}; the DOCTYPE check is "
                f"{'not refusing entity declarations' if parsed else 'refusing ordinary figures'}")

    for tag in ("image", "foreignObject", "script", "path"):
        with tempfile.TemporaryDirectory() as d:
            f = pathlib.Path(d) / "figure.svg"
            f.write_text(f'<svg xmlns="http://www.w3.org/2000/svg"><title>t</title><{tag}/></svg>', encoding="utf-8")
            if bool(check(f, drawn=True)) != (tag != "path"):
                problems.append(f"self-test: a figure with <{tag}> is judged wrongly")
    return problems


def main() -> int:
    dead = self_test() + self_test_logos()
    for d in dead:
        print(f"  FAIL  {d}")

    files = sorted(ASSETS.glob("*.svg"))
    if not files:
        print("no SVG assets found")
        return 1

    problems: list[str] = list(dead)
    for f in files:
        found = check(f, drawn=(ASSETS / "src" / f"{f.stem}.drawio").is_file())
        if f.name.startswith(FLOW_FIGURES):
            found += orphan_boxes(f)
        problems += found
        print(f"  {'FAIL' if found else 'ok  '}  {f.name}")
        for p in found:
            print(f"          {p}")

    logos = sorted(LOGOS.glob("*.svg"))
    sources = (LOGOS / "SOURCES.md").read_text(encoding="utf-8") if logos else ""
    for f in logos:
        found = check_logo(f, sources)
        problems += found
        print(f"  {'FAIL' if found else 'ok  '}  logos/{f.name}")
        for p in found:
            print(f"          {p}")
    if not logos:
        problems.append("no tool logos found")
        print(f"  FAIL  no tool logos in {LOGOS}")

    if problems:
        print(f"\n  {len(problems)} problem(s) across {len(files)} figure(s) and {len(logos)} logo(s).")
        return 1
    print(f"\n  {len(files)} figure(s) and {len(logos)} logo(s) sound.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
