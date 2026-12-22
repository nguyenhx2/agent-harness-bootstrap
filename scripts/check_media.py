#!/usr/bin/env python3
"""Assert every shipped clip was rendered from the scene source that ships beside it.

`check_numbers.py` derives every published figure from the scripts and fails when a document
contradicts one. It reads text. The clips under `video/mp4/` and `video/gif/` are pixels, and
their figures are BURNED IN at render time, so that gate could never see them.

It cost us. `video/gif/04-solution.gif` (since retired) was the first moving image on the README,
and it read "guardrail eval 69/69" for three releases while the scene source said 107/107 and
every text document on the site agreed with the source. The number had moved twice, 69 to 89 to 107, and
the GIF was re-rendered for neither. Two more clips had drifted the same way.

The check a renderer can actually make is provenance, not pixels: an artifact is stale when its
scene source changed after the artifact was last produced from it. This records the source hash
in `video/RENDERED.json` at render time and compares it here.

THE RENDERS ARE COMMITTED, under `video/mp4/` and `video/gif/`, and GitHub Pages serves them from there
(`https://nguyenhx2.github.io/agent-harness-bootstrap/video/mp4/00-intro.mp4`). From v1.24.0 to
v1.25.0 they were release assets instead; a release is for software, so they came back.
`video/RENDERED.json` pins each file's sha256 and size next to the scene hash, so a clip that is
missing, replaced or truncated fails here, before a deploy publishes it.

The same gate checks that every reference in the README, the site, the deck and the video page uses
the Pages URL and names a file listed in RENDERED.json. One URL scheme works everywhere the text is
read: on GitHub, on the site, and in a copy of the README somewhere else.

The only clip left is the narrated intro, whose scene source is `video/intro/SCRIPT.md` (and
`SCRIPT.ja.md` for the Japanese render): every spoken line, every caption and the generated block of
on-screen figures live there. The Manim clips and their HTML twins were retired, 01 to 06 in
v1.21.0 and 07 in v1.21.1, and with them the shared Manim theme this script used to warn about.

What this does NOT catch, stated plainly rather than implied: a figure that is wrong in the SOURCE
too. That is `check_numbers.py`'s job, and it reads both scripts like any other markdown file. Nor
does it hash the fframes crate (`video/intro/fframes/src/*.rs`) or the cached audio: a layout or
voice change cannot make a published number false, which is the failure this gate exists to stop.

This script had no self-test: its ability to fail was proven once by hand, then never again -
the "green and useless" failure mode `check_numbers.py` and `check_svg.py` both guard against,
and `check_numbers.py`'s self-test caught a dead pattern the first time it ran. `self_test()`
below builds disposable fixtures in a temp directory - never the real `video/` tree - and proves
every branch this script can report still fires, among them a source edited after the recording, an
artifact with no recorded provenance, and a clip that is missing or is not the pinned one.
It runs at the start of every verification invocation, before any real artifact is checked.

Usage:
    python scripts/check_media.py            # verify (CI)
    python scripts/check_media.py --update <artifact> [<artifact> ...]   # after a render

Exit 0 = every artifact matches its source and its pin and every reference is the Pages URL, 1 = not.
"""
from __future__ import annotations

import hashlib
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "video/RENDERED.json"

# The ONE scheme every reference uses: where Pages serves the committed files.
PAGES = "https://nguyenhx2.github.io/agent-harness-bootstrap/video/"

# Every file that names a render.
REF_FILES = ("README.md", "README.ja.md", "site/index.html", "site/index.ja.html",
             "video/index.html", "video/README.md", "presentation/index.html",
             "video/intro/SCRIPT.md", "video/intro/SCRIPT.ja.md", "site/DESIGN.md")
# `mp4/` or `gif/` starting a path segment: the directory a render lives in. `image/gif` and
# `video/mp4` (MIME types) have no slash after, so they are not matched.
DIR_REF = re.compile(r"(?<![\w.-])(?:mp4|gif)/")
FILE_REF = re.compile(r"(?<![\w.-])((?:mp4|gif)/(?:ja/)?[\w.-]+\.(?:mp4|gif|png))")

# artifact (relative to ROOT) -> the scene source it is rendered from.
def pairs() -> dict[str, str]:
    """Every shipped artifact mapped to the scene source that produces it."""
    out: dict[str, str] = {}
    # The intro (fframes). Its scene source is SCRIPT.md, not the .rs: the script carries every
    # spoken line, every caption, and the generated block of on-screen figures that
    # video/intro/derive_figures.py writes - so a figure that moves in the repo moves this file,
    # and the clip reads stale until `bash video/intro/render.sh` re-renders it.
    for art in ("video/mp4/00-intro.mp4", "video/gif/00-intro.gif",
                "video/gif/00-intro-poster.png"):
        out[art] = "video/intro/SCRIPT.md"
    # The Japanese intro: same composition, its own script, narration and captions.
    for art in ("video/mp4/ja/00-intro.mp4", "video/gif/ja/00-intro.gif",
                "video/gif/ja/00-intro-poster.png"):
        out[art] = "video/intro/SCRIPT.ja.md"
    return out


