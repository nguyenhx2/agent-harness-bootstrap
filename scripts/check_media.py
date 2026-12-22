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

THE RENDERS ARE NOT IN THE TREE. About 30 MB of mp4 and gif used to be committed, and every clone
carried them. They are now published, not versioned: as assets of ONE GitHub release (flat names),
which `video/RENDERED.json` names in `release`, and on GitHub Pages at the paths the tree used to serve
(`https://nguyenhx2.github.io/agent-harness-bootstrap/video/mp4/00-intro.mp4`). Pages is the one
URL scheme every reference uses, so a link that worked before still works. `video/RENDERED.json`
pins each file's sha256 and size next to the scene hash, which is what makes that safe: a Pages
deploy downloads the assets and refuses any whose bytes differ from the pin, and so does the release
workflow, as a check. A software release does not carry them: nobody opens its page for a clip.

So this gate has two jobs on the files themselves. When a local render is present (after
`render.sh`) its bytes must match the pin. When it is not (a clone, CI) the pin is all there is,
and the gate instead checks that every reference in the README, the site, the deck and the video
page uses the published URL - never a path in the tree - and names a file listed in
RENDERED.json.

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
all three branches this script can report still fire: a matching hash reads current, a source
edited after the recording reads stale, and an artifact with no recorded provenance is flagged.
It runs at the start of every verification invocation, before any real artifact is checked.

Usage:
    python scripts/check_media.py            # verify (CI)
    python scripts/check_media.py --update --release <tag> <artifact> [<artifact> ...]
                                             # after a render; <tag> is the release that holds it
    python scripts/check_media.py --stage <dir>      # local renders -> <dir>, flat release names
    python scripts/check_media.py --fetch <dir>      # published assets -> <dir>, pins verified
    python scripts/check_media.py --fetch-tree       # the same, into video/ where Pages serves it

Exit 0 = every artifact matches its source and its pin and every reference is published, 1 = not.
"""
from __future__ import annotations

import hashlib
import json
import pathlib
import re
import shutil
import sys
import urllib.error
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "video/RENDERED.json"

# The ONE scheme every reference uses. Pages serves the renders at the paths the tree used to.
PAGES = "https://nguyenhx2.github.io/agent-harness-bootstrap/video/"
# Where the same bytes live as release assets: the source Pages is deployed from. A fixed tag, never
# `latest`: the newest release is the software's.
RELEASES = "https://github.com/nguyenhx2/agent-harness-bootstrap/releases/download/{tag}/"
TAG = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")

# Every file that names a render. A path into the tree here is a defect: the tree no longer has it.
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


def asset_name(artifact: str) -> str:
    """The flat release-asset name: `video/mp4/ja/00-intro.mp4` -> `intro-ja.mp4`."""
    rel = artifact.removeprefix("video/")
    lang = "ja" if "/ja/" in rel else "en"
    stem = pathlib.PurePosixPath(rel).stem
    ext = pathlib.PurePosixPath(rel).suffix
    kind = "-poster" if stem.endswith("-poster") else ""
    return f"{stem.removeprefix('00-').removesuffix('-poster')}-{lang}{kind}{ext}"


def digest(rel: str, root: pathlib.Path = ROOT) -> str:
    return hashlib.sha256((root / rel).read_bytes()).hexdigest()


def load() -> dict[str, dict]:
    if not MANIFEST.is_file():
        return {}
    return json.loads(MANIFEST.read_text(encoding="utf-8")).get("files", {})


def release_tag(manifest: pathlib.Path = MANIFEST) -> str:
    """The release that holds the pinned files; "" when RENDERED.json names none it could fetch."""
    tag = json.loads(manifest.read_text(encoding="utf-8")).get("release") if manifest.is_file() else ""
    return tag if isinstance(tag, str) and TAG.fullmatch(tag) and tag != "latest" else ""


def save(data: dict[str, dict], tag: str) -> None:
    body = {
        "comment": "Each shipped render: the sha256 of the scene source it was rendered from, and "
                   "the sha256 and size of the file itself. The files are not in the tree; they "
                   "are assets of the release named in `release` and are served by GitHub Pages. Written by "
                   "scripts/check_media.py --update, verified by the same script.",
        "version": 2,
        "release": tag,
        "files": dict(sorted(data.items())),
    }
    MANIFEST.write_text(json.dumps(body, indent=2) + "\n", encoding="utf-8", newline="\n")


def update(targets: list[str], tag: str) -> int:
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
        data[rel] = {"asset": asset_name(rel), "rendered_from": digest(known[rel]),
                     "sha256": hashlib.sha256(raw).hexdigest(), "size": len(raw)}
        print(f"  recorded  {rel}  <-  {known[rel]}  ({len(raw)} bytes)")
    save(data, tag)
    return 0


def verify(known: dict[str, str], recorded: dict[str, dict],
           root: pathlib.Path) -> tuple[list[tuple[str, str]], list[str], list[str], int]:
    """The branches that judge the artifacts: current, stale, missing provenance, drifted pin.

    -> (stale, missing, drifted, current). A render that is absent locally is NOT missing: it is
    published, and the pin in `recorded` is what stands for it. A render that is present must be
    the one pinned.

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
        if not all(k in entry for k in ("rendered_from", "sha256", "size", "asset")):
            missing.append(f"{artifact} (provenance incomplete: needs rendered_from, sha256, "
                           "size, asset - run --update)")
            continue
        if entry["rendered_from"] != digest(source, root):
            stale.append((artifact, source))
            continue
        local = root / artifact
        if local.is_file():
            raw = local.read_bytes()
            if hashlib.sha256(raw).hexdigest() != entry["sha256"] or len(raw) != entry["size"]:
                drifted.append(artifact)
                continue
        ok += 1
    return stale, missing, drifted, ok


