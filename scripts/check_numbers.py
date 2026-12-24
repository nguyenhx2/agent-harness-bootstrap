#!/usr/bin/env python3
"""Assert the figures quoted in the docs match reality.

"No invented numbers" is a contributing rule. A rule nobody checks drifts: the session-tax figure has
been wrong in two files at once, the read-path reduction was quoted after it had moved, and FLOWS.md
carried "four unconditional rules, seven path-scoped, 77%" long after the answer was 6, 8 and 66%.

Reality here means two things:
  - the percentages that benchmark.py computes, and
  - the artifact counts you get by listing the assets directory.

Both are derived, never typed. Exits non-zero on a contradiction.

    python scripts/check_numbers.py
"""

from __future__ import annotations

import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "harness-bootstrap/assets/claude"

# Scan every document, not a hand-maintained list: the last stale figure survived precisely because
# the file holding it was not on the list.
SKIP_PARTS = {".git", "node_modules", ".eval-workdir", "dist", "baseline", "assets", "worktrees"}

WORD = {"one": 1, "two": 2, "three": 3, "four": 4, "five": 5, "six": 6, "seven": 7,
        "eight": 8, "nine": 9, "ten": 10, "eleven": 11, "twelve": 12, "thirteen": 13,
        "fourteen": 14, "fifteen": 15, "sixteen": 16}
NUM = r"(\d+|" + "|".join(WORD) + r")"


def as_int(tok: str) -> int:
    return int(tok) if tok.isdigit() else WORD[tok.lower()]


def _const(rel: str, name: str) -> int:
    """Read a module-level integer constant that its own script asserts against reality.

    Most of these suites generate cases at run time, so a static scan of the source undercounts.
    The pattern used here instead: the script declares the number, fails loudly if the real count
    differs, and this reads the declaration. That makes the constant as trustworthy as a run.
    """
    m = re.search(rf'^{name}\s*=\s*(\d+)',
                  (ROOT / rel).read_text(encoding="utf-8"), re.M)
    if not m:
        sys.exit(f"{rel} no longer defines {name}, so its published figure cannot be policed.")
    return int(m.group(1))


def spec_sections() -> tuple[int, int]:
    """spec-builder's spec set: (core sections always written, optional sections). -> (6, 8) today.

    A section is optional exactly when its manifest entry carries a `when` flag; everything else is
    written on every run. `docs/specs/README.md` is the folder's index rather than a numbered
    section, so it is excluded from the core count - the published claim is "6 core sections", and
    there are seven unconditional entries.

    Derived because it had already drifted: the README said eight optional, while docs/FLOWS.md,
    the presentation outline and the deck in three languages all said nine. Nothing checked it, so
    nothing caught it.
    """
    entries = json.loads((ROOT / "spec-builder/assets/manifest.json").read_text(encoding="utf-8"))
    if isinstance(entries, dict):
        entries = entries.get("files", [])
    core = optional = 0
    for e in entries:
        dest = str(e.get("dest", ""))
        if "docs/specs/" not in dest or dest.endswith("/README.md"):
            continue
        if e.get("when"):
            optional += 1
        else:
            core += 1
    return core, optional


def roster_range() -> tuple[int, int]:
    counts = roster_counts()
    return min(counts.values()), max(counts.values())


def roster_counts() -> dict[frozenset, int]:
    """How many of the shipped agent seats a single run can install, at least and at most.

    "Tailored, not comprehensive" is the claim the README makes about the roster, and a range
    is the honest way to state it. It is computed with the scaffolder's OWN `wanted()` over
    every combination of the flags that gate an agent, so it cannot drift from what a real run
    would install: re-implementing the selection rule here would just create a second answer.
    dev-agent is a template instantiated per module, not a seat, and is excluded.

    Only flag sets the scaffolder would accept are counted, and each is counted as the scaffolder
    acts on it: `validate_flags` refuses a contradictory set (a code-only flag with no code
    purpose, `unit` without `tests`), and `effective_flags` adds the default purpose, the derived
    `checker` and the merged reviewer. Counting raw combinations would report a zero-seat
    minimum - the empty set with no purpose at all, which no real run can produce.
    """
    import itertools

    sys.path.insert(0, str(ROOT / "harness-bootstrap" / "scripts"))
    import scaffold  # noqa: E402

    manifest = json.loads((ROOT / "harness-bootstrap/assets/manifest.json")
                          .read_text(encoding="utf-8"))
    entries = manifest if isinstance(manifest, list) else manifest.get(
        "files", manifest.get("items", []))
    agents = [e for e in entries
              if "agents/" in str(e.get("dest", ""))
              and pathlib.Path(str(e.get("dest"))).stem != "dev-agent"]

    derived = getattr(scaffold, "DERIVED_FLAGS", set())
    gating = sorted({f for e in agents
                     for f in (e.get("when") or []) + (e.get("when_any") or [])
                     + (e.get("when_not") or [])} - derived)
    counts: dict[frozenset, int] = {}
    for r in range(len(gating) + 1):
        for combo in itertools.combinations(gating, r):
            raw = set(combo) | {"posix"}  # exactly one OS flag is mandatory; it gates no seat
            if scaffold.validate_flags(raw):
                continue
            flags = scaffold.effective_flags(raw)
            counts[frozenset(raw)] = sum(1 for e in agents if scaffold.wanted(e, flags))
    return counts


def flag_sync() -> list[str]:
    """The flag set must be identical in the four places that claim to agree.

    scaffold.py says of KNOWN_FLAGS: "Keep in sync with assets/manifest.json's schema comment,
    SKILL.md, and reference/intake.md - the auditors check all four agree." No auditor did. The
    only other reader of KNOWN_FLAGS was build_wiki.py, which renders the set and never compares
    it, so the sentence described a control that did not exist.

    The failure it lets through is silent both ways: a flag in KNOWN_FLAGS but not in intake.md is
    a capability no questionnaire can reach, and a flag documented in SKILL.md but not in
    KNOWN_FLAGS is a scaffolder error the user meets at the worst possible moment.

    Each source is parsed for bare flag tokens rather than for its prose, because the four are
    written in four different shapes: a Python set, a JSON comment string, and two markdown
    sentences with backticks.
    """
    scaffold = (ROOT / "harness-bootstrap/scripts/scaffold.py").read_text(encoding="utf-8")
    m = re.search(r"KNOWN_FLAGS = \{(.*?)\}", scaffold, re.S)
    if not m:
        return ["scaffold.py no longer defines KNOWN_FLAGS, so the flag set cannot be policed"]
    # [a-z0-9_]+, not [a-z_]+: an earlier version of this dropped `e2e` on the floor because the
    # digit did not match, so one real flag was silently exempt from the very check meant to
    # cover all of them.
    truth = sorted(set(re.findall(r'"([a-z0-9_]+)"', m.group(1))))

    manifest = json.loads((ROOT / "harness-bootstrap/assets/manifest.json")
                          .read_text(encoding="utf-8"))
    comment = manifest.get("_comment", "") if isinstance(manifest, dict) else ""

    skill = (ROOT / "harness-bootstrap/SKILL.md").read_text(encoding="utf-8")
    intake = (ROOT / "harness-bootstrap/reference/intake.md").read_text(encoding="utf-8")

    def window(text: str, anchor: str, span: int, end: str = "") -> str:
        # Asides in parentheses are dropped: "(needs ci)" beside another flag is not `ci` on the
        # list, and it used to stand in for a flag that had gone missing from it.
        # `end` closes the list where the prose after it names flags again.
        i = text.find(anchor)
        if i == -1:
            return ""
        found = text[i:i + span]
        return re.sub(r"\([^()]*\)", "", found.split(end)[0] if end else found)

    # Each source states the set once, in its own shape. Search the enumeration rather than the
    # whole file: a flag mentioned in passing elsewhere is not the same as being on the list.
    sources = {
        "manifest.json _comment": window(comment, "Flags:", 1000),
        "SKILL.md": window(skill, "Flags gate conditional assets", 800,
                           end="The scaffolder refuses"),
        "intake.md": window(intake, "Flags are exactly:", 600),
    }

    problems = []
    for name, text in sources.items():
        if not text:
            problems.append(f"{name} no longer contains its flag enumeration, so it cannot be "
                            f"compared - fix the anchor in flag_sync() or restore the list")
            continue
        # Word-boundary search, so `db` does not count as found inside `db_engineer`.
        missing = [f for f in truth if not re.search(rf"(?<![a-z0-9_]){re.escape(f)}(?![a-z0-9_])",
                                                     text)]
        if missing:
            problems.append(f"{name} is missing flag(s) KNOWN_FLAGS has: {', '.join(missing)}")
    return problems


