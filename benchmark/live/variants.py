"""The fold eval's variants: one scaffold, then one transform per column.

Every variant starts from the same harness (run.py's HARNESS_VARS with FOLD_FLAGS, which adds
`solo_review` so the review gate is one `reviewer` seat in every column). A variant then removes
agent files, applies parts of the fold overlay (benchmark/live/variants/fold/), and may change agent
frontmatter. The only difference between two columns is the transform.

Every text replacement goes through _replace(), which raises when its anchor is absent or not
unique: a replacement that silently matches nothing would publish a column that is not the variant
it claims to be. After the transform, check_variant() asserts what the transform promised.

Layout after anthropics/single-agent-loop-kit (Apache-2.0), skill/steps/03-fold.md: fold a seat
into the main loop and keep it only if the folded version scores worse. Reimplemented here; no code
is copied.

Stdlib only.
"""
from __future__ import annotations

import hashlib
import json
import pathlib
import re

HERE = pathlib.Path(__file__).resolve().parent
OVERLAY = HERE / "variants" / "fold"

# The 8 agent files the fold scaffold installs. Verified by run.py --check against the built repo,
# not trusted from this list.
BASE_SEATS = ("orchestrator", "invoicer-dev", "qa-test", "ba-analyst", "debugger", "devops",
              "spec-guardian", "reviewer")
# `team_pack` since 2.0, where the reviewer-only roster this eval measured became the default: the
# `shipped` column stays the roster it was when it was paid for.
FOLD_FLAGS = ["posix", "purpose_code", "tests", "unit", "solo_review", "team_pack"]

# The roster table AGENTS.md renders for the fold scaffold: the 8 seats actually installed, with the
# model each agent file pins (run.py --check asserts the two agree). HARNESS_VARS keeps its own
# table for the bare/harness benchmark; that one names `code-reviewer`, which solo_review does not
# install, and a roster naming a seat that does not exist would handicap the `shipped` column.
FOLD_ROSTER_ROWS = (("orchestrator", "opus"), ("invoicer-dev", "sonnet"), ("qa-test", "sonnet"),
                    ("ba-analyst", "sonnet"), ("debugger", "opus"), ("devops", "sonnet"),
                    ("spec-guardian", "sonnet"), ("reviewer", "opus"))
FOLD_ROSTER_TABLE = "| Agent | Model |\n|---|---|\n" + "\n".join(
    f"| {name} | {model} |" for name, model in FOLD_ROSTER_ROWS)
SEAT_MODEL = dict(FOLD_ROSTER_ROWS)

# Which overlay part folds which seat. The roster part removes the remaining seats from the roster
# table and model-tiers.md; it folds nothing (the main session already does the writing work).
PART_SEAT = {"spec": "spec-guardian", "debug": "debugger", "ci": "devops"}
PART_ORDER = ("spec", "debug", "ci", "roster")

AGENTS = "AGENTS.md"
IMPL = ".claude/commands/implement-fr.md"
REVIEW = ".claude/commands/review-changes.md"
TIERS = ".claude/rules/model-tiers.md"
REVIEWER = ".claude/agents/reviewer.md"
STRICT_FILES = (AGENTS, IMPL, REVIEW, TIERS)


def _tier_row(text: str) -> str:
    return text + "\n"


TIER_ROWS = {
    "orchestrator": "| Judgment | Planning, decomposition, dispatch | `orchestrator` (high) | `opus` |",
    "debugger": "| Judgment | Root cause under incomplete information | `debugger` (xhigh) | `opus` |",
    "invoicer-dev": "| Implementation | Code against a settled contract | `<domain>-dev` (medium) "
                    "| `sonnet` |",
    "qa-test": "| Implementation | Tests against stated criteria | `qa-test` (medium) | `sonnet` |",
    "devops": "| Implementation | CI, build and infrastructure | `devops` (medium) | `sonnet` |",
    "ba-analyst": "| Implementation | Requirements and specs | `ba-analyst` (high) | `sonnet` |",
    "spec-guardian": "| Implementation | Scope and acceptance-criteria lock | `spec-guardian` "
                     "(medium) | `sonnet` |",
}


