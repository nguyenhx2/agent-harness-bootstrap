#!/usr/bin/env python3
"""What the update client of harness-view 2.0.0 accepts, frozen, so no later release strands it.

A copy of 2.0.0 can only be updated by a release its own code accepts, and that code cannot be
changed once it is on people's machines. `hv-release verify` runs the rules of the version being
released, which may have grown; this file keeps the rules of 2.0.0 (hv-core's update/manifest.rs and
update/archive.rs as published), and scripts/check_release_assets.py runs them on the files about to
be published (ADR 0004, "Forward compatibility").

Do not loosen this file, or tools/harness-view/tests/update-client-2.0.json, to make a release pass:
that hides the problem from the check and not from the clients. Dropping 2.0 clients is a decision
for the release notes; then this file goes away with it.

    python scripts/client_2_0.py --self-test
"""
from __future__ import annotations

import io
import json
import pathlib
import re
import sys
import tarfile
import tempfile
import warnings
import zipfile

TABLE = (pathlib.Path(__file__).resolve().parent.parent / "tools" / "harness-view" / "tests"
         / "update-client-2.0.json")
TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc",
           "x86_64-unknown-linux-gnu")
DOCS = ("README.md", "SCHEMA.md", "LICENSE", "THIRD-PARTY.md", "VERSION")
MARKER = "harness-view.portable"  # skipped, never written: an update keeps the copy's mode
MAX_ENTRY, MAX_TOTAL, MAX_MANIFEST = 256 * 1024 * 1024, 512 * 1024 * 1024, 256 * 1024
PLAIN = re.compile(r"[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}")
SEMVER = re.compile(r"(0|[1-9][0-9]{0,8})(\.(0|[1-9][0-9]{0,8})){2}")
PROGRAM = re.compile(r".*(\.(exe|dll|so|dylib|sys|bat|cmd|ps1|sh)|\.so\..*)", re.I)


def exes(target: str) -> tuple[str, str]:
    x = ".exe" if "windows" in target else ""
    return f"harness-view{x}", f"harness-view-app{x}"


def _entries(path: pathlib.Path) -> list[tuple[str, str, int, int]]:
    """(raw name, "file" | "dir" | "other", mode, unpacked size) of every entry."""
    out = []
    if path.name.endswith(".zip"):
        with zipfile.ZipFile(path) as z:
            for i in z.infolist():
                mode = i.external_attr >> 16 if i.create_system else 0  # 0: DOS, no modes
                # orig_filename: `filename` already had its separators rewritten.
                name = i.orig_filename
                link = mode & 0o170000 == 0o120000
                if i.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED) \
                        or i.flag_bits & 1:
                    raise zipfile.BadZipFile(f"{name}: a compression or encryption it cannot open")
                out.append((name, "other" if link else "dir" if name.endswith("/") else "file",
                            mode, i.file_size))
        return out
    with tarfile.open(path, "r:gz") as t:
        for m in t:
            kind = "file" if m.type in (tarfile.REGTYPE, tarfile.AREGTYPE) else \
                "dir" if m.isdir() else "other"
            out.append((m.name, kind, m.mode, m.size))
        if t.pax_headers:  # an entry of its own to the client, and not a plain file
            out.append(("pax_global_header", "other", 0, 0))
    return out


def check_archive(path: pathlib.Path, target: str) -> list[str]:
    """Why a 2.0.0 client on `target` would refuse the app archive `path`; empty when it installs."""
    name = path.name
    if not name.endswith((".zip", ".tar.gz")):
        return [f"{name}: neither .zip nor .tar.gz"]
    top = name.removesuffix(".zip").removesuffix(".tar.gz")
    known = {*exes(target), *DOCS}
    fixed = {k.lower() for k in known} | {MARKER}
    try:
        entries = _entries(path)
    except (OSError, tarfile.TarError, zipfile.BadZipFile, EOFError) as e:
        return [f"{name}: cannot be read ({e})"]
    problems, seen, total = [], set(), 0
    for raw, kind, mode, size in entries:
        if raw in (top, f"{top}/"):
            if kind != "dir":
                problems.append(f"{raw} is not a folder")
            continue
        file = raw.removeprefix(f"{top}/")
        total += size
        if kind != "file":
            problems.append(f"{raw} is a folder, a link or a device")
        elif file not in known and file != MARKER and (
                file.lower() in fixed or not PLAIN.fullmatch(file)):
            problems.append(f"{raw} is not a name it accepts")
        elif file not in known and (PROGRAM.fullmatch(file) or mode & 0o111):
            problems.append(f"{raw} is a program or library it does not know")
        if file.lower() in seen:
            problems.append(f"{raw} is there twice")
        seen.add(file.lower())
        if size > MAX_ENTRY:
            problems.append(f"{raw} is larger than it accepts")
    if total > MAX_TOTAL:
        problems.append("the archive unpacks to more than it accepts")
    names = {raw.removeprefix(f"{top}/") for raw, *_ in entries}
    problems += [f"{e} is missing" for e in exes(target) if e not in names]
    return [f"{name}: {p}" for p in problems]