def check_refs(root: pathlib.Path, recorded: dict[str, dict],
               ref_files: tuple[str, ...] = REF_FILES) -> list[str]:
    """Every reference to a render must be the published URL and must name a pinned file."""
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
                                f"points into the tree, which no longer holds the renders - use "
                                f"{PAGES}...")
        for m in FILE_REF.finditer(text):
            if f"video/{m.group(1)}" not in recorded:
                line = text.count("\n", 0, m.start()) + 1
                problems.append(f"{rel}:{line}: `{m.group(1)}` is not a file listed in "
                                "video/RENDERED.json")
    return problems


def _download(url: str) -> bytes | None:
    """-> the bytes, None on 404; anything else is an error worth stopping for."""
    try:
        with urllib.request.urlopen(url, timeout=120) as r:      # noqa: S310 (fixed https URL)
            return r.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return None
        raise


def fetch(dest: pathlib.Path, recorded: dict[str, dict], tree: bool, tag: str) -> int:
    """Download every pinned asset, verify it against the pin, write it under `dest`.

    `tree` writes each at its artifact path (`dest/video/mp4/00-intro.mp4`, where Pages serves it);
    otherwise flat by asset name, which is how a release carries them.
    """
    if not recorded or not tag:
        print("  FAIL  video/RENDERED.json pins no render, or no release that holds them")
        return 1
    failed = 0
    for artifact, entry in sorted(recorded.items()):
        data = _download(RELEASES.format(tag=tag) + entry["asset"])
        if data is None:
            print(f"  FAIL  {entry['asset']} is not on the release {tag}")
            failed += 1
            continue
        if hashlib.sha256(data).hexdigest() != entry["sha256"] or len(data) != entry["size"]:
            print(f"  FAIL  {entry['asset']} differs from the pin in video/RENDERED.json "
                  f"(got {len(data)} bytes) - upload the pinned render, or --update the pin")
            failed += 1
            continue
        out = dest / (artifact if tree else entry["asset"])
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(data)
        print(f"  ok    {entry['asset']}  ->  {out}")
    return 1 if failed else 0


def stage(dest: pathlib.Path, recorded: dict[str, dict]) -> int:
    """Copy the local renders to `dest` under their flat asset names, pins verified."""
    dest.mkdir(parents=True, exist_ok=True)
    for artifact, entry in sorted(recorded.items()):
        src = ROOT / artifact
        if not src.is_file():
            print(f"  FAIL  {artifact} is not on disk: render first, or stage from a checkout "
                  "that still has the files")
            return 1
        raw = src.read_bytes()
        if hashlib.sha256(raw).hexdigest() != entry["sha256"] or len(raw) != entry["size"]:
            print(f"  FAIL  {artifact} differs from its pin - refusing to stage a different file")
            return 1
        shutil.copyfile(src, dest / entry["asset"])
        print(f"  staged  {entry['asset']}")
    return 0


