#!/usr/bin/env python3
"""Pack harness-view for one target, and prove that what was packed starts as documented.

One archive per target (ADR 0010 point 11), named in release_files.py, with one top folder named like
it. It is the portable copy: `harness-view.portable` in it keeps the app's data beside the programs
(hv-core's paths.rs). The self-update installs from the same archive and never writes that file, so
an update keeps the mode of the copy it updates.

`--pack` writes them from built executables: no timestamp, the executable bit set here rather than
taken from the file system, and no `._*` entry, which macOS tar adds and the updater refuses.

`--check` unpacks the archive the way the README says and, with every per-user folder pointed at an
empty one, requires: the documented files and no other, VERSION, the executable bit and a valid
ad-hoc signature where the system wants them, both executables starting, a scan of the fixture, a
window that stays open, and the log beside the programs with nothing in the per-user folders. Then it
deletes the marker, as the README says to, and requires the opposite.

    python scripts/package_app.py --bin target/release --target T --version V --out out --pack --check
    python scripts/package_app.py --self-test

On Linux without a display, run `--check` under `xvfb-run -a`.
"""
from __future__ import annotations

import argparse
import gzip
import io
import os
import pathlib
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile

import release_files
from check_installer import ARCHIVE_RS, PATHS_RS, ROOT, TOOL, portable_marker, updater_files

DATA = "harness-view-data"
MARKER = portable_marker(PATHS_RS.read_text(encoding="utf-8"))
EXES = ("harness-view", "harness-view-app")
USER_VARS = ("LOCALAPPDATA", "APPDATA", "HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME")


def suffix(target: str) -> str:
    return ".exe" if "windows" in target else ""


def expected(target: str) -> set[str]:
    """The files of an archive: the updater's own list and the marker."""
    files = {n if n[:-4] not in EXES else n[:-4] + suffix(target)
             for n in updater_files(ARCHIVE_RS.read_text(encoding="utf-8"))}
    return files | {MARKER}


def stage(folder: pathlib.Path, bins: pathlib.Path, target: str, version: str) -> None:
    folder.mkdir(parents=True)
    for exe in EXES:
        shutil.copyfile(bins / (exe + suffix(target)), folder / (exe + suffix(target)))
    for doc in ("README.md", "SCHEMA.md", "THIRD-PARTY.md"):
        shutil.copyfile(TOOL / doc, folder / doc)
    shutil.copyfile(ROOT / "LICENSE.md", folder / "LICENSE")
    (folder / "VERSION").write_text(f"{version}\n", encoding="utf-8", newline="\n")
    shutil.copyfile(TOOL / "packaging" / MARKER, folder / MARKER)


def pack(folder: pathlib.Path, out: pathlib.Path, target: str) -> pathlib.Path:
    """`folder` as an archive of the same name; the same files always give the same bytes."""
    files = sorted(folder.iterdir())
    mode = {p: 0o755 if p.name.removesuffix(suffix(target)) in EXES else 0o644 for p in files}
    if suffix(target):
        made = out / f"{folder.name}.zip"
        with zipfile.ZipFile(made, "w", zipfile.ZIP_DEFLATED) as z:
            for p in files:
                info = zipfile.ZipInfo(f"{folder.name}/{p.name}")
                info.compress_type = zipfile.ZIP_DEFLATED
                info.create_system = 3  # Unix wherever this runs, or the modes below mean nothing
                info.external_attr = (stat.S_IFREG | mode[p]) << 16
                z.writestr(info, p.read_bytes())
        return made
    made = out / f"{folder.name}.tar.gz"
    with made.open("wb") as raw, gzip.GzipFile("", "wb", fileobj=raw, mtime=0) as gz, \
            tarfile.open(fileobj=gz, mode="w", format=tarfile.USTAR_FORMAT) as t:
        for p in files:
            info = tarfile.TarInfo(f"{folder.name}/{p.name}")
            info.size, info.mode = p.stat().st_size, mode[p]
            with p.open("rb") as f:
                t.addfile(info, f)
    return made


def unpack(archive: pathlib.Path, into: pathlib.Path) -> None:
    if archive.name.endswith(".zip"):
        with zipfile.ZipFile(archive) as z:
            z.extractall(into)
    else:  # the README's own command
        subprocess.run(["tar", "xzf", str(archive.resolve())], cwd=into, check=True)


def contents(top: pathlib.Path, target: str, version: str) -> list[str]:
    """What is wrong with an unpacked archive before anything in it is started."""
    if not top.is_dir() or [p.name for p in top.parent.iterdir()] != [top.name]:
        return [f"the archive does not unpack into one folder {top.name}"]
    problems = []
    names, want = {p.name for p in top.iterdir()}, expected(target)
    if names != want:
        problems.append(f"missing {sorted(want - names)}, unexpected {sorted(names - want)}")
    stamp = top / "VERSION"
    if stamp.is_file() and stamp.read_text(encoding="utf-8").strip() != version:
        problems.append(f"VERSION says {stamp.read_text(encoding='utf-8').strip()!r}")
    if os.name != "nt":
        problems += [f"{exe} is not executable" for exe in EXES
                     if (top / exe).is_file() and not os.access(top / exe, os.X_OK)]
    return problems