def check_manifest(raw: bytes) -> list[str]:
    """Why a 2.0.0 client would refuse a whole manifest, or find nothing in it for its system."""
    if len(raw) > MAX_MANIFEST:
        return ["manifest.json: larger than it reads"]
    m = json.loads(raw)
    problems = []
    if type(m.get("schema")) is not int or m["schema"] != 1:  # the client reads a u32
        problems.append(f"schema {m.get('schema')} is not 1")
    withdrawn = m.get("withdrawn")
    if not isinstance(withdrawn, list):
        problems.append("withdrawn is not a list")
    for v in [m.get("version"), *(withdrawn if isinstance(withdrawn, list) else [])]:
        if not isinstance(v, str) or not SEMVER.fullmatch(v):
            problems.append(f"{v!r} is not X.Y.Z")
    apps = []
    for a in m.get("artifacts", []):
        text = {k: a.get(k) if isinstance(a.get(k), str) else "" for k in
                ("asset", "kind", "sha256", "target")}
        size = a.get("size")
        if not (PLAIN.fullmatch(text["asset"]) and text["kind"]
                and re.fullmatch(r"[0-9a-f]{64}", text["sha256"])
                and re.fullmatch(r"[A-Za-z0-9_-]+", text["target"])
                and type(size) is int and 0 <= size < 2 ** 64):
            problems.append(f"the entry of {a.get('asset')!r} is malformed")
        if text["kind"] == "app":
            apps.append(text["target"])
    problems += [f"{t} has {apps.count(t)} app archives, not one" for t in TARGETS
                 if apps.count(t) != 1]
    return [f"manifest.json: {p}" for p in problems]


def check(folder: pathlib.Path) -> list[str]:
    """Every rule, over the folder about to be published."""
    raw = (folder / "manifest.json").read_bytes()
    problems = check_manifest(raw)
    for a in json.loads(raw).get("artifacts", []):
        if a.get("kind") == "app" and (folder / str(a.get("asset"))).is_file():
            problems += check_archive(folder / a["asset"], str(a.get("target")))
    return [f"a 2.0 copy could not update to this release: {p}" for p in problems]


# ------------------------------------------------------------------ self-test
TAR_TYPES = {"file": tarfile.REGTYPE, "symlink": tarfile.SYMTYPE, "hardlink": tarfile.LNKTYPE,
             "fifo": tarfile.FIFOTYPE, "dir": tarfile.DIRTYPE}


def write_archive(path: pathlib.Path, entries: list[tuple[str, str, int]]) -> None:
    """An archive of (name, type, mode); the names go in as they are, hostile ones too."""
    if path.name.endswith(".zip"):
        with warnings.catch_warnings(), zipfile.ZipFile(path, "w") as z:
            warnings.simplefilter("ignore")  # a name twice is one of the cases
            for name, kind, mode in entries:
                info = zipfile.ZipInfo("x")
                info.filename = info.orig_filename = name
                info.create_system = 3
                info.external_attr = ({"symlink": 0o120000, "dir": 0o040000}.get(kind, 0o100000)
                                      | mode) << 16
                z.writestr(info, b"" if kind == "dir" else b"x")
        return
    with tarfile.open(path, "w:gz", format=tarfile.USTAR_FORMAT) as t:
        for name, kind, mode in entries:
            info = tarfile.TarInfo(name)
            info.type, info.mode = TAR_TYPES[kind], mode
            info.linkname = "harness-view" if kind in ("symlink", "hardlink") else ""
            info.size = 1 if kind == "file" else 0
            t.addfile(info, io.BytesIO(b"x"))


