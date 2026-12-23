#!/usr/bin/env python3
"""Retake the harness-view UI screenshots from the CURRENT build of the app.

A screenshot is pixels, and every text gate in this repository is blind to it: one read v1.12.0 for
two releases while the release page said v1.14.0. This is the retake half of the fix. The gate half
is scripts/validate_release.py (the captured version must be the release) and
scripts/check_numbers.py (a caption's figures must be the captured ones).

    python scripts/capture/capture_screens.py <repository> --build

It opens a copy of <repository> in the real app (a DEBUG build: the HV_DEV_* variables of
crates/hv-app/src/dev.rs do not exist in a release build) and writes, at 1440x900 and scale 2,
harness-view-{flow,arrange,key,assess,tools,plan,settings}.png with a Japanese (-ja) and a dark (-dark) version of
each, plus CAPTURED.json, to docs/assets. The repository itself is only read. The app gets its own
data folder, a Claude folder of its own and a neutral data-folder text, so no picture shows a path
or a setting of this machine. The task titles of the plan are the owner's work and may name
customers, so the copy's board shows the TITLES below instead; every id, owner, phase, priority and
status is the repository's.

--build compiles the two programs first, into CARGO_TARGET_DIR when it is set. Without it, a build
whose version is not the one in Cargo.toml is refused. No timestamps are written.

Exit 0 = every picture written, 1 = something failed (the old pictures are left alone).
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
TOOL = ROOT / "tools" / "harness-view"
WIDTH, HEIGHT, SCALE = 1440, 900, 2
# Picture name -> the app's page (`PageId` in hv-core), which it reads from its config, and what is
# open over it (`HV_DEV_OPEN`): the arrangement menu of the graph's toolbar, or its Key.
PAGES = {"flow": ("harness", ""), "arrange": ("harness", "menu"), "key": ("harness", "key"),
         "assess": ("assess", ""), "tools": ("tools", ""), "plan": ("plan", ""), "settings": ("settings", "")}
VARIANTS = (("en", "light", ""), ("ja", "light", "-ja"), ("en", "dark", "-dark"))
DATA_DIR = r"C:\Users\you\AppData\Local\harness-view"
TITLES = (
    "write the specification from the interview notes", "record the technology decisions",
    "scaffold the workspace and the pipeline", "state where data may leave the system",
    "keep provider keys out of the repository", "register the sign-in application",
    "settle the wordmark and the palette", "API client with paging and retries",
    "job queue with progress and cancel", "read and write documents without losing formatting",
    "extract the text of a document and put it back", "list the comments of a document",
    "limit the memory of a large import", "stream long files instead of loading them",
    "save each user's preferences", "one interface for every model provider",
    "shared components for the design system", "tell the user what is sent to a provider",
    "options for the translation screen", "history and usage for each user",
    "test nested shapes in a presentation", "show notices from a running job",
)
SKIP = shutil.ignore_patterns(".git", "node_modules", "target", "dist")


def fail(why: str) -> SystemExit:
    return SystemExit(f"  FAIL  {why}")


def program(name: str) -> pathlib.Path:
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR") or TOOL / "target")
    return target / "debug" / (name + (".exe" if os.name == "nt" else ""))


def output(*cmd: object, ok: tuple[int, ...] = (0,)) -> str:
    r = subprocess.run([str(c) for c in cmd], capture_output=True, text=True, encoding="utf-8")
    if r.returncode not in ok:
        raise fail(f"{cmd[0]} exited {r.returncode}: {(r.stderr or r.stdout).strip()[:500]}")
    return r.stdout


def png_size(path: pathlib.Path) -> tuple[int, int]:
    head = path.read_bytes()[:24]
    if head[:8] != b"\x89PNG\r\n\x1a\n":
        raise fail(f"{path.name} is not a PNG")
    return struct.unpack(">II", head[16:24])


def neutral_plan(repo: pathlib.Path) -> None:
    """Replace the title of the copy's master plan and of every task row in it."""
    plan = repo / "docs" / "tasks" / "master-plan.md"
    if not plan.is_file():
        raise fail(f"{repo.name} has no docs/tasks/master-plan.md, so there is no Plan page to show")
    lines, n = [], 0
    for line in plan.read_text(encoding="utf-8").splitlines():
        cells = line.split("|")
        if line.startswith("title:"):
            line = 'title: "Master plan"'
        elif re.search(r"TASK-\d", "".join(cells[1:2])):
            if len(cells) < 9:
                continue        # a note about a task, not a row of the board
            # A `|` inside a title would move the columns after it; the last six cells (owner to
            # status, and the empty one after the closing `|`) are fixed.
            line = "|".join(["", cells[1], f" {TITLES[n % len(TITLES)]} ", *cells[-6:]])
            n += 1
        lines.append(line)
    if not n:
        raise fail(f"no task row found in {repo.name}'s master plan: its titles would be shown")
    plan.write_text("\n".join(lines) + "\n", encoding="utf-8")


