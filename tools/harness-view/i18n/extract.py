# Adapted from ccsk (MIT), i18n/extract.py.
"""Collect the translatable strings of harness-view into i18n/harness-view-app.pot, and add new
ones (untranslated) to every i18n/<lang>/LC_MESSAGES/harness-view-app.po, keeping what is
translated there already. A build tool, not a gate: scripts/check_i18n.py is the gate (ADR 0003).

UI: @tr("...") in crates/hv-app/ui/**/*.slint. Rust: tr("..."), trf("...", ...) and n_("...")
in crates/*/src/**/*.rs. English is the source language, so the msgid is the English text.
Data: the title, summary and argument labels of every entry of harness-bootstrap/assets/
operations.json, which hv-core compiles in and shows through tr() on the field (ADR 0006), and
what every tool of assets/references/models-and-tools.json does (view::editors).

A Slint plural, @tr("{n} file" | "{n} files" % count), is one entry with a msgid_plural, and its
translation is msgstr[0]: Slint looks a plural up only in msgstr[N], so a plain msgstr on it would
leave the window in English. Such an entry is keyed "msgid" + PLURAL_SEP + "msgid_plural" (the key a
.mo file uses), so a template written without the plural differs from the source and the gate says
the template is stale.

Deterministic on purpose (repository invariant 4): no POT-Creation-Date or PO-Revision-Date
header, entries sorted by msgid, LF line endings, so running it twice changes nothing.

Run from anywhere: python tools/harness-view/i18n/extract.py
"""
from __future__ import annotations

import json
import pathlib
import re

TOOL = pathlib.Path(__file__).resolve().parent.parent
I18N = TOOL / "i18n"
DOMAIN = "harness-view-app"
LANGS = ["ja"]
PLURAL = {"ja": "nplurals=1; plural=0;"}
STR = r'"((?:[^"\\]|\\.)*)"'
PLURAL_SEP = "\x00"


def unescape(s: str) -> str:
    s = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m.group(1), 16)), s)
    out, i = [], 0
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s):
            out.append({"n": "\n", "t": "\t", '"': '"', "\\": "\\"}.get(s[i + 1], "\\" + s[i + 1]))
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out)


