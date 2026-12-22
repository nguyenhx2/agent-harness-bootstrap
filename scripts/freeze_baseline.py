#!/usr/bin/env python3
"""Freeze what an earlier release shipped, from its git tag, into two files.

A harness older than 2.0 has no .claude/harness.json, so nothing in it says which files its team
edited. The scaffolder answers that by rendering what that release would have written and comparing
(scaffold.py, `baseline_digests`), and check_roster.py builds its upgrade fixtures with that
release's own scaffolder. CI checks out one commit without tags, so both read a frozen copy:

  harness-bootstrap/assets/baseline/<version>.json.gz   shipped: the manifest, the text of every
                                                        asset that holds a placeholder or a block,
                                                        the sha256 of every other one
  eval/fixtures/harness-<version>.json.gz               tests only: the text of those others, and
                                                        the release's own scaffold scripts

    python scripts/freeze_baseline.py            # write both from the tag
    python scripts/freeze_baseline.py --check    # compare the content with the tag

Stdlib only.
"""
from __future__ import annotations

import argparse
import gzip
import io
import json
import pathlib
import subprocess
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "shared"))
import scaffold_engine as engine  # noqa: E402

VERSION = "1.25.0"
BASELINE = ROOT / f"harness-bootstrap/assets/baseline/{VERSION}.json.gz"
FIXTURE = ROOT / f"eval/fixtures/harness-{VERSION}.json.gz"
SCRIPTS = ("scripts/scaffold.py", "scripts/scaffold_engine.py")


def from_tag() -> tuple[dict, dict]:
    r = subprocess.run(["git", "archive", "--format=zip", f"v{VERSION}", "harness-bootstrap"],
                       cwd=ROOT, capture_output=True)
    if r.returncode:
        raise SystemExit(f"no tag v{VERSION} here: {r.stderr.decode(errors='replace').strip()}")
    z = zipfile.ZipFile(io.BytesIO(r.stdout))

    def text(rel: str) -> str:
        return z.read(f"harness-bootstrap/{rel}").decode("utf-8").replace("\r\n", "\n")

    files = json.loads(text("assets/manifest.json"))["files"]
    base: dict = {"files": files, "sha256": {}, "text": {}}
    rest = {s: text(s) for s in SCRIPTS}
    rest["assets/manifest.json"] = text("assets/manifest.json")
    for name in z.namelist():
        rel = name.removeprefix("harness-bootstrap/")
        if not rel.startswith("assets/") or rel.endswith("/") or rel in rest:
            continue
        src, body = rel.removeprefix("assets/"), text(rel)
        entry = next((e for e in files if e["src"] == src), None)
        if entry and entry.get("subst", True) and "{{" in body:
            base["text"][src] = body
            continue
        rest[rel] = body
        if entry:
            base["sha256"][src] = engine.digest(body.encode("utf-8"))
    return base, rest


def load(path: pathlib.Path) -> dict:
    return json.loads(gzip.decompress(path.read_bytes()))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--check", action="store_true")
    a = ap.parse_args()
    bad = 0
    for path, doc in zip((BASELINE, FIXTURE), from_tag()):
        if a.check:
            same = path.is_file() and load(path) == doc
            bad += not same
            print(f"  {'ok  ' if same else 'FAIL'}  {path.relative_to(ROOT).as_posix()}")
            continue
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(gzip.compress(json.dumps(doc, sort_keys=True).encode("utf-8"), 9, mtime=0))
        print(f"  wrote {path.relative_to(ROOT).as_posix()} ({path.stat().st_size // 1024} KB)")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
