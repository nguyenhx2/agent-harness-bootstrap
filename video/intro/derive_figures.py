#!/usr/bin/env python3
"""Derive every figure the intro clip shows on screen. Never typed, always read.

Writes three things, none carrying a timestamp:

  - video/intro/data/figures.json  what the fframes crate (video/intro/fframes/) reads at render time
  - the generated block at the foot of video/intro/SCRIPT.md and of SCRIPT.ja.md, so a re-derived
    figure changes the scene source scripts/check_media.py hashes, which reports the rendered clip
    stale until it is rendered again.

The clip shows one set of figures: a score before and after two fixes. The rules, their weights and
their wording are read from the published rubric, the restored values from the shipped reviewer.

    py -3.13 video/intro/derive_figures.py           # write
    py -3.13 video/intro/derive_figures.py --check   # exit 1 if any output is stale
"""
from __future__ import annotations

import json
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
FIGURES = HERE / "data" / "figures.json"
SCRIPTS = {"en": HERE / "SCRIPT.md", "ja": HERE / "SCRIPT.ja.md"}
BEGIN, END = "[//]: # (figures:begin)", "[//]: # (figures:end)"
RUBRIC = ROOT / "tools/harness-view/RUBRIC.md"
RUBRIC_JA = ROOT / "tools/harness-view/RUBRIC.ja.md"
# The worklist on screen: what `harness-view assess` reports, in its order, for a freshly scaffolded
# code harness whose reviewer was given Edit (and no longer denies it) and lost its model. The score
# before, after the first fix and after the second was read off the program itself; the arithmetic
# below reproduces it (86, 99, 100 when this was written).
WORKLIST = ("SAF-01", "COST-02", "SAF-02")

sys.path.insert(0, str(ROOT / "scripts"))
import check_numbers  # noqa: E402