def po_quote(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t") + '"'


def collect(tool: pathlib.Path = TOOL) -> dict[str, str]:
    """msgid -> first place it appears, as `path:line` relative to tools/harness-view."""
    found: dict[str, str] = {}

    def scan(files, pattern):
        for f in sorted(files):
            text = f.read_text(encoding="utf-8")
            for m in re.finditer(pattern, text):
                line = text.count("\n", 0, m.start()) + 1
                found.setdefault(unescape(m.group(1)), f"{f.relative_to(tool).as_posix()}:{line}")

    ui = sorted((tool / "crates" / "hv-app" / "ui").rglob("*.slint"))
    for f in ui:
        text = f.read_text(encoding="utf-8")
        for m in re.finditer(r"@tr\(\s*" + STR + r"\s*\|\s*" + STR, text):
            line = text.count("\n", 0, m.start()) + 1
            key = unescape(m.group(1)) + PLURAL_SEP + unescape(m.group(2))
            found.setdefault(key, f"{f.relative_to(tool).as_posix()}:{line}")
    scan(ui, r"@tr\(\s*" + STR + r"(?!\s*\|)")
    scan((tool / "crates").glob("*/src/**/*.rs"), r"\b(?:tr|trf|n_)\(\s*" + STR)
    ops = tool.parent.parent / "harness-bootstrap" / "assets" / "operations.json"
    if ops.is_file():
        rel = "../../harness-bootstrap/assets/operations.json"
        for o in json.loads(ops.read_text(encoding="utf-8")).get("operations", []):
            for text in [o.get("title"), o.get("summary")] + [a.get("label") for a in o.get("args", [])]:
                if isinstance(text, str):
                    found.setdefault(text, f"{rel}:{o.get('id', '')}")
    ref = tool.parent.parent / "harness-bootstrap" / "assets" / "references" / "models-and-tools.json"
    if ref.is_file():
        rel = "../../harness-bootstrap/assets/references/models-and-tools.json"
        for vendor in json.loads(ref.read_text(encoding="utf-8")).get("vendors", {}).values():
            for t in vendor.get("tools", []):
                if isinstance(t.get("desc"), str):
                    found.setdefault(t["desc"], f"{rel}:{t.get('name', '')}")
    found.pop("", None)
    return found


def eval_po(q: str) -> str:
    q = q.strip()
    return unescape(q[1:-1] if len(q) >= 2 and q[0] == q[-1] == '"' else q)


def read_po(path: pathlib.Path) -> dict[str, dict]:
    """msgid -> {"str": msgstr, "fuzzy": bool, "obsolete": bool}. The header is under "".
    A plural entry is keyed msgid + PLURAL_SEP + msgid_plural and its "str" is msgstr[0]; a plain
    msgstr on it counts as untranslated, because Slint would not show it."""
    out: dict[str, dict] = {}
    if not path.exists():
        return out
    cur: dict | None = None
    part = None

    def flush():
        nonlocal cur
        if cur is not None and cur.get("id") is not None:
            key, text = cur["id"], cur.get("str", "")
            if cur.get("plural") is not None:
                key, text = key + PLURAL_SEP + cur["plural"], cur.get("str0", "")
            out[key] = {"str": text, "fuzzy": cur["fuzzy"], "obsolete": cur["obsolete"]}
        cur = None

    for raw in path.read_text(encoding="utf-8").splitlines() + [""]:
        line = raw.strip()
        obsolete = line.startswith("#~")
        if obsolete:
            line = line[2:].strip()
        if not line:
            flush()
            part = None
            continue
        if cur is None:
            cur = {"id": None, "fuzzy": False, "obsolete": False}
        if obsolete:
            cur["obsolete"] = True
        if line.startswith("#,"):
            cur["fuzzy"] = cur["fuzzy"] or "fuzzy" in line
            continue
        if line.startswith("#"):
            continue
        if line.startswith("msgid "):
            if part in ("str", "str0", "strN"):
                flush()
                cur = {"id": None, "fuzzy": False, "obsolete": obsolete}
            cur["id"] = eval_po(line[6:])
            part = "id"
        elif line.startswith("msgid_plural "):
            cur["plural"] = eval_po(line[13:])
            part = "plural"
        elif line.startswith("msgstr "):
            cur["str"] = eval_po(line[7:])
            part = "str"
        elif line.startswith("msgstr["):
            index, _, rest = line[7:].partition("]")
            part = "str0" if index.strip() == "0" else "strN"
            if part == "str0":
                cur["str0"] = eval_po(rest)
        elif line.startswith('"'):
            if part == "id":
                cur["id"] += eval_po(line)
            elif part == "plural":
                cur["plural"] += eval_po(line)
            elif part in ("str", "str0"):
                cur[part] = cur.get(part, "") + eval_po(line)
    return out


def write_po(path: pathlib.Path, lang: str | None, entries: dict[str, str], old: dict[str, dict]) -> None:
    lines = ['msgid ""', 'msgstr ""', '"Content-Type: text/plain; charset=UTF-8\\n"']
    if lang:
        lines += [f'"Language: {lang}\\n"', f'"Plural-Forms: {PLURAL[lang]}\\n"']
    lines.append("")
    for msgid in sorted(entries):
        lines.append(f"#: {entries[msgid]}")
        single, sep, plural = msgid.partition(PLURAL_SEP)
        lines.append("msgid " + po_quote(single))
        prev = old.get(msgid)
        keep = prev["str"] if prev and not prev["obsolete"] else ""
        if sep:
            lines.append("msgid_plural " + po_quote(plural))
            lines.append("msgstr[0] " + po_quote(keep))
        else:
            lines.append("msgstr " + po_quote(keep))
        lines.append("")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines), encoding="utf-8", newline="\n")


def main() -> int:
    entries = collect()
    write_po(I18N / f"{DOMAIN}.pot", None, entries, {})
    for lang in LANGS:
        p = I18N / lang / "LC_MESSAGES" / f"{DOMAIN}.po"
        old = read_po(p)
        write_po(p, lang, entries, old)
        done = sum(1 for k in entries if old.get(k, {}).get("str"))
        print(f"{lang}: {done}/{len(entries)} translated")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
