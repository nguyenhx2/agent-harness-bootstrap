#!/usr/bin/env python3
"""Score a produced docs/specs/ against the checkable facts of ten golden cases.

spec-builder's trigger cases say when the skill loads. These say whether what it writes is any good:
each case under evals/golden/ has an `input/` folder (what the user brought), an `expect.json` (facts
a produced spec set must satisfy) and a `sample/` (a hand-checked output that already does).

    python spec-builder/evals/golden_eval.py                  score every committed sample (CI)
    python spec-builder/evals/golden_eval.py --case retract   one case
    python spec-builder/evals/golden_eval.py --produced DIR   score DIR/<case>/docs/specs instead
    python spec-builder/evals/golden_eval.py --print-commands DIR   the paid `claude -p` runs
    python spec-builder/evals/golden_eval.py --regen          rewrite the samples' generated files
    python spec-builder/evals/golden_eval.py --self-test

Generation is a paid model run and stays out of CI; scoring is free and deterministic, so CI scores
the committed samples (proving the facts and the checker still agree) and a maintainer scores a real
run with --produced. The facts, all optional per case:

    fr_count [lo, hi]         live and retired FRs together
    spec_check_exit 0         spec-check.py reports no error (and the sheet and index are current)
    statuses {id: status}     an FR carries exactly this Status
    all_frs_status s          every FR carries it
    ids_present [ids]         these FRs exist (IDs are appended, never renumbered)
    id_module CODE            every FR, criterion and OI ID carries the module code
    forbidden_in_frs [str]    none appears in any FR (a requirement nobody stated)
    required_in_frs [str]     each appears in some FR (case-insensitive)
    oi_naming [str]           each appears in some open issue (an unreadable file, a conflict)
    assumption_naming [str]   each appears in some assumption
    forbidden_patterns [re]   none matches any spec file
    files_present / files_absent [paths under docs/specs]
    revision_rows_min n       13-revision-history.md has at least n version rows
    lang xx                   confirmation.md was generated in that language

A key that is not in this list fails the case: a mistyped fact must not pass by matching nothing.
Stdlib only; spec-check.py is loaded from this skill's own assets, so the skill stays self-contained.
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import re
import shutil
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
GOLDEN = HERE / "golden"
SPEC_CHECK = HERE.parent / "assets" / "scripts" / "spec-check.py"
FACTS = ("fr_count", "spec_check_exit", "statuses", "all_frs_status", "ids_present", "id_module",
         "forbidden_in_frs", "required_in_frs", "oi_naming", "assumption_naming",
         "forbidden_patterns", "files_present", "files_absent", "revision_rows_min", "lang")


def load_spec_check():
    spec = importlib.util.spec_from_file_location("spec_check_golden", SPEC_CHECK)
    mod = importlib.util.module_from_spec(spec)
    sys.modules["spec_check_golden"] = mod
    spec.loader.exec_module(mod)
    return mod


sc = load_spec_check()


def cases() -> list[str]:
    return sorted(p.name for p in GOLDEN.iterdir() if (p / "expect.json").is_file())


def spec_text(root: Path) -> dict[str, str]:
    base = root / sc.SPECS
    return {p.relative_to(base).as_posix(): sc.blank_out(p.read_text(encoding="utf-8"))
            for p in sorted(base.rglob("*.md")) if p.name != sc.SHEET}


def score(root: Path, expect: dict) -> list[tuple[str, str]]:
    """-> [(fact, why)] for every fact the spec set under `root` does not satisfy."""
    bad: list[tuple[str, str]] = []
    for key in expect:
        if key != "description" and key not in FACTS:
            bad.append((key, f"unknown fact {key!r}; the known ones are {', '.join(FACTS)}"))
    if not (root / sc.SPECS).is_dir():
        return bad + [("spec_check_exit", f"{root / sc.SPECS} does not exist")]
    rep = sc.Report()
    spec = sc.read_spec(root, rep)
    frs = spec["frs"]
    fr_text = {fid: f"{f.title}\n{f.statement}\n{f.body}" for fid, f in frs.items()}
    files = spec_text(root)

    def fail(fact: str, why: str) -> None:
        bad.append((fact, why))

    if "fr_count" in expect:
        lo, hi = expect["fr_count"]
        if not lo <= len(frs) <= hi:
            fail("fr_count", f"{len(frs)} FRs, expected {lo} to {hi}")
    if expect.get("spec_check_exit") is not None:
        full = sc.run(root, write=False, lang=None)
        want = expect["spec_check_exit"]
        got = 1 if full.errors else 0
        if got != want:
            fail("spec_check_exit", f"spec-check exits {got}: "
                                    + "; ".join(f"[{c}] {m}" for c, m in full.errors[:3]))
    for fid, status in expect.get("statuses", {}).items():
        if fid not in frs or frs[fid].status != status:
            fail("statuses", f"{fid} is {frs[fid].status if fid in frs else 'missing'}, "
                             f"expected {status}")
    if "all_frs_status" in expect:
        odd = [f.id for f in frs.values() if f.status != expect["all_frs_status"]]
        if odd:
            fail("all_frs_status", f"{', '.join(odd)} not {expect['all_frs_status']}")
    for fid in expect.get("ids_present", []):
        if fid not in frs:
            fail("ids_present", f"{fid} is missing (renumbered or dropped)")
    if "id_module" in expect:
        code = expect["id_module"]
        ids = list(frs) + [c.id for f in frs.values() for c in f.criteria] + list(spec["ois"])
        bare = [i for i in ids if f"-{code}-" not in i]
        if not ids or bare:
            fail("id_module", f"IDs without the module code {code}: {', '.join(bare) or 'no IDs'}")
    for term in expect.get("forbidden_in_frs", []):
        hit = [fid for fid, t in fr_text.items() if term.lower() in t.lower()]
        if hit:
            fail("forbidden_in_frs", f"{term!r} appears in {', '.join(hit)}: nobody stated it")
    for term in expect.get("required_in_frs", []):
        if not any(term.lower() in t.lower() for t in fr_text.values()):
            fail("required_in_frs", f"{term!r} appears in no FR")
    oi_text = [" ".join(o.values()) for o in spec["ois"].values()]
    for term in expect.get("oi_naming", []):
        if not any(term.lower() in t.lower() for t in oi_text):
            fail("oi_naming", f"no open issue names {term!r}")
    as_text = [" ".join(a.values()) for a in spec["assumptions"].values()]
    for term in expect.get("assumption_naming", []):
        if not any(term.lower() in t.lower() for t in as_text):
            fail("assumption_naming", f"no assumption names {term!r}")
    for pat in expect.get("forbidden_patterns", []):
        hit = [name for name, t in files.items() if re.search(pat, t)]
        if hit:
            fail("forbidden_patterns", f"/{pat}/ matches {', '.join(hit)}")
    for rel in expect.get("files_present", []):
        if not (root / sc.SPECS / rel).is_file():
            fail("files_present", f"{rel} is missing")
    for rel in expect.get("files_absent", []):
        if (root / sc.SPECS / rel).exists():
            fail("files_absent", f"{rel} exists but this project does not need it")
    if "revision_rows_min" in expect:
        rows = [ln for ln in files.get("13-revision-history.md", "").split("\n")
                if re.match(r"^\|\s*\d+\.\d+\s*\|", ln)]
        if len(rows) < expect["revision_rows_min"]:
            fail("revision_rows_min", f"{len(rows)} revision rows, expected "
                                      f"{expect['revision_rows_min']}")
    if "lang" in expect:
        sheet = root / sc.SPECS / sc.SHEET
        m = sc.LANG_MARK.search(sheet.read_text(encoding="utf-8")) if sheet.is_file() else None
        if not m or m.group("lang") != expect["lang"]:
            fail("lang", f"the sheet is {m.group('lang') if m else 'missing'}, expected "
                         f"{expect['lang']}")
    return bad


def load_expect(name: str) -> dict:
    return json.loads((GOLDEN / name / "expect.json").read_text(encoding="utf-8"))


def run_cases(names: list[str], produced: Path | None) -> int:
    failed = 0
    for name in names:
        root = (produced / name) if produced else (GOLDEN / name / "sample")
        bad = score(root, load_expect(name))
        print(f"  {'ok  ' if not bad else 'FAIL'} {name}")
        for fact, why in bad:
            print(f"         [{fact}] {why}")
        failed += bool(bad)
    print(f"golden_eval: {len(names) - failed}/{len(names)} case(s) pass"
          + (f" ({produced})" if produced else " (committed samples)"))
    return 1 if failed else 0


def regen() -> int:
    """Rewrite each sample's confirmation.md and index.json from its 05 and 11 (maintainers)."""
    for name in cases():
        root = GOLDEN / name / "sample"
        lang = load_expect(name).get("lang")
        rep = sc.run(root, write=True, lang=lang)
        print(f"  {name}: {len(rep.errors)} error(s)")
    return 0


