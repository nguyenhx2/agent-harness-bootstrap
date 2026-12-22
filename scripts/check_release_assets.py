#!/usr/bin/env python3
"""What a release publishes, what its signed manifest lists and what SHA256SUMS lists are one set.

`--assemble` is how release.yml lays the folder out, in the dry run as in the real one, so what is
rehearsed is what is published. SHA256SUMS is written there, over the downloads of the manifest.

The updater trusts manifest.json alone (ADR 0004), and a person who downloads by hand checks either
file. A download missing from them has no digest anyone vouches for; an entry with no file behind it
is a download that does not exist. Neither shows on the release page. So, over the folder that is
about to be published:

  1. every file is a download the manifest lists, or one of the few known side files (the manifest
     and its signature, SHA256SUMS, `<download>.sha256`, the eval and benchmark output, the clips of
     video/RENDERED.json). An unknown file fails: it is published by accident or listed by nobody;
  2. every download the manifest lists is there, with the size and SHA-256 it states;
  3. SHA256SUMS lists exactly the same downloads, with the same digests, and so does each
     `<download>.sha256`;
  4. the manifest is of the version being released, and lists at least one download of each kind;
  5. a copy of 2.0.0 can still update to this release: the manifest and every app archive pass the
     frozen rules of that client (client_2_0.py), whatever the current client accepts.

    python scripts/check_release_assets.py --dir release --version 2.0.0
    python scripts/check_release_assets.py --assemble collected --manifest-dir signed \
        --dir release --version 2.0.0        # lay the folder out first, SHA256SUMS included
    python scripts/check_release_assets.py --self-test
"""
from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
import shutil
import sys
import tempfile
from collections.abc import Callable

import client_2_0

ROOT = pathlib.Path(__file__).resolve().parent.parent
RENDERED = ROOT / "video" / "RENDERED.json"
MANIFEST, SIGNATURE, SUMS = "manifest.json", "manifest.json.minisig", "SHA256SUMS"
SIDE = {MANIFEST, SIGNATURE, SUMS, "eval-results.md", "benchmark-results.md"}
KINDS = {"app", "bundle", "installer", "portable", "skill"}
SUM_LINE = re.compile(r"^(?P<sha>[0-9a-f]{64}) [ *](?P<name>\S.*)$")


