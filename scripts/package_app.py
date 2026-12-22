#!/usr/bin/env python3
"""Pack harness-view for one target, and prove that what was packed starts as documented.

Two archives per target (ADR 0010), each with one top folder named like the archive:

    harness-view-<version>-<target>            the plain copy; the self-update installs this one
    harness-view-<version>-<target>-portable   the same files and `harness-view.portable`, which
                                               keeps the app's data beside it (hv-core's paths.rs)

`--pack` writes them from built executables: no timestamp, the executable bit set here rather than
taken from the file system, and no `._*` entry, which macOS tar adds and the updater refuses.

`--check` unpacks each archive the way the README says and, with every per-user folder pointed at an
empty one, requires: the documented files and no other, VERSION, the executable bit and a valid
ad-hoc signature where the system wants them, both executables starting, a scan of the fixture, a
window that stays open, and the log in the right place - beside a portable copy with nothing in the
per-user folders, in the per-user folder with nothing beside the program for the other one.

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
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile

from check_installer import ARCHIVE_RS, PATHS_RS, ROOT, TOOL, portable_marker, updater_files

DATA = "harness-view-data"
MARKER = portable_marker(PATHS_RS.read_text(encoding="utf-8"))
EXES = ("harness-view", "harness-view-app")
USER_VARS = ("LOCALAPPDATA", "APPDATA", "HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME")


def suffix(target: str) -> str:
    return ".exe" if "windows" in target else ""


def expected(target: str, portable: bool) -> set[str]:
    """The files of an archive, from the updater's own list."""
    files = {n if n[:-4] not in EXES else n[:-4] + suffix(target)
             for n in updater_files(ARCHIVE_RS.read_text(encoding="utf-8"))}
    return files | ({MARKER} if portable else set())


def stage(folder: pathlib.Path, bins: pathlib.Path, target: str, version: str,
          portable: bool) -> None:
    folder.mkdir(parents=True)
    for exe in EXES:
        shutil.copyfile(bins / (exe + suffix(target)), folder / (exe + suffix(target)))
    for doc in ("README.md", "SCHEMA.md", "THIRD-PARTY.md"):
        shutil.copyfile(TOOL / doc, folder / doc)
    shutil.copyfile(ROOT / "LICENSE.md", folder / "LICENSE")
    (folder / "VERSION").write_text(f"{version}\n", encoding="utf-8", newline="\n")
    if portable:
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


def contents(top: pathlib.Path, target: str, version: str, portable: bool) -> list[str]:
    """What is wrong with an unpacked archive before anything in it is started."""
    if not top.is_dir() or [p.name for p in top.parent.iterdir()] != [top.name]:
        return [f"the archive does not unpack into one folder {top.name}"]
    problems = []
    names, want = {p.name for p in top.iterdir()}, expected(target, portable)
    if names != want:
        problems.append(f"missing {sorted(want - names)}, unexpected {sorted(names - want)}")
    stamp = top / "VERSION"
    if stamp.is_file() and stamp.read_text(encoding="utf-8").strip() != version:
        problems.append(f"VERSION says {stamp.read_text(encoding='utf-8').strip()!r}")
    if os.name != "nt":
        problems += [f"{exe} is not executable" for exe in EXES
                     if (top / exe).is_file() and not os.access(top / exe, os.X_OK)]
    return problems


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


def check(archive: pathlib.Path, target: str, version: str) -> list[str]:
    name = archive.name.removesuffix(".zip").removesuffix(".tar.gz")
    portable = name.endswith("-portable")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
        scratch = pathlib.Path(td).resolve()
        (scratch / "unpacked").mkdir()
        unpack(archive, scratch / "unpacked")
        top = scratch / "unpacked" / name
        return contents(top, target, version, portable) or \
            start(top, target, version, portable, scratch)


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
            for portable in (False, True):
                name = f"harness-view-2.0.0-{target}" + ("-portable" if portable else "")
                stage(d / "s" / name, d / "bin", target, "2.0.0", portable)
                made = pack(d / "s" / name, d, target)
                first = made.read_bytes()
                if pack(d / "s" / name, d, target).read_bytes() != first:
                    problems.append(f"{made.name}: two packs of the same files differ")
                if made.name.endswith(".tar.gz"):
                    with tarfile.open(fileobj=io.BytesIO(first)) as t:
                        modes = {m.name.rsplit("/", 1)[1]: m.mode for m in t}
                    if any(modes[e] != 0o755 for e in EXES) or modes["VERSION"] != 0o644:
                        problems.append(f"{made.name}: wrong modes {modes}")
                into = d / f"u{portable}"
                into.mkdir()
                if suffix(target):
                    with zipfile.ZipFile(made) as z:
                        z.extractall(into)
                else:
                    with tarfile.open(made) as t:
                        t.extractall(into, filter="data")
                top = into / name
                if found := contents(top, target, "2.0.0", portable):
                    problems.append(f"{made.name}: a good archive was refused: {found}")
                if not contents(top, target, "2.0.0", not portable):
                    problems.append(f"{made.name}: a marker on the wrong side was not reported")
                if not contents(top, target, "2.0.1", portable):
                    problems.append(f"{made.name}: another VERSION was not reported")
                (top / "THIRD-PARTY.md").unlink()
                (top / "._harness-view").write_text("x", encoding="utf-8")
                found = " ".join(contents(top, target, "2.0.0", portable))
                if "THIRD-PARTY.md" not in found or "._harness-view" not in found:
                    problems.append(f"{made.name}: a missing and an extra file: {found!r}")
    return problems


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--pack", action="store_true")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--bin", type=pathlib.Path, help="folder with the built executables")
    ap.add_argument("--out", type=pathlib.Path)
    ap.add_argument("--stage", type=pathlib.Path, help="keep the plain copy's files here "
                    "(what check_installer.py --compile takes)")
    ap.add_argument("--target")
    ap.add_argument("--version")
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
    names = [f"harness-view-{a.version}-{a.target}{p}" for p in ("", "-portable")]
    ext = ".zip" if suffix(a.target) else ".tar.gz"
    if a.pack:
        a.out.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory() as td:
            for name in names:
                folder = pathlib.Path(td) / name
                stage(folder, a.bin, a.target, a.version, name.endswith("-portable"))
                made = pack(folder, a.out, a.target)
                print(f"  packed {made} ({made.stat().st_size} bytes)")
            if a.stage:
                shutil.copytree(pathlib.Path(td) / names[0], a.stage, dirs_exist_ok=True)
    failed = 0
    if a.check:
        for name in names:
            found = check(a.out / (name + ext), a.target, a.version)
            failed += bool(found)
            print("\n".join(f"  FAIL  {name}{ext}: {p}" for p in found) if found else
                  f"  {name}{ext}: complete, starts, scans, opens a window, keeps its data "
                  f"{'beside it' if name.endswith('-portable') else 'in the user folder'}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