def newer_glibc(top: pathlib.Path, limit: str) -> list[str]:
    """The programs that need a glibc newer than `limit`: they do not start on an older Linux.

    The machine that built them always has the glibc they need, so starting them there proves
    nothing. A 2.0.0 dry run built on a new image needed 2.43 and passed; Ubuntu 24.04 has 2.39.
    """
    key = lambda v: tuple(int(n) for n in v.split("."))
    found = []
    for exe in EXES:
        needs = {m.decode() for m in re.findall(rb"GLIBC_(\d+(?:\.\d+)+)", (top / exe).read_bytes())}
        if not needs:
            found.append(f"{exe}: names no glibc version, so the limit {limit} cannot be checked")
        elif key(most := max(needs, key=key)) > key(limit):
            found.append(f"{exe}: needs glibc {most}, the limit is {limit}: build it on an older image")
    return found


def start(top: pathlib.Path, target: str, version: str, portable: bool,
          scratch: pathlib.Path) -> list[str]:
    """Run both executables out of `top`; `scratch` holds the stand-in user folder."""
    problems = []
    user = scratch / "user"
    user.mkdir()
    env = {k: v for k, v in os.environ.items() if k not in ("HV_HOME", "CLAUDE_CONFIG_DIR")}
    env |= {v: str(user) for v in USER_VARS}
    env |= {"CLAUDE_CONFIG_DIR": str(scratch / "claude"), "HARNESS_VIEW_NO_UPDATE": "1",
            "HV_RENDERER": "software"}
    cli, app = (str(top / (e + suffix(target))) for e in EXES)

    def line(exe: str) -> str:
        r = subprocess.run([exe, "--version"], env=env, capture_output=True, text=True, timeout=60)
        return r.stdout.strip() if r.returncode == 0 else f"exit {r.returncode} {r.stderr.strip()}"

    if target.startswith("aarch64-apple"):  # the linker signs only for Apple silicon
        for exe in (cli, app):  # which kills an executable without at least this
            r = subprocess.run(["codesign", "--verify", exe], capture_output=True, text=True)
            if r.returncode:
                problems.append(f"{exe}: no valid ad-hoc signature: {r.stderr.strip()}")
    if (got := line(cli)) != f"harness-view {version}":
        problems.append(f"harness-view --version printed {got!r}")
    # On Windows a release build is a GUI program and has no output to capture.
    if (got := line(app)) != f"harness-view-app {version}" and not (os.name == "nt" and not got):
        problems.append(f"harness-view-app --version printed {got!r}")

    repo = scratch / "repo"
    shutil.copytree(TOOL / "tests" / "fixture", repo)
    graph = scratch / "graph.json"
    r = subprocess.run([cli, "scan", str(repo), "-o", str(graph)], env=env, capture_output=True,
                       text=True, timeout=120)
    if r.returncode or '"nodes"' not in (graph.read_text("utf-8") if graph.is_file() else ""):
        problems.append(f"scan wrote no graph: {r.stderr.strip()}")

    with (scratch / "app.log").open("w+", encoding="utf-8") as log:
        window = subprocess.Popen([app, str(repo)], env=env, stdout=log, stderr=log)
        time.sleep(10)
        ended = window.poll()
        window.kill()
        window.wait()
        log.seek(0)
        if ended is not None:
            problems.append(f"the window closed by itself (exit {ended}): {log.read().strip()}")
    beside = top / DATA / "harness-view.log"
    per_user = [p for p in user.rglob("harness-view.log")]
    if portable and not beside.is_file():
        problems.append(f"a portable copy has no {DATA}/harness-view.log beside it")
    if portable and [p for p in user.rglob("harness-view*")]:
        problems.append("a portable copy wrote to the per-user folder")
    if not portable and (not per_user or (top / DATA).exists()):
        problems.append("a copy that is not portable did not use the per-user folder alone")
    return problems


def check(archive: pathlib.Path, target: str, version: str, max_glibc: str = "") -> list[str]:
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
        scratch = pathlib.Path(td).resolve()
        (scratch / "unpacked").mkdir()
        unpack(archive, scratch / "unpacked")
        top = scratch / "unpacked" / release_files.stem(archive.name)
        if problems := contents(top, target, version):
            return problems
        if max_glibc and "linux" in target and (problems := newer_glibc(top, max_glibc)):
            return problems
        for portable in (True, False):
            if not portable:
                (top / MARKER).unlink()
                shutil.rmtree(top / DATA, ignore_errors=True)
            run = scratch / ("portable" if portable else "per-user")
            run.mkdir()
            problems += start(top, target, version, portable, run)
        return problems