def shoot(app: pathlib.Path, repo: pathlib.Path, page: str, opened: str, lang: str, theme: str,
          tmp: pathlib.Path, out: pathlib.Path) -> None:
    """One picture, from a data folder nobody has used: what a first run shows."""
    home = tmp / f"home-{out.stem}"
    config = json.dumps({"language": lang, "theme": theme, "last_page": page})
    # The per-user folder of each system (hv-core, paths.rs), moved. HV_HOME would do the same, but
    # then the Settings page says that it is set, which no first run does.
    for data in ("harness-view", "Library/Application Support/harness-view"):
        (home / data).mkdir(parents=True)
        (home / data / "config.json").write_text(config, encoding="utf-8")
    (home / "claude").mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith(("HV_", "HARNESS_VIEW_"))}
    env |= {"LOCALAPPDATA": str(home), "XDG_DATA_HOME": str(home), "CLAUDE_CONFIG_DIR": str(home / "claude"),
            "HV_DEV_BACKGROUND": "1", "HV_DEV_SIZE": f"{WIDTH}x{HEIGHT}",
            "HV_DEV_DATA_DIR": DATA_DIR, "HV_DEV_SNAPSHOT": str(out),
            "SLINT_SCALE_FACTOR": str(SCALE)}
    if opened:
        env["HV_DEV_OPEN"] = opened
    if sys.platform == "darwin":
        env["HOME"] = str(home)
    r = subprocess.run([str(app), str(repo)], env=env, capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=180)
    if r.returncode or not out.is_file():
        raise fail(f"{out.stem} ({lang}, {theme}): the app exited {r.returncode} without a picture: "
                   f"{r.stderr.strip()[:500]}")
    if png_size(out) != (WIDTH * SCALE, HEIGHT * SCALE):
        raise fail(f"{out.stem} ({lang}, {theme}): the picture is {png_size(out)}, "
                   f"not {(WIDTH * SCALE, HEIGHT * SCALE)}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("repository", type=pathlib.Path, help="a repository with a .claude/ folder")
    ap.add_argument("--build", action="store_true", help="compile the two programs first")
    ap.add_argument("--out", type=pathlib.Path, default=ROOT / "docs" / "assets")
    a = ap.parse_args()
    source = a.repository.resolve()
    if not (source / ".claude").is_dir():
        raise fail(f"{source} has no .claude/ folder")
    if a.build:
        subprocess.run(["cargo", "build", "--locked", "-p", "harness-view", "-p", "harness-view-app"],
                       cwd=TOOL, check=True)
    app, cli = program("harness-view-app"), program("harness-view")
    want = re.search(r'^version = "([^"]+)"', (TOOL / "Cargo.toml").read_text(encoding="utf-8"), re.M)
    for exe in (app, cli):
        if not exe.is_file():
            raise fail(f"no debug build at {exe}: add --build")
        have = output(exe, "--version").split()[-1]
        if want is None or have != want[1]:
            raise fail(f"{exe.name} is {have}, Cargo.toml is {want and want[1]}: add --build")

    with tempfile.TemporaryDirectory(prefix="hv-capture-") as t:
        tmp = pathlib.Path(t)
        # A copy: the app and the scan may write under .claude/state/, and the owner's folder is
        # not theirs to touch. The folder name stays, because it is what the pictures show.
        repo = tmp / "repo" / source.name
        shutil.copytree(source, repo, ignore=SKIP)
        # Counted before the plan is touched, so the figures are the repository's own.
        output(cli, "scan", repo, "-o", tmp / "graph.json")
        graph = json.loads((tmp / "graph.json").read_text(encoding="utf-8"))
        # Exit 1 is the verdict "there are high findings", not a failure to run.
        report = json.loads(output(cli, "assess", repo, "--json", ok=(0, 1)))
        neutral_plan(repo)
        done = []
        for name, (page, opened) in PAGES.items():
            for lang, theme, suffix in VARIANTS:
                out = tmp / f"harness-view-{name}{suffix}.png"
                shoot(app, repo, page, opened, lang, theme, tmp, out)
                print(f"  ok    {out.name}", flush=True)
                done.append(out)
        a.out.mkdir(parents=True, exist_ok=True)
        for p in done:
            shutil.copyfile(p, a.out / p.name)
    captured = {
        "comment": "What the harness-view UI screenshots were captured from. Written by "
                   "scripts/capture/capture_screens.py, held by validate_release.py "
                   "(tool_version == release) and check_numbers.py (caption figures == these).",
        "version": 1,
        "tool_version": want[1],
        "target": source.name,
        "nodes": len(graph["nodes"]),
        "edges": len(graph["edges"]),
        "score": report["scores"]["overall"],
    }
    (a.out / "CAPTURED.json").write_text(json.dumps(captured, indent=2) + "\n", encoding="utf-8",
                                         newline="\n")
    print(f"captured: v{want[1]}, {captured['nodes']} nodes, {captured['edges']} edges, "
          f"score {captured['score']}/100")
    return 0


if __name__ == "__main__":
    sys.exit(main())
