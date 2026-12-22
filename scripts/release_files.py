"""The files of a release, by name: the one list every script and the release page use.

One name per file, the same in every release and readable without knowing a target triple, so
`releases/latest/download/<name>` keeps working. The version is inside: a `VERSION` file in every
archive, the file properties of the Windows programs.

`hv-release` (tools/harness-view/crates/hv-release) holds the same names for the manifest and
refuses a folder that differs from its own list, so the two cannot drift apart in a release.
"""
from __future__ import annotations

import re

# target triple -> the archive a person downloads and the self-update installs.
APPS = {
    "x86_64-pc-windows-msvc": "harness-view-windows-x64-portable.zip",
    "aarch64-apple-darwin": "harness-view-macos-apple-silicon-portable.tar.gz",
    "x86_64-apple-darwin": "harness-view-macos-intel-portable.tar.gz",
    "x86_64-unknown-linux-gnu": "harness-view-linux-x64-portable.tar.gz",
}
INSTALLER = "harness-view-windows-x64-setup.exe"
SKILLS = ("harness-bootstrap.zip", "spec-builder.zip")
BUNDLE = "agent-harness-bootstrap.zip"
DOWNLOADS = (INSTALLER, *APPS.values(), BUNDLE, *SKILLS)

MANIFEST, SIGNATURE, SUMS = "manifest.json", "manifest.json.minisig", "SHA256SUMS"
# Everything on a release page, and nothing else.
PUBLISHED = frozenset((*DOWNLOADS, MANIFEST, SIGNATURE, SUMS))

# A release file named in a document: a zip of the skills, or an archive or installer of the app.
NAMED = re.compile(r"(?<![\w./{-])(?:(?:agent-harness-bootstrap|harness-bootstrap|spec-builder)[\w.<>-]*\.zip"
                   r"|harness-view-(?!app\b)[\w.<>-]+\.(?:zip|tar\.gz|exe|msi|dmg|pkg|deb|AppImage))\b")


def unknown_names(text: str) -> list[str]:
    """Release files `text` names that no release carries."""
    return sorted({m.group() for m in NAMED.finditer(text)} - PUBLISHED)


def stem(archive: str) -> str:
    """The one top folder inside `archive`, which the updater requires to be named like it."""
    return archive.removesuffix(".zip").removesuffix(".tar.gz")
