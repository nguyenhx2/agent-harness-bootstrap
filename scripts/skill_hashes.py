#!/usr/bin/env python3
"""The files of every released version of the two skills, as hashes: what the app compares a copy with.

The clean-up of the Skills page (#114) must tell a file its user changed from one that a release put
there. A copy can hold files of several releases, and releases before 2.0 are not signed for the app,
so the hashes of all of them are built into it.

    python scripts/skill_hashes.py            write the table from the release tags of this clone
    python scripts/skill_hashes.py --check    the table is what the tags give, and the check can fail

The hash is taken with LF line ends: a checkout on Windows is not a change. Run it after a release;
until then the app compares a copy of that release with its signed download.
"""

from __future__ import annotations

import hashlib
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
TABLE = ROOT / "tools/harness-view/crates/hv-core/src/skills/released.txt"
SKILLS = ("harness-bootstrap", "spec-builder")
# Of a SHA-256, in hexadecimal: enough that no two files meet by chance.
LENGTH = 24


def git(*args: str, data: bytes | None = None) -> bytes:
    return subprocess.run(["git", "-C", str(ROOT), *args], input=data, capture_output=True, check=True).stdout


def digest(data: bytes) -> str:
    return hashlib.sha256(data.replace(b"\r\n", b"\n")).hexdigest()[:LENGTH]


def tags() -> list[str]:
    found = [t for t in git("tag", "--list", "v*").decode().split() if re.fullmatch(r"v\d+\.\d+\.\d+", t)]
    return sorted(found, key=lambda t: [int(n) for n in t[1:].split(".")])


def blobs(ids: list[str]) -> dict[str, bytes]:
    out, raw, at = {}, git("cat-file", "--batch", data="\n".join(ids).encode() + b"\n"), 0
    for blob in ids:
        end = raw.index(b"\n", at)
        size = int(raw[at:end].split()[2])
        out[blob] = raw[end + 1 : end + 1 + size]
        at = end + 1 + size + 1
    return out


def build(versions: list[str]) -> str:
    """One line per skill and version it was in, then one per file: its path and every hash it had."""
    at: dict[str, set[str]] = {}
    lines = []
    for tag in versions:
        with_it = []
        for line in git("ls-tree", "-r", "-z", tag, "--", *SKILLS).decode().split("\0"):
            if not line:
                continue
            meta, path = line.split("\t", 1)
            if meta.split()[1] == "blob":
                at.setdefault(path, set()).add(meta.split()[2])
                with_it.append(path.split("/")[0])
        lines += [f"@{skill} {tag[1:]}" for skill in SKILLS if skill in with_it]
    data = blobs(sorted({b for ids in at.values() for b in ids}))
    lines += [f"{path}\t{' '.join(sorted({digest(data[b]) for b in at[path]}))}" for path in sorted(at)]
    return "\n".join(lines) + "\n"


def problems(table: str, want: str) -> list[str]:
    have, need = set(table.splitlines()), set(want.splitlines())
    return [f"missing: {line[:120]}" for line in sorted(need - have)] + [f"not from a release: {line[:120]}" for line in sorted(have - need)]


def main(argv: list[str]) -> int:
    all_tags = tags()
    if not all_tags:
        print("skill_hashes: this clone has no release tags (git fetch --tags)", file=sys.stderr)
        return 2
    if argv == ["--check"]:
        table = TABLE.read_text(encoding="utf-8")
        # The releases the table knows; a newer one is compared with its download until it is added.
        known = [t for t in all_tags if re.search(rf"^@\S+ {re.escape(t[1:])}$", table, re.M)]
        want = build(known)
        first = table.index("\t") + 1
        broken = table[:first] + ("0" if table[first] != "0" else "1") + table[first + 1 :]
        if not known or not problems(broken, want):
            print("skill_hashes: the check does not see a wrong hash", file=sys.stderr)
            return 1
        found = problems(table, want)
        for p in found:
            print(f"skill_hashes: {p}", file=sys.stderr)
        print(f"skill_hashes: {'FAILED' if found else 'ok'}, {len(known)} releases")
        return 1 if found else 0
    TABLE.write_text(build(all_tags), encoding="utf-8", newline="\n")
    print(f"skill_hashes: {len(all_tags)} releases written to {TABLE.relative_to(ROOT).as_posix()}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