def _roster_row(seat: str) -> tuple[str, str, str]:
    return (AGENTS, f"| {seat} | {SEAT_MODEL[seat]} |\n", "")


def overlay_text(name: str) -> str:
    return (OVERLAY / name).read_text(encoding="utf-8")


def parts_table() -> dict:
    """part -> {"files": {repo path: overlay file}, "edits": [(path, old, new)]}.

    `new` may be ("overlay", <file>): the overlay file's text, read at apply time."""
    return {
        "spec": {
            "files": {".claude/commands/spec-lock.md": "spec-lock.md"},
            "edits": [
                (AGENTS, "`spec-guardian`\nlocks the scope", "lock the scope\nwith `/spec-lock`"),
                (IMPL, "3. Dispatch `spec-guardian` to lock", "3. Run `/spec-lock` to lock"),
                (REVIEW, "| spec check | a linked task, or a spec | `spec-guardian` |",
                 "| spec check | a linked task, or a spec | `reviewer`, criterion by criterion |"),
                (REVIEW, "   - spec check: Dispatch `spec-guardian` - the acceptance criteria of "
                         "the linked FR and task.",
                 "   - spec check: `reviewer`, criterion by criterion, in the same dispatch - the "
                 "acceptance criteria of the linked FR and task."),
                (REVIEWER, "## Output\n", ("overlay+", "reviewer-criteria.md", "## Output\n")),
                (TIERS, _tier_row(TIER_ROWS["spec-guardian"]), ""),
                _roster_row("spec-guardian"),
            ],
        },
        "debug": {
            "files": {".claude/skills/debug/SKILL.md": "debug/SKILL.md"},
            "edits": [(TIERS, _tier_row(TIER_ROWS["debugger"]), ""), _roster_row("debugger")],
        },
        "ci": {
            "files": {".claude/rules/ci.md": "ci.md"},
            "edits": [(TIERS, _tier_row(TIER_ROWS["devops"]), ""), _roster_row("devops")],
        },
        "roster": {
            "files": {},
            "edits": [e for seat in ("orchestrator", "invoicer-dev", "qa-test", "ba-analyst")
                      for e in ((TIERS, _tier_row(TIER_ROWS[seat]), ""), _roster_row(seat))],
        },
    }


FRONTMATTER_HAIKU = [
    (".claude/agents/spec-guardian.md", "\nmodel: sonnet\n", "\nmodel: haiku\n"),
    (".claude/agents/devops.md", "\nmodel: sonnet\n", "\nmodel: haiku\n"),
    (".claude/agents/debugger.md", "\nmodel: opus\n", "\nmodel: haiku\n"),
    (".claude/agents/debugger.md", "\neffort: xhigh\n", "\neffort: high\n"),
]


def _all_but(*seats: str) -> tuple[str, ...]:
    return tuple(s for s in BASE_SEATS if s not in seats)


# stage: when the variant is paid for (see the spec, section 6).
VARIANTS = {
    "shipped": {"keep": BASE_SEATS, "parts": (), "frontmatter": [], "engaged": False,
                "paid_when": "always"},
    "reviewer-only": {"keep": ("reviewer",), "parts": ("spec", "debug", "ci", "roster"),
                      "frontmatter": [], "engaged": False, "paid_when": "always"},
    "shipped-engaged": {"keep": BASE_SEATS, "parts": (), "frontmatter": [], "engaged": True,
                        "paid_when": "a debugger or devops task whose seat stage A never "
                                     "dispatched"},
    "no-spec-guardian": {"keep": _all_but("spec-guardian"), "parts": ("spec",), "frontmatter": [],
                         "engaged": False, "paid_when": "a spec task flips"},
    "no-debugger": {"keep": _all_but("debugger"), "parts": ("debug",), "frontmatter": [],
                    "engaged": False, "paid_when": "a debugger task flips"},
    "no-devops": {"keep": _all_but("devops"), "parts": ("ci",), "frontmatter": [],
                  "engaged": False, "paid_when": "the devops task flips"},
    "haiku-readers": {"keep": BASE_SEATS, "parts": (), "frontmatter": FRONTMATTER_HAIKU,
                      "engaged": False, "paid_when": "a flip shows a seat must stay"},
}
# Which single-seat ablation answers "was it this seat" for a task's seat.
ABLATION = {"spec-guardian": "no-spec-guardian", "debugger": "no-debugger", "devops": "no-devops"}


