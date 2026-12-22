#!/usr/bin/env python3
# Adapted from ccsk (MIT), i18n/check.py.
"""Translation gate for harness-view (ADR 0003). Stdlib only; runs from a bare clone.

The app's UI text is English in the source (`@tr("...")` in Slint, `tr`/`trf`/`n_` in Rust) and
Japanese in `tools/harness-view/i18n/ja/LC_MESSAGES/harness-view-app.po`. This fails when:

  1. the template is stale: a msgid in the source is missing from `harness-view-app.pot`, or the
     template holds one the source no longer has (run `python tools/harness-view/i18n/extract.py`);
  2. an entry of the template is missing from a catalogue or untranslated (allowed with
     `--allow-untranslated`, which is how eval.yml runs it, so a page slice can land English text
     and the catalogue owner follows);
  3. an entry is fuzzy - a guessed translation the app would show as if it were real;
  4. a translation's placeholders (`{}`, `{0}`, `{1}` ...) differ from the source's, as a multiset:
     a dropped `{}` loses a value, an extra one prints a literal brace;
  5. a catalogue holds an obsolete entry (`#~`, or a msgid the template does not have);
  6. a `.po` or `.pot` carries a `POT-Creation-Date` or `PO-Revision-Date` header (invariant 4:
     generated files carry no timestamp).

    python scripts/check_i18n.py                       # strict: the release gate
    python scripts/check_i18n.py --allow-untranslated  # what eval.yml runs on pull requests
    python scripts/check_i18n.py --self-test           # prove every detector fires

Exit 0 = clean, 1 = problems (one per line), 2 = usage error.
"""
from __future__ import annotations

import importlib.util
import pathlib
import re
import sys
import tempfile
from collections import Counter

ROOT = pathlib.Path(__file__).resolve().parent.parent
TOOL = ROOT / "tools" / "harness-view"
PLACEHOLDER = re.compile(r"\{\d*\}")
DATE_HEADER = re.compile(r"^\"?(POT-Creation-Date|PO-Revision-Date)\s*:", re.M)


def load_extract(tool: pathlib.Path):
    """The extractor that writes the template: the gate collects msgids with the same code, so
    the two cannot disagree about what counts as one."""
    spec = importlib.util.spec_from_file_location("hv_i18n_extract", tool / "i18n" / "extract.py")
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot load {tool / 'i18n' / 'extract.py'}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def check(tool: pathlib.Path, allow_untranslated: bool) -> tuple[list[str], list[str]]:
    """(problems, notes) for the catalogues under `tool`."""
    ex = load_extract(tool)
    problems: list[str] = []
    notes: list[str] = []
    i18n = tool / "i18n"
    pot_path = i18n / f"{ex.DOMAIN}.pot"
    if not pot_path.is_file():
        return [f"{pot_path.relative_to(tool).as_posix()} is missing - run i18n/extract.py"], notes

    source = set(ex.collect(tool))
    pot = {k: v for k, v in ex.read_po(pot_path).items() if k}
    for msgid in sorted(source - set(pot)):
        problems.append(f"stale template: {msgid!r} is in the source but not in the .pot - run i18n/extract.py")
    for msgid in sorted(set(pot) - source):
        problems.append(f"stale template: {msgid!r} is in the .pot but no longer in the source - run i18n/extract.py")

    files = [pot_path] + [i18n / lang / "LC_MESSAGES" / f"{ex.DOMAIN}.po" for lang in ex.LANGS]
    for f in files:
        if f.is_file() and DATE_HEADER.search(f.read_text(encoding="utf-8")):
            problems.append(f"{f.relative_to(tool).as_posix()}: carries a date header - generated files carry no timestamp")

    for lang in ex.LANGS:
        path = i18n / lang / "LC_MESSAGES" / f"{ex.DOMAIN}.po"
        rel = path.relative_to(tool).as_posix()
        if not path.is_file():
            problems.append(f"{rel} is missing - run i18n/extract.py")
            continue
        po = ex.read_po(path)
        untranslated = 0
        for msgid in sorted(pot):
            e = po.get(msgid)
            if e is None or e["obsolete"] or not e["str"]:
                untranslated += 1
                if not allow_untranslated:
                    problems.append(f"{rel}: untranslated: {msgid!r}")
                continue
            if e["fuzzy"]:
                problems.append(f"{rel}: fuzzy: {msgid!r} - review it and remove the fuzzy flag")
            want, got = Counter(PLACEHOLDER.findall(msgid)), Counter(PLACEHOLDER.findall(e["str"]))
            if want != got:
                problems.append(f"{rel}: placeholders differ: {msgid!r} has {sorted(want.elements())}, "
                                f"the translation {e['str']!r} has {sorted(got.elements())}")
        for msgid, e in sorted(po.items()):
            if not msgid:
                continue
            if e["obsolete"] or msgid not in pot:
                problems.append(f"{rel}: obsolete entry {msgid!r} - remove it (or run i18n/extract.py)")
        notes.append(f"{lang}: {len(pot) - untranslated}/{len(pot)} translated")
    return problems, notes