def self_test() -> list[str]:
    """Prove every branch the gate can report still fires, on fixtures, never the real tree.

    Provenance (a) a matching hash reads current, (b) a source edited after the recording reads
    stale, (c) an artifact with nothing recorded is flagged; the pin (d) a local render whose bytes
    differ from the pin is flagged, and (e) an absent render with a pin is NOT; the references
    (f) a path into the tree is flagged, (g) the published URL passes, (h) a name RENDERED.json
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
            return {"asset": f"{k}.mp4", "rendered_from": digest(src, root),
                    "sha256": hashlib.sha256(raw).hexdigest(), "size": len(raw)}

        recorded = {names[k][0]: entry(k, *names[k]) for k in "abde"}   # c is never recorded
        # b: the source moves AFTER its hash was captured.
        (root / names["b"][1]).write_text("scene b, edited", encoding="utf-8", newline="\n")
        # d: the local render is replaced by different bytes.
        (root / names["d"][0]).write_bytes(b"a different render")
        # e: the render is not on disk at all (a clone): published, so not a problem.
        (root / names["e"][0]).unlink()

        known = {art: src for art, src in names.values()}
        stale, missing, drifted, ok = verify(known, recorded, root)
        if ok != 2:
            problems.append(f"DEAD CHECK: (a) matching hash, and (e) an absent published render, "
                            f"must both read current (got {ok}, expected 2)")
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
            problems.append(f"DEAD CHECK: (g) the published URL is reported: {got['ok.md']}")
        if not got["tree.md"]:
            problems.append("DEAD CHECK: (f) a path into the tree is not reported")
        if not got["rel.html"]:
            problems.append("DEAD CHECK: (f) a relative src to mp4/ is not reported")
        if not any("not a file listed" in p for p in got["unknown.md"]):
            problems.append("DEAD CHECK: (h) a name RENDERED.json does not list is not reported")
    with tempfile.TemporaryDirectory() as td:
        f = pathlib.Path(td) / "RENDERED.json"
        for body, want in (({"release": "media-1"}, "media-1"), ({"release": "latest"}, ""), ({}, "")):
            f.write_text(json.dumps(body), encoding="utf-8")
            if release_tag(f) != want:
                problems.append(f"DEAD CHECK: (i) the release named by {body} is read as {release_tag(f)!r}")
    if asset_name("video/mp4/ja/00-intro.mp4") != "intro-ja.mp4" \
            or asset_name("video/gif/00-intro-poster.png") != "intro-en-poster.png":
        problems.append("the flat asset name is not what the release and Pages workflows expect")
    return problems


def main(argv: list[str]) -> int:
    if argv and argv[0] == "--update":
        if len(argv) < 4 or argv[1] != "--release" or not TAG.fullmatch(argv[2]) or argv[2] == "latest":
            print("  FAIL  --update needs --release <the tag that holds the files> and at least one "
                  "artifact path")
            return 1
        return update(argv[3:], argv[2])

    dead = self_test()
    if dead:
        print("  DEAD CHECK - a detector branch cannot fire, so a real stale clip could pass "
              "silently:")
        for d in dead:
            print(f"    {d}")
        return 1

    if argv and argv[0] == "--stage":
        return stage(pathlib.Path(argv[1]), load()) if len(argv) == 2 else 1
    if argv and argv[0] == "--fetch":
        return fetch(pathlib.Path(argv[1]), load(), False, release_tag()) if len(argv) == 2 else 1
    if argv and argv[0] == "--fetch-tree":
        return fetch(ROOT, load(), True, release_tag())

    known = pairs()
    recorded = load()
    stale, missing, drifted, ok = verify(known, recorded, ROOT)
    refs = check_refs(ROOT, recorded)

    for artifact, source in stale:
        print(f"  FAIL  {artifact}")
        print(f"        {source} changed after this clip was last rendered, so any figure")
        print("        burned into it may now contradict the source. Re-render, then:")
        print(f"        python scripts/check_media.py --update --release <tag> {artifact}")
    for m in missing:
        print(f"  FAIL  {m}")
    for d in drifted:
        print(f"  FAIL  {d}")
        print("        the local render is not the file RENDERED.json pins. If it is a new "
              "render:")
        print(f"        python scripts/check_media.py --update --release <tag> {d}")
    for r in refs:
        print(f"  FAIL  {r}")

    if not release_tag():
        refs.append("video/RENDERED.json: `release` names no fixed tag to fetch the renders from")
        print(f"  FAIL  {refs[-1]}")
    n = len(stale) + len(missing) + len(drifted) + len(refs)
    if n:
        print(f"\n  {n} problem(s), {ok} current.")
        return 1

    print(f"  ok    {ok} clips pinned and rendered from the source that ships beside them; "
          f"{len(REF_FILES)} files reference them only by the published URL")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