def rubric() -> dict:
    en = RUBRIC.read_text(encoding="utf-8")
    ja = RUBRIC_JA.read_text(encoding="utf-8")
    rules = re.findall(r"^### ([A-Z]+-\d+) `", en, re.M)
    # A category is a `##` heading that owns at least one rule.
    def categories(text: str) -> list[tuple[str, list[str]]]:
        found = [(m.group(1), re.findall(r"^### ([A-Z]+-\d+) `", m.group(2), re.M))
                 for m in re.finditer(r"^## (.+)\n([\s\S]*?)(?=^## |\Z)", text, re.M)]
        return [(name, ids) for name, ids in found if ids]
    cats, cats_ja = categories(en), categories(ja)
    if [ids for _, ids in cats] != [ids for _, ids in cats_ja]:
        sys.exit("RUBRIC.md and RUBRIC.ja.md list different rules; the assess scene cannot be derived.")
    weights = dict(re.findall(r"^\| (high|medium|low|info) \| (\d+) \|", en, re.M))
    if len(rules) < 10 or len(cats) < 3 or "high" not in weights:
        sys.exit("RUBRIC.md no longer parses; the assess scene cannot be derived.")

    def rule(rid: str) -> dict:
        def block(text: str) -> str:
            m = re.search(rf"^### {rid} `([^`]+)`\n([\s\S]*?)(?=^### |^## |\Z)", text, re.M)
            if not m:
                sys.exit(f"RUBRIC no longer has {rid}; the assess scene cannot be derived.")
            return m.group(0)
        b, bj = block(en), block(ja)
        sev = re.search(r"severity: (\w+) \(weight (\d+)\) · effort: (\d)", b)

        def field(label: str, src: str) -> str:
            text = re.search(rf"^- {label}: (.+)$", src, re.M).group(1)
            return text.replace("{name}", "reviewer").replace("{extra}", "Edit")
        return {"id": rid, "severity": sev.group(1), "weight": int(sev.group(2)),
                "effort": int(sev.group(3)),
                "full": field("full marks", b), "full_ja": field("満点の条件", bj),
                "finding": field("finding", b), "finding_ja": field("指摘", bj),
                "fix": field("fix", b), "fix_ja": field("修正", bj)}

    # The score of a harness with one finding of each worklist rule, by the published method: each
    # category loses its weights, the overall is the integer mean, capped at Safety while a high
    # Safety finding is open (assess.rs, overall_of).
    work = [rule(r) for r in WORKLIST]
    if cats[0][0] != "Safety":
        sys.exit("RUBRIC.md no longer starts with Safety; the assess scene cannot be derived.")

    # A freshly built harness has no tasks yet, so Board health reads n/a and is left out of the mean.
    na = next(i for i, (n, _) in enumerate(cats) if n == "Board health")

    def scores(items: list[dict]) -> tuple[list[int], int]:
        per = [max(0, 100 - sum(w["weight"] for w in items if w["id"] in ids)) for _, ids in cats]
        mean = (sum(per) - per[na]) // (len(per) - 1)
        capped = any(w["id"] in cats[0][1] and w["severity"] == "high" for w in items)
        return per, min(mean, per[0]) if capped else mean

    per, overall = scores(work)
    # Where the shipped reviewer states its tools: the place the first finding points at.
    seat = (check_numbers.ASSETS / "agents/reviewer.md").read_text(encoding="utf-8").splitlines()
    work[0]["line"] = next(i for i, x in enumerate(seat, 1) if x.startswith("tools:"))
    front = {k: v for k, _, v in (x.partition(": ") for x in seat[1:12])}
    for w in work:
        w["after"] = scores([x for x in work if x is not w])[1]
    return {"worklist": work, "overall": overall,
            # The reviewer as shipped: what the two fixes restore.
            "seat": {"tools": front["tools"], "denied": front["disallowedTools"], "model": front["model"]},
            "steps": [scores([w for w in work if w["id"].startswith("COST")])[1], scores([])[1]],
            "scores": [{"name": n, "name_ja": nj, "score": None if i == na else s,
                        "findings": sum(w["id"] in ids for w in work)}
                       for i, ((n, ids), (nj, _), s) in enumerate(zip(cats, cats_ja, per))]}


def derive() -> dict:
    return {"rubric": rubric()}


def block(f: dict, lang: str) -> str:
    r = f["rubric"]
    ids = ", ".join(x["id"] for x in r["worklist"])
    path = [r["overall"], *r["steps"]]
    if lang == "ja":
        lines = [f"- score: レビュアーの編集権限と未指定のモデルを直す例。{ids}。総合は "
                 + " から ".join(str(x) for x in path) + " へ"]
    else:
        lines = [f"- score scene: a reviewer that may edit and pins no model, then fixed: {ids}; overall "
                 + " to ".join(str(x) for x in path)]
    return "\n".join([BEGIN, *lines, END])


def main(argv: list[str]) -> int:
    f = derive()
    want_json = json.dumps(f, indent=2, ensure_ascii=False) + "\n"
    outputs = [(FIGURES, FIGURES.read_text(encoding="utf-8") if FIGURES.is_file() else "", want_json)]
    for lang, path in SCRIPTS.items():
        text = path.read_text(encoding="utf-8")
        if BEGIN not in text or END not in text:
            sys.exit(f"{path.name} has no figures block; add the begin/end markers back.")
        want = re.sub(re.escape(BEGIN) + r".*?" + re.escape(END), lambda _: block(f, lang), text,
                      flags=re.S)
        outputs.append((path, text, want))
    if "--check" in argv:
        stale = [p.name for p, have, want in outputs if have != want]
        if stale:
            print(f"  FAIL  stale: {', '.join(stale)} - run derive_figures.py, then re-render")
            return 1
        print("  ok    intro figures match the repository")
        return 0
    for p, have, want in outputs:
        if have != want:
            p.write_text(want, encoding="utf-8", newline="\n")
    print(want_json, end="")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
