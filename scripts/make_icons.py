#!/usr/bin/env python3
"""Draw every icon this repository ships from its SVG source, with the standard library only.

    py -3.13 scripts/make_icons.py                  # self-test, then write every output
    py -3.13 scripts/make_icons.py --check          # self-test, redraw, compare with the committed files
    py -3.13 scripts/make_icons.py --banner         # redraw the banner and social PNGs from their SVG
    py -3.13 scripts/make_icons.py --draw SVG N PNG  # one drawing at N px, for looking at a change

One mark for the app and the project, one source:

    tools/harness-view/assets/icon.svg      the mark, 1024 grid, one <g id> per layer
    tools/harness-view/assets/icon-<N>.svg  the same icon fitted to N px, where the 1024 grid falls
                                            between pixels (FITTED)

Outputs:

    tools/harness-view/assets/icon.ico      Windows: exe, taskbar, Explorer, installer (ICO_SIZES)
    tools/harness-view/assets/icon.icns     macOS container (ICNS_CHUNKS)
    tools/harness-view/assets/icon-<N>.png  PNG set: the window icon, Linux, documents (PNG_SIZES)
    <skill>/.claude-plugin/icon.png         512x512, the Claude plugin directory listing
    the files in MARKED                     the drawing itself, inline, between <!-- mark --> and
                                            <!-- /mark -->; the rest of the file is written by hand
    docs/assets/readme-banner*.png          only with --banner: text needs a browser, so a Chrome or
    docs/assets/social-preview*.png         Edge on this machine draws them. Each PNG carries the hash
                                            of its SVG and of the picture in it; --check compares that

Each size is drawn from the vector, never scaled down from a bigger picture, so an edge that lies
on a pixel boundary stays sharp. --check compares pixels, not file bytes: another zlib may pack
the same picture differently.

The renderer takes the small part of SVG these files use (path with absolute M/L/H/V/C/Q/A/Z,
rect, circle, polygon, flat fills, vertical linear and radial gradients, round strokes) and stops
with an error on anything else, so a shape is never dropped in silence.
"""
from __future__ import annotations

import hashlib
import math
import os
import pathlib
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "tools" / "harness-view" / "assets"
SRC = OUT / "icon.svg"
DOCS = ROOT / "docs" / "assets"
# Pictures with text and the key visual (docs/assets/hero): the README banner and the social preview.
BANNERS = [DOCS / f"{name}{lang}.svg" for name in ("readme-banner", "social-preview") for lang in ("", ".ja")]
# Every file that draws the mark inline. The page of the intro clip shows docs/assets/logo.svg.
MARKED = [DOCS / "logo-mark.svg", DOCS / "logo.svg", *BANNERS,
          ROOT / "site" / "index.html", ROOT / "site" / "index.ja.html",
          ROOT / "presentation" / "index.html"]
# <!-- mark reversed -->: for a field of the lens's own blue or violet, where the lens would sink.
REVERSED = {"#3B6FE0": "#EAF4FC"}
MARK_BLOCK = re.compile(r"<!-- mark( reversed)? -->.*?<!-- /mark -->", re.S)
# The Claude plugin directory looks for a square PNG at .claude-plugin/icon.png, 512 to 2048 px.
# It takes the icon only the first time a plugin is saved in the portal, so it has to be in place
# before the first submission, not added later.
PLUGIN_ICONS = [ROOT / skill / ".claude-plugin" / "icon.png"
                for skill in ("harness-bootstrap", "spec-builder")]
PLUGIN_ICON_SIZE = 512

# At 100, 125, 150 and 200 percent the title bar draws 16, 20, 24 and 32 px and the taskbar 24, 30,
# 36 and 48 px; 256 is Explorer's large view.
ICO_SIZES = [16, 20, 24, 30, 32, 36, 40, 48, 64, 128, 256]
PNG_SIZES = [16, 32, 48, 64, 128, 256, 512, 1024]
# (icns chunk type, pixel size). PNG-backed chunks, which macOS 10.7+ accepts.
ICNS_CHUNKS = [(b"icp4", 16), (b"icp5", 32), (b"ic07", 128),
               (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)]