def self_test() -> int:
    """A clean miniature tool tree passes; each planted defect is reported by its detector."""
    ex_src = (TOOL / "i18n" / "extract.py").read_text(encoding="utf-8")
    header = ('msgid ""\nmsgstr ""\n"Content-Type: text/plain; charset=UTF-8\\n"\n'
              '"Language: ja\\n"\n"Plural-Forms: nplurals=1; plural=0;\\n"\n\n')
    pot_header = 'msgid ""\nmsgstr ""\n"Content-Type: text/plain; charset=UTF-8\\n"\n\n'

    def entry(msgid: str, msgstr: str, flags: str = "") -> str:
        return (f"#, {flags}\n" if flags else "") + f'msgid "{msgid}"\nmsgstr "{msgstr}"\n\n'

    clean_po = entry("Open", "\u958b\u304f") + entry("{} of {}", "{} / {}") + entry("{0} in {1}", "{1} \u306e {0}")
    clean_pot = entry("Open", "") + entry("{} of {}", "") + entry("{0} in {1}", "")
    slint = 'export component X { Text { text: @tr("Open"); } Text { text: @tr("{} of {}", 1, 2); } }\n'
    rust = 'fn f() { let _ = trf("{0} in {1}", &[&1, &2]); }\n'

    def tree(d: pathlib.Path, *, po=clean_po, pot=clean_pot, ui=slint, rs=rust) -> pathlib.Path:
        (d / "i18n" / "ja" / "LC_MESSAGES").mkdir(parents=True)
        (d / "i18n" / "extract.py").write_text(ex_src, encoding="utf-8")
        (d / "i18n" / "harness-view-app.pot").write_text(pot_header + pot, encoding="utf-8")
        (d / "i18n" / "ja" / "LC_MESSAGES" / "harness-view-app.po").write_text(header + po, encoding="utf-8")
        (d / "crates" / "hv-app" / "ui").mkdir(parents=True)
        (d / "crates" / "hv-app" / "ui" / "x.slint").write_text(ui, encoding="utf-8")
        (d / "crates" / "hv-core" / "src").mkdir(parents=True)
        (d / "crates" / "hv-core" / "src" / "x.rs").write_text(rs, encoding="utf-8")
        return d

    cases = [
        ("clean catalogue", {}, False, None),
        ("untranslated id", {"po": entry("Open", "") + clean_po.split("\n\n", 1)[1]}, False, "untranslated"),
        ("untranslated id, allowed", {"po": entry("Open", "") + clean_po.split("\n\n", 1)[1]}, True, None),
        ("placeholder mismatch", {"po": clean_po.replace('msgstr "{} / {}"', 'msgstr "{} / "')}, True,
         "placeholders differ"),
        ("numbered placeholder swapped for a bare one",
         {"po": clean_po.replace('"{1} \u306e {0}"', '"{} \u306e {0}"')}, True, "placeholders differ"),
        ("date header", {"po": clean_po.replace('msgid "Open"', 'msgid "Open"', 1)}, True, "date header"),
        ("fuzzy entry", {"po": clean_po.replace('msgid "Open"', '#, fuzzy\nmsgid "Open"', 1)}, True, "fuzzy"),
        ("obsolete entry", {"po": clean_po + '#~ msgid "Gone"\n#~ msgstr "\u53bb"\n\n'}, True, "obsolete"),
        ("entry the template lacks", {"po": clean_po + entry("Gone", "\u53bb")}, True, "obsolete"),
        ("stale template", {"ui": slint.replace('@tr("Open")', '@tr("Open a repository")')}, True, "stale template"),
    ]
    bad = 0
    for label, kw, allow, expect in cases:
        with tempfile.TemporaryDirectory() as d:
            t = tree(pathlib.Path(d), **kw)
            if label == "date header":
                p = t / "i18n" / "ja" / "LC_MESSAGES" / "harness-view-app.po"
                text = p.read_text(encoding="utf-8")
                p.write_text(text.replace('"Language: ja\\n"', '"PO-Revision-Date: 2026-12-22 10:00+0900\\n"\n"Language: ja\\n"'),
                             encoding="utf-8")
            problems, _ = check(t, allow)
        if expect is None:
            ok = not problems
        else:
            ok = any(expect in p for p in problems)
        bad += not ok
        shown = next((p for p in problems if expect and expect in p), problems[0] if problems else "no problem reported")
        print(f"  {'ok  ' if ok else 'FAIL'}  {label}: {shown}")
    print("self-test " + ("passed" if not bad else f"FAILED ({bad})"))
    return 1 if bad else 0


def main(argv: list[str]) -> int:
    args = set(argv)
    if not args <= {"--allow-untranslated", "--self-test"}:
        print(__doc__)
        return 2
    if "--self-test" in args:
        return self_test()
    problems, notes = check(TOOL, "--allow-untranslated" in args)
    for n in notes:
        print(n)
    if problems:
        print(f"I18N CHECK FAILED ({len(problems)} problem(s)):")
        for p in problems:
            print("  - " + p)
        return 1
    print("ok: the harness-view catalogues match the source")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