def print_commands(out: Path) -> int:
    print("# A paid run per case. Review the prompts, then run them from a clean checkout of the skill.")
    for name in cases():
        src = GOLDEN / name / "input"
        print(f'mkdir -p "{out}/{name}" && cd "{out}/{name}" && claude -p "Use the spec-builder skill '
              f'on the files in {src}. Answer its questions yourself with the most conservative '
              f'choice and record each guess as an assumption. Write docs/specs/ here and run '
              f'spec-check.py --write." && cd -')
    print(f"\n# then: python {Path(__file__).name} --produced {out}")
    return 0


# ------------------------------------------------------------------------------ self-test
# (case, fact that must go red, file under docs/specs, old text, new text) - replace all.
MUTATIONS = [
    ("one-line-idea", "fr_count", "05-functional-requirements.md",
     "## FR-02 List my defects {#fr-02}", ""),
    ("one-line-idea", "spec_check_exit", "05-functional-requirements.md",
     "## FR-02 List my defects {#fr-02}", "## FR-02 List my defects"),
    ("one-line-idea", "forbidden_in_frs", "05-functional-requirements.md",
     "AC-01.1 Given a technician", "AC-01.1 With SSO, given a technician"),
    ("one-line-idea", "assumption_naming", "11-assumptions-constraints.md",
     "Priorities are proposed", "Scope is proposed"),
    ("one-line-idea", "all_frs_status", "05-functional-requirements.md",
     "**Status**: Draft", "**Status**: Confirmed"),
    ("transcript", "required_in_frs", "05-functional-requirements.md", "1000 euro", "the limit"),
    ("scanned-pdf-stub", "oi_naming", "11-assumptions-constraints.md", "scan-contract.pdf",
     "a document"),
    ("retract", "statuses", "05-functional-requirements.md", "**Status**: Withdrawn",
     "**Status**: Confirmed"),
    ("ingest", "ids_present", "05-functional-requirements.md", "FR-03", "FR-04"),
    ("ingest", "revision_rows_min", "13-revision-history.md", "| 1.1 | sample", "| x | sample"),
    ("non-code-repo", "files_present", "README.md", None, None),
    ("non-code-repo", "files_absent", "07-non-functional-requirements.md", "", "# NFR\n"),
    ("module-form", "forbidden_patterns", "modules/billing/05-functional-requirements.md",
     "FR-BLG-02", "FR-02"),
    ("module-form", "id_module", "modules/billing/11-assumptions-constraints.md",
     "OI-BLG-01", "OI-01"),
    ("japanese-input", "lang", "confirmation.md", "lang=ja", "lang=en"),
    ("conflicting-sources", "spec_check_exit", "11-assumptions-constraints.md",
     "| PO | before build | Open |", "|  | before build | Open |"),
]