# Sizes that are not a multiple of 16 have a drawing of their own; the others use icon.svg.
FITTED = {20: "icon-20.svg", 24: "icon-24.svg", 30: "icon-30.svg", 36: "icon-36.svg",
          40: "icon-20.svg"}
TOLERANCE = 2  # levels of 255 a channel may differ, for floating point on another machine

NS = "{http://www.w3.org/2000/svg}"
SUB = 16  # sample rows per pixel row; coverage along x is exact
SMOOTH = 48  # segments per curve


# ---------------------------------------------------------------- svg parsing

def parse_color(v: str) -> tuple[int, int, int]:
    m = re.fullmatch(r"#([0-9a-fA-F]{6})", v.strip())
    if not m:
        raise ValueError(f"unsupported colour {v!r} - this renderer takes #rrggbb only")
    h = m.group(1)
    return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)


def arc_points(p0, r: float, large: int, sweep: int, p1) -> list[tuple[float, float]]:
    """A circular SVG arc from p0 to p1 as points, p0 left out."""
    (x0, y0), (x1, y1) = p0, p1
    dx, dy = x1 - x0, y1 - y0
    chord = math.hypot(dx, dy)
    if chord == 0:
        return []
    r = max(r, chord / 2)
    h = math.sqrt(max(0.0, r * r - chord * chord / 4))
    side = 1 if large != sweep else -1
    cx = (x0 + x1) / 2 - side * h * dy / chord
    cy = (y0 + y1) / 2 + side * h * dx / chord
    a0, a1 = math.atan2(y0 - cy, x0 - cx), math.atan2(y1 - cy, x1 - cx)
    if sweep and a1 < a0:
        a1 += 2 * math.pi
    if not sweep and a1 > a0:
        a1 -= 2 * math.pi
    pts = [(cx + r * math.cos(a0 + (a1 - a0) * i / SMOOTH),
            cy + r * math.sin(a0 + (a1 - a0) * i / SMOOTH)) for i in range(1, SMOOTH)]
    return pts + [p1]


def path_shapes(d: str) -> list[tuple[list[tuple[float, float]], bool]]:
    """The subpaths of an SVG path as (points, closed). Absolute commands only."""
    tokens = re.findall(r"[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)", d)
    need = {"M": 2, "L": 2, "H": 1, "V": 1, "C": 6, "Q": 4, "A": 7}
    shapes: list[tuple[list[tuple[float, float]], bool]] = []
    pts: list[tuple[float, float]] = []
    i = 0
    cmd = ""
    while i < len(tokens):
        if tokens[i].isalpha():
            cmd = tokens[i]
            i += 1
            if cmd == "Z":
                shapes.append((pts, True))
                pts = pts[:1]
                continue
        if cmd not in need:
            raise ValueError(f"unsupported path command {cmd!r}: absolute M L H V C Q A Z only")
        v = [float(t) for t in tokens[i:i + need[cmd]]]
        i += need[cmd]
        if cmd == "M":
            if len(pts) > 1:
                shapes.append((pts, False))
            pts = [(v[0], v[1])]
            cmd = "L"
            continue
        x0, y0 = pts[-1]
        if cmd == "L":
            pts.append((v[0], v[1]))
        elif cmd == "H":
            pts.append((v[0], y0))
        elif cmd == "V":
            pts.append((x0, v[0]))
        elif cmd == "A":
            if v[0] != v[1]:
                raise ValueError("only circular arcs are supported")
            pts += arc_points((x0, y0), v[0], int(v[3]), int(v[4]), (v[5], v[6]))
        else:
            ctrl = [(x0, y0)] + list(zip(v[0::2], v[1::2]))
            n = len(ctrl) - 1
            for s in range(1, SMOOTH + 1):
                t = s / SMOOTH
                w = [math.comb(n, k) * (1 - t) ** (n - k) * t ** k for k in range(n + 1)]
                pts.append((sum(a * p[0] for a, p in zip(w, ctrl)),
                            sum(a * p[1] for a, p in zip(w, ctrl))))
    if len(pts) > 1:
        shapes.append((pts, False))
    return [(p, c) for p, c in shapes if len(p) > 1]