def _cap() -> dict:
    return json.loads((ROOT / "docs/assets/CAPTURED.json").read_text(encoding="utf-8"))


def context_figures() -> dict[str, int]:
    """Session-start and first-touch context of the default profile, now and at v1.23.0."""
    r = subprocess.run([sys.executable, str(ROOT / "scripts/measure_context.py"), "--json"],
                       capture_output=True, text=True, encoding="utf-8", errors="replace",
                       cwd=ROOT)
    if r.returncode != 0:
        sys.exit(f"measure_context failed ({r.returncode}):\n{r.stderr}")
    now = json.loads(r.stdout)["profiles"]["default"]
    before = json.loads((ROOT / "benchmark/results/context-v1.23.0.json")
                        .read_text(encoding="utf-8"))["profiles"]["default"]
    b, a = before["session_start"]["tokens"], now["session_start"]["tokens"]
    return {"ctx_start_tokens": a, "ctx_start_bytes": now["session_start"]["bytes"],
            "ctx_touch_tokens": now["first_touch"]["tokens"],
            "ctx_start_tokens_before": b,
            "ctx_start_pct": round((b - a) / b * 100)}


def canonical() -> dict[str, int]:
    r = subprocess.run([sys.executable, str(ROOT / "benchmark/benchmark.py"), "--json",
                        "--count-guardrails"],   # firing them is the benchmark step's job, not this one's
                       capture_output=True, text=True, encoding="utf-8", errors="replace",
                       cwd=ROOT)
    if r.returncode != 0:
        sys.exit(f"benchmark failed:\n{r.stderr}")
    d = json.loads(r.stdout)
    if not d["guardrails"]:
        sys.exit(f"benchmark counted no guardrail case:\n{r.stderr}")
    old, new, tax = d["old"], d["new"], d["session_tax"]

    def pct(a: int, b: int) -> int:
        return round((a - b) / a * 100)

    scoped, always = tax["scoped_bytes"], tax["always_bytes"]
    ctx = context_figures()

    # Counted from the filesystem, not from anyone's memory.
    agents = sorted(p.stem for p in (ASSETS / "agents").glob("*.md"))
    return {
        "read_pct": pct(old["read_bytes"], new["read_bytes"]),
        "write_pct": pct(old["write_bytes"], new["write_bytes"]),
        "read_files_pct": pct(old["read_files"], new["read_files"]),
        # Exact "after" byte figures, counted from disk. These drifted silently once (83,339 lingered
        # in four files after the read path grew to 85,641) because only the percentages were guarded.
        "read_bytes_after": new["read_bytes"],
        "write_bytes_after": new["write_bytes"],
        "tax_pct": round(scoped / (scoped + always) * 100),
        # What a generated harness loads (default profile), measured by scripts/measure_context.py.
        # The "before" is frozen in benchmark/results/context-v1.23.0.json, the same provenance
        # pattern as RENDERED.json and CAPTURED.json.
        **ctx,
        "unconditional_rules": len(tax["always_files"]),
        "scoped_rules": len(tax["scoped_files"]),
        "rules": len(tax["always_files"]) + len(tax["scoped_files"]),
        # dev-agent.md is a template instantiated per domain, not a shipped agent.
        "agents": len([a for a in agents if a != "dev-agent"]),
        "commands": len(list((ASSETS / "commands").glob("*.md"))),
        "hooks": len({p.stem for p in (ASSETS / "hooks").glob("*.*")
                      if p.suffix in (".sh", ".ps1")}),
        # The eval case count, derived from the eval file itself - the "N/N" badge in the deck and
        # the intro videos bakes it, and it drifted twice before this check existed.
        # Most eval cases are generated at run time, so counting them by scanning the source
        # undercounts. The eval declares CASES_PER_FLAVOR and asserts it against the real count
        # on every run, which makes the constant safe to read here.
        "eval_cases": int(re.search(r'^CASES_PER_FLAVOR\s*=\s*(\d+)',
                                    (ROOT / "eval/guardrail_eval.py").read_text(encoding="utf-8"),
                                    re.M).group(1)),
        # The same total split by intent, and the port adapter's own suite. All three are quoted
        # in the deck outline, all three are asserted against reality by the script that owns
        # them, and all three drifted unnoticed: the outline claimed "15 must-block, 25 must-allow"
        # beside a "107/107" that the split does not add up to, and "5/5" for a suite of 18.
        "eval_block": _const("eval/guardrail_eval.py", "MUST_BLOCK_PER_FLAVOR"),
        "eval_allow": _const("eval/guardrail_eval.py", "MUST_ALLOW_PER_FLAVOR"),
        # Both flavors run, so the published figure is per-flavor x 2.
        "adapter_cases": 2 * _const("harness-bootstrap/scripts/port.py", "CHECKS_PER_FLAVOR"),
        # Baseline A replays only the hook suite's must-block payloads, which is a SUBSET of
        # eval_block: the rest of the eval covers scaffold, ledger and toggle behaviour, which
        # is not a safety win to count here. Two different true numbers, so two keys - a single
        # "N must-block" rule would have to call one of them wrong.
        "bench_block": d["guardrails"]["cases"],
        # The tailored-roster claim: how few and how many seats a run can install.
        "roster_min": roster_range()[0],
        "roster_max": roster_range()[1],
        # spec-builder's selective section set, straight off its manifest. This figure was NOT
        # derived until it had already drifted: the README said "up to eight optional" while
        # docs/FLOWS.md, the outline and the deck (in all three languages) said nine. The manifest
        # is the only thing that knows - a section is optional exactly when its entry carries a
        # `when` flag - so it is counted here rather than remembered. `docs/specs/README.md` is the
        # index, not a section, which is why the core count published is one lower than the number
        # of unconditional entries.
        "spec_optional": spec_sections()[1],
        "spec_core": spec_sections()[0],
        # The scanned-PDF threshold spec-builder's router applies (a page under this many
        # extracted characters routes to vision). Quoted on the README (both languages), the
        # wiki FAQ and two reference files; derived here from the constant so a retuned
        # threshold cannot leave four documents quoting the old number.
        # What the harness-view UI screenshots actually show, recorded at capture time by
        # the app's HV_DEV_SNAPSHOT retake. The captions beside those screenshots quote
        # these figures, and a caption that quotes a number the picture does not show is
        # the same lie as a stale badge - just harder to see.
        "cap_nodes": _cap()["nodes"],
        "cap_edges": _cap()["edges"],
        "cap_score": _cap()["score"],
        "scan_chars": int(re.search(
            r"^TEXT_LAYER_MIN_CHARS_PER_PAGE\s*=\s*(\d+)",
            (ROOT / "spec-builder/scripts/route_sources.py").read_text(encoding="utf-8"),
            re.M).group(1)),
        # The published version. Not an artifact count, but the same failure class: a figure
        # written by hand into a user-facing page that nothing re-reads on the way past. The
        # install snippets now name the UNVERSIONED archive the release also attaches, which
        # takes them out of this entirely; the badge cannot avoid naming a number, so it is
        # checked. validate_release.py already asserts CHANGELOG and SKILL.md agree, which
        # makes either one safe to read here.
        "version": re.search(r"^## v(\d+\.\d+\.\d+)",
                             (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"),
                             re.M).group(1),
    }


# Checked in every document. These phrasings have exactly one meaning in this repo.
CHECKS = [
    # These live in markdown table rows, so the pattern has to cross the '|' cell separators. An
    # earlier version excluded '|' and therefore matched nothing: the check looked green and was
    # dead. Every pattern here is exercised by the self-test at the bottom of this file.
    # "bytes" is load-bearing. "Read path (files read) ... -71%" is a DIFFERENT metric that is also
    # correct, and an earlier pattern conflated the two and reported a false mismatch.
    ("read-path reduction",   r"[Rr]ead path \(bytes[^\n]*?[-−](\d\d)%|[Bb]ytes the model must read[^\n]*?[-−](\d\d)%", "read_pct"),
    ("write-path reduction",  r"[Ww]rite path \(bytes[^\n]*?[-−](\d\d)%|[Bb]ytes the model must write[^\n]*?[-−](\d\d)%", "write_pct"),
    ("read-path files",       r"[Rr]ead path \(files[^\n]*?[-−](\d\d)%", "read_files_pct"),
    # The emphasis blanking above turns '**63%**' into '  63%  ', so every one of these
    # tolerates the run of spaces it leaves behind rather than demanding a tight phrase.
    ("session tax",           rf"{NUM}% *of (?:the )?rule content", "tax_pct"),
    ("rule content kept out", r"[Rr]ule content kept out[^\n]*?\b(\d\d)%", "tax_pct"),
    # Same figure, stated as a label under a big number instead of in a sentence. The landing
    # pages and the Japanese README both write it this way and neither was ever checked.
    ("session tax (label)",   r"\b(\d\d)%[\s\S]{0,140}?of rule content stays out", "tax_pct"),
    ("session tax (ja label)", r"\b(\d\d)%[\s\S]{0,160}?既定セッションから外れるルール本文", "tax_pct"),
    ("session tax (ja prose)", r"ルール本文の[^\n]{0,8}?(\d\d)%", "tax_pct"),
    # Both word orders. "6 rules unconditional" sat in the deck outline while the count was 7,
    # because only "N unconditional rules" was ever matched.
    # The router's scanned-PDF threshold, in every phrasing a document states it: EN prose
    # ("under 80 characters a/per page"), the reference's "fewer than 80 characters", the
    # heading form "80-chars-per-page", and the Japanese "80文字未満".
    # \s+ everywhere a space appears, because the first version demanded single spaces and
    # both the README and the FAQ wrap this phrase across a line break - the gate was born
    # dead and only the mutation test noticed.
    ("scanned-pdf threshold", r"under\s+(\d+)\s+characters\s+(?:a|per)\s+page"
                              r"|fewer\s+than\s+(\d+)\s+[a-z ]*characters"
                              r"|(\d+)-chars-per-page"
                              r"|(\d+)文字未満", "scan_chars"),
    # The screenshot captions. EN prose and the two Japanese phrasings; the site pages
    # carry their own variants below in MEDIA_CHECKS.
    ("captured nodes",        r"(\d+) nodes, \d+ edges", "cap_nodes"),
    ("captured edges",        r"\d+ nodes, (\d+) edges", "cap_edges"),
    ("captured score",        r"scored (\d+)/100", "cap_score"),
    ("captured nodes (ja)",   r"ノード (\d+)、エッジ", "cap_nodes"),
    ("captured edges (ja)",   r"ノード \d+、エッジ (\d+)", "cap_edges"),
    ("captured score (ja)",   r"採点は (\d+)/100", "cap_score"),
    ("unconditional rules",   rf"{NUM} unconditional rules?\b", "unconditional_rules"),
    ("unconditional rules (reversed)", r"\b(\d+) +rules? +unconditional\b", "unconditional_rules"),
    ("path-scoped rules",     rf"{NUM} (?:of \d+ (?:rules are )?)?path-scoped", "scoped_rules"),
    # The roster range behind "tailored, not comprehensive". Both ends are checked, because a
    # claim that the build is smaller than the catalogue is only worth making if it is true.
    ("roster range low",      r"\b(\d+) to \d+ of (?:the |them|its )?\d* ?(?:seat|agent)s?\b", "roster_min"),
    ("roster range high",     r"\b\d+ to (\d+) of (?:the |them|its )?\d* ?(?:seat|agent)s?\b", "roster_max"),
    # spec-builder's selective set. The optional half is the one that drifted - the README said
    # eight while FLOWS, the outline and the deck in three languages all said nine - but both
    # halves are checked, because a claim about a "core" is only worth making if the core is real.
    ("spec optional",         r"up to (\d+) optional", "spec_optional"),
    # Anchored to the optional clause it sits beside. A bare `(\d+)[- ]core` matched "3-core" in a
    # vendored third-party skill's docs, which is a different subject entirely.
    ("spec core",             r"(\d+)(?:-file)? core[^.]{0,40}?up to \d+ optional", "spec_core"),
]

# A cheap plain-substring pre-check before each CHECKS regex: every pattern above requires one of
# these literal (lowercased) phrases to appear, so if none is present the regex cannot match and
# running it is wasted work. Each entry is a SAFE SUPERSET of what its pattern needs - never
# narrower - so this can only skip a file the regex would have skipped anyway. Most documents in a
# repo do not mention "path-scoped" or "unconditional rule" at all; on a doc-heavy tree this avoids
# firing all 7 regexes against every file's full text. Names not listed here always run the regex.
REQUIRED_SUBSTR: dict[str, tuple[str, ...]] = {
    "read-path reduction":   ("read path (bytes", "the model must read"),
    "write-path reduction":  ("write path (bytes", "the model must write"),
    "read-path files":       ("read path (files",),
    "session tax":           ("rule content",),
    "rule content kept out": ("rule content kept out",),
    "session tax (label)":   ("rule content stays out",),
    "session tax (ja label)": ("ルール本文",),
    "session tax (ja prose)": ("ルール本文",),
    # "characters" alone, not "characters a page": the phrase wraps across a line break in
    # the README, and a pre-filter narrower than its regex silently disables the check for
    # exactly that file - the contract above says SAFE SUPERSET, and this one was not.
    "scanned-pdf threshold": ("characters", "-chars-per-page", "文字未満"),
    "captured nodes":         ("nodes,",),
    "captured edges":         ("nodes,",),
    "captured score":         ("scored",),
    "captured nodes (ja)":    ("ノード",),
    "captured edges (ja)":    ("ノード",),
    "captured score (ja)":    ("採点",),
    "unconditional rules":   ("unconditional rule",),
    "unconditional rules (reversed)": ("rules unconditional", "rule unconditional"),
    "path-scoped rules":     ("path-scoped",),
}

# Counts of the shipped artifact set, checked only in the two files that describe it. Elsewhere the
# same words carry different claims - "5-6 agents" is a preset size, "the two rules that matter" is a
# heading - and a checker that flags those is a checker people learn to ignore.
# PRESENTATION-OUTLINE.md is the deck's script and restates every asset count. It was outside
# this set, so it still said "15 rules" and "6 rules unconditional" after both had moved.
COUNT_FILES = {"README.md", "README.ja.md", "CHANGELOG.md", "docs/PRESENTATION-OUTLINE.md"}

# The Japanese phrasings of the same four counts. The English patterns key on "23 hooks" and so
# walked straight past site/index.ja.html ("23 のフック") and the deck's Japanese strings ("23フック")
# while the real count moved on: a gate that cannot read a language says nothing about it.
# Two word orders occur, number first ("23 のフック", "23フック") and noun first, as the video
# copies write it ("フック10"). Two details keep these from crying wolf:
#   - the number needs two or more digits in either order, because "終了コード 2 のフック" is an
#     exit code, "1コマンド" is a singular and "エージェント1名" is one agent, none of them a count; and
#   - "つの" is not an accepted joiner, because "2つのコマンド" counts something else (the two
#     commands the intro names), not the shipped set.
_JA_NUM = r"(?<![\d,.])(\d{2,3}) ?(?:の|個の)?"
JA_COUNT_CHECKS = [
    ("hook count (ja)",         _JA_NUM + r"(?:ブロッキング)?フック", "hooks"),
    ("hook count (ja, noun first)", r"フック ?(\d{2,3})(?!\d)", "hooks"),
    ("command count (ja)",      _JA_NUM + r"コマンド", "commands"),
    ("command count (ja, noun first)", r"コマンド(\d{2,3})(?!\d)", "commands"),
    ("agent count (ja)",        _JA_NUM + r"エージェント", "agents"),
    ("agent count (ja, noun first)", r"エージェント(\d{2,3})(?!\d)", "agents"),
    ("agent count (ja, seats)", r"エージェント (\d{1,3}) 体(?!のうち)", "agents"),
    ("rule count (ja)",         _JA_NUM + r"ルール", "rules"),
    # The roster range in Japanese: "18体のうち3〜17体". The English range pattern needs "to" and
    # "seats", so a Japanese figure that carried one was never read at all.
    ("roster total (ja)",       r"(\d+) ?体のうち", "agents"),
    ("roster range low (ja)",   r"体のうち ?(\d+)(?:〜|~|から)\d+ ?体", "roster_min"),
    ("roster range high (ja)",  r"体のうち ?\d+(?:〜|~|から)(\d+) ?体", "roster_max"),
]
COUNT_CHECKS = [
    ("agent count",   rf"{NUM} agents,", "agents"),
    ("rule count",    rf"{NUM} rules(?:,| -)", "rules"),
    ("command count", rf"{NUM} (?:slash )?commands,", "commands"),
    ("hook count",    rf"{NUM} (?:blocking )?hooks", "hooks"),
    # The shields badges in both READMEs. README.ja.md read "hooks-26" for a release after the
    # count reached 27: the URL has no word the prose patterns key on, and its alt text put the
    # noun first with a space ("フック 26 本"), which the noun-first pattern did not allow.
    ("hook badge",    r"badge/hooks-(\d+)-", "hooks"),
    ("agent badge",   r"badge/agents-(\d+)%20", "agents"),
] + [c for c in JA_COUNT_CHECKS]

# The exact "after" byte figure that follows the known baseline constant in a before|after row. The
# token columns are prefixed "~" and so are not captured; the detail-table rows do not carry the
# baseline constant and so are covered by the summary rows instead.
# The presentation deck and the landing pages bake several counts as display text. They are
# not markdown, so the .md walk never sees them - and they drifted on every release until this list
# existed. English phrasings only: every baked stat has an EN variant, and the VI/JA strings are
# edited in the same pass.
#
# The Manim clip sources and their HTML twins (video/src, video/html) used to be scanned here. They
# were retired with the clips, 01 to 06 in v1.21.0 and 07 in v1.21.1. The one remaining clip, the
# narrated intro, is scripted in markdown (video/intro/SCRIPT.md, SCRIPT.ja.md), so the markdown
# walk already reads it.
# index.html is the GitHub Pages landing page. It bakes the same artifact counts as the deck and
# is the first thing a visitor reads, so it is policed the same way. Its Japanese twin is a
# translation of the checked English source.
# The landing pages moved into site/ when the page became a Vite build (the served
# index.html is produced by CI from these sources). The gate follows the SOURCES,
# because the built output is never committed and a gate on an uncommitted file is
# a gate on nothing.
MEDIA_FILES = ["presentation/index.html", "site/index.html", "site/index.ja.html"]
# The figures bake the same numbers as the prose and nothing was reading them: the roster
# range and the session-tax percentage both appear inside docs/assets/*.svg.
MEDIA_GLOBS = ["docs/assets/*.svg"]
MEDIA_CHECKS = [
    ("media command count", r"(\d+) commands\b", "commands"),
    ("media hook count",    r"(\d+) (?:blocking )?hooks\b", "hooks"),
    ("media agent count",   r"(\d+) agents\b", "agents"),
    # The deck and the figures quote the roster range too, so it is policed on both paths:
    # the markdown walk covers the READMEs, this covers the deck and docs/assets/*.svg.
    ("media roster low",    r"\b(\d+) to \d+ of (?:the |them|its )?\d* ?(?:seat|agent)s?\b", "roster_min"),
    ("media roster high",   r"\b\d+ to (\d+) of (?:the |them|its )?\d* ?(?:seat|agent)s?\b", "roster_max"),
    # The deck states the spec set in all three languages. Vietnamese and Japanese need their own
    # patterns: neither phrases it with the word "optional", and the figure drifted in all three
    # at once precisely because nothing was reading any of them.
    ("media spec optional",      r"up to (\d+) optional", "spec_optional"),
    ("media spec optional (vi)", r"tối đa (\d+) mục tuỳ chọn", "spec_optional"),
    ("media spec optional (ja)", r"最大(\d+)セクションは任意", "spec_optional"),
    # The landing pages state the session tax as a big number over a label, and nothing read
    # it: both index.html and index.ja.html said 63% against a real 64% for several releases.
    ("media session tax",    r"\b(\d\d)%[\s\S]{0,140}?of rule content stays out", "tax_pct"),
    ("media session tax ja", r"\b(\d\d)%[\s\S]{0,160}?既定セッションから外れるルール本文", "tax_pct"),
    ("media session tax en", r"\b(\d\d)% *of (?:the )?rule content", "tax_pct"),
    ("media session tax ja prose", r"ルール本文の[^\n]{0,8}?(\d\d)%", "tax_pct"),
    # The screenshot captions on the landing pages quote the assess score shown in the
    # picture; the picture's own provenance lives in docs/assets/CAPTURED.json.
    ("media captured score",    r"harness (\d+)/100", "cap_score"),
    ("media captured score ja", r"(\d+)/100 と採点", "cap_score"),
] + [("media " + n, pat, key) for n, pat, key in JA_COUNT_CHECKS]
# "N/N" pairs (the eval badge). Only equal pairs are claims; 04/05-style dates are not, and a pair
# far from the canonical count (a video timestamp, a score in an example) is not either.
# The optional spaces matter. A clip rendered the eval result as "26 / 26" and this regex,
# which demanded a tight slash, walked past it for four releases while the suite grew to 107.
# ASCII, because a Japanese letter is a word character: "589/589と" has no \b after the number.
EVAL_PAIR = re.compile(r"\b(\d{1,4}) ?/ ?(\d{1,4})\b", re.ASCII)


def stale_pair(a: int, b: int, cases: int) -> bool:
    """An equal pair of another size, or a pair of which only one half was brought up to date."""
    return (a not in (cases, 2 * cases)) if a == b else cases in (a, b)

# The guardrail-eval shields badge, whose numbers are a direct claim about the suite.
# It needs its own check because the prose rule above only looks at EQUAL pairs, to
# avoid matching a must-block/must-allow split. A badge reading "38/40" is unequal, so
# it slipped through for several releases while also implying the suite was failing.
EVAL_BADGE = re.compile(r"guardrail(?:%20|\s)eval-(\d{1,3})/(\d{1,3})", re.I)

# The eval total split by intent, and the size of the suite it is a split of. These are quoted
# only where the suite is described, so they are checked only there: CHANGELOG entries state what
# was true at their release and must not be rewritten, and benchmark/RESULTS.md quotes the hook
# subset instead (see bench_block). Every one of these drifted at once - the deck claimed
# "15 must-block, 25 must-allow" beside a 107/107 the pair does not add up to, and eval/README.md
# claimed a split summing to 69 - because the prose rule below only inspects EQUAL pairs.
SPLIT_FILES = {"docs/PRESENTATION-OUTLINE.md", "docs/ASSESSMENT.md", "eval/README.md",
               "docs/tools/claude-code.md", "README.md", "README.ja.md"}
SPLIT_CHECKS = [
    ("must-block split", r"(\d+) must-block", "eval_block"),
    ("must-allow split", r"(\d+) must-allow", "eval_allow"),
    ("blocked split",    r"\((\d+) blocked,", "eval_block"),
    ("allowed split",    r"(\d+) allowed\)", "eval_allow"),
    ("payload total",    r"(?:fires|\() ?(\d+) payloads", "eval_cases"),
]
# Baseline A's own subset, stated only in the benchmark write-up.
BENCH_FILES = {"benchmark/RESULTS.md"}
BENCH_CHECKS = [
    ("baseline block count", r"(\d+) must-block payloads", "bench_block"),
    ("eval cases per flavor", r"(\d+) cases per flavor", "eval_cases"),
]
# The port adapter's self-test result. It needs its own rule because the prose pair rule below
# deliberately EXCLUDES any pair whose context mentions an adapter or a self-test - which is why
# "5/5" survived in three places while the suite grew to 18.
ADAPTER_PAIR = re.compile(r"\b(\d{1,3}) ?/ ?(\d{1,3})\b")

# The version badge on the landing pages. Only the badge uses this markup, so the pattern needs no
# context words - and matching the markup rather than the label covers the Japanese page too,
# which carries the same badge with a translated caption.
VERSION_BADGE = re.compile(r"<b>v(\d+\.\d+\.\d+)</b>")

BYTE_CHECKS = [
    ("read-path after bytes",  r"234,196\s*\|\s*([\d,]{4,})", "read_bytes_after"),
    ("write-path after bytes", r"95,064\s*\|\s*([\d,]{4,})",  "write_bytes_after"),
    # Context a generated harness loads (scripts/measure_context.py). Tokens are compared with the
    # commas stripped, like the byte figures.
    ("context at session start",
     r"[Ss]ession start[^\n|]{0,40}?\|?[^\n]{0,40}?~?([\d,]{4,6}) tokens", "ctx_start_tokens"),
    ("context at first source touch",
     r"[Ff]irst source touch[^\n]{0,60}?~?([\d,]{4,6}) tokens", "ctx_touch_tokens"),
    ("session start before",
     r"v1\.23\.0[^\n]{0,60}?~?([\d,]{4,6}) tokens at session start", "ctx_start_tokens_before"),
    ("session start reduction",
     r"[Ss]ession start[^\n]{0,80}?[-\u2212](\d\d)%", "ctx_start_pct"),
]


def as_bytes(tok: str) -> int:
    return int(tok.replace(",", ""))


def live_part(text: str, historical: bool) -> str:
    """What the byte figures are compared in. A CHANGELOG's released entries state what THAT release
    loaded, so only its newest entry is live; every other file is live in full."""
    if not historical:
        return text
    heads = [m.start() for m in re.finditer(r"^## \[", text, re.M)]
    return text[:heads[1]] if len(heads) > 1 else text


def self_test(c: dict[str, int]) -> list[str]:
    """A pattern that matches nothing looks identical to a pattern that finds no problems: green,
    and useless. One of these was dead for its whole life. So every pattern must prove it can still
    fire, by matching a line built from the canonical values."""
    n = c["eval_cases"]
    for text, stale in ((f"{n - 2}/{n - 2}と", True), (f"{n}/{n - 2}。", True), (f"{2 * n - 4}/{2 * n - 4}", True), (f"{n}/{n}と", False)):
        m = EVAL_PAIR.search(text)
        if m is None or stale_pair(int(m[1]), int(m[2]), n) is not stale:
            return [f"eval badge: {text!r} is not judged {'stale' if stale else 'true'}"]
    lines = {
        "read-path reduction":   "| Read path (bytes the model must pull into context) | 234,196 | 83,339 | -{read_pct}% |",
        "write-path reduction":  "| Write path (bytes the model must author) | 95,064 | 14,595 | -{write_pct}% |",
        "read-path files":       "| Read path (files read) | 24 | 7 | -{read_files_pct}% |",
        "session tax":           "keeping {tax_pct}% of rule content out of the default session",
        "rule content kept out": "| Rule content kept out of the default session | - | 49,394 of 74,697 B | **{tax_pct}%** |",
        # The bolded form is the one that mattered: this probe carries the '  ' the emphasis
        # blanking leaves behind, so it proves the pattern survives a headline number.
        "session tax (label)":   '<div class="big">{tax_pct}%</div>\n'
                                 '<div class="lab">of rule content stays out of the session</div>',
        "session tax (ja label)": '<div class="big">{tax_pct}%</div>\n'
                                  '<div class="lab">既定セッションから外れるルール本文の割合。</div>',
        "session tax (ja prose)": "ルール本文の  {tax_pct}%  が既定セッションの外に出る",
        "scanned-pdf threshold": "a scan (under {scan_chars} characters a page) routes to vision",
        "captured nodes":         "{cap_nodes} nodes, {cap_edges} edges, scored {cap_score}/100",
        "captured edges":         "{cap_nodes} nodes, {cap_edges} edges, scored {cap_score}/100",
        "captured score":         "{cap_nodes} nodes, {cap_edges} edges, scored {cap_score}/100",
        "captured nodes (ja)":    "ノード {cap_nodes}、エッジ {cap_edges}",
        "captured edges (ja)":    "ノード {cap_nodes}、エッジ {cap_edges}",
        "captured score (ja)":    "採点は {cap_score}/100",
        "media captured score":    "scoring a real harness {cap_score}/100 and naming",
        "media captured score ja": "を {cap_score}/100 と採点",
        "unconditional rules":   "{unconditional_rules} unconditional rules stay loaded",
        "unconditional rules (reversed)": "  {unconditional_rules}   rules unconditional",
        "path-scoped rules":     "{scoped_rules} path-scoped rules load on demand",
        "agent count":           "{agents} agents, each with a model",
        "rule count":            "{rules} rules - 6 always loaded",
        "command count":         "{commands} slash commands, two of them gated",
        "hook count":            "{hooks} blocking hooks",
        "media command count":    "{commands} commands",
        "media hook count":       "{hooks} blocking hooks",
        "media agent count":      "{agents} agents",
        "read-path after bytes":  "| Read path | 234,196 | {read_bytes_after} | -63% |",
        "write-path after bytes": "| Write path | 95,064 | {write_bytes_after} | -85% |",
        "context at session start": "| Session start | {ctx_start_bytes} B | ~{ctx_start_tokens} tokens |",
        "context at first source touch": "First source touch adds ~{ctx_touch_tokens} tokens",
        "session start before": "v1.23.0 loaded ~{ctx_start_tokens_before} tokens at session start",
        "session start reduction": "Session start fell by -{ctx_start_pct}% against v1.23.0",
        "must-block split":       "{eval_block} must-block, {eval_allow} must-allow",
        "must-allow split":       "{eval_block} must-block, {eval_allow} must-allow",
        "blocked split":          "**107/107** ({eval_block} blocked, {eval_allow} allowed)",
        "allowed split":          "**107/107** ({eval_block} blocked, {eval_allow} allowed)",
        "payload total":          "fires {eval_cases} payloads at a real generated harness",
        "baseline block count":   "counts only the {bench_block} must-block payloads",
        "eval cases per flavor":  "the eval's full {eval_cases} cases per flavor include",
        "roster range low":      "installs {roster_min} to {roster_max} of the 16 agents",
        "roster range high":     "installs {roster_min} to {roster_max} of the 16 agents",
        "media roster low":      "{roster_min} to {roster_max} of the 16 agents",
        "media roster high":     "{roster_min} to {roster_max} of the 16 agents",
        "spec optional":         "{spec_core} core sections, up to {spec_optional} optional",
        "spec core":             "{spec_core} core sections, up to {spec_optional} optional",
        "media spec optional":      "({spec_core} core sections, up to {spec_optional} optional)",
        "media spec optional (vi)": "({spec_core} mục cốt lõi, tối đa {spec_optional} mục tuỳ chọn)",
        "media spec optional (ja)": "(コア{spec_core}セクション常時、最大{spec_optional}セクションは任意)",
        "media session tax":     '<div class="big">{tax_pct}%</div>\n'
                                 '<div class="lab">of rule content stays out of the session</div>',
        "media session tax ja":  '<div class="big">{tax_pct}%</div>\n'
                                 '<div class="lab">既定セッションから外れるルール本文の割合。</div>',
        "media session tax en":  "keeping {tax_pct}% of rule content out of the session",
        "media session tax ja prose": "ルール本文の{tax_pct}%が既定セッションの外に出る",
    }
    # One probe per Japanese count pattern, built from the canonical figures. Each is written the
    # way a real page writes it, so a pattern that drifts away from the page's phrasing dies here.
    ja_probes = {
        "hook count (ja)":         "{hooks} のフックと 3 つのコマンド",
        "hook count (ja, noun first)": "ブロッキングフック{hooks}",
        "hook badge":             "img.shields.io/badge/hooks-{hooks}-blue.svg",
        "agent badge":            "img.shields.io/badge/agents-{agents}%20%2B%20dev%20template",
        "command count (ja)":      "{hooks} のフックと {commands} のコマンド",
        "command count (ja, noun first)": "コマンド{commands}",
        "agent count (ja)":        "{agents} のエージェントから必要なものを選ぶ",
        "agent count (ja, noun first)": "エージェント{agents}",
        "agent count (ja, seats)": "alt エージェント {agents} 体と、モジュールごと",
        "rule count (ja)":         "{rules} のルール、うち {scoped_rules} は対象パスでのみ",
        "roster total (ja)":       "{agents}体のうち{roster_min}〜{roster_max}体、加えて実在する",
        "roster range low (ja)":   "{agents}体のうち{roster_min}〜{roster_max}体、加えて実在する",
        "roster range high (ja)":  "{agents}体のうち{roster_min}〜{roster_max}体、加えて実在する",
    }
    for n, probe in ja_probes.items():
        lines[n] = probe
        lines["media " + n] = probe
    dead = []
    # roster_range is a computation, not a pattern, so it proves itself differently: every purpose
    # a real run can scaffold fields at least one seat, the independent check of its work. A
    # minimum of 0 means it counted a flag set the scaffolder refuses or never produces.
    if c["roster_min"] < 1:
        dead.append(f"roster_range: minimum {c['roster_min']} counts a flag set no real run "
                    "produces - it must expand flags the way scaffold.py does")
    sys.path.insert(0, str(ROOT / "harness-bootstrap" / "scripts"))
    import scaffold  # noqa: E402
    refused = [sorted(f) for f in roster_counts() if scaffold.validate_flags(set(f))]
    if refused:
        dead.append(f"roster_range: counts {len(refused)} flag set(s) the scaffolder refuses, "
                    f"e.g. {refused[0]}")
    for name, pat, key in (CHECKS + COUNT_CHECKS + BYTE_CHECKS + MEDIA_CHECKS
                           + SPLIT_CHECKS + BENCH_CHECKS):
        probe = lines[name].format(**c)
        if not re.search(pat, probe, re.I):
            dead.append(f"{name}: pattern never matches, so it can never fail")
    # A CHANGELOG's released figure must not be compared with today's, and its newest entry must be.
    log = "## [2.0.0]\nnew\n\n## [1.0.0]\nold\n"
    if live_part(log, True).count("new") != 1 or "old" in live_part(log, True) \
            or "old" not in live_part(log, False):
        dead.append("live_part: a released CHANGELOG entry is checked, or the newest one is not")
    return dead


# ---------------------------------------------------------------------------- model pricing
# harness-bootstrap/assets/references/pricing.json is the one source of every model price, ratio and
# context figure. The tables below are GENERATED from it and compared byte for byte, and every ratio
# quoted in prose ("Opus is 2x Sonnet") is recomputed from it. Change one price there and this gate
# is red until the docs follow. `check_numbers.py --print-pricing` prints the blocks to paste.
PRICING = ROOT / "harness-bootstrap/assets/references/pricing.json"
PRICING_ORDER = ("fable", "opus", "sonnet", "haiku")
PRICING_SKIP = {".git", "node_modules", ".eval-workdir", "dist", "baseline", "plugins", "worktrees",
                "target", ".claude-plugin"}
# (file, block name). Each file carries <!-- pricing:begin NAME --> ... <!-- pricing:end -->.
PRICING_BLOCKS = (
    ("harness-bootstrap/reference/cost-model.md", "cost-model"),
    ("harness-bootstrap/reference/roster.md", "roster"),
    ("harness-bootstrap/assets/claude/rules/model-tiers.md", "tiers"),
)
_ALIASES = r"(Fable|Opus|Sonnet|Haiku)"
# "Opus is 2x Sonnet", "Haiku is 20x cheaper than Sonnet", "Fable costs 2x Opus".
RATIO_EN = re.compile(_ALIASES + r" (?:is|costs) (\d+(?:\.\d+)?)x (cheaper than )?" + _ALIASES)
# "Opus は Sonnet の 2 倍" - the subject is the dearer model, the object the base.
RATIO_JA = re.compile(_ALIASES + r" は " + _ALIASES + r" の (\d+(?:\.\d+)?) ?倍")
# "Opus $4/$20", "Sonnet 5.5 at $2 / $10": the pair must be the model's input and output price.
PRICE_PAIR = re.compile(_ALIASES + r"(?: \d(?:\.\d)?)?(?: at|:)? \$(\d+(?:\.\d+)?) ?/ ?\$(\d+(?:\.\d+)?)")


def money(v: float) -> str:
    return f"${v:.2f}"


def load_pricing() -> dict:
    return json.loads(PRICING.read_text(encoding="utf-8"))


def pricing_blocks(pr: dict) -> dict[str, str]:
    m = pr["models"]
    cost = ["| Model | Alias | Id | Input $/1M | Output $/1M | Cache read $/1M | Context | Default effort |",
            "|---|---|---|---|---|---|---|---|"]
    roster = ["| Alias | Model id | Input / output $ per 1M | Context |", "|---|---|---|---|"]
    tiers = ["| Alias | Model id | Default effort |", "|---|---|---|"]
    for a in PRICING_ORDER:
        e = m[a]
        fr = "from " if e.get("from") else ""
        cost.append(f"| {e['label']} | `{a}` | `{e['id']}` | {fr}{money(e['input'])} | "
                    f"{fr}{money(e['output'])} | {fr}{money(e['cache_read'])} | {e['context']} | "
                    f"`{e['default_effort']}` |")
        roster.append(f"| `{a}` | `{e['id']}` | {fr}{money(e['input'])} / {fr}{money(e['output'])} | "
                      f"{e['context']} |")
        tiers.append(f"| `{a}` | `{e['id']}` | `{e['default_effort']}` |")
    return {"cost-model": "\n".join(cost), "roster": "\n".join(roster), "tiers": "\n".join(tiers)}


def _block_re(name: str):
    return re.compile(r"<!-- pricing:begin " + re.escape(name) + r" -->\n(.*?)\n<!-- pricing:end -->",
                      re.S)


def pricing_problems(pr: dict, docs: dict[str, str]) -> list[str]:
    """`docs` maps a repo-relative path to its text. Pure, so the self-test can feed it a mutated
    price file and demand a failure."""
    out: list[str] = []
    m = pr["models"]
    want = pricing_blocks(pr)
    for rel, name in PRICING_BLOCKS:
        mt = _block_re(name).search(docs.get(rel, ""))
        if not mt:
            out.append(f"{rel}: no <!-- pricing:begin {name} --> block")
        elif mt.group(1) != want[name]:
            out.append(f"{rel}: the {name} table is not the one generated from pricing.json "
                       "(run check_numbers.py --print-pricing)")

    def ratio(a: str, b: str) -> float:
        return m[a]["input"] / m[b]["input"]

    for rel, text in sorted(docs.items()):
        t = re.sub(r"<!-- pricing:begin.*?<!-- pricing:end -->", lambda x: " " * len(x.group(0)), text,
                   flags=re.S)
        t = t.replace("*", " ").replace("`", " ")
        if "CHANGELOG" in rel:
            continue
        for x in RATIO_EN.finditer(t):
            hi, n, cheaper, lo = x.group(1).lower(), float(x.group(2)), x.group(3), x.group(4).lower()
            real = ratio(lo, hi) if cheaper else ratio(hi, lo)
            if abs(real - n) > 0.005:
                line = t[:x.start()].count("\n") + 1
                out.append(f"{rel}:{line}: says {x.group(0)!r}, pricing.json gives {real:g}x")
        for x in RATIO_JA.finditer(t):
            hi, lo, n = x.group(1).lower(), x.group(2).lower(), float(x.group(3))
            real = ratio(hi, lo)
            if abs(real - n) > 0.005:
                line = t[:x.start()].count("\n") + 1
                out.append(f"{rel}:{line}: says {x.group(0)!r}, pricing.json gives {real:g}x")
        for x in PRICE_PAIR.finditer(t):
            a = x.group(1).lower()
            i, o = float(x.group(2)), float(x.group(3))
            if (i, o) != (m[a]["input"], m[a]["output"]):
                line = t[:x.start()].count("\n") + 1
                out.append(f"{rel}:{line}: says {x.group(0)!r}, pricing.json has "
                           f"${m[a]['input']:g}/${m[a]['output']:g}")
    return out


def pricing_docs() -> dict[str, str]:
    docs: dict[str, str] = {}
    for p in ROOT.rglob("*.md"):
        rel = p.relative_to(ROOT)
        if PRICING_SKIP & set(rel.parts) or rel.as_posix().startswith((".claude/skills", "benchmark/results")):
            continue
        docs[rel.as_posix()] = p.read_text(encoding="utf-8")
    return docs


# Any model id in prose or assets must be one pricing.json names. A retired id left in a doc is the
# same stale-figure failure as a stale price. Dated records are exempt: the changelog and the
# benchmark snapshots state what was true at their release.
MODEL_ID = re.compile(r"\bclaude-(?:opus|sonnet|haiku|fable)-\d+(?:-\d+)?\b")
ID_ALLOW = ("CHANGELOG", "scripts/check_numbers.py", "benchmark/results/", "docs/history/", "plugins/", ".claude/skills/")
ID_SUFFIXES = {".md", ".json", ".py", ".rs", ".html", ".js", ".yml", ".yaml", ".toml", ".sh", ".ps1"}


def model_id_problems(pr: dict, files: dict[str, str]) -> list[str]:
    ok = {e["id"] for e in pr["models"].values()}
    out = []
    for rel, text in sorted(files.items()):
        if any(a in rel for a in ID_ALLOW):
            continue
        for x in MODEL_ID.finditer(text):
            if x.group(0) not in ok:
                line = text[:x.start()].count("\n") + 1
                out.append(f"{rel}:{line}: model id {x.group(0)!r} is not one pricing.json names "
                           f"({', '.join(sorted(ok))})")
    return out


def model_id_files() -> dict[str, str]:
    r = subprocess.run(["git", "ls-files", "--cached", "--others", "--exclude-standard"],
                       capture_output=True, text=True, cwd=ROOT, encoding="utf-8")
    files = {}
    for rel in r.stdout.splitlines():
        p = ROOT / rel
        if p.suffix in ID_SUFFIXES and p.is_file() and not any(a in rel for a in ID_ALLOW):
            files[rel] = p.read_text(encoding="utf-8", errors="replace")
    return files


def pricing_self_test(pr: dict) -> list[str]:
    dead: list[str] = []
    m = pr["models"]
    probes = {
        "ratio en": (RATIO_EN, "Opus is 2x Sonnet; Haiku is 20x cheaper than Sonnet"),
        "ratio ja": (RATIO_JA, "Opus は Sonnet の 2 倍"),
        "price pair": (PRICE_PAIR, "Sonnet 5.5 at $2 / $10"),
    }
    for name, (pat, probe) in probes.items():
        if not pat.search(probe):
            dead.append(f"pricing {name}: pattern never matches, so it can never fail")
    # The detector must fire when a price moves: mutate one, keep the docs, demand a complaint.
    docs = pricing_docs()
    if pricing_problems(pr, docs):
        return dead  # the real docs already disagree; main() reports that, the mutation is moot
    for key, val in (("input", m["opus"]["input"] + 1), ("output", m["haiku"]["output"] * 3)):
        mut = json.loads(json.dumps(pr))
        mut["models"]["opus" if key == "input" else "haiku"][key] = val
        if not pricing_problems(mut, docs):
            dead.append(f"pricing: changing {key} left the docs green - the table check is dead")
    good = {"a.md": "use claude-sonnet-5-6 here"}
    stale = {"a.md": "use claude-opus-5-5 here", "CHANGELOG.md": "claude-opus-4-1 was"}
    if model_id_problems(pr, good):
        dead.append("pricing: a current model id was flagged")
    if len(model_id_problems(pr, stale)) != 1:
        dead.append("pricing: a stale model id was not flagged (or the changelog was) - id check is dead")
    mut = json.loads(json.dumps(pr))
    mut["models"]["sonnet"]["input"] = 1  # the "2x" ratios must now be wrong
    if not any("pricing.json gives" in p for p in pricing_problems(mut, docs)):
        dead.append("pricing: a moved ratio produced no prose complaint - the ratio check is dead")
    return dead


def main() -> int:
    c = canonical()
    print("  canonical (benchmark.py + the assets directory):")
    for k, v in c.items():
        print(f"    {k:<22} {v}")

    pr = load_pricing()
    dead = self_test(c) + pricing_self_test(pr)
    if dead:
        print("\n  DEAD CHECKS - these would pass on any input:")
        for d in dead:
            print(f"    {d}")
        return 1

    pp = pricing_problems(pr, pricing_docs()) + model_id_problems(pr, model_id_files())
    print("\n  model pricing (pricing.json vs the docs that quote it):")
    if pp:
        for p in pp:
            print(f"    MISMATCH  {p}")
        return 1
    print("    tables and quoted ratios match pricing.json.")

    flag_problems = flag_sync()
    print("\n  flag set (scaffold.py vs the three places that claim to match it):")
    if flag_problems:
        for p in flag_problems:
            print(f"    MISMATCH  {p}")
        print("\n  the flag list has drifted. Fix the source that is wrong, not KNOWN_FLAGS,")
        print("  unless KNOWN_FLAGS is the one that is wrong.")
        return 1
    print("    all four sources list the same flags.")

    bad = 0
    print("\n  documents:")
    for p in sorted(ROOT.rglob("*.md")):
        if SKIP_PARTS & set(p.relative_to(ROOT).parts):
            continue
        text = p.read_text(encoding="utf-8")
        # A shields.io badge URL escapes its slash as %2F, so "107%2F107" hid from the
        # pair regex below. The README carried 38/40 in the image while its own alt text
        # said 107/107, and this checker saw only the alt text. This shifts character
        # offsets but adds no newline, so the reported line numbers stay correct. Done
        # before the blanking below so raw and text stay offset-aligned.
        text = text.replace("%2F", "/").replace("%2f", "/")
        # Blank out inline code spans. A figure in backticks is a quotation - a changelog entry
        # naming the wrong number it fixed, for instance - not a claim the repo is making. Skip
        # the regex entirely when there is no backtick to blank - cheap and exact, same result.
        #
        # `raw` keeps the spans, because blanking them also erased the words that IDENTIFY a
        # claim. "`port.py --self-test` is 5/5" lost its subject and read as a bare pair, so a
        # stale figure sat in the release skill's own quality gate while this checker was green.
        # Blanking replaces each span with spaces of equal length, so the two share offsets:
        # match on `text` (a backticked figure is still not a claim), read context from `raw`.
        raw = text
        if "`" in text:
            text = re.sub(r"`[^`\n]*`", lambda m: " " * len(m.group(0)), text)
        # Markdown emphasis around a figure defeated EVERY pattern here, silently. The main
        # README said "keeps **63%** of rule content out of the default session" while the real
        # figure was 64%, and the session-tax check found ZERO matches in that file: the '**'
        # sits between "63%" and " of rule content", so the regex never reached the phrase that
        # identifies the claim. A bolded figure is the NORMAL way to write a headline number in
        # this repo, so the check was dead exactly where it mattered most. One asterisk becomes
        # one space, which keeps every offset and therefore every reported line number correct.
        # `raw` keeps the markup, for the context reads above.
        if "*" in text:
            text = text.replace("*", " ")
        rel = p.relative_to(ROOT).as_posix()
        # benchmark/results/vX.Y.Z.md is a dated snapshot: raw benchmark output of that release
        # beside its predecessor's, written by a script. Its figures are a record of those two
        # runs, not a claim about today, so holding them to today's numbers would falsify them.
        if rel.startswith("benchmark/results/"):
            continue
        text_lower = text.lower()
        # The shields badge states the suite result outright, so both halves must be the
        # real case count. Checked separately from the prose rule below, which only looks
        # at equal pairs and therefore cannot see a badge claiming 38/40.
        for m in EVAL_BADGE.finditer(text):
            a, b = int(m.group(1)), int(m.group(2))
            if a != c["eval_cases"] or b != c["eval_cases"]:
                line = text[:m.start()].count("\n") + 1
                print(f"    MISMATCH  {rel}:{line}  guardrail eval badge: says {a}/{b}, "
                      f"reality is {c['eval_cases']}/{c['eval_cases']}")
                bad += 1
        # A changelog entry states what was true at ITS release: "5/5" in an older section is a
        # correct historical record, not a stale claim, and rewriting it would falsify the
        # history. Current-state documents get no such exemption.
        # benchmark/results/vX.Y.Z.md quotes a past release's raw benchmark output beside the
        # current one on purpose; its older figures are the baseline, not a stale claim.
        historical = rel.endswith("CHANGELOG.md")
        # Eval badge in prose: "26/26" near eval-ish words is a claim about the suite. This drifted
        # across fifteen files at once while only the media files were scanned.
        for m in (() if historical else EVAL_PAIR.finditer(text)):
            a, b = int(m.group(1)), int(m.group(2))
            ctx = raw[max(0, m.start() - 120):m.start() + 60].lower()
            if stale_pair(a, b, c["eval_cases"]) \
                    and re.search(r"eval|guardrail|payload|forbidden|permitted|judged|"
                                  r"floor hold|proof|禁止|許可|bị cấm", ctx) \
                    and not re.search(r"adapter|port|self-test", ctx) \
                    and not re.search(r"->|→|\bwas\b|from", ctx):
                line = text[:m.start()].count("\n") + 1
                print(f"    MISMATCH  {rel}:{line}  eval badge: says {a}/{b}, reality is "
                      f"{c['eval_cases']}/{c['eval_cases']}")
                bad += 1
        # The adapter self-test result, wherever it is quoted next to what produced it.
        for m in (() if historical else ADAPTER_PAIR.finditer(text)):
            a, b = int(m.group(1)), int(m.group(2))
            ctx = raw[max(0, m.start() - 130):m.start() + 70].lower()
            if a == b and a != c["adapter_cases"] \
                    and re.search(r"adapter|port\.py|--self-test", ctx) \
                    and not re.search(r"->|→|\bwas\b|from", ctx):
                line = text[:m.start()].count("\n") + 1
                print(f"    MISMATCH  {rel}:{line}  port adapter self-test: says {a}/{b}, "
                      f"reality is {c['adapter_cases']}/{c['adapter_cases']}")
                bad += 1
        # A CHANGELOG entry records what a PAST release captured. Re-pointing the camera at
        # another project moves today's figures, and rewriting the history to match would
        # falsify what that release actually shipped. The pair rules below already carry this
        # exemption; the caption checks need it for the same reason, and so does the
        # path-scoped rule count, which v1.0.0 recorded as 9 and was still 9 until v1.19.3.
        checks = [c for c in CHECKS
                  if not (historical and (c[0].startswith("captured")
                                          or c[0] == "path-scoped rules"))]
        active = (checks
                  # The roster range ("1 to 17 of the 18 agents") names what it counts, so every
                  # current document answers for it: the wiki said it for releases, unread.
                  + (COUNT_CHECKS if rel in COUNT_FILES else [] if historical else
                     [k for k in COUNT_CHECKS if k[0].startswith("roster")])
                  + (SPLIT_CHECKS if rel in SPLIT_FILES else [])
                  + (BENCH_CHECKS if rel in BENCH_FILES else []))
        for name, pat, key in active:
            reqs = REQUIRED_SUBSTR.get(name)
            if reqs is not None and not any(r in text_lower for r in reqs):
                continue
            for m in re.finditer(pat, text, re.I):
                tok = next(g for g in m.groups() if g)
                got = as_int(tok)
                if got != c[key]:
                    line = text[:m.start()].count("\n") + 1
                    print(f"    MISMATCH  {rel}:{line}  {name}: says {got}, reality is {c[key]}")
                    bad += 1
        for name, pat, key in BYTE_CHECKS:
            for m in re.finditer(pat, live_part(text, historical)):
                got = as_bytes(next(g for g in m.groups() if g))
                if got != c[key]:
                    line = text[:m.start()].count("\n") + 1
                    print(f"    MISMATCH  {rel}:{line}  {name}: says {got:,}, reality is {c[key]:,}")
                    bad += 1

    media_paths = [ROOT / f for f in MEDIA_FILES if (ROOT / f).exists()]
    for g in MEDIA_GLOBS:
        media_paths.extend(sorted(ROOT.glob(g)))
    for p in media_paths:
        text = p.read_text(encoding="utf-8", errors="replace")
        rel = p.relative_to(ROOT).as_posix()
        for name, pat, key in MEDIA_CHECKS:
            for m in re.finditer(pat, text):
                got = as_int(m.group(1))
                if got != c[key]:
                    line = text[:m.start()].count("\n") + 1
                    print(f"    MISMATCH  {rel}:{line}  {name}: says {got}, reality is {c[key]}")
                    bad += 1
        for m in EVAL_PAIR.finditer(text):
            a, b = int(m.group(1)), int(m.group(2))
            # Only a pair sitting near the words eval/guardrail/payload is the eval badge; "5/5"
            # next to "adapter" is the port self-test, and equal pairs elsewhere are not claims.
            # The window reaches further forward than the prose one: in the deck the number is a
            # slide-data value and the words that identify it ("forbidden", "floor hold", "proof")
            # follow it rather than precede it. A badge that sat just outside the old window is
            # exactly how the v1.8.0 deck kept claiming 40/40 after the suite reached 68.
            ctx = text[max(0, m.start() - 120):m.start() + 200].lower()
            # The other true pairs a page may legitimately quote next to the same words. Each is
            # derived, not typed: an earlier version excluded the literal string "5/5", which
            # silently stopped excluding anything the moment that suite grew to 18.
            other_truths = {c["eval_cases"], 2 * c["eval_cases"],
                            c["adapter_cases"], c["bench_block"]}
            # There is deliberately no "adapter not in ctx" exclusion here. The window is 200
            # characters wide, so on the landing page the word "adapter" in the NEXT badge fell
            # inside the eval badge's context and silenced it: a 99/99 eval claim went unreported.
            # `other_truths` already lets the adapter's own number through, which is what the
            # string exclusion was really for.
            if a == b and a not in other_truths \
                    and re.search(r"eval|guardrail|payload|ペイロード|ガードレール|forbidden|"
                                  r"permitted|judged|floor hold|proof|禁止|許可|bị cấm", ctx):
                line = text[:m.start()].count("\n") + 1
                print(f"    MISMATCH  {rel}:{line}  eval badge: says {a}/{b}, reality is "
                      f"{c['eval_cases']}/{c['eval_cases']}")
                bad += 1
        # The version badge. The install snippets beside it name the unversioned archive on
        # purpose, so this is the only place on these pages that has to carry a number.
        for m in VERSION_BADGE.finditer(text):
            if m.group(1) != c["version"]:
                line = text[:m.start()].count("\n") + 1
                print(f"    MISMATCH  {rel}:{line}  version badge: says v{m.group(1)}, "
                      f"reality is v{c['version']}")
                bad += 1
        # The adapter's own figure, in the pages as well as the markdown. Same rule, so a page
        # cannot quote a self-test result the markdown would have been failed for.
        for m in ADAPTER_PAIR.finditer(text):
            a, b = int(m.group(1)), int(m.group(2))
            ctx = text[max(0, m.start() - 130):m.start() + 70].lower()
            if a == b and a != c["adapter_cases"] \
                    and re.search(r"adapter|port\.py|--self-test", ctx) \
                    and not re.search(r"->|→|\bwas\b|from", ctx):
                line = text[:m.start()].count("\n") + 1
                print(f"    MISMATCH  {rel}:{line}  port adapter self-test: says {a}/{b}, "
                      f"reality is {c['adapter_cases']}/{c['adapter_cases']}")
                bad += 1

    if bad:
        print(f"\n  {bad} figure(s) contradict reality. Fix the doc, or the code if the doc is right.")
        return 1
    print("    every checked figure matches.")
    return 0


if __name__ == "__main__":
    if "--print-pricing" in sys.argv:
        for _n, _b in pricing_blocks(load_pricing()).items():
            print(f"--- {_n}\n{_b}\n")
        sys.exit(0)
    sys.exit(main())