def digest(rel: str, root: pathlib.Path = ROOT) -> str:
    return hashlib.sha256((root / rel).read_bytes()).hexdigest()


def load() -> dict[str, dict]:
    if not MANIFEST.is_file():
        return {}
    return json.loads(MANIFEST.read_text(encoding="utf-8")).get("files", {})


def save(data: dict[str, dict]) -> None:
    body = {
        "comment": "Each shipped render: the sha256 of the scene source it was rendered from, and "
                   "the sha256 and size of the file itself. The files are committed and are "
                   "served by GitHub Pages. Written by "
                   "scripts/check_media.py --update, verified by the same script.",
        "version": 3,
        "files": dict(sorted(data.items())),
    }
    MANIFEST.write_text(json.dumps(body, indent=2) + "\n", encoding="utf-8", newline="\n")


def update(targets: list[str]) -> int:
    known = pairs()
    data = load()
    bad = [t for t in targets if t.replace("\\", "/") not in known]
    if bad:
        print(f"  FAIL  not a shipped artifact: {', '.join(bad)}")
        return 1
    for t in targets:
        rel = t.replace("\\", "/")
        if not (ROOT / rel).is_file():
            print(f"  FAIL  {rel} is not on disk: --update pins a local render")
            return 1
        raw = (ROOT / rel).read_bytes()
        data[rel] = {"rendered_from": digest(known[rel]),
                     "sha256": hashlib.sha256(raw).hexdigest(), "size": len(raw)}
        print(f"  recorded  {rel}  <-  {known[rel]}  ({len(raw)} bytes)")
    save(data)
    return 0


def verify(known: dict[str, str], recorded: dict[str, dict],
           root: pathlib.Path) -> tuple[list[tuple[str, str]], list[str], list[str], int]:
    """The branches that judge the artifacts: current, stale, missing provenance, drifted pin.

    -> (stale, missing, drifted, current). Every pinned render must be on disk and be the one pinned.

    Parameterised on `root` (rather than reading the ROOT global) so `self_test()` below can
    run it against disposable fixtures instead of the real `video/` tree.
    """
    stale: list[tuple[str, str]] = []
    missing: list[str] = []
    drifted: list[str] = []
    ok = 0
    for artifact, source in sorted(known.items()):
        if not (root / source).is_file():
            missing.append(f"{source} (scene source is absent)")
            continue
        entry = recorded.get(artifact)
        if not entry:
            missing.append(f"{artifact} (no provenance recorded)")
            continue
        if not all(k in entry for k in ("rendered_from", "sha256", "size")):
            missing.append(f"{artifact} (provenance incomplete: needs rendered_from, sha256, "
                           "size - run --update)")
            continue
        if entry["rendered_from"] != digest(source, root):
            stale.append((artifact, source))
            continue
        local = root / artifact
        if not local.is_file():
            missing.append(f"{artifact} (the file is not in the tree)")
            continue
        raw = local.read_bytes()
        if hashlib.sha256(raw).hexdigest() != entry["sha256"] or len(raw) != entry["size"]:
            drifted.append(artifact)
            continue
        ok += 1
    return stale, missing, drifted, ok


def check_refs(root: pathlib.Path, recorded: dict[str, dict],
               ref_files: tuple[str, ...] = REF_FILES) -> list[str]:
    """Every reference to a render must be the Pages URL and must name a pinned file."""
    problems: list[str] = []
    for rel in ref_files:
        path = root / rel
        if not path.is_file():
            problems.append(f"{rel}: listed in REF_FILES but absent")
            continue
        text = path.read_text(encoding="utf-8")
        for m in DIR_REF.finditer(text):
            line = text.count("\n", 0, m.start()) + 1
            if not text[:m.start()].endswith(PAGES):
                token = re.match(r"[^\s\"'`)<>]*", text[m.start():]).group()
                problems.append(f"{rel}:{line}: `{token}` "
                                f"is a relative path, which works in one place only - use "
                                f"{PAGES}...")
        for m in FILE_REF.finditer(text):
            if f"video/{m.group(1)}" not in recorded:
                line = text.count("\n", 0, m.start()) + 1
                problems.append(f"{rel}:{line}: `{m.group(1)}` is not a file listed in "
                                "video/RENDERED.json")
    return problems