def circle_points(cx: float, cy: float, r: float) -> list[tuple[float, float]]:
    n = SMOOTH * 4
    return [(cx + r * math.cos(2 * math.pi * i / n), cy + r * math.sin(2 * math.pi * i / n))
            for i in range(n)]


def element_shapes(el: ET.Element) -> list[tuple[list[tuple[float, float]], bool]]:
    num = lambda k: float(el.get(k, 0))  # noqa: E731
    if el.tag == NS + "path":
        return path_shapes(el.get("d", ""))
    if el.tag == NS + "polygon":
        raw = [float(v) for v in re.findall(r"-?\d*\.?\d+", el.get("points", ""))]
        return [(list(zip(raw[0::2], raw[1::2])), True)]
    if el.tag == NS + "circle":
        return [(circle_points(num("cx"), num("cy"), num("r")), True)]
    if el.tag == NS + "rect":
        x, y, w, h, r = num("x"), num("y"), num("width"), num("height"), num("rx")
        if not r:
            return [([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], True)]
        return path_shapes(
            f"M {x + r} {y} H {x + w - r} A {r} {r} 0 0 1 {x + w} {y + r} V {y + h - r} "
            f"A {r} {r} 0 0 1 {x + w - r} {y + h} H {x + r} A {r} {r} 0 0 1 {x} {y + h - r} "
            f"V {y + r} A {r} {r} 0 0 1 {x + r} {y} Z")
    raise ValueError(f"unsupported element <{el.tag.replace(NS, '')}>")


def outline(shapes, width: float) -> list[list[tuple[float, float]]]:
    """A round-capped, round-joined stroke, as polygons that all turn the same way."""
    r = width / 2
    out = []
    for pts, closed in shapes:
        line = pts + [pts[0]] if closed and pts[0] != pts[-1] else pts
        for (x0, y0), (x1, y1) in zip(line, line[1:]):
            n = math.hypot(x1 - x0, y1 - y0)
            if n:
                nx, ny = (y1 - y0) / n * r, -(x1 - x0) / n * r
                out.append([(x0 + nx, y0 + ny), (x1 + nx, y1 + ny),
                            (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)])
        out += [circle_points(x, y, r) for x, y in line]
    return out


# ---------------------------------------------------------------- painting

