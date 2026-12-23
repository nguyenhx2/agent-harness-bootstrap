#!/usr/bin/env python3
"""Turn a draw.io SVG export into a figure this repo can ship.

draw.io's export is close but not shippable as it comes out:

  - it opens with a DOCTYPE, which scripts/check_svg.py refuses outright;
  - it styles every shape with CSS light-dark(), so the card would flip dark on
    GitHub's dark theme while the text colours stayed put;
  - it draws an invisible hit-area rect behind every text cell, which the
    orphan-box check would read as an unconnected box;
  - it has no <title> or <desc>, so a screen reader gets nothing;
  - it embeds an icon as an <image> with a data: address, which is one more thing a
    viewer may refuse to load.

This script fixes all five; an icon becomes the shapes it is made of, inline.
The title and description come from the `figure-title` and `figure-desc`
attributes on the source's <diagram> element,
so the accessible text lives beside the drawing it describes. The output is a
pure function of its two inputs - no timestamp - so a re-export is
byte-identical.

    "C:/Program Files/draw.io/draw.io.exe" -x -f svg --svg-theme light \
        -o raw.svg docs/assets/src/harness-overview.drawio
    python scripts/drawio_clean.py docs/assets/src/harness-overview.drawio \
        raw.svg docs/assets/harness-overview.svg

Stdlib only, like every script here.
"""
from __future__ import annotations

import base64
import pathlib
import re
import sys
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape


def meta(source: pathlib.Path) -> tuple[str, str, str]:
    diagram = ET.parse(source).getroot().find("diagram")
    if diagram is None:
        raise SystemExit(f"{source}: no <diagram> element")
    title, desc = diagram.get("figure-title"), diagram.get("figure-desc")
    if not title or not desc:
        raise SystemExit(f"{source}: <diagram> needs figure-title and figure-desc attributes")
    return title, desc, diagram.get("id") or source.stem


ICON = re.compile(r'<image ([^>]*?)(?:xlink:)?href="data:image/svg\+xml;base64,([^"]+)"([^>]*?)(?:/>|>\s*</image>)')
# Presentation attributes an icon's root may carry; its other attributes are about a file of its own.
KEPT = ("viewBox", "fill", "stroke", "stroke-width", "preserveAspectRatio")
NOTICE = ("<!-- Icons: Heroicons v2.2.0, MIT, Copyright (c) Tailwind Labs, Inc. Logos name the tools they "
          "belong to and are trademarks of their owners. See docs/assets/src/README.md. -->")


def inline_icons(svg: str) -> str:
    """Put the shapes of each embedded SVG icon where its <image> stands, with ids of their own."""
    count = 0

    def one(m: re.Match[str]) -> str:
        nonlocal count
        count += 1
        icon = re.sub(r"<\?xml[^>]*\?>|<!--.*?-->|<title>.*?</title>", "",
                      base64.b64decode(m[2]).decode("utf-8"), flags=re.S)
        root = re.search(r"<svg\b([^>]*)>(.*)</svg>", icon, re.S)
        if not root:
            raise ValueError("an embedded icon is not an SVG")
        shapes = root[2]
        for name in re.findall(r'\bid="([^"]+)"', shapes):
            for old, new in ((f'id="{name}"', f'id="i{count}-{name}"'), (f"url(#{name})", f"url(#i{count}-{name})")):
                shapes = shapes.replace(old, new)
        place = " ".join(re.findall(r'(?<![\w-])(?:x|y|width|height)="[^"]*"', m[1] + m[3]))
        look = " ".join(f'{k}="{v}"' for k, v in re.findall(r'([\w-]+)="([^"]*)"', root[1]) if k in KEPT)
        return f"<svg {place} {look}>{re.sub(r'>\s+<', '><', shapes.strip())}</svg>"

    out = ICON.sub(one, svg)
    return out.replace("</desc>", "</desc>" + NOTICE, 1) if count else out


def clean(svg: str, title: str, desc: str, ident: str) -> str:
    s = re.sub(r"<\?xml[^>]*\?>\s*", "", svg)
    s = re.sub(r"<!DOCTYPE[^>]*>\s*", "", s)
    s = re.sub(r'\s+style="[^"]*light-dark[^"]*"', "", s)
    s = re.sub(r'<rect [^>]*fill="none" stroke="none"[^>]*/>', "", s)
    s = re.sub(r'\s+pointer-events="[^"]*"', "", s)
    s = re.sub(r'\s+data-cell-id="[^"]*"', "", s)

    head, _, body = s.partition(">")
    if "xlink:" not in body:
        head = head.replace(' xmlns:xlink="http://www.w3.org/1999/xlink"', "")
    head = re.sub(r'\s+style="[^"]*"', "", head, count=1)
    head = re.sub(r'\s+version="1\.1"', "", head, count=1)
    head = re.sub(r'(width|height)="(\d+(?:\.\d+)?)px"', r'\1="\2"', head)
    head += (f' role="img" aria-labelledby="{ident}-title {ident}-desc">'
             f'<title id="{ident}-title">{escape(title)}</title>'
             f'<desc id="{ident}-desc">{escape(desc)}</desc>')
    return inline_icons(head + body.rstrip() + "\n")


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print("usage: drawio_clean.py SOURCE.drawio RAW_EXPORT.svg OUT.svg")
        return 2
    source, raw, out = (pathlib.Path(a) for a in argv)
    title, desc, ident = meta(source)
    text = clean(raw.read_text(encoding="utf-8"), title, desc, ident)
    out.write_text(text, encoding="utf-8", newline="\n")
    print(f"{raw} -> {out}")
    return 0


def cli(argv: list[str]) -> int:
    """main() with one-line errors for a missing file, a non-UTF-8 export or broken XML."""
    try:
        return main(argv)
    except (OSError, ValueError, ET.ParseError) as e:
        print(f"error: {type(e).__name__}: {' '.join(str(e).split())}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(cli(sys.argv[1:]))