def plant_archive(path: pathlib.Path, target: str, *extra: tuple[str, str, int],
                  without: str = "") -> None:
    top = path.name.removesuffix(".zip").removesuffix(".tar.gz")
    x = exes(target)[0].removeprefix("harness-view")
    base = [(f"{top}/{n}{x}", "file", 0o755) for n in ("harness-view", "harness-view-app")
            if n != without]
    write_archive(path, [*base, (f"{top}/README.md", "file", 0o644),
                         *((n.replace("{top}", top).replace("{exe}", x), k, m)
                           for n, k, m in extra)])


def good_manifest() -> dict:
    arts = [{"asset": f"a-{t}.zip", "kind": "app", "sha256": "a" * 64, "size": 1, "target": t}
            for t in TARGETS]
    return {"artifacts": arts, "schema": 1, "version": "2.1.0", "withdrawn": ["2.0.1"]}


def self_test() -> list[str]:
    problems = []
    cases = json.loads(TABLE.read_text(encoding="utf-8"))["cases"]
    if len(cases) < 45 or not any(c["accept"] for c in cases) or all(c["accept"] for c in cases):
        problems.append(f"{TABLE.name} lost rows ({len(cases)})")
    with tempfile.TemporaryDirectory() as td:
        for target, ext in (("x86_64-pc-windows-msvc", "zip"),
                            ("x86_64-unknown-linux-gnu", "tar.gz")):
            path = pathlib.Path(td) / f"harness-view-9.9.9-{target}.{ext}"
            for c in cases:
                kind = c.get("type", "file")
                if ext == "zip" and kind in ("hardlink", "fifo"):
                    continue
                extra = [(c["entry"], kind, int(c.get("mode", "644"), 8))] if "entry" in c else []
                plant_archive(path, target, *extra, without=c.get("without", ""))
                found = check_archive(path, target)
                if bool(found) == c["accept"]:
                    problems.append(f"{c['what']} ({ext}): {found or 'accepted'}")

        lzma = pathlib.Path(td) / "lzma.zip"
        with zipfile.ZipFile(lzma, "w", zipfile.ZIP_LZMA) as z:
            for n in exes(TARGETS[0]):
                z.writestr(n, b"x")
        if not check_archive(lzma, TARGETS[0]):
            problems.append("a zip compressed with LZMA was accepted")

    def bad(what: str, change) -> None:
        m = good_manifest()
        change(m)
        if not check_manifest(json.dumps(m).encode()):
            problems.append(f"a manifest with {what} was accepted")

    new_kind = good_manifest()
    new_kind["artifacts"].append({**new_kind["artifacts"][0], "kind": "msix", "note": "new field"})
    if found := check_manifest(json.dumps(new_kind).encode()):
        problems.append(f"a manifest with a new kind and a new field was refused: {found}")
    bad("another schema", lambda m: m.update(schema=2))
    bad("a schema that is no whole number", lambda m: m.update(schema=1.0))
    bad("a pre-release version", lambda m: m.update(version="2.1.0-rc1"))
    bad("no withdrawn list", lambda m: m.pop("withdrawn"))
    bad("a target missing", lambda m: m["artifacts"].pop())
    bad("two archives for a target", lambda m: m["artifacts"].append(m["artifacts"][0]))
    bad("a path as asset", lambda m: m["artifacts"][0].update(asset="../a.zip"))
    bad("a size as text", lambda m: m["artifacts"][0].update(size="1"))
    bad("an entry of a new kind without a digest",
        lambda m: m["artifacts"].append({"asset": "n.msix", "kind": "msix", "sha256": "",
                                         "size": 1, "target": "any"}))
    return problems


def main() -> int:
    problems = self_test()
    if problems:
        print("FAIL: client_2_0 self-test - the frozen client rules cannot be trusted:")
        print("\n".join(f"  {p}" for p in problems))
        return 1
    print("  self-test: the frozen rules of the 2.0.0 client match their table")
    return 0


if __name__ == "__main__":
    sys.exit(main())