def coverage(polys, size: int) -> dict[int, list[float]]:
    """Row -> how much of each pixel the polygons cover, 0 to 1 (nonzero winding)."""
    buckets: dict[int, list] = {}
    for poly in polys:
        for (x0, y0), (x1, y1) in zip(poly, poly[1:] + poly[:1]):
            if y0 == y1:
                continue
            turn = 1 if y1 > y0 else -1
            if turn < 0:
                x0, y0, x1, y1 = x1, y1, x0, y0
            slope = (x1 - x0) / (y1 - y0)
            first = max(0, math.ceil(y0 * SUB - 0.5))
            last = min(size * SUB - 1, math.ceil(y1 * SUB - 0.5) - 1)
            for s in range(first, last + 1):
                buckets.setdefault(s, []).append((x0 + ((s + 0.5) / SUB - y0) * slope, turn))
    rows: dict[int, list[float]] = {}
    for s, hits in buckets.items():
        hits.sort()
        # `step` holds the change from pixel to pixel; a running sum gives the coverage.
        step = rows.setdefault(s // SUB, [0.0] * (size + 2))
        wind = 0
        for x, turn in hits:
            before = wind
            wind += turn
            if (before == 0) == (wind == 0):
                continue
            x = min(max(x, 0.0), float(size))
            sign = 1 / SUB if before == 0 else -1 / SUB
            px = int(x)
            step[px] += sign * (px + 1 - x)
            step[px + 1] += sign * (x - px)
    for step in rows.values():
        run = 0.0
        for i, v in enumerate(step):
            run += v
            step[i] = run
    return rows


def lerp_stops(stops, t: float) -> tuple[float, float, float]:
    if t <= stops[0][0]:
        return stops[0][1]
    for (o0, c0), (o1, c1) in zip(stops, stops[1:]):
        if t <= o1:
            f = (t - o0) / (o1 - o0)
            return tuple(a + (b - a) * f for a, b in zip(c0, c1))
    return stops[-1][1]


def painter(spec: str, grads: dict, scale: float):
    """fill -> function (pixel x, pixel y) -> colour."""
    if not spec.startswith("url(#"):
        flat = parse_color(spec)
        return lambda x, y: flat
    tag, g, stops = grads[spec[5:-1]]
    if tag == "linearGradient":
        if g["x1"] != g["x2"]:
            raise ValueError("only vertical linear gradients are supported")
        y1, span = g["y1"] * scale, (g["y2"] - g["y1"]) * scale
        return lambda x, y: lerp_stops(stops, (y + 0.5 - y1) / span)
    cx, cy, r = g["cx"] * scale, g["cy"] * scale, g["r"] * scale
    return lambda x, y: lerp_stops(stops, math.hypot(x + 0.5 - cx, y + 0.5 - cy) / r)


def render(svg: pathlib.Path, size: int) -> bytes:
    """The drawing at `size` x `size` pixels, as straight-alpha RGBA bytes."""
    root = ET.parse(svg).getroot()
    x0, y0, w, h = (float(v) for v in root.get("viewBox", "").split())
    if x0 or y0 or w != h:
        raise ValueError(f"{svg.name}: the viewBox must be square and start at 0 0")
    scale = size / w
    grads = {}
    for g in root.iter():
        if g.tag in (NS + "linearGradient", NS + "radialGradient"):
            grads[g.get("id")] = (
                g.tag.replace(NS, ""),
                {k: float(g.get(k)) for k in ("x1", "y1", "x2", "y2", "cx", "cy", "r") if g.get(k)},
                [(float(s.get("offset")), parse_color(s.get("stop-color"))) for s in g])
    pixels = [0.0] * (size * size * 4)  # premultiplied

    def paint(polys, spec: str, alpha: float) -> None:
        colour = painter(spec, grads, scale)
        for y, row in coverage([[(x * scale, y * scale) for x, y in p] for p in polys], size).items():
            for x in range(size):
                a = min(1.0, row[x]) * alpha
                if a <= 1e-6:
                    continue
                i = (y * size + x) * 4
                for k, c in enumerate(colour(x, y)):
                    pixels[i + k] = c * a + pixels[i + k] * (1 - a)
                pixels[i + 3] = a + pixels[i + 3] * (1 - a)

    def walk(el: ET.Element, inherited: dict) -> None:
        if el.tag in (NS + "defs", NS + "title", NS + "desc"):
            return
        attrs = {**inherited, **el.attrib}
        for name in ("transform", "style", "class", "clip-path", "mask", "filter", "fill-rule",
                     "fill-opacity", "stroke-opacity"):
            if name in el.attrib:
                raise ValueError(f"{svg.name}: attribute {name!r} is not supported")
        if el.tag in (NS + "svg", NS + "g"):
            for child in el:
                walk(child, attrs)
            return
        shapes = element_shapes(el)
        alpha = float(attrs.get("opacity", 1))
        if attrs.get("fill", "#000000") != "none":
            paint([p for p, _ in shapes], attrs.get("fill", "#000000"), alpha)
        if attrs.get("stroke", "none") != "none":
            if "round" not in (attrs.get("stroke-linecap"), attrs.get("stroke-linejoin")):
                raise ValueError(f"{svg.name}: only round strokes are supported")
            paint(outline(shapes, float(attrs.get("stroke-width", 1))), attrs["stroke"], alpha)

    walk(root, {})
    out = bytearray(size * size * 4)
    for i in range(0, len(pixels), 4):
        a = pixels[i + 3]
        if a > 1e-6:
            for k in range(3):
                out[i + k] = min(255, round(pixels[i + k] / a))
            out[i + 3] = min(255, round(a * 255))
    return bytes(out)


# ---------------------------------------------------------------- containers

def png_encode(rgba: bytes, size: int) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    line = size * 4
    raw = b"".join(b"\0" + rgba[y * line:(y + 1) * line] for y in range(size))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def png_decode(data: bytes) -> tuple[int, bytes]:
    """(size, RGBA) of a PNG that png_encode wrote. Another encoder's file is not ours: error."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    at, body, size = 8, b"", 0
    while at + 8 <= len(data):
        n, kind = struct.unpack(">I4s", data[at:at + 8])
        part = data[at + 8:at + 8 + n]
        if kind == b"IHDR":
            size, height, *form = struct.unpack(">IIBBBBB", part)
            if size != height or form != [8, 6, 0, 0, 0]:
                raise ValueError("not a square 8-bit RGBA PNG")
        elif kind == b"IDAT":
            body += part
        at += 12 + n
    try:
        raw = zlib.decompress(body)
    except zlib.error as e:
        raise ValueError(f"damaged image data ({e})") from e
    line = size * 4 + 1
    if not size or len(raw) != line * size or any(raw[y * line] for y in range(size)):
        raise ValueError("not written by make_icons.py")
    return size, b"".join(raw[y * line + 1:(y + 1) * line] for y in range(size))


def bmp_encode(rgba: bytes, size: int) -> bytes:
    """An ICO entry as a 32-bit bitmap: every Windows reader takes it, PNG entries not at all sizes."""
    rows = []
    for y in reversed(range(size)):
        row = rgba[y * size * 4:(y + 1) * size * 4]
        rows.append(b"".join(bytes((row[i + 2], row[i + 1], row[i], row[i + 3]))
                             for i in range(0, len(row), 4)))
    mask = b"\0" * ((size + 31) // 32 * 4 * size)
    head = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    return head + b"".join(rows) + mask


def bmp_decode(data: bytes) -> tuple[int, bytes]:
    if len(data) < 40 or struct.unpack("<I", data[:4])[0] != 40:
        raise ValueError("not a bitmap entry")
    size = struct.unpack("<i", data[4:8])[0]
    if len(data) < 40 + size * size * 4:
        raise ValueError("truncated")
    out = bytearray()
    for y in reversed(range(size)):
        row = data[40 + y * size * 4:40 + (y + 1) * size * 4]
        for i in range(0, len(row), 4):
            out += bytes((row[i + 2], row[i + 1], row[i], row[i + 3]))
    return size, bytes(out)


def ico_encode(images: dict[int, bytes]) -> bytes:
    at = 6 + 16 * len(images)
    head, body = struct.pack("<HHH", 0, 1, len(images)), b""
    for size, rgba in sorted(images.items()):
        data = png_encode(rgba, size) if size >= 256 else bmp_encode(rgba, size)
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), at + len(body))
        body += data
    return head + body


def ico_decode(data: bytes) -> dict[int, bytes]:
    if data[:4] != b"\0\0\1\0":
        raise ValueError("not an ICO")
    out = {}
    for i in range(struct.unpack("<H", data[4:6])[0]):
        entry = data[6 + i * 16:22 + i * 16]
        if len(entry) < 16:
            raise ValueError("truncated")
        n, at = struct.unpack("<II", entry[8:])
        part = data[at:at + n]
        size, rgba = (png_decode if part[:4] == b"\x89PNG" else bmp_decode)(part)
        if (entry[0] or 256) != size:
            raise ValueError(f"the directory says {entry[0] or 256} px, the picture is {size}")
        out[size] = rgba
    return out


def icns_encode(images: dict[int, bytes]) -> bytes:
    body = b""
    for kind, size in ICNS_CHUNKS:
        data = png_encode(images[size], size)
        body += kind + struct.pack(">I", len(data) + 8) + data
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def icns_decode(data: bytes) -> dict[int, bytes]:
    if data[:4] != b"icns" or struct.unpack(">I", data[4:8])[0] != len(data):
        raise ValueError("not an ICNS, or truncated")
    out, at, want = {}, 8, dict(ICNS_CHUNKS)
    while at < len(data):
        kind, n = struct.unpack(">4sI", data[at:at + 8])
        size, rgba = png_decode(data[at + 8:at + n])
        if want.get(kind) != size:
            raise ValueError(f"chunk {kind!r} holds {size} px")
        out[size] = rgba
        at += n
    return out


# ---------------------------------------------------------------- outputs

def expected() -> dict[pathlib.Path, dict[int, bytes]]:
    """Every output file -> the pictures it must hold, by size."""
    app = {s: render(OUT / FITTED.get(s, SRC.name), s)
           for s in sorted({*ICO_SIZES, *PNG_SIZES, *(s for _, s in ICNS_CHUNKS)})}
    out = {OUT / "icon.ico": {s: app[s] for s in ICO_SIZES},
           OUT / "icon.icns": {s: app[s] for _, s in ICNS_CHUNKS}}
    out.update({OUT / f"icon-{s}.png": {s: app[s]} for s in PNG_SIZES})
    out.update({p: {PLUGIN_ICON_SIZE: app[PLUGIN_ICON_SIZE]} for p in PLUGIN_ICONS})
    return out


def encode(path: pathlib.Path, images: dict[int, bytes]) -> bytes:
    if path.suffix == ".ico":
        return ico_encode(images)
    if path.suffix == ".icns":
        return icns_encode(images)
    (size, rgba), = images.items()
    return png_encode(rgba, size)


def decode(path: pathlib.Path, data: bytes) -> dict[int, bytes]:
    if path.suffix == ".ico":
        return ico_decode(data)
    if path.suffix == ".icns":
        return icns_decode(data)
    return dict([png_decode(data)])


def differs(a: bytes, b: bytes) -> bool:
    return a != b and any(abs(x - y) > TOLERANCE for x, y in zip(a, b))


def problems_in(path: pathlib.Path, want: dict[int, bytes]) -> list[str]:
    if not path.is_file():
        return ["is missing"]
    try:
        have = decode(path, path.read_bytes())
    except (ValueError, struct.error) as e:
        return [f"cannot be read: {e}"]
    found = []
    if missing := sorted(set(want) - set(have)):
        found.append(f"lacks {', '.join(f'{s} px' for s in missing)}")
    if extra := sorted(set(have) - set(want)):
        found.append(f"holds {', '.join(f'{s} px' for s in extra)}, which nothing draws")
    if stale := [s for s in sorted(set(want) & set(have)) if differs(want[s], have[s])]:
        found.append(f"is not what the SVG source draws at {', '.join(f'{s} px' for s in stale)}")
    return found


def mark_shapes(reverse: bool) -> str:
    """The shapes of icon.svg on one line, without its layer ids: a page may hold several copies."""
    out = []
    for el in ET.parse(SRC).getroot().iter():
        if el.tag in (NS + "path", NS + "rect", NS + "circle"):
            attrs = {k: " ".join(v.split()) for k, v in el.attrib.items()}
            if reverse:
                attrs["fill"] = REVERSED.get(attrs["fill"], attrs["fill"])
            out.append(f"<{el.tag.replace(NS, '')} " + " ".join(f'{k}="{v}"' for k, v in attrs.items()) + "/>")
    return "".join(out)


def with_mark(text: str) -> str:
    """`text` with every marked block redrawn. No block at all is an error: a copy went astray."""
    done, n = MARK_BLOCK.subn(
        lambda m: f"<!-- mark{m[1] or ''} -->{mark_shapes(bool(m[1]))}<!-- /mark -->", text)
    if not n:
        raise ValueError("has no <!-- mark --> block")
    return done


def text_problems(path: pathlib.Path) -> list[str]:
    try:
        text = path.read_bytes().decode("utf-8")
        return [] if with_mark(text) == text else ["draws another mark than icon.svg"]
    except (OSError, ValueError) as e:
        return [str(e)]


def svg_hash(svg: pathlib.Path) -> bytes:
    """Of the SVG and of every picture it links, so a new picture makes the PNG stale as well."""
    text = svg.read_bytes().replace(b"\r\n", b"\n")
    done = hashlib.sha256(text)
    for href in re.findall(rb'<image [^>]*href="([^"]+)"', text):
        done.update((svg.parent / href.decode()).read_bytes())
    return done.hexdigest().encode()


def hash_chunk(svg: pathlib.Path) -> bytes:
    body = b"tEXtsvg-sha256\0" + svg_hash(svg)
    return struct.pack(">I", len(body) - 4) + body + struct.pack(">I", zlib.crc32(body))


def banner_problems(svg: pathlib.Path) -> list[str]:
    png = svg.with_suffix(".png")
    if not png.is_file():
        return ["is missing"]
    try:
        fresh = hash_chunk(svg) in png.read_bytes()
    except OSError as e:
        return [f"has no picture to draw: {e.filename}"]
    return [] if fresh else [f"was not drawn from {svg.name} and its picture as they are now"]


def browser() -> str | None:
    found = [shutil.which(n) for n in ("google-chrome", "chromium", "chrome", "msedge")]
    found += [str(pathlib.Path(os.environ.get(v, "")) / p) for v in ("ProgramFiles", "ProgramFiles(x86)")
              for p in ("Google/Chrome/Application/chrome.exe", "Microsoft/Edge/Application/msedge.exe")]
    found.append("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
    return next((f for f in found if f and pathlib.Path(f).is_file()), None)


def draw_banners() -> int:
    exe = browser()
    if not exe:
        print("error: --banner needs Chrome, Chromium or Edge", file=sys.stderr)
        return 1
    for svg in BANNERS:
        _, _, w, h = ET.parse(svg).getroot().get("viewBox").split()
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            shot = pathlib.Path(tmp) / "banner.png"
            subprocess.run([exe, "--headless", "--disable-gpu", "--hide-scrollbars",
                            f"--user-data-dir={pathlib.Path(tmp) / 'profile'}",
                            "--force-device-scale-factor=1", f"--window-size={w},{h}",
                            f"--screenshot={shot}", svg.as_uri()],
                           check=True, capture_output=True, timeout=120)
            data = shot.read_bytes()
        if struct.unpack(">II", data[16:24]) != (int(w), int(h)):
            print(f"error: {svg.name} was drawn at the wrong size", file=sys.stderr)
            return 1
        at = 8 + 25  # after the signature and IHDR
        svg.with_suffix(".png").write_bytes(data[:at] + hash_chunk(svg) + data[at:])
        print(f"{svg.with_suffix('.png').relative_to(ROOT).as_posix()}  {w}x{h}")
    return 0


def self_test() -> list[str]:
    """Break an icon file each way the check must notice; return what it did not notice."""
    dead = []
    with tempfile.TemporaryDirectory() as tmp:
        t = pathlib.Path(tmp)
        svg = t / "t.svg"
        head = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8">'
        svg.write_text(head + '<rect x="2" y="2" width="4" height="4" fill="#ff0000"/></svg>',
                       encoding="utf-8")
        art = {s: render(svg, s) for s in (16, 32)}
        inside, outside = art[16][(8 * 16 + 8) * 4:][:4], art[16][:4]
        if (inside, outside) != (b"\xff\0\0\xff", b"\0\0\0\0"):
            dead.append("the renderer draws a plain square wrong")
        svg.write_text(head + '<path d="m2 2 l4 0" fill="#ff0000"/></svg>', encoding="utf-8")
        try:
            render(svg, 16)
            dead.append("a path command outside the subset is accepted")
        except ValueError:
            pass
        ico, png = t / "icon.ico", t / "icon-16.png"
        old = {16: bytes(len(art[16])), 32: art[32]}
        cases = [("a missing file", ico, None, art), ("a missing size", ico, ico_encode({16: art[16]}), art),
                 ("a stale size", ico, ico_encode(old), art),
                 ("a truncated file", ico, ico_encode(art)[:-200], art),
                 ("a stale PNG", png, png_encode(old[16], 16), {16: art[16]}),
                 ("an extra size", ico, ico_encode(art), {16: art[16]})]
        for name, path, data, want in cases:
            if data is not None:
                path.write_bytes(data)
            if not problems_in(path, want):
                dead.append(f"{name} is not noticed")
        for path, want in ((ico, art), (png, {16: art[16]})):
            path.write_bytes(encode(path, want))
            if got := problems_in(path, want):
                dead.append(f"a correct {path.name} is reported: {got[0]}")
        good = with_mark("<svg><!-- mark --><!-- /mark --></svg>")
        for name, text, bad in (("a stale copy of the mark", good.replace("#101B33", "#101B34"), True),
                                ("a copy that lost its block", "<svg></svg>", True),
                                ("a correct copy of the mark", good, False)):
            svg.write_text(text, encoding="utf-8")
            if bool(text_problems(svg)) != bad:
                dead.append(f"{name} is {'not noticed' if bad else 'reported'}")
        svg.with_suffix(".png").write_bytes(hash_chunk(svg))
        if banner_problems(svg):
            dead.append("a banner drawn from its SVG is reported")
        svg.write_text(good + "<!-- edited -->", encoding="utf-8")
        if not banner_problems(svg):
            dead.append("a banner older than its SVG is not noticed")
        picture = t / "p.jpg"
        picture.write_bytes(b"one")
        svg.write_text('<svg><image x="0" href="p.jpg"/></svg>', encoding="utf-8")
        svg.with_suffix(".png").write_bytes(hash_chunk(svg))
        if banner_problems(svg):
            dead.append("a banner drawn from its picture is reported")
        picture.write_bytes(b"two")
        if not banner_problems(svg):
            dead.append("a banner older than its picture is not noticed")
    return dead


def main() -> int:
    args = sys.argv[1:]
    if args[:1] == ["--draw"] and len(args) == 4:
        size = int(args[2])
        pathlib.Path(args[3]).write_bytes(png_encode(render(pathlib.Path(args[1]), size), size))
        return 0
    if args == ["--banner"]:
        return draw_banners()
    if args not in ([], ["--check"]):
        print("usage: make_icons.py [--check | --banner | --draw SVG SIZE PNG]", file=sys.stderr)
        return 2
    if dead := self_test():
        for d in dead:
            print(f"  - self-test: {d}")
        return 1
    try:
        wanted = expected()
    except (OSError, ValueError, ET.ParseError) as e:
        print(f"  - a source cannot be drawn: {e}")
        return 1
    if args:
        name = lambda p: p.relative_to(ROOT).as_posix()  # noqa: E731
        problems = [f"{name(p)} {what}" for p, want in wanted.items() for what in problems_in(p, want)]
        problems += [f"{name(p)} {what}" for p in MARKED for what in text_problems(p)]
        problems += [f"{name(p.with_suffix('.png'))} {what}" for p in BANNERS for what in banner_problems(p)]
        if problems:
            print("\n".join(f"  - {p}" for p in problems))
            print("run: py -3.13 scripts/make_icons.py, then with --banner when a banner is named")
            return 1
        print(f"ok: {len(wanted)} icon files, {len(MARKED)} inline copies and {len(BANNERS)} banners "
              f"match icon.svg; icon.ico carries {ICO_SIZES}")
        return 0
    for path, images in wanted.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(encode(path, images))
        print(f"{path.relative_to(ROOT).as_posix():<48}{', '.join(map(str, images))}")
    for path in MARKED:
        path.write_bytes(with_mark(path.read_bytes().decode("utf-8")).encode("utf-8"))
        print(f"{path.relative_to(ROOT).as_posix():<48}inline mark")
    return 0


if __name__ == "__main__":
    sys.exit(main())