def sha256(path: pathlib.Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def clips() -> set[str]:
    """The asset names of the rendered clips, which video/RENDERED.json pins on its own."""
    return {f["asset"] for f in json.loads(RENDERED.read_text(encoding="utf-8"))["files"].values()}


def read_sums(path: pathlib.Path) -> tuple[dict[str, str], list[str]]:
    listed: dict[str, str] = {}
    problems = []
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        m = SUM_LINE.match(line)
        if not m:
            problems.append(f"{path.name}:{n}: not a `<sha256>  <name>` line")
        elif m["name"] in listed:
            problems.append(f"{path.name}:{n}: lists {m['name']} twice")
        else:
            listed[m["name"]] = m["sha"]
    return listed, problems


def write_sums(folder: pathlib.Path, names: list[str]) -> None:
    (folder / SUMS).write_text("".join(f"{sha256(folder / n)}  {n}\n" for n in sorted(names)),
                               encoding="utf-8", newline="\n")


def assemble(collected: pathlib.Path, manifest_dir: pathlib.Path, folder: pathlib.Path) -> list[str]:
    """Copy the workflow's artifacts (one folder per upload) into the folder to publish."""
    folder.mkdir(parents=True)
    problems = []
    sources = [p for d in ("skills", "media", "bin-*") for f in sorted(collected.glob(d))
               for p in sorted(f.iterdir()) if p.name != SUMS]
    for p in [*sources, manifest_dir / MANIFEST, manifest_dir / SIGNATURE]:
        if (folder / p.name).exists():
            problems.append(f"{p.name} comes from two uploads")
        shutil.copyfile(p, folder / p.name)
    listed = json.loads((folder / MANIFEST).read_text(encoding="utf-8"))["artifacts"]
    write_sums(folder, [a["asset"] for a in listed if (folder / a["asset"]).is_file()])
    return problems


def check(folder: pathlib.Path, version: str, clip_names: set[str]) -> list[str]:
    missing = [n for n in (MANIFEST, SIGNATURE, SUMS) if not (folder / n).is_file()]
    if missing:
        return [f"{n} is not among the files to publish" for n in missing]
    manifest = json.loads((folder / MANIFEST).read_text(encoding="utf-8"))
    problems = []
    if manifest["version"] != version:
        problems.append(f"the manifest is of {manifest['version']}, the release is {version}")
    listed = {a["asset"]: a for a in manifest["artifacts"]}
    if len(listed) != len(manifest["artifacts"]):
        problems.append("the manifest lists a download twice")
    for kind in sorted(KINDS - {a["kind"] for a in listed.values()}):
        problems.append(f"the manifest lists no {kind} download")

    present = {p.name for p in folder.iterdir()}
    side = SIDE | clip_names | {f"{n}.sha256" for n in listed}
    problems += [f"{n} would be published, but the manifest does not list it"
                 for n in sorted(present - side - set(listed))]
    problems += [f"the manifest lists {n}, which would not be published"
                 for n in sorted(set(listed) - present)]

    actual = {n: sha256(folder / n) for n in sorted(set(listed) & present)}
    for n, digest in actual.items():
        if (listed[n]["sha256"], listed[n]["size"]) != (digest, (folder / n).stat().st_size):
            problems.append(f"{n} is not the file the manifest describes")
    sums, bad = read_sums(folder / SUMS)
    problems += bad
    problems += [f"{SUMS} does not list {n}" for n in sorted(set(listed) - set(sums))]
    problems += [f"{SUMS} lists {n}, which the manifest does not"
                 for n in sorted(set(sums) - set(listed))]
    problems += [f"{SUMS} has another digest for {n}" for n, d in actual.items()
                 if n in sums and sums[n] != d]
    for n, d in actual.items():
        beside = folder / f"{n}.sha256"
        if beside.is_file() and read_sums(beside)[0] != {n: d}:
            problems.append(f"{beside.name} does not state the digest of {n}")
    return problems + client_2_0.check(folder)


# ------------------------------------------------------------------ self-test
def plant(folder: pathlib.Path) -> None:
    """A small complete release: one download per kind and every side file."""
    names = [(k, f"{k}.zip", "any") for k in sorted(KINDS - {"app"})]
    for _, n, _ in names:
        (folder / n).write_text(f"body of {n}", encoding="utf-8")
    # The first app archive is named app.zip, for the defects below; one per target.
    apps = [("app", f"app{i or ''}.zip", t) for i, t in enumerate(client_2_0.TARGETS)]
    for _, n, t in apps:
        client_2_0.plant_archive(folder / n, t)
    names = sorted(apps + names)
    write_sums(folder, [n for _, n, _ in names])
    arts = [{"asset": n, "kind": k, "sha256": sha256(folder / n), "target": t,
             "size": (folder / n).stat().st_size} for k, n, t in names]
    (folder / MANIFEST).write_text(json.dumps(
        {"artifacts": arts, "schema": 1, "version": "2.0.0", "withdrawn": []}), encoding="utf-8")
    (folder / "app.zip.sha256").write_text(f"{sha256(folder / 'app.zip')}  app.zip\n",
                                           encoding="utf-8")
    for n in (SIGNATURE, "eval-results.md", "benchmark-results.md", "clip.mp4"):
        (folder / n).write_text("x", encoding="utf-8")


def _edit_manifest(change: Callable[[dict], object]) -> Callable[[pathlib.Path], None]:
    def go(d: pathlib.Path) -> None:
        m = json.loads((d / MANIFEST).read_text(encoding="utf-8"))
        change(m)
        (d / MANIFEST).write_text(json.dumps(m), encoding="utf-8")
    return go


def _drop_sum(d: pathlib.Path) -> None:
    lines = (d / SUMS).read_text(encoding="utf-8").splitlines(keepends=True)
    (d / SUMS).write_text("".join(x for x in lines if "installer" not in x), encoding="utf-8")


def _strands_2_0(d: pathlib.Path) -> None:
    """A release that is consistent in itself, with a library 2.0.0 does not know."""
    n, t = "app2.zip", client_2_0.TARGETS[2]
    client_2_0.plant_archive(d / n, t, ("{top}/engine.dll", "file", 0o644))
    m = json.loads((d / MANIFEST).read_text(encoding="utf-8"))
    for a in m["artifacts"]:
        if a["asset"] == n:
            a.update(sha256=sha256(d / n), size=(d / n).stat().st_size)
    (d / MANIFEST).write_text(json.dumps(m), encoding="utf-8")
    write_sums(d, [a["asset"] for a in m["artifacts"]])


def _wrong_sum(d: pathlib.Path) -> None:
    text = (d / SUMS).read_text(encoding="utf-8")
    (d / SUMS).write_text(text.replace(sha256(d / "app.zip"), "0" * 64), encoding="utf-8")


# (what is broken, how, a phrase the report must hold)
DEFECTS: tuple[tuple[str, Callable[[pathlib.Path], object], str], ...] = (
    ("a download the manifest leaves out",
     _edit_manifest(lambda m: m["artifacts"].remove(
         next(a for a in m["artifacts"] if a["kind"] == "installer"))), "installer.zip would be published"),
    ("a manifest entry with no file", lambda d: (d / "portable.zip").unlink(),
     "lists portable.zip, which would not be published"),
    ("an unknown extra file", lambda d: (d / "setup.msi").write_text("x"),
     "setup.msi would be published"),
    ("a file changed after the manifest", lambda d: (d / "app.zip").write_text("other"),
     "app.zip is not the file"),
    ("a download missing from SHA256SUMS", _drop_sum, "SHA256SUMS does not list installer.zip"),
    ("a wrong digest in SHA256SUMS", _wrong_sum, "another digest for app.zip"),
    ("a stale .sha256 file", lambda d: (d / "app.zip.sha256").write_text("0" * 64 + "  app.zip\n"),
     "app.zip.sha256 does not state"),
    ("another version", _edit_manifest(lambda m: m.update(version="1.9.0")), "manifest is of 1.9.0"),
    ("an app archive a 2.0 copy refuses", _strands_2_0,
     "a 2.0 copy could not update to this release: app2.zip: app2/engine.dll"),
    ("a manifest a 2.0 copy refuses", _edit_manifest(lambda m: m.update(schema=2)),
     "a 2.0 copy could not update to this release: manifest.json"),
    ("no signature", lambda d: (d / SIGNATURE).unlink(), "minisig is not among"),
)


def self_test() -> list[str]:
    problems = client_2_0.self_test()
    for label, damage, phrase in (("nothing", lambda d: None, ""), *DEFECTS):
        with tempfile.TemporaryDirectory() as td:
            d = pathlib.Path(td)
            plant(d)
            damage(d)
            found = check(d, "2.0.0", {"clip.mp4"})
        if not phrase and found:
            problems.append(f"a complete release was refused: {found}")
        elif phrase and not any(phrase in f for f in found):
            problems.append(f"{label} was not reported (got {found or 'nothing'})")
    with tempfile.TemporaryDirectory() as td:
        d = pathlib.Path(td)
        (d / "plan").mkdir()
        plant(d / "plan")
        for up, names in (("skills", ("skill.zip", "bundle.zip", SUMS)), ("media", ("clip.mp4",)),
                          ("bin-a", ("app.zip", "app.zip.sha256", "app1.zip")),
                          ("bin-b", ("app2.zip", "app3.zip", "portable.zip", "installer.zip")),
                          ("signed", (MANIFEST, SIGNATURE))):
            (d / "up" / up).mkdir(parents=True)
            for n in names:
                shutil.copyfile(d / "plan" / n, d / "up" / up / n)
        found = assemble(d / "up", d / "up" / "signed", d / "out") + \
            check(d / "out", "2.0.0", {"clip.mp4"})
        if found:
            problems.append(f"an assembled release was refused: {found}")
        shutil.copyfile(d / "plan" / "app.zip", d / "up" / "bin-b" / "app.zip")
        if not assemble(d / "up", d / "up" / "signed", d / "out2"):
            problems.append("one file name from two uploads was not reported")
    if not clips():
        problems.append("video/RENDERED.json names no clip")
    return problems


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--dir", type=pathlib.Path)
    ap.add_argument("--version")
    ap.add_argument("--assemble", type=pathlib.Path, metavar="COLLECTED")
    ap.add_argument("--manifest-dir", type=pathlib.Path)
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    problems = self_test()
    if problems:
        print("FAIL: check_release_assets self-test - this gate cannot be trusted:")
        print("\n".join(f"  {p}" for p in problems))
        return 1
    print(f"  self-test: a complete release passes and {len(DEFECTS)} planted defects are reported")
    if a.self_test:
        return 0
    if a.dir is None or not a.version:
        ap.error("--dir and --version are required (or --self-test)")
    problems = []
    if a.assemble:
        if a.manifest_dir is None:
            ap.error("--assemble needs --manifest-dir")
        problems = assemble(a.assemble, a.manifest_dir, a.dir)
    problems += check(a.dir, a.version, clips())
    print("\n".join(f"  FAIL  {p}" for p in problems) if problems else
          f"  every download in {a.dir} is in the manifest and in {SUMS}, and nothing else is")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