def self_test() -> list[str]:
    """Prove every branch the gate can report still fires, on fixtures, never the real tree.

    Provenance (a) a matching hash reads current, (b) a source edited after the recording reads
    stale, (c) an artifact with nothing recorded is flagged; the pin (d) a local render whose bytes
    differ from the pin is flagged, and (e) so is a pinned render that is absent; the references
    (f) a relative path is flagged, (g) the Pages URL passes, (h) a name RENDERED.json
    does not list is flagged.

    A pattern or comparison that stops matching anything still prints and exits 0 - exactly the
    failure this repo keeps finding - so each branch is checked individually rather than trusting
    an aggregate pass/fail.
    """
    import tempfile

    problems: list[str] = []
    with tempfile.TemporaryDirectory() as td:
        root = pathlib.Path(td)
        (root / "video/mp4").mkdir(parents=True)
        (root / "video/intro").mkdir(parents=True)

        names = {k: (f"video/mp4/{k}.mp4", f"video/intro/{k}.md") for k in "abcde"}
        for k, (art, src) in names.items():
            (root / src).write_text(f"scene {k}", encoding="utf-8", newline="\n")
            (root / art).write_bytes(f"fixture {k}".encode())

        def entry(k: str, art: str, src: str) -> dict:
            raw = (root / art).read_bytes()
            return {"rendered_from": digest(src, root),
                    "sha256": hashlib.sha256(raw).hexdigest(), "size": len(raw)}

        recorded = {names[k][0]: entry(k, *names[k]) for k in "abde"}   # c is never recorded
        # b: the source moves AFTER its hash was captured.
        (root / names["b"][1]).write_text("scene b, edited", encoding="utf-8", newline="\n")
        # d: the local render is replaced by different bytes.
        (root / names["d"][0]).write_bytes(b"a different render")
        # e: the pinned render is not on disk at all.
        (root / names["e"][0]).unlink()

        known = {art: src for art, src in names.values()}
        stale, missing, drifted, ok = verify(known, recorded, root)
        if ok != 1:
            problems.append(f"DEAD CHECK: (a) only the matching hash must read current (got {ok}, "
                            "expected 1)")
        if not any(m.startswith(names["e"][0]) and "not in the tree" in m for m in missing):
            problems.append("DEAD CHECK: (e) a pinned render that is absent -> flagged never fires")
        if not any(a == names["b"][0] for a, _ in stale):
            problems.append("DEAD CHECK: (b) source edited after recording -> stale never fires")
        if not any(m.startswith(names["c"][0]) and "no provenance recorded" in m for m in missing):
            problems.append("DEAD CHECK: (c) artifact with no recorded provenance -> flagged "
                            "never fires")
        if drifted != [names["d"][0]]:
            problems.append(f"DEAD CHECK: (d) a local render that differs from its pin -> flagged "
                            f"never fires (got {drifted})")

        refs = {"mp4/00-intro.mp4"}
        rec = {f"video/{r}": {} for r in refs}
        page = {
            "ok.md": f"[a]({PAGES}mp4/00-intro.mp4) and type=\"video/mp4\" image/gif",
            "tree.md": "[a](video/mp4/00-intro.mp4)",
            "rel.html": "<video src=\"mp4/00-intro.mp4\">",
            "unknown.md": f"[a]({PAGES}mp4/99-nothing.mp4)",
        }
        for name, text in page.items():
            (root / name).write_text(text, encoding="utf-8", newline="\n")
        got = {n: check_refs(root, rec, (n,)) for n in page}
        if got["ok.md"]:
            problems.append(f"DEAD CHECK: (g) the Pages URL is reported: {got['ok.md']}")
        if not got["tree.md"]:
            problems.append("DEAD CHECK: (f) a path into the tree is not reported")
        if not got["rel.html"]:
            problems.append("DEAD CHECK: (f) a relative src to mp4/ is not reported")
        if not any("not a file listed" in p for p in got["unknown.md"]):
            problems.append("DEAD CHECK: (h) a name RENDERED.json does not list is not reported")
    return problems


def main(argv: list[str]) -> int:
    if argv and argv[0] == "--update":
        if len(argv) < 2:
            print("  FAIL  --update needs at least one artifact path")
            return 1
        return update(argv[1:])

    dead = self_test()
    if dead:
        print("  DEAD CHECK - a detector branch cannot fire, so a real stale clip could pass "
              "silently:")
        for d in dead:
            print(f"    {d}")
        return 1

    if argv:
        print(f"  FAIL  unknown argument {argv[0]}: only --update <artifact> ... exists")
        return 1

    known = pairs()
    recorded = load()
    stale, missing, drifted, ok = verify(known, recorded, ROOT)
    refs = check_refs(ROOT, recorded)

    for artifact, source in stale:
        print(f"  FAIL  {artifact}")
        print(f"        {source} changed after this clip was last rendered, so any figure")
        print("        burned into it may now contradict the source. Re-render, then:")
        print(f"        python scripts/check_media.py --update {artifact}")
    for m in missing:
        print(f"  FAIL  {m}")
    for d in drifted:
        print(f"  FAIL  {d}")
        print("        the file is not the one RENDERED.json pins. If it is a new "
              "render:")
        print(f"        python scripts/check_media.py --update {d}")
    for r in refs:
        print(f"  FAIL  {r}")

    n = len(stale) + len(missing) + len(drifted) + len(refs)
    if n:
        print(f"\n  {n} problem(s), {ok} current.")
        return 1

    print(f"  ok    {ok} clips pinned and rendered from the source that ships beside them; "
          f"{len(REF_FILES)} files reference them only by the Pages URL")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