def self_test() -> list[str]:
    problems: list[str] = []
    names = cases()
    if len(names) != 10:
        problems.append(f"expected 10 golden cases, found {len(names)}")
    facts_used: set[str] = set()
    for name in names:
        expect = load_expect(name)
        facts_used |= set(expect) - {"description"}
        if not (GOLDEN / name / "input").is_dir() or not any((GOLDEN / name / "input").iterdir()):
            problems.append(f"{name}: no input")
        bad = score(GOLDEN / name / "sample", expect)
        if bad:
            problems.append(f"{name}: the committed sample fails its own facts: {bad}")
        if len(set(expect) - {"description"}) < 3:
            problems.append(f"{name}: fewer than three facts - a case that checks little proves little")
    for fact in FACTS:
        if fact not in facts_used:
            problems.append(f"fact {fact!r} is used by no case")
        if not any(m[1] == fact for m in MUTATIONS):
            problems.append(f"fact {fact!r} has no mutation proving it can fail")
    for name, fact, rel, old, new in MUTATIONS:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "sample"
            shutil.copytree(GOLDEN / name / "sample", root)
            target = root / sc.SPECS / rel
            if old is None:
                target.unlink()
            elif old == "":
                target.write_text(new, encoding="utf-8")
            else:
                text = target.read_text(encoding="utf-8")
                if old not in text:
                    problems.append(f"{name}/{fact}: mutation anchor {old!r} not found in {rel}")
                    continue
                target.write_text(text.replace(old, new), encoding="utf-8")
            got = {f for f, _ in score(root, load_expect(name))}
            if fact not in got:
                problems.append(f"{name}: planted defect for {fact!r} was not detected (got "
                                f"{sorted(got)})")
    typo = score(GOLDEN / names[0] / "sample", {"fr_cuont": [1, 2]})
    if not any(f == "fr_cuont" for f, _ in typo):
        problems.append("a mistyped fact name passed silently")
    return problems


def main() -> int:
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--case", action="append", help="score only this case (repeatable)")
    ap.add_argument("--produced", type=Path, help="DIR holding <case>/docs/specs from a real run")
    ap.add_argument("--print-commands", type=Path, metavar="DIR",
                    help="print the paid claude -p command per case, writing under DIR")
    ap.add_argument("--regen", action="store_true", help="rewrite the samples' generated files")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    if a.regen:
        return regen()
    if a.print_commands:
        return print_commands(a.print_commands)
    problems = self_test()
    if problems:
        print("golden_eval: SELF-TEST FAILED - the scorer cannot be trusted:", file=sys.stderr)
        for p in problems:
            print(f"  {p}", file=sys.stderr)
        return 2
    print("golden_eval: self-test ok (10 cases, every fact kind fails when its defect is planted)")
    if a.self_test:
        return 0
    names = a.case or cases()
    unknown = [n for n in names if n not in cases()]
    if unknown:
        print(f"golden_eval: no such case: {', '.join(unknown)}", file=sys.stderr)
        return 2
    return run_cases(names, a.produced)


if __name__ == "__main__":
    sys.exit(main())