def self_test() -> list[str]:
    """Pack stand-in executables for a target of each kind, then damage the unpacked copy."""
    problems = []
    if not MARKER or not (TOOL / "packaging" / MARKER).is_file():
        return [f"packaging/ has no marker file {MARKER!r}"]
    for target in ("x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"):
        with tempfile.TemporaryDirectory() as td:
            d = pathlib.Path(td)
            (d / "bin").mkdir()
            for exe in EXES:
                (d / "bin" / (exe + suffix(target))).write_text("x", encoding="utf-8")
            archive = release_files.APPS[target]
            name = release_files.stem(archive)
            stage(d / "s" / name, d / "bin", target, "2.0.0")
            made = pack(d / "s" / name, d, target)
            first = made.read_bytes()
            if made.name != archive:
                problems.append(f"packed {made.name}, the release carries {archive}")
            if pack(d / "s" / name, d, target).read_bytes() != first:
                problems.append(f"{made.name}: two packs of the same files differ")
            if made.name.endswith(".tar.gz"):
                with tarfile.open(fileobj=io.BytesIO(first)) as t:
                    modes = {m.name.rsplit("/", 1)[1]: m.mode for m in t}
                if any(modes[e] != 0o755 for e in EXES) or {modes["VERSION"], modes[MARKER]} != {0o644}:
                    problems.append(f"{made.name}: wrong modes {modes}")
            into = d / "u"
            into.mkdir()
            if suffix(target):
                with zipfile.ZipFile(made) as z:
                    z.extractall(into)
            else:
                with tarfile.open(made) as t:
                    t.extractall(into, filter="data")
            top = into / name
            if found := contents(top, target, "2.0.0"):
                problems.append(f"{made.name}: a good archive was refused: {found}")
            if not contents(top, target, "2.0.1"):
                problems.append(f"{made.name}: another VERSION was not reported")
            for gone in ("THIRD-PARTY.md", MARKER):
                (top / gone).unlink()
            (top / "._harness-view").write_text("x", encoding="utf-8")
            found = " ".join(contents(top, target, "2.0.0"))
            if any(n not in found for n in ("THIRD-PARTY.md", MARKER, "._harness-view")):
                problems.append(f"{made.name}: missing and extra files: {found!r}")
    with tempfile.TemporaryDirectory() as td:
        top = pathlib.Path(td)
        for needs, bad in ((b"GLIBC_2.9\0GLIBC_2.35\0", False), (b"GLIBC_2.4\0GLIBC_2.36\0", True), (b"x", True)):
            for exe in EXES:
                (top / exe).write_bytes(needs)
            if bool(newer_glibc(top, "2.35")) != bad:
                problems.append(f"glibc limit 2.35: {needs!r} was {'accepted' if bad else 'refused'}")
    return problems


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--pack", action="store_true")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--bin", type=pathlib.Path, help="folder with the built executables")
    ap.add_argument("--out", type=pathlib.Path)
    ap.add_argument("--stage", type=pathlib.Path, help="keep the files without the marker here "
                    "(what check_installer.py --compile takes)")
    ap.add_argument("--target")
    ap.add_argument("--version")
    ap.add_argument("--max-glibc", default="", help="with --check, refuse Linux programs that need a newer one")
    a = ap.parse_args()
    problems = self_test()
    if problems:
        print("FAIL: package_app self-test - its archives and checks cannot be trusted:")
        print("\n".join(f"  {p}" for p in problems))
        return 1
    print("  self-test: archives are repeatable, and planted defects are reported")
    if a.self_test:
        return 0
    if not (a.out and a.target and a.version and (a.bin or not a.pack)):
        ap.error("--out, --target and --version are required, and --bin with --pack")
    if a.target not in release_files.APPS:
        ap.error(f"--target: a release has no archive for {a.target}")
    archive = a.out / release_files.APPS[a.target]
    if a.pack:
        a.out.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory() as td:
            folder = pathlib.Path(td) / release_files.stem(archive.name)
            stage(folder, a.bin, a.target, a.version)
            made = pack(folder, a.out, a.target)
            print(f"  packed {made} ({made.stat().st_size} bytes)")
            if a.stage:
                (folder / MARKER).unlink()
                shutil.copytree(folder, a.stage, dirs_exist_ok=True)
    if a.check:
        found = check(archive, a.target, a.version, a.max_glibc)
        print("\n".join(f"  FAIL  {archive.name}: {p}" for p in found) if found else
              f"  {archive.name}: complete, starts, scans, opens a window, keeps its data beside it, "
              f"and in the user folder once {MARKER} is deleted")
        return 1 if found else 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