def removed(name: str) -> tuple[str, ...]:
    return tuple(s for s in BASE_SEATS if s not in VARIANTS[name]["keep"])


def folded(name: str) -> tuple[str, ...]:
    """Seats an overlay part replaces (the ones a fold verdict is about)."""
    return tuple(PART_SEAT[p] for p in VARIANTS[name]["parts"] if p in PART_SEAT)


def variant_edits(name: str, table: dict | None = None) -> list[tuple[str, str, object]]:
    """The variant's replacements, in order. `table` (for the mutation test) may carry a
    "frontmatter" list that replaces the variant's own."""
    table = table or parts_table()
    edits = [e for part in PART_ORDER if part in VARIANTS[name]["parts"]
             for e in table[part]["edits"]]
    front = table.get("frontmatter", VARIANTS[name]["frontmatter"])
    return edits + list(front if VARIANTS[name]["frontmatter"] else [])


def variant_files(name: str, table: dict | None = None) -> dict[str, str]:
    table = table or parts_table()
    out: dict[str, str] = {}
    for part in PART_ORDER:
        if part in VARIANTS[name]["parts"]:
            out.update(table[part]["files"])
    return out


def _resolve(new) -> str:
    if isinstance(new, tuple) and new[0] == "overlay+":
        return overlay_text(new[1]) + new[2]
    return new


def overlay_sha256(name: str) -> str:
    """sha256 over the variant's overlay files (sorted by repo path, bytes) and its replacement
    table. H10 must ship the same text or re-run the eval; this is provenance, not a gate."""
    h = hashlib.sha256()
    spec = VARIANTS[name]
    h.update(json.dumps({"keep": list(spec["keep"]), "parts": list(spec["parts"]),
                         "engaged": spec["engaged"]}, sort_keys=True).encode("utf-8"))
    for dest, src in sorted(variant_files(name).items()):
        h.update(dest.encode("utf-8") + b"\0" + (OVERLAY / src).read_bytes() + b"\0")
    for path, old, new in variant_edits(name):
        h.update(json.dumps([path, old, list(new) if isinstance(new, tuple) else new]
                            ).encode("utf-8") + b"\0")
    return h.hexdigest()


def _replace(repo: pathlib.Path, rel: str, old: str, new: str) -> None:
    path = repo / rel
    if not path.is_file():
        raise RuntimeError(f"variant edit: {rel} does not exist")
    text = path.read_text(encoding="utf-8")
    count = text.count(old)
    if count != 1:
        raise RuntimeError(f"variant edit: anchor found {count} times in {rel}: {old[:60]!r}")
    path.write_text(text.replace(old, new, 1), encoding="utf-8", newline="\n")


def apply_variant(repo: pathlib.Path, name: str, table: dict | None = None) -> None:
    """Transform a freshly scaffolded fold repo into variant `name`. Raises on any anchor that is
    absent, so a stale replacement table can never build a silently wrong column."""
    if name not in VARIANTS:
        raise KeyError(f"unknown variant {name!r}")
    agents = repo / ".claude" / "agents"
    for seat in removed(name):
        f = agents / f"{seat}.md"
        if not f.is_file():
            raise RuntimeError(f"variant {name}: {seat}.md to remove does not exist")
        f.unlink()
    for dest, src in variant_files(name, table).items():
        out = repo / dest
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(overlay_text(src), encoding="utf-8", newline="\n")
    for rel, old, new in variant_edits(name, table):
        _replace(repo, rel, old, _resolve(new))


def _roster_section(agents_md: str) -> str:
    m = re.search(r"## Agents and orchestration\n(.*?)\nRouting:", agents_md, re.S)
    return m.group(1) if m else ""


def _mentions(text: str, seat: str) -> bool:
    return re.search(rf"(?<![\w-]){re.escape(seat)}(?![\w-])", text) is not None


def check_variant(repo: pathlib.Path, name: str) -> list[str]:
    """The promises of the transform (spec section 2, rule 2). Returns the problems found.

    Every removed seat's file is gone, every kept one exists. A seat an overlay part folds
    (spec-guardian, debugger, devops) is named nowhere in AGENTS.md, implement-fr.md,
    review-changes.md or model-tiers.md. A seat the roster part drops (orchestrator and the writing
    seats) is gone from the AGENTS.md roster table and from model-tiers.md; the routing table keeps
    naming the owners on purpose (it is the ownership map), and every other mention is recorded by
    dangling_refs()."""
    bad = []
    agents = repo / ".claude" / "agents"
    present = sorted(p.stem for p in agents.glob("*.md"))
    if present != sorted(VARIANTS[name]["keep"]):
        bad.append(f"{name}: agent files {present} != expected {sorted(VARIANTS[name]['keep'])}")
    texts = {rel: (repo / rel).read_text(encoding="utf-8") for rel in STRICT_FILES}
    for seat in folded(name):
        for rel, text in texts.items():
            if _mentions(text, seat):
                bad.append(f"{name}: folded seat {seat} still named in {rel}")
    for seat in removed(name):
        if _mentions(_roster_section(texts[AGENTS]), seat):
            bad.append(f"{name}: removed seat {seat} still in the AGENTS.md roster table")
        if _mentions(texts[TIERS], seat):
            bad.append(f"{name}: removed seat {seat} still in model-tiers.md")
    for dest in variant_files(name):
        if not (repo / dest).is_file():
            bad.append(f"{name}: overlay file {dest} missing")
    return bad


def dangling_refs(repo: pathlib.Path, name: str) -> list[str]:
    """Every remaining mention of a removed seat in the harness's text, as `path: seat`."""
    gone = removed(name)
    if not gone:
        return []
    files = [repo / "AGENTS.md", repo / "CLAUDE.md"]
    files += sorted(p for p in (repo / ".claude").rglob("*")
                    if p.is_file() and p.suffix in (".md", ".sh", ".json", "")
                    and "state" not in p.relative_to(repo).parts)
    out = set()
    for f in files:
        if not f.is_file():
            continue
        text = f.read_text(encoding="utf-8", errors="replace")
        for seat in gone:
            if _mentions(text, seat):
                out.add(f"{f.relative_to(repo).as_posix()}: {seat}")
    return sorted(out)


def roster_seen(init_agents: list) -> list[str]:
    """The base seats a session's init event listed. Built-in and plugin agents are ignored."""
    return sorted(a for a in (init_agents or []) if a in BASE_SEATS)


def roster_ok(name: str, init_agents: list) -> bool:
    """False when the session saw a roster other than the variant's: such a session never ran the
    variant, so it is `invalid` (an infra error), not a fail."""
    return roster_seen(init_agents) == sorted(VARIANTS[name]["keep"])


def frontmatter_models(repo: pathlib.Path) -> dict[str, str]:
    out = {}
    for f in sorted((repo / ".claude" / "agents").glob("*.md")):
        m = re.search(r"^model:\s*(\S+)", f.read_text(encoding="utf-8"), re.M)
        out[f.stem] = m.group(1) if m else "?"
    return out
