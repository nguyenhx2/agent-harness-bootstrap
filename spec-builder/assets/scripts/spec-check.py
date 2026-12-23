#!/usr/bin/env python3
"""spec-check: keep a spec set readable by its two readers.

A person (a PO, a client, a reviewer) confirms the spec from ONE page; an agent acts on it from ONE
small JSON file instead of reading every section. Both are generated from the spec, never written
by hand, and this script proves they still say what the spec says.

    docs/specs/confirmation.md   the one-page sheet a person answers: each FR in plain words, its
                                 acceptance criteria, its open issues, and a Decision column
                                 (yes / no / change). Only the reply columns are human-owned; they
                                 survive every regeneration, keyed by ID.
    docs/specs/index.json        what an agent reads first: per FR its title, priority, status,
                                 criteria count and IDs, open issues, linked tasks, and the file and
                                 anchor to open when it needs the full text.

Checks (each an error, exit 1):
    dup-id          an FR, BR, UC, US, AS, OI, CO or DP is defined twice
    anchor          an FR heading lacks its {#fr-nn} anchor, or the anchor is not the ID
    priority        an FR has no **Priority**, or it is not Must / Should / Could / Won't
    status          an FR has no **Status**, or it is not Draft / Confirmed / Withdrawn / Superseded
    no-criteria     a live FR has no acceptance criterion
    negative-case   a live FR has only one criterion, so its negative case is missing
    criterion-id    a criterion has no AC-nn.n ID, a duplicate one, or one numbered for another FR
    criterion-form  a criterion is not "Given ..., when ..., then ..." or "Done when ..."
    undefined-ref   an FR or OI is mentioned but defined nowhere
    owner           an open issue has no owner
    task-ref        a task file names an FR the spec does not define
    decision        a reply in the sheet is not yes / no / change
    issue           an FR's **Issue** is not #n, owner/repo#n or an issue URL
    elicitation     docs/specs/.elicitation.json is malformed (see "Recorded answers" below)
    evidence        (only with --evidence) an acceptance criterion of a Confirmed FR whose task is
                    Done appears in no test and in no evidence table of that task
    stale           confirmation.md, index.json (or confirmation.html, once it exists) is missing
                    or no longer matches the spec

Warnings (printed, exit 0): a sheet decision that has not been folded back into 05 yet, a
Confirmed FR still blocked by an open issue, and three heuristics that must never block a real spec:
    vague           a criterion or NFR uses an unmeasurable word (fast, easy, robust, etc, 高速,
                    適切 ...) and its sentence carries no number, quoted text or `code`
    nfr-measure     an NFR row with a Target column whose target has no number, no unit and no
                    named standard
    fr-hash         a task or test recorded FR-nn@<hash> and the FR's content has changed since

The warnings are heuristics: a word list cannot read, so they point and never decide.

Content hash. index.json gives every FR a short `hash` of what the requirement says: title,
priority, description, rules and criteria; not Status, Issue or tick boxes. A task or test that wants
to be told when the requirement moved under it writes the hash it built against anywhere in its
file, as `FR-03@3fa91c2b`. The recorded hash is compared on every run; a mismatch is the
`fr-hash` warning, "spec changed since".

Change impact: `--impact <git-ref>` lists the FRs whose hash differs from that ref, and for each the
criteria, tasks and tests that cite it. Run it before folding a source in (/spec-ingest) and after a
retraction (/spec-retract) instead of describing the ripple in prose.

Confirmation sheet: confirmation.md is the source of replies. `--html` also writes
confirmation.html, one self-contained page (no server, no network, text built with textContent
only) with yes / no / change controls that end in a paste-back block; `--replies <file>` folds that
block back into confirmation.md. Sheet language: `en` and `ja` are built in; any other code is read
from docs/specs/labels/<lang>.json (the same keys as LABELS["en"], missing ones fall back to en).

Recorded answers: docs/specs/.elicitation.json holds every question asked and how it was settled,
so a re-run never re-asks and /spec-ingest can show what was assumed against what was answered.
Ids only, never a date: {"schema": 1, "items": [{"id": "Q-01", "question": "...",
"status": "answered" | "assumed" | "open", "answer": "...", "ref": "AS-02"}]}. An answered item
carries its answer; an assumed or open one names the AS-nn or OI-nn in section 11 that holds the
gap. `--elicitation` prints answered against assumed.

The keywords Given / when / then / Done when stay English whatever the prose language - they are
structure, like the table headers; the clauses between them are in the user's language.

Stdlib only. No timestamps in either generated file: both are prompt-cache prefix content.

Usage:
    python .claude/scripts/spec-check.py                    check (runs the self-test first)
    python .claude/scripts/spec-check.py --write            regenerate both files, then check
    python .claude/scripts/spec-check.py --write --lang ja  sheet headings in Japanese (kept after)
    python .claude/scripts/spec-check.py --write --html     also write confirmation.html
    python .claude/scripts/spec-check.py --replies reply.txt  fold a pasted-back block into the sheet
    python .claude/scripts/spec-check.py --evidence         also require evidence per criterion
    python .claude/scripts/spec-check.py --impact main      FRs changed since a ref, and who cites them
    python .claude/scripts/spec-check.py --elicitation      answered against assumed
    python .claude/scripts/spec-check.py --target <repo>    a repo other than the current directory
    python .claude/scripts/spec-check.py --self-test
"""

from __future__ import annotations

import argparse
import hashlib
import html as htmllib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

SPECS = "docs/specs"
SHEET = "confirmation.md"
SHEET_HTML = "confirmation.html"
INDEX = "index.json"
ELICITATION = ".elicitation.json"
LABEL_DIR = "labels"
TASK_DIRS = ("docs/tasks/active", "docs/tasks/pending", "docs/tasks/done")

MOD = r"(?:[A-Z][A-Z0-9]{1,3}-)?"
FR_ID = rf"FR-{MOD}\d{{1,5}}"
FR_HEAD = re.compile(rf"^##\s+(?P<id>{FR_ID})\b(?P<rest>.*)$")
ANCHOR = re.compile(r"\{#(?P<a>[A-Za-z0-9-]+)\}\s*$")
FR_MENTION = re.compile(rf"(?<![A-Za-z0-9-])(?P<id>{FR_ID})(?![0-9])")
OI_MENTION = re.compile(rf"(?<![A-Za-z0-9-])(?P<id>OI-{MOD}\d{{1,5}})(?![0-9])")
FIELD = re.compile(r"^\*\*(?P<k>Priority|Status|Issue)\*\*\s*:\s*(?P<v>.*?)\s*$")
ISSUE_REF = re.compile(r"^(?:[\w.-]+/[\w.-]+)?#\d{1,9}$|^https?://\S+/issues/\d+/?$")
NFR_ID = r"NFR-(?:[A-Z][A-Z0-9]{1,3}-)?[A-Z]{2,5}-\d{1,3}"
AC_ANY = re.compile(r"(?<![A-Za-z0-9])AC[-_ ]?(?:(?P<mod>[A-Z][A-Z0-9]{1,3})[-_ ])?"
                    r"(?P<num>\d{1,5})[-_.](?P<n>\d{1,3})(?!\d)", re.I)
HASH_MARK = re.compile(rf"(?<![A-Za-z0-9-])(?P<id>{FR_ID})@(?P<h>[0-9a-f]{{8}})(?![0-9a-zA-Z])")
AC_ITEM = re.compile(r"^\s*-\s+(?:\[(?P<box>[ xX])\]\s*)?(?P<body>.*)$")
AC_ID = re.compile(rf"^(?P<id>AC-{MOD}(?P<num>\d{{1,5}})\.(?P<n>\d{{1,3}}))\b[.:]?\s*(?P<text>.*)$")
GWT = re.compile(r"^Given\b.+?\bwhen\b.+?\bthen\b\s*\S", re.I | re.S)
DONE_WHEN = re.compile(r"^Done when\b\s*\S", re.I)
DEF_ROW = re.compile(rf"^(?P<id>(?:BR|UC|US|AS|OI|CO|DP)-{MOD}\d{{1,5}})\b")
TASK_FILE = re.compile(r"^(TASK-\d+(?:[a-z](?![0-9A-Za-z]))?)")   # TASK-048b is a task of its own

PRIORITIES = {"must": "Must", "should": "Should", "could": "Could", "won't": "Won't",
              "wont": "Won't"}
STATUSES = {"draft": "Draft", "confirmed": "Confirmed", "withdrawn": "Withdrawn",
            "superseded": "Superseded"}
RETIRED = {"Withdrawn", "Superseded"}

# Words that cannot fail a test. A small list per language, on purpose: a long one flags every
# sentence. A match is a warning only when the sentence carries nothing measurable (below).
VAGUE = {
    "en": ["fast", "faster", "quick", "quickly", "slow", "user-friendly", "user friendly", "easy",
           "easily", "intuitive", "intuitively", "simple", "simply", "robust", "scalable",
           "flexible", "seamless", "seamlessly", "efficient", "efficiently", "appropriate",
           "appropriately", "reasonable", "reasonably", "adequate", "adequately", "good", "better",
           "best", "modern", "responsive", "performant", "high-performance", "state-of-the-art",
           "as needed", "if necessary", "as appropriate", "and so on", "etc"],
    "ja": ["高速", "迅速", "素早", "使いやすい", "分かりやすい", "わかりやすい", "簡単", "直感的",
           "適切", "適宜", "柔軟", "十分", "快適", "堅牢", "スムーズ", "必要に応じて", "など"],
}
# A sentence is measurable, whatever else it says, when it has a digit, a quoted string or a
# `code` token: something a test can compare against.
MEASURABLE = re.compile(r"\d|\"[^\"]+\"|'[^']+'|“[^”]+”|「[^」]+」|`[^`]+`")
UNIT = re.compile(
    r"%|％|\b(?:ms|msec|milliseconds?|seconds?|secs?|minutes?|mins?|hours?|hrs?|days?|weeks?|"
    r"months?|years?|percent|rps|qps|tps|kb|mb|gb|tb|kib|mib|gib|daily|weekly|monthly|hourly|"
    r"annually|quarterly)\b|秒|分間|時間|毎日|毎週|毎月|パーセント|\b(?:per\s+(?:second|minute|hour|day))\b",
    re.I)
STANDARD = re.compile(
    r"\b(?:OWASP|ASVS|ISO|IEC|NIST|PCI|DSS|GDPR|HIPAA|SOC\s?2|APPI|WCAG|RFC|CIS|FIPS|CCPA|SLSA|"
    r"JIS|FISC|ISMS|SOX)\b|個人情報保護法|マイナンバー法")
TEST_DIRS = {"tests", "test", "__tests__", "spec", "e2e", "integration", "cypress", "playwright"}
TEST_FILE = re.compile(r"(?:^test_|_test\.|\.test\.|\.spec\.|^tests?\.|Tests?\.[a-z]+$)", re.I)
SKIP_DIRS = {".git", "node_modules", "target", "dist", "build", ".venv", "venv", "__pycache__",
             "docs", ".claude", ".next", "vendor"}
TEST_MAX_BYTES = 1_000_000
TEST_MAX_FILES = 20_000
# The summary-table column that carries each FR's plain-words line: "Requirement" in the full
# shape, the purpose's own noun in a light contract.
STATEMENT_HEADS = {"requirement", "question", "decision", "deliverable"}
REPLIES = {"": "", "yes": "yes", "y": "yes", "no": "no", "n": "no", "change": "change",
           "はい": "yes", "いいえ": "no", "変更": "change"}

LABELS = {
    "en": {
        "title": "Confirmation sheet",
        "desc": "One page to confirm the spec. Generated from it by spec-check.py.",
        "how": ("Read each requirement and its acceptance criteria, then write **yes**, **no** or "
                "**change** in Decision, with a comment for anything but yes. Answer the open "
                "questions and confirm the assumptions below. Only the Decision, Comment, Answer "
                "and Confirmed columns are yours: every other cell is rewritten from the spec."),
        "reqs": "Requirements",
        "req_head": ["ID", "Requirement", "Priority", "Acceptance criteria", "Open issues",
                     "Decision", "Comment"],
        "ois": "Open questions",
        "oi_head": ["ID", "Question", "Blocks", "Owner", "Needed by", "Answer"],
        "ass": "Assumptions to confirm",
        "as_head": ["ID", "Assumption", "Impact if false", "Owner", "Confirmed", "Comment"],
        "none": "None.",
        "retired": "Withdrawn or superseded, not for confirmation",
        "dec_yes": "yes", "dec_no": "no", "dec_change": "change",
        "html_intro": ("Pick yes, no or change for each requirement and assumption, answer the open "
                       "questions, then copy the reply block at the bottom and paste it back. "
                       "This page sends nothing anywhere."),
        "html_comment": "Comment", "html_answer": "Answer",
        "html_block": "Reply block",
        "html_copy": "Copy", "html_copied": "Copied", "html_empty": "No reply yet.",
        "html_no_js": "This page needs JavaScript to build its reply block.",
    },
    "ja": {
        "title": "確認シート",
        "desc": "仕様を1ページで確認するためのシート。spec-check.py が仕様から生成します。",
        "how": ("各要件と受け入れ基準を読み、Decision 欄に **yes**、**no**、**change** のいずれかを"
                "記入してください (はい / いいえ / 変更 も可)。yes 以外にはコメントを添えてください。"
                "下の未解決の質問に回答し、前提を確認してください。記入できるのは Decision、"
                "Comment、Answer、Confirmed の各列だけです。それ以外のセルは仕様から再生成されます。"),
        "reqs": "要件",
        "req_head": ["ID", "要件", "優先度", "受け入れ基準", "未解決事項", "Decision", "Comment"],
        "ois": "未解決の質問",
        "oi_head": ["ID", "質問", "影響する要件", "担当", "期限", "Answer"],
        "ass": "確認が必要な前提",
        "as_head": ["ID", "前提", "誤りだった場合の影響", "担当", "Confirmed", "Comment"],
        "none": "なし。",
        "retired": "取り下げ済み・置き換え済み (確認対象外)",
        "dec_yes": "はい", "dec_no": "いいえ", "dec_change": "変更",
        "html_intro": ("各要件と前提について はい・いいえ・変更 を選び、未解決の質問に回答してください。"
                       "最後に下の回答ブロックをコピーして返送してください。このページは何も送信しません。"),
        "html_comment": "コメント", "html_answer": "回答",
        "html_block": "回答ブロック",
        "html_copy": "コピー", "html_copied": "コピーしました", "html_empty": "回答はまだありません。",
        "html_no_js": "回答ブロックの作成には JavaScript が必要です。",
    },
}
LANG_MARK = re.compile(r"<!-- spec-check: generated, lang=(?P<lang>[a-z]{2,3})")
LANG_CODE = re.compile(r"^[a-z]{2,3}$")


@dataclass
class Criterion:
    id: str
    text: str
    form: str


@dataclass
class FR:
    id: str
    title: str
    file: str
    anchor: str
    line: int
    priority: str = ""
    status: str = ""
    issue: str = ""
    hash: str = ""
    statement: str = ""
    criteria: list[Criterion] = field(default_factory=list)
    open_issues: list[str] = field(default_factory=list)
    tasks: list[str] = field(default_factory=list)
    done_tasks: list[str] = field(default_factory=list)       # task ids whose status is Done
    evidenced: set = field(default_factory=set)               # (mod, num, n) keys in their evidence
    body: str = ""


@dataclass
class Report:
    errors: list[tuple[str, str]] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)

    warned: list[str] = field(default_factory=list)
    spec: dict = field(default_factory=dict)       # what run() read, for --impact and --elicitation
    scan: object = None
    refs: dict = field(default_factory=dict)
    elicitation: list = field(default_factory=list)

    def err(self, code: str, msg: str) -> None:
        self.errors.append((code, msg))

    def warn(self, code: str, msg: str) -> None:
        self.warned.append(code)
        self.warnings.append(f"[{code}] {msg}")

    def codes(self) -> set[str]:
        return {c for c, _ in self.errors}

    def warn_codes(self) -> set[str]:
        return set(self.warned)


# ------------------------------------------------------------------------------ reading
def blank_out(text: str) -> str:
    """HTML comments and fenced code are guidance or examples, never content. Keep line count."""
    text = re.sub(r"<!--.*?-->", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    out, fenced = [], False
    for line in text.split("\n"):
        if line.lstrip().startswith("```"):
            fenced = not fenced
            out.append("")
            continue
        out.append("" if fenced else line)
    return "\n".join(out)


def split_row(line: str) -> list[str]:
    s = line.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|") and not s.endswith("\\|"):
        s = s[:-1]
    return [c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", s)]


def tables(text: str) -> list[tuple[list[str], list[list[str]]]]:
    """-> [(header cells, [row cells])] for every pipe table in the text."""
    lines = text.split("\n")
    found, i = [], 0
    while i < len(lines) - 1:
        if lines[i].strip().startswith("|") and re.match(r"^\s*\|?\s*:?-{2,}", lines[i + 1]):
            head = split_row(lines[i])
            rows, j = [], i + 2
            while j < len(lines) and lines[j].strip().startswith("|"):
                rows.append(split_row(lines[j]))
                j += 1
            found.append((head, rows))
            i = j
        else:
            i += 1
    return found


def col(head: list[str], name: str, default: int) -> int:
    for k, h in enumerate(head):
        if h.strip().lower() == name:
            return k
    return default


def cell(row: list[str], k: int) -> str:
    return row[k] if 0 <= k < len(row) else ""


def spec_files(root: Path) -> list[Path]:
    base = root / SPECS
    if not base.is_dir():
        return []
    return sorted(p for p in base.rglob("*.md") if p.name != SHEET)


def section_of(path: Path) -> str:
    """'05' for 05-functional-requirements.md and for anything inside 05-functional-requirements/."""
    for part in reversed(path.parts):
        m = re.match(r"^(\d\d)-", part)
        if m:
            return m.group(1)
    return ""


def fr_sort_key(fr_id: str) -> tuple[str, int]:
    m = re.match(r"^FR-(?:([A-Z][A-Z0-9]{1,3})-)?(\d+)$", fr_id)
    return ((m.group(1) or "") if m else "", int(m.group(2)) if m else 0)


class CheckError(Exception):
    """An input this checker cannot read at all. Reported in one line, exit 2."""


def read_utf8(path: Path) -> str:
    """A spec, task or sheet file as text, or a CheckError naming the file and the byte."""
    try:
        return path.read_text(encoding="utf-8")
    except UnicodeDecodeError as e:
        raise CheckError(f"{path} is not UTF-8 text ({e.reason} at byte {e.start}). Re-save it "
                         f"as UTF-8; the checker will not guess an encoding for a spec.")
    except OSError as e:
        raise CheckError(f"{path} cannot be read: {e.strerror or e}")


def fr_hash(fr: "FR") -> str:
    """Eight hex digits over what the FR SAYS: title, priority, description, rules, criteria.

    Not Status, Issue or a tick box - confirming, linking or ticking is not the requirement moving.
    Whitespace is collapsed so re-wrapping a paragraph is not a change either."""
    lines = [f"{fr.id} {fr.title} priority={fr.priority.strip().lower()}"]
    for raw in fr.body.split("\n"):
        if re.match(r"^\*\*(?:Status|Issue)\*\*", raw.strip()):
            continue
        line = " ".join(re.sub(r"\[[ xX]\]", "", raw).split())
        if line:
            lines.append(line)
    return hashlib.sha256("\n".join(lines).encode("utf-8")).hexdigest()[:8]


def vague_words(text: str) -> list[str]:
    """The unmeasurable words in a sentence, or [] when the sentence has something to measure."""
    if MEASURABLE.search(text):
        return []
    found = []
    for word in VAGUE["en"]:
        if re.search(rf"(?<![A-Za-z]){re.escape(word)}(?![A-Za-z])", text, re.I):
            found.append(word)
    found += [w for w in VAGUE["ja"] if w in text]
    return found


def has_measure(text: str) -> bool:
    return bool(re.search(r"\d", text) or UNIT.search(text) or STANDARD.search(text))


def ac_key(m: "re.Match[str]") -> tuple[str, int, int]:
    return ((m.group("mod") or "").upper(), int(m.group("num")), int(m.group("n")))


def read_spec(root: Path, rep: Report) -> dict:
    files = spec_files(root)
    if not files:
        rep.err("undefined-ref", f"{SPECS}/ holds no spec files under {root}")
    frs: dict[str, FR] = {}
    statements: dict[str, str] = {}
    defined: dict[str, list[str]] = {}
    ois: dict[str, dict] = {}
    assumptions: dict[str, dict] = {}
    nfrs: dict[str, dict] = {}
    mentions: list[tuple[str, str, str]] = []          # (kind, id, where)

    for path in files:
        rel = path.relative_to(root).as_posix()
        text = blank_out(read_utf8(path))
        sec = section_of(path.relative_to(root / SPECS))
        lines = text.split("\n")

        for n, line in enumerate(lines, 1):
            line = re.sub(r"`[^`]*`", "", line)        # inline code is an example, not a mention
            for m in FR_MENTION.finditer(line):
                mentions.append(("FR", m.group("id"), f"{rel}:{n}"))
            for m in OI_MENTION.finditer(line):
                mentions.append(("OI", m.group("id"), f"{rel}:{n}"))

        # Definitions in tables: only in the section that owns the prefix, so a mention in a
        # cross-reference table elsewhere is never mistaken for a second definition.
        owns = {"05": ("BR", "UC", "US"), "11": ("AS", "OI", "CO", "DP")}.get(sec, ())
        for head, rows in tables(text):
            low = [h.lower() for h in head]
            for row in rows:
                first = re.sub(r"\s*\{#[^}]*\}", "", cell(row, 0))
                m = DEF_ROW.match(first)
                if m and m.group("id").split("-")[0] in owns and first == m.group("id"):
                    defined.setdefault(m.group("id"), []).append(rel)
                    oid = m.group("id")
                    if oid.startswith("OI-"):
                        resolved = "resolution" in low
                        ois[oid] = {
                            "id": oid,
                            "question": cell(row, col(low, "question", 1)),
                            "blocks": "" if resolved else cell(row, col(low, "blocks", 2)),
                            "owner": "" if resolved else cell(row, col(low, "owner", 3)),
                            "needed_by": "" if resolved else cell(row, col(low, "needed by", 4)),
                            "status": "Resolved" if resolved
                                      else cell(row, col(low, "status", 5)) or "Open",
                        }
                    elif oid.startswith("AS-"):
                        assumptions[oid] = {
                            "id": oid,
                            "assumption": cell(row, col(low, "assumption", 1)),
                            "impact": cell(row, col(low, "impact if false", 3)),
                            "owner": cell(row, col(low, "owner", 4)),
                            "confirmed": cell(row, col(low, "confirmed", 5)),
                        }
                # The one-line statement in 05's summary table is the plain-words line.
                said = next((k for k, h in enumerate(low) if h in STATEMENT_HEADS), -1)
                if sec == "05" and said > 0:
                    sm = re.match(rf"^\[?(?P<id>{FR_ID})\]?", cell(row, 0))
                    if sm:
                        statements.setdefault(sm.group("id"), cell(row, said))

        if sec == "07":
            for head, rows in tables(text):
                low = [h.lower() for h in head]
                tcol = col(low, "target", -1)
                for row in rows:
                    nm = re.match(rf"^{NFR_ID}$", re.sub(r"\s*\{{#[^}}]*\}}", "", cell(row, 0)))
                    if not nm:
                        continue
                    n = nfrs.setdefault(nm.group(0), {"id": nm.group(0), "file": rel,
                                                      "requirement": "", "target": None})
                    n["requirement"] = n["requirement"] or cell(row, col(low, "requirement", 1))
                    if tcol > 0:
                        n["target"] = ((n["target"] or "") + " " + cell(row, tcol)).strip()

        if sec != "05":
            continue
        current: FR | None = None
        sub = ""
        for n, line in enumerate(lines, 1):
            hm = FR_HEAD.match(line)
            if hm:
                rest = hm.group("rest").strip()
                am = ANCHOR.search(rest)
                title = ANCHOR.sub("", rest).strip()
                fid = hm.group("id")
                current = FR(fid, title, rel, am.group("a") if am else "", n)
                sub = ""
                if fid in frs:
                    rep.err("dup-id", f"{fid} is defined twice: {frs[fid].file}:{frs[fid].line} "
                                      f"and {rel}:{n}")
                    current = None
                    continue
                if not am or am.group("a") != fid.lower():
                    rep.err("anchor", f"{rel}:{n} {fid} needs the anchor {{#{fid.lower()}}} "
                                      f"at the end of its heading")
                frs[fid] = current
                continue
            if line.startswith("## "):
                current = None
                continue
            if current is None:
                continue
            current.body += line + "\n"
            if line.startswith("### "):
                sub = line[4:].strip().lower()
                continue
            fm = FIELD.match(line)
            if fm:
                setattr(current, fm.group("k").lower(), fm.group("v"))
                continue
            if sub == "acceptance criteria":
                im = AC_ITEM.match(line)
                if not im or not im.group("body").strip():
                    continue
                body = im.group("body").strip()
                am2 = AC_ID.match(body)
                if not am2:
                    rep.err("criterion-id", f"{rel}:{n} {current.id} has a criterion with no "
                                            f"AC-nn.n ID: {body[:60]!r}")
                    continue
                num = fr_sort_key(current.id)[1]
                if int(am2.group("num")) != num:
                    rep.err("criterion-id", f"{rel}:{n} {am2.group('id')} sits under "
                                            f"{current.id}; number it AC-{num:02d}.n")
                if any(c.id == am2.group("id") for c in current.criteria):
                    rep.err("criterion-id", f"{rel}:{n} {am2.group('id')} appears twice")
                text_ = am2.group("text").strip()
                words = vague_words(text_)
                if words:
                    rep.warn("vague", f"{rel}:{n} {am2.group('id')} says {', '.join(words)} with "
                                      f"nothing to measure - name the number, the message or the "
                                      f"state a test can check")
                form = "gwt" if GWT.match(text_) else "done-when" if DONE_WHEN.match(text_) else ""
                if not form:
                    rep.err("criterion-form", f"{rel}:{n} {am2.group('id')} is not checkable as "
                                              f"written - use 'Given ..., when ..., then ...' or "
                                              f"'Done when ...'")
                current.criteria.append(Criterion(am2.group("id"), text_, form or "free"))

    for fid, places in sorted(defined.items()):
        if len(places) > 1:
            rep.err("dup-id", f"{fid} is defined {len(places)} times ({', '.join(places)})")

    for fr in frs.values():
        fr.statement = statements.get(fr.id, "") or fr.title
        if fr.issue and not ISSUE_REF.match(fr.issue.strip()):
            rep.err("issue", f"{fr.file}:{fr.line} {fr.id} **Issue** is {fr.issue!r}; use #12, "
                             f"owner/repo#12 or the issue's URL")
        p = PRIORITIES.get(fr.priority.strip().lower())
        if not p:
            rep.err("priority", f"{fr.file}:{fr.line} {fr.id} **Priority** is "
                                f"{fr.priority or 'missing'!r}; use Must, Should, Could or Won't")
        fr.priority = p or fr.priority
        s = STATUSES.get(fr.status.strip().lower())
        if not s:
            rep.err("status", f"{fr.file}:{fr.line} {fr.id} **Status** is "
                              f"{fr.status or 'missing'!r}; use Draft, Confirmed, Withdrawn or "
                              f"Superseded")
        fr.status = s or fr.status
        fr.hash = fr_hash(fr)
        if fr.status not in RETIRED:
            if not fr.criteria:
                rep.err("no-criteria", f"{fr.file}:{fr.line} {fr.id} has no acceptance "
                                       f"criterion - it cannot be implemented or confirmed")
            elif len(fr.criteria) == 1:
                rep.err("negative-case", f"{fr.file}:{fr.line} {fr.id} has one criterion; add "
                                         f"the negative case (what must NOT happen, or the error "
                                         f"the user sees)")

    for kind, mid, where in mentions:
        if kind == "FR" and mid not in frs:
            rep.err("undefined-ref", f"{where} names {mid}, which no FR heading defines")
        if kind == "OI" and mid not in ois:
            rep.err("undefined-ref", f"{where} names {mid}, which section 11 does not define")

    for oid, oi in sorted(ois.items()):
        if oi["status"].lower() in ("resolved", "closed"):
            continue
        owner = oi["owner"].strip()
        if not owner or owner.lower() in ("tbd", "-"):
            rep.err("owner", f"{oid} has no owner - an open issue nobody owns is a wish")
        for m in FR_MENTION.finditer(oi["blocks"]):
            if m.group("id") in frs and oid not in frs[m.group("id")].open_issues:
                frs[m.group("id")].open_issues.append(oid)
    for fr in frs.values():
        for m in OI_MENTION.finditer(fr.body):
            oid = m.group("id")
            live = oid in ois and ois[oid]["status"].lower() not in ("resolved", "closed")
            if live and oid not in fr.open_issues:
                fr.open_issues.append(oid)
        fr.open_issues.sort(key=lambda x: int(x.rsplit("-", 1)[1]))

    for nid, n in sorted(nfrs.items()):
        for what, text in (("requirement", n["requirement"]), ("target", n["target"] or "")):
            words = vague_words(text) if text else []
            if words:
                rep.warn("vague", f"{n['file']} {nid} {what} says {', '.join(words)} with nothing "
                                  f"to measure")
        if n["target"] is not None and not has_measure(n["target"]):
            rep.warn("nfr-measure", f"{n['file']} {nid} has a Target with no number, unit or "
                                    f"named standard: {n['target'][:60]!r}")

    return {"frs": frs, "ois": ois, "assumptions": assumptions, "nfrs": nfrs}


def evidence_section(text: str) -> str:
    """The body of a task's `## ... evidence ...` section, or "" - the only part of a task file whose
    criterion IDs count as proof (the criteria list above it merely restates them)."""
    out, on = [], False
    for line in text.replace("\r\n", "\n").split("\n"):
        if line.startswith("## "):
            on = "evidence" in line.lower()
            continue
        if on:
            out.append(line)
    return "\n".join(out)


def read_tasks(root: Path, frs: dict[str, FR], rep: Report,
               marks: list[tuple[str, str, str]] | None = None,
               refs: dict[str, list[str]] | None = None) -> None:
    """Link tasks to FRs. `marks` collects FR-nn@hash records, `refs` every FR a task names."""
    for d in TASK_DIRS:
        folder = root / d
        if not folder.is_dir():
            continue
        for p in sorted(folder.glob("TASK-*.md")):
            tm = TASK_FILE.match(p.name)
            text = read_utf8(p)
            fm = re.match(r"^---\n(.*?)\n---", text.replace("\r\n", "\n"), re.S)
            if not (tm and fm):
                continue
            tid = tm.group(1)
            if marks is not None:
                marks += [(f"{d}/{p.name}", m.group("id"), m.group("h"))
                          for m in HASH_MARK.finditer(text)]
            status = next((ln.split(":", 1)[1].strip().lower() for ln in fm.group(1).split("\n")
                           if ln.startswith("status:")), "")
            done = d.endswith("/done") or status == "done"
            evidence = {ac_key(m) for m in AC_ANY.finditer(evidence_section(text))}
            line = next((ln for ln in fm.group(1).split("\n") if ln.startswith("fr:")), "")
            for m in FR_MENTION.finditer(line):
                fid = m.group("id")
                if refs is not None:
                    refs.setdefault(fid, []).append(tid)
                if fid not in frs:
                    rep.err("task-ref", f"{d}/{p.name} names {fid}, which the spec does not "
                                        f"define")
                    continue
                if tid not in frs[fid].tasks:
                    frs[fid].tasks.append(tid)
                if done and tid not in frs[fid].done_tasks:
                    frs[fid].done_tasks.append(tid)
                    frs[fid].evidenced |= evidence


@dataclass
class TestScan:
    """What the repo's test files say about the spec: criteria and FRs they cite, hashes recorded."""
    ac: dict = field(default_factory=dict)         # (mod, num, n) -> [test file, ...]
    fr: dict = field(default_factory=dict)         # FR id -> [test file, ...]
    marks: list = field(default_factory=list)      # (file, FR id, hash)
    files: int = 0


def is_test_file(path: Path, root: Path) -> bool:
    rel = path.relative_to(root).parts
    return bool(TEST_FILE.search(path.name)) or any(part.lower() in TEST_DIRS for part in rel[:-1])


def scan_tests(root: Path) -> TestScan:
    """One pass over the repo's test files. Pruned and capped: a spec checker must stay fast."""
    scan = TestScan()
    for dirpath, dirs, names in os.walk(root):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS and not d.startswith(".")]
        for name in names:
            path = Path(dirpath) / name
            if not is_test_file(path, root):
                continue
            try:
                if path.stat().st_size > TEST_MAX_BYTES:
                    continue
                text = path.read_text(encoding="utf-8", errors="ignore")
            except OSError:
                continue
            scan.files += 1
            if scan.files > TEST_MAX_FILES:
                return scan
            rel = path.relative_to(root).as_posix()
            for m in AC_ANY.finditer(text):
                hits = scan.ac.setdefault(ac_key(m), [])
                if rel not in hits:
                    hits.append(rel)
            for m in FR_MENTION.finditer(text):
                hits = scan.fr.setdefault(m.group("id"), [])
                if rel not in hits:
                    hits.append(rel)
            scan.marks += [(rel, m.group("id"), m.group("h")) for m in HASH_MARK.finditer(text)]
    return scan


def check_evidence(frs: dict[str, FR], scan: TestScan, rep: Report) -> None:
    """agentic-loop.md: "one test or check per criterion, named by its ID". A Confirmed FR whose task
    is Done must show it: every criterion appears in a test file, or in the task's evidence section."""
    for fr in sorted(frs.values(), key=lambda f: fr_sort_key(f.id)):
        if fr.status != "Confirmed" or not fr.done_tasks:
            continue
        for c in fr.criteria:
            m = AC_ANY.match(c.id)
            if not m:
                continue
            key = ac_key(m)
            if key not in scan.ac and key not in fr.evidenced:
                rep.err("evidence", f"{fr.id} is Confirmed and {', '.join(fr.done_tasks)} is Done, "
                                    f"but {c.id} is named in no test file and in no evidence "
                                    f"section of that task")


def check_hash_marks(frs: dict[str, FR], marks: list[tuple[str, str, str]], rep: Report) -> None:
    for where, fid, recorded in sorted(set(marks)):
        fr = frs.get(fid)
        if fr and fr.hash != recorded:
            rep.warn("fr-hash", f"{where} was built against {fid}@{recorded}, but the spec now "
                                f"says {fid}@{fr.hash} - spec changed since")


def read_replies(sheet: Path, rep: Report) -> tuple[str, dict[str, list[str]]]:
    """The human-owned cells of an existing sheet, keyed by ID: (lang, {id: [reply cells]})."""
    if not sheet.is_file():
        return "", {}
    text = read_utf8(sheet)
    lm = LANG_MARK.search(text)
    replies: dict[str, list[str]] = {}
    for head, rows in tables(text):
        width = len(head)
        for row in rows:
            rid = re.sub(r"[\[\]]|\(.*?\)", "", cell(row, 0)).strip()
            if not re.match(rf"^(?:FR|OI|AS)-{MOD}\d{{1,5}}$", rid):
                continue
            # FR rows end in Decision + Comment, AS rows in Confirmed + Comment, OI rows in Answer.
            keep = 1 if rid.startswith("OI-") else 2
            row = (row + [""] * width)[:width]
            replies[rid] = row[-keep:]
    for rid, cells in replies.items():
        if rid.startswith(("FR-", "AS-")) and cells[0].strip().lower() not in REPLIES:
            rep.err("decision", f"{SPECS}/{SHEET}: {rid} reads {cells[0]!r}; write yes, no or "
                                f"change (or はい, いいえ, 変更)")
    return (lm.group("lang") if lm else ""), replies


# --------------------------------------------------------------------------- generating
def esc(s: str) -> str:
    return s.replace("|", "\\|").replace("\n", " ").strip()


def load_labels(root: Path, lang: str) -> dict:
    """Headings and prose for the sheet in `lang`: built in (en, ja) or docs/specs/labels/<lang>.json.

    A file may carry any subset of LABELS["en"]'s keys; the rest fall back to English. The three
    header lists must keep their length because the reply columns are read back by position."""
    if lang in LABELS:
        return LABELS[lang]
    path = root / SPECS / LABEL_DIR / f"{lang}.json"
    if not path.is_file():
        raise CheckError(f"no labels for --lang {lang}: write {SPECS}/{LABEL_DIR}/{lang}.json "
                         f"with the keys of the built-in 'en' labels (any subset; the rest stay "
                         f"English), or use one of {', '.join(sorted(LABELS))}")
    try:
        data = json.loads(read_utf8(path))
    except ValueError as e:
        raise CheckError(f"{path} is not valid JSON: {e}")
    if not isinstance(data, dict):
        raise CheckError(f"{path} must be a JSON object of label keys")
    out = dict(LABELS["en"])
    for key, val in data.items():
        base = LABELS["en"].get(key)
        if base is None:
            raise CheckError(f"{path}: unknown label key {key!r}")
        if isinstance(base, list):
            if not (isinstance(val, list) and len(val) == len(base)
                    and all(isinstance(v, str) for v in val)):
                raise CheckError(f"{path}: {key!r} must be a list of {len(base)} strings")
        elif not isinstance(val, str):
            raise CheckError(f"{path}: {key!r} must be a string")
        out[key] = val
    return out


def render(spec: dict, replies: dict[str, list[str]], lang: str,
           labels: dict | None = None) -> tuple[str, str]:
    L = labels or LABELS[lang]
    frs = sorted(spec["frs"].values(), key=lambda f: fr_sort_key(f.id))
    live = [f for f in frs if f.status not in RETIRED]
    ois = [o for o in sorted(spec["ois"].values(), key=lambda o: o["id"])
           if o["status"].lower() not in ("resolved", "closed")]
    ass = sorted(spec["assumptions"].values(), key=lambda a: a["id"])

    def table(head: list[str], rows: list[list[str]]) -> list[str]:
        out = ["| " + " | ".join(head) + " |", "|" + "|".join("---" for _ in head) + "|"]
        out += ["| " + " | ".join(r) + " |" for r in rows]
        return out

    md = ["---", f'title: "{L["title"]}"', f'description: "{L["desc"]}"',
          "tags: [specs, confirmation]", "---", "",
          f"<!-- spec-check: generated, lang={lang}. Regenerate with "
          f"`python .claude/scripts/spec-check.py --write`; never edit a spec cell here. -->", "",
          f"# {L['title']}", "", L["how"], "", f"## {L['reqs']}", ""]
    rows = []
    for f in live:
        crit = "<br>".join(esc(f"{c.id} {c.text}") for c in f.criteria) or "-"
        r = (replies.get(f.id, []) + ["", ""])[:2]
        rows.append([f"[{f.id}]({Path(f.file).relative_to(SPECS).as_posix()}#{f.anchor})",
                     esc(f.statement), f.priority, crit, ", ".join(f.open_issues) or "-",
                     esc(r[0]), esc(r[1])])
    md += table(L["req_head"], rows) if rows else [L["none"]]
    md += ["", f"## {L['ois']}", ""]
    rows = [[o["id"], esc(o["question"]), esc(o["blocks"]) or "-", esc(o["owner"]),
             esc(o["needed_by"]) or "-", esc((replies.get(o["id"]) or [""])[-1])] for o in ois]
    md += table(L["oi_head"], rows) if rows else [L["none"]]
    md += ["", f"## {L['ass']}", ""]
    rows = []
    for a in ass:
        r = (replies.get(a["id"], []) + ["", ""])[:2]
        rows.append([a["id"], esc(a["assumption"]), esc(a["impact"]), esc(a["owner"]),
                     esc(r[0]), esc(r[1])])
    md += table(L["as_head"], rows) if rows else [L["none"]]
    retired = [f for f in frs if f.status in RETIRED]
    if retired:
        md += ["", f"{L['retired']}: " + ", ".join(f"{f.id} ({f.status})" for f in retired)]
    sheet = "\n".join(md) + "\n"

    index = {
        "schema": 1,
        "about": "Generated by spec-check.py from docs/specs/. Read this before any section; "
                 "open a section only at the file and anchor of the FR you act on.",
        "frs": [{
            "id": f.id, "title": f.title, "statement": f.statement, "priority": f.priority,
            "status": f.status, "hash": f.hash,
            **({"issue": f.issue.strip()} if f.issue.strip() else {}),
            "decision": REPLIES.get((replies.get(f.id) or [""])[0].strip().lower(), ""),
            "criteria": len(f.criteria), "criteria_ids": [c.id for c in f.criteria],
            "criteria_form": sorted({c.form for c in f.criteria}),
            "open_issues": f.open_issues, "tasks": sorted(f.tasks),
            "file": f.file, "anchor": f.anchor,
        } for f in frs],
        "open_issues": [{"id": o["id"], "question": o["question"], "owner": o["owner"],
                         "needed_by": o["needed_by"], "status": o["status"],
                         "blocks": [m.group("id") for m in FR_MENTION.finditer(o["blocks"])]}
                        for o in ois],
        "assumptions": [{"id": a["id"], "assumption": a["assumption"],
                         "confirmed": a["confirmed"]} for a in ass],
    }
    return sheet, json.dumps(index, indent=1, ensure_ascii=False) + "\n"


# ------------------------------------------------------------------------- the HTML sheet
HTML_STYLE = """
body{font:16px/1.5 system-ui,sans-serif;margin:1.5rem;color:#1b1f24;background:#fff}
h1{margin:0 0 .5rem}h2{margin:2rem 0 .5rem}p{margin:.25rem 0 1rem}
table{border-collapse:collapse;width:100%}
th,td{border:1px solid #c9d1d9;padding:.4rem .6rem;text-align:left;vertical-align:top}
th{background:#f3f5f7}td.id,td.pri{white-space:nowrap}
td ul{margin:0;padding-left:1.1rem}
input[type=text]{width:100%;min-width:12rem;box-sizing:border-box;font:inherit;padding:.25rem}
label.dec{display:inline-block;margin-right:.75rem;white-space:nowrap}
textarea{width:100%;min-height:9rem;box-sizing:border-box;font:14px/1.4 ui-monospace,monospace}
button{font:inherit;padding:.35rem .9rem;margin-top:.5rem;cursor:pointer}
@media(prefers-color-scheme:dark){body{background:#0d1117;color:#e6edf3}
th{background:#161b22}th,td{border-color:#30363d}textarea,input,button{background:#161b22;color:inherit}}
""".strip()

# Everything from the spec reaches the page as JSON text and leaves it as textContent or a form
# value: no innerHTML, no outerHTML, no insertAdjacentHTML, no document.write.
HTML_SCRIPT = r"""
(function () {
  "use strict";
  var data = JSON.parse(document.getElementById("spec-data").textContent);
  var L = data.labels, app = document.getElementById("app"), fields = [];
  function el(tag, text, cls) {
    var e = document.createElement(tag);
    if (text !== null && text !== undefined) { e.textContent = text; }
    if (cls) { e.className = cls; }
    return e;
  }
  function td(child, cls) {
    var c = el("td", null, cls);
    if (typeof child === "string") { c.textContent = child; } else if (child) { c.appendChild(child); }
    return c;
  }
  function table(head) {
    var t = el("table"), tr = el("tr");
    head.forEach(function (h) { tr.appendChild(el("th", h)); });
    t.appendChild(el("thead")).appendChild(tr);
    t.appendChild(el("tbody"));
    return t;
  }
  function textInput(label, value) {
    var i = el("input"); i.type = "text"; i.value = value || ""; i.setAttribute("aria-label", label);
    i.addEventListener("input", refresh);
    return i;
  }
  function radios(id, value) {
    var box = el("div"), group = [];
    [["yes", L.dec_yes], ["no", L.dec_no], ["change", L.dec_change]].forEach(function (d) {
      var lab = el("label", null, "dec"), r = el("input");
      r.type = "radio"; r.name = "dec-" + id; r.value = d[0]; r.checked = (d[0] === value);
      r.addEventListener("change", refresh);
      lab.appendChild(r); lab.appendChild(document.createTextNode(" " + d[1]));
      box.appendChild(lab); group.push(r);
    });
    box.value = function () {
      for (var k = 0; k < group.length; k++) { if (group[k].checked) { return group[k].value; } }
      return "";
    };
    return box;
  }
  function list(items) {
    if (!items.length) { return "-"; }
    var ul = el("ul");
    items.forEach(function (x) { ul.appendChild(el("li", x)); });
    return ul;
  }
  function section(title, head, rows) {
    app.appendChild(el("h2", title));
    if (!rows.length) { app.appendChild(el("p", L.none)); return; }
    var t = table(head), body = t.lastChild;
    rows.forEach(function (r) { body.appendChild(r); });
    app.appendChild(t);
  }
  function row(cells) {
    var tr = el("tr");
    cells.forEach(function (c) { tr.appendChild(c); });
    return tr;
  }

  section(L.reqs, L.req_head, data.frs.map(function (f) {
    var d = radios(f.id, f.decision), c = textInput(L.html_comment, f.comment);
    fields.push({id: f.id, dec: d, text: c});
    return row([td(f.id, "id"), td(f.statement), td(f.priority, "pri"), td(list(f.criteria)),
                td(f.open_issues.join(", ") || "-"), td(d), td(c)]);
  }));
  section(L.ois, L.oi_head, data.ois.map(function (o) {
    var a = textInput(L.html_answer, o.answer);
    fields.push({id: o.id, text: a});
    return row([td(o.id, "id"), td(o.question), td(o.blocks || "-"), td(o.owner),
                td(o.needed_by || "-"), td(a)]);
  }));
  section(L.ass, L.as_head, data.assumptions.map(function (a) {
    var d = radios(a.id, a.decision), c = textInput(L.html_comment, a.comment);
    fields.push({id: a.id, dec: d, text: c});
    return row([td(a.id, "id"), td(a.assumption), td(a.impact), td(a.owner), td(d), td(c)]);
  }));

  app.appendChild(el("h2", L.html_block));
  var out = el("textarea"), copy = el("button", L.html_copy), note = el("p");
  out.readOnly = true; out.setAttribute("aria-label", L.html_block); copy.type = "button";
  app.appendChild(out); app.appendChild(copy); app.appendChild(note);

  function clean(s) { return String(s).replace(/\s+/g, " ").replace(/\|/g, "/").trim(); }
  function refresh() {
    var lines = [];
    fields.forEach(function (f) {
      var dec = f.dec ? f.dec.value() : "", txt = clean(f.text.value);
      if (!dec && !txt) { return; }
      lines.push(f.dec ? f.id + " | " + dec + " | " + txt : f.id + " | " + txt);
    });
    out.value = lines.length ? "spec-check replies\n" + lines.join("\n") + "\n" : "";
    note.textContent = lines.length ? "" : L.html_empty;
  }
  copy.addEventListener("click", function () {
    out.select();
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(out.value);
    } else { try { document.execCommand("copy"); } catch (e) { return; } }
    note.textContent = L.html_copied;
  });
  refresh();
})();
""".strip()


def render_html(spec: dict, replies: dict[str, list[str]], lang: str, labels: dict) -> str:
    """The sheet as one self-contained page: yes / no / change controls and a paste-back block.

    No server and no network: the page cannot send anything. confirmation.md stays the source of
    replies; the block this page produces is folded into it with `spec-check.py --replies`."""
    def reply(rid: str) -> list[str]:
        return (replies.get(rid, []) + ["", ""])[:2]

    frs = [f for f in sorted(spec["frs"].values(), key=lambda f: fr_sort_key(f.id))
           if f.status not in RETIRED]
    ois = [o for o in sorted(spec["ois"].values(), key=lambda o: o["id"])
           if o["status"].lower() not in ("resolved", "closed")]
    ass = sorted(spec["assumptions"].values(), key=lambda a: a["id"])
    keep = ("title", "reqs", "req_head", "ois", "oi_head", "ass", "as_head", "none", "dec_yes",
            "dec_no", "dec_change", "html_comment", "html_answer", "html_block", "html_copy",
            "html_copied", "html_empty")
    data = {
        "labels": {k: labels[k] for k in keep},
        "frs": [{"id": f.id, "statement": f.statement, "priority": f.priority,
                 "criteria": [f"{c.id} {c.text}" for c in f.criteria],
                 "open_issues": f.open_issues,
                 "decision": REPLIES.get(reply(f.id)[0].strip().lower(), ""),
                 "comment": reply(f.id)[1]} for f in frs],
        "ois": [{"id": o["id"], "question": o["question"], "blocks": o["blocks"],
                 "owner": o["owner"], "needed_by": o["needed_by"],
                 "answer": (replies.get(o["id"]) or [""])[-1]} for o in ois],
        "assumptions": [{"id": a["id"], "assumption": a["assumption"], "impact": a["impact"],
                         "owner": a["owner"],
                         "decision": REPLIES.get(reply(a["id"])[0].strip().lower(), ""),
                         "comment": reply(a["id"])[1]} for a in ass],
    }
    blob = (json.dumps(data, ensure_ascii=False, indent=1)
            .replace("<", "\\u003c").replace(">", "\\u003e").replace("&", "\\u0026"))
    esc_ = htmllib.escape
    return "\n".join([
        "<!DOCTYPE html>", f'<html lang="{esc_(lang)}">', "<head>", '<meta charset="utf-8">',
        '<meta name="viewport" content="width=device-width, initial-scale=1">',
        f"<title>{esc_(labels['title'])}</title>",
        "<!-- spec-check: generated. Regenerate with `spec-check.py --write --html`; replies come "
        "back through confirmation.md. -->",
        f"<style>\n{HTML_STYLE}\n</style>", "</head>", "<body>",
        f"<h1>{esc_(labels['title'])}</h1>", f"<p>{esc_(labels['html_intro'])}</p>",
        f'<noscript><p>{esc_(labels["html_no_js"])}</p></noscript>', '<div id="app"></div>',
        f'<script type="application/json" id="spec-data">\n{blob}\n</script>',
        f"<script>\n{HTML_SCRIPT}\n</script>", "</body>", "</html>", ""])


REPLY_ID = re.compile(rf"^(?:FR|AS|OI)-{MOD}\d{{1,5}}$")


def parse_reply_block(text: str, spec: dict, rep: Report) -> dict[str, list[str]]:
    """The block confirmation.html produces: `ID | decision | comment` (FR, AS) or `ID | answer`
    (OI), one per line, under a `spec-check replies` line. -> {id: reply cells}."""
    known = {f.id for f in spec["frs"].values() if f.status not in RETIRED}
    known |= set(spec["ois"]) | set(spec["assumptions"])
    out: dict[str, list[str]] = {}
    for n, raw in enumerate(text.replace("\r\n", "\n").split("\n"), 1):
        line = raw.strip()
        if not line or line.lower().startswith("spec-check replies"):
            continue
        parts = [x.strip() for x in line.split("|", 2)]
        rid = parts[0]
        if len(parts) < 2 or not REPLY_ID.match(rid):
            rep.err("decision", f"reply block line {n} is not 'ID | decision | comment': {line[:50]!r}")
            continue
        if rid not in known:
            rep.err("decision", f"reply block line {n}: {rid} is not in the sheet")
            continue
        if rid.startswith("OI-"):
            out[rid] = [line.split("|", 1)[1].strip()]
            continue
        decision = REPLIES.get(parts[1].lower(), None)
        if decision is None:
            rep.err("decision", f"reply block line {n}: {rid} reads {parts[1]!r}; write yes, no "
                                f"or change")
            continue
        out[rid] = [decision, parts[2] if len(parts) > 2 else ""]
    return out


# ------------------------------------------------------------------- recorded answers
ELICIT_STATUS = {"answered", "assumed", "open"}
ELICIT_DATES = {"date", "time", "timestamp", "at", "when", "created", "asked_at", "answered_at"}


def read_elicitation(root: Path, spec: dict, rep: Report) -> list[dict]:
    """docs/specs/.elicitation.json: every question asked and how it was settled. [] when absent."""
    path = root / SPECS / ELICITATION
    if not path.is_file():
        return []
    where = f"{SPECS}/{ELICITATION}"
    try:
        data = json.loads(read_utf8(path))
    except ValueError as e:
        rep.err("elicitation", f"{where} is not valid JSON: {e}")
        return []
    items = data.get("items") if isinstance(data, dict) else None
    if not isinstance(items, list):
        rep.err("elicitation", f'{where} must be {{"schema": 1, "items": [...]}}')
        return []
    seen: set[str] = set()
    for k, it in enumerate(items, 1):
        if not isinstance(it, dict):
            rep.err("elicitation", f"{where} item {k} is not an object")
            continue
        iid = str(it.get("id", ""))
        tag = f"{where} item {k} ({iid or 'no id'})"
        if not re.match(r"^Q-\d{1,4}$", iid):
            rep.err("elicitation", f"{tag} needs an id like Q-01")
        elif iid in seen:
            rep.err("elicitation", f"{tag} repeats an id")
        seen.add(iid)
        if not str(it.get("question", "")).strip():
            rep.err("elicitation", f"{tag} has no question")
        status = it.get("status")
        if status not in ELICIT_STATUS:
            rep.err("elicitation", f"{tag} status must be answered, assumed or open")
        if status == "answered" and not str(it.get("answer", "")).strip():
            rep.err("elicitation", f"{tag} is answered but records no answer")
        if status in ("assumed", "open"):
            ref = str(it.get("ref", ""))
            if ref not in spec["assumptions"] and ref not in spec["ois"]:
                rep.err("elicitation", f"{tag} is {status} but ref {ref!r} is no AS-nn or OI-nn "
                                       f"in section 11")
        stray = sorted(ELICIT_DATES & {str(key).lower() for key in it})
        if stray:
            rep.err("elicitation", f"{tag} carries {', '.join(stray)}: ids only, never a date")
    return [it for it in items if isinstance(it, dict)]


def elicitation_summary(items: list[dict], spec: dict) -> list[str]:
    """Answered against assumed, for /spec-ingest to show before it asks anything again."""
    count = {s: sum(1 for i in items if i.get("status") == s) for s in sorted(ELICIT_STATUS)}
    out = [f"elicitation: {count['answered']} answered, {count['assumed']} assumed, "
           f"{count['open']} open"]
    for it in items:
        if it.get("status") == "answered":
            out.append(f"  answered  {it.get('id')}  {it.get('question')} -> {it.get('answer')}")
    for it in items:
        if it.get("status") in ("assumed", "open"):
            ref = str(it.get("ref", ""))
            a = spec["assumptions"].get(ref)
            state = f" (confirmed: {a['confirmed'] or 'no'})" if a else ""
            out.append(f"  {it.get('status'):<9} {it.get('id')}  {it.get('question')} -> {ref}{state}")
    return out


# ------------------------------------------------------------------------ change impact
def old_spec_from_git(root: Path, ref: str, dest: Path) -> None:
    """Write docs/specs/**/*.md as of `ref` into dest, so the same reader can parse it."""
    if not ref or ref.startswith("-"):
        raise CheckError(f"--impact needs a git ref (a branch, tag or commit), not {ref!r}")
    git = shutil.which("git")
    if not git:
        raise CheckError("--impact needs git on PATH")

    def run_git(*args: str) -> bytes:
        proc = subprocess.run([git, "-C", str(root), *args], capture_output=True)
        if proc.returncode != 0:
            msg = proc.stderr.decode("utf-8", "replace").strip().splitlines()
            raise CheckError(f"git {args[0]} failed under {root}: {msg[-1] if msg else 'no output'}")
        return proc.stdout

    run_git("rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}")
    names = run_git("ls-tree", "-r", "--name-only", "-z", ref, "--", SPECS).split(b"\0")
    for raw in names:
        name = raw.decode("utf-8", "replace")
        if not name.endswith(".md") or Path(name).name == SHEET:
            continue
        target = dest / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(run_git("show", f"{ref}:{name}"))


def impact_rows(old: dict[str, "FR"], new: dict[str, "FR"], scan: TestScan,
                refs: dict[str, list[str]]) -> list[dict]:
    """Per FR whose hash moved, appeared or vanished since `old`: what cites it."""
    rows = []
    for fid in sorted(set(old) | set(new), key=fr_sort_key):
        a, b = old.get(fid), new.get(fid)
        if a and b and a.hash == b.hash:
            continue
        change = "new" if not a else "removed" if not b else "changed"
        fr = b or a
        tests: list[str] = []
        for path in list(scan.fr.get(fid, [])) + [t for c in fr.criteria
                                                  for m in [AC_ANY.match(c.id)] if m
                                                  for t in scan.ac.get(ac_key(m), [])]:
            if path not in tests:
                tests.append(path)
        done = set(b.done_tasks) if b else set()
        tasks = sorted(set(refs.get(fid, [])) | (set(b.tasks) if b else set()))
        rows.append({"id": fid, "change": change, "from": a.hash if a else "-",
                     "to": b.hash if b else "-", "criteria": [c.id for c in fr.criteria],
                     "tasks": [t + (" (Done)" if t in done else "") for t in tasks],
                     "tests": tests})
    return rows


def format_impact(ref: str, rows: list[dict]) -> list[str]:
    if not rows:
        return [f"impact: no FR changed since {ref}"]
    out = [f"impact: {len(rows)} FR(s) changed since {ref}"]
    for r in rows:
        out.append(f"  {r['id']}  {r['change']}  {r['from']} -> {r['to']}")
        out.append(f"      criteria  {', '.join(r['criteria']) or '-'}")
        out.append(f"      tasks     {', '.join(r['tasks']) or '-'}")
        out.append(f"      tests     {', '.join(r['tests']) or '-'}")
    return out


# ------------------------------------------------------------------------------- running
def run(root: Path, write: bool, lang: str | None, html: bool = False, evidence: bool = False,
        reply_block: str | None = None) -> Report:
    rep = Report()
    spec = read_spec(root, rep)
    marks: list[tuple[str, str, str]] = []
    refs: dict[str, list[str]] = {}
    read_tasks(root, spec["frs"], rep, marks, refs)
    scan = scan_tests(root)
    check_hash_marks(spec["frs"], marks + scan.marks, rep)
    if evidence:
        check_evidence(spec["frs"], scan, rep)
    items = read_elicitation(root, spec, rep)
    rep.spec, rep.scan, rep.refs, rep.elicitation = spec, scan, refs, items

    sheet_p, index_p = root / SPECS / SHEET, root / SPECS / INDEX
    html_p = root / SPECS / SHEET_HTML
    old_lang, replies = read_replies(sheet_p, rep)
    lang = lang or old_lang or "en"
    labels = load_labels(root, lang)
    if reply_block is not None:
        replies.update(parse_reply_block(reply_block, spec, rep))
    sheet, index = render(spec, replies, lang, labels)
    want_html = html or html_p.is_file()
    page = render_html(spec, replies, lang, labels) if want_html else ""

    for fr in spec["frs"].values():
        decision = REPLIES.get((replies.get(fr.id) or [""])[0].strip().lower(), "")
        if decision == "yes" and fr.status == "Draft":
            rep.warnings.append(f"{fr.id} was confirmed in the sheet; set **Status**: Confirmed "
                                f"in 05 and add a revision row")
        elif decision in ("no", "change"):
            rep.warnings.append(f"{fr.id} came back '{decision}' - fold the comment in with "
                                f"/spec-ingest before implementing it")
        if fr.status == "Confirmed" and fr.open_issues:
            rep.warnings.append(f"{fr.id} is Confirmed but still blocked by "
                                f"{', '.join(fr.open_issues)}")

    outputs = [(sheet_p, sheet), (index_p, index)] + ([(html_p, page)] if want_html else [])
    if write and (root / SPECS).is_dir():
        for path, text in outputs:
            path.write_bytes(text.encode("utf-8"))
    for p, want in outputs:
        if not p.is_file():
            rep.err("stale", f"{SPECS}/{p.name} is missing - run spec-check.py --write")
        elif p.read_bytes() != want.encode("utf-8"):
            rep.err("stale", f"{SPECS}/{p.name} no longer matches the spec - run "
                             f"spec-check.py --write and review the diff")
    return rep


# ----------------------------------------------------------------------------- self-test
FIXTURE_05 = """---
title: "Functional requirements"
---

# Functional requirements

<!-- FR-99 in a comment is guidance, never a mention. -->

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | Approvers can reject a request with a reason | Must | approver |
| [FR-02](#fr-02) | Requesters see the status of their requests | Should | requester |

## FR-01 Reject a request {#fr-01}

**Priority**: Must
**Status**: Draft
**Actor**: approver

### Business rules

| ID | Rule | Source |
|----|------|--------|
| BR-01 | A rejection needs a reason | policy |

### Acceptance criteria

- [ ] AC-01.1 Given a pending request, when the approver rejects it with a reason, then its status is Rejected.
- [ ] AC-01.2 Given a pending request, when the approver rejects it with no reason, then the rejection is refused.

### Dependencies

- Blocked by: [OI-01](11-assumptions-constraints.md#oi-01)

## FR-02 Show status {#fr-02}

**Priority**: Should
**Status**: Confirmed

### Acceptance criteria

- [ ] AC-02.1 Done when the requester's list shows the status of every request they own.
- [ ] AC-02.2 Given another user's request, when the requester opens its URL, then access is denied.

## Use cases

| ID | Use case | Actor | Precondition | Main success scenario | Serves |
|----|----------|-------|--------------|-----------------------|--------|
| UC-01 | Reject | approver | pending | rejects | [FR-01](#fr-01) |
"""

FIXTURE_11 = """---
title: "Assumptions and constraints"
---

## Assumptions

| ID | Assumption | Why we are assuming it | Impact if false | Owner | Confirmed |
|----|-----------|------------------------|-----------------|-------|-----------|
| AS-01 | One approver per request | implied | the flow changes | PO | No |

## Open issues

| ID | Question | Blocks | Owner | Needed by | Status |
|----|----------|--------|-------|-----------|--------|
| OI-01 {#oi-01} | Is a reason mandatory for every rejection? | [FR-01](05-functional-requirements.md#fr-01) | PO | sprint 2 | Open |

### Resolved issues

| ID | Question | Resolution | Decided by |
|----|----------|-----------|------------|
| OI-00 | Email or in-app? | in-app | PO |
"""

FIXTURE_TASK = """---
title: "TASK-001: reject"
status: Active
fr: FR-01
---
"""


FIXTURE_07 = """---
title: "Non-functional requirements"
---

## Performance

| ID | Requirement | Target | Measured how | Applies to |
|----|-------------|--------|--------------|------------|
| NFR-PERF-01 | Status list response | p95 under 300 ms at 50 users | APM | [FR-02](05-functional-requirements.md#fr-02) |

## Security

| ID | Requirement |
|----|-------------|
| NFR-SEC-01 | Authorisation is enforced server-side on every request. |
"""

FIXTURE_DONE = """---
title: "TASK-002: status"
status: Done
fr: FR-02
---

## Acceptance criteria

- [x] AC-02.1 and AC-02.2 hold.

## Evidence

| Criterion | Evidence |
|-----------|----------|
| AC-02.1 | screenshot of the list, QA-114 |
"""

FIXTURE_TEST = "def test_ac_02_2_other_users_request_is_denied():\n    pass\n"

FIXTURE_ELICIT = {"schema": 1, "items": [
    {"id": "Q-01", "question": "Is a reason mandatory?", "status": "assumed", "ref": "AS-01"},
    {"id": "Q-02", "question": "Who approves?", "status": "answered", "answer": "the line manager"},
    {"id": "Q-03", "question": "Email or in-app?", "status": "open", "ref": "OI-01"}]}


def _fixture(base: Path, extras: bool = True) -> Path:
    root = base / "repo"
    (root / SPECS).mkdir(parents=True)
    (root / "docs/tasks/active").mkdir(parents=True)
    (root / SPECS / "05-functional-requirements.md").write_text(FIXTURE_05, encoding="utf-8")
    (root / SPECS / "11-assumptions-constraints.md").write_text(FIXTURE_11, encoding="utf-8")
    (root / "docs/tasks/active/TASK-001-reject.md").write_text(FIXTURE_TASK, encoding="utf-8")
    if extras:
        (root / SPECS / "07-non-functional-requirements.md").write_text(FIXTURE_07, encoding="utf-8")
        (root / "docs/tasks/done").mkdir(parents=True)
        (root / "docs/tasks/done/TASK-002-status.md").write_text(FIXTURE_DONE, encoding="utf-8")
        (root / "tests").mkdir()
        (root / "tests/test_status.py").write_text(FIXTURE_TEST, encoding="utf-8")
        (root / SPECS / ELICITATION).write_text(json.dumps(FIXTURE_ELICIT), encoding="utf-8")
    return root


def _edit(root: Path, rel: str, old: str, new: str) -> bool:
    path = root / rel
    src = path.read_text(encoding="utf-8")
    if old not in src:
        return False
    path.write_text(src.replace(old, new, 1), encoding="utf-8")
    return True


def self_test_new() -> list[str]:
    """The checks added after the first release: each fires on a planted defect, stays quiet on its
    negative control, and `vague` and `nfr-measure` never become errors."""
    bad: list[str] = []
    f05, f07 = "docs/specs/05-functional-requirements.md", "docs/specs/07-non-functional-requirements.md"
    elicit = f"{SPECS}/{ELICITATION}"

    # -- the clean fixture raises none of the new warnings, with every opt-in switched on
    with tempfile.TemporaryDirectory() as tmp:
        root = _fixture(Path(tmp))
        rep = run(root, write=True, lang="en", html=True, evidence=True)
        if rep.errors:
            bad.append(f"clean fixture with --evidence --html reports {rep.errors}")
        for code in ("vague", "nfr-measure", "fr-hash"):
            if code in rep.warn_codes():
                bad.append(f"{code}: the clean fixture raised it ({rep.warnings})")
        idx = json.loads((root / SPECS / INDEX).read_text(encoding="utf-8"))
        if not all(re.match(r"^[0-9a-f]{8}$", f.get("hash", "")) for f in idx["frs"]):
            bad.append("fr-hash: index.json rows carry no 8-digit hash")
        if any("issue" in f for f in idx["frs"]):
            bad.append("issue: an FR with no **Issue** got an issue key")

    # -- warnings: planted defect -> that warning, and never an error
    warn_cases = {
        "vague (criterion)": (f05, "shows the status of every request they own",
                              "shows the status of every request they own quickly", "vague"),
        "vague (NFR)": (f07, "p95 under 300 ms at 50 users", "fast and robust", "vague"),
        "vague (Japanese)": (f05, "shows the status of every request they own",
                             "適切に表示する", "vague"),
        "nfr-measure": (f07, "p95 under 300 ms at 50 users", "as short as practical",
                        "nfr-measure"),
    }
    for label, (rel, old, new, code) in warn_cases.items():
        with tempfile.TemporaryDirectory() as tmp:
            root = _fixture(Path(tmp))
            if not _edit(root, rel, old, new):
                bad.append(f"{label}: mutation anchor not found")
                continue
            rep = run(root, write=True, lang="en")
            if code not in rep.warn_codes():
                bad.append(f"{label}: planted defect did not warn (got {sorted(rep.warn_codes())})")
            if rep.errors:
                bad.append(f"{label}: a heuristic warning became an error: {rep.errors}")
    # negative controls: something measurable in the same sentence silences `vague`; a number,
    # a unit or a named standard satisfies `nfr-measure`
    for label, (rel, old, new) in {
        "vague, quoted text": (f05, "shows the status of every request they own",
                               'shows the status of every request they own quickly, "Pending"'),
        "vague, a number": (f05, "shows the status of every request they own",
                            "shows the status of every request they own quickly, within 2 s"),
        "nfr-measure, a unit": (f07, "p95 under 300 ms at 50 users", "within a few seconds"),
        "nfr-measure, a standard": (f07, "p95 under 300 ms at 50 users", "per OWASP ASVS"),
    }.items():
        with tempfile.TemporaryDirectory() as tmp:
            root = _fixture(Path(tmp))
            _edit(root, rel, old, new)
            rep = run(root, write=True, lang="en")
            if rep.warn_codes() & {"vague", "nfr-measure"}:
                bad.append(f"{label}: warned although the sentence is measurable ({rep.warnings})")

    # -- fr-hash: content moves the hash, status and ticks do not, a stale record is listed
    with tempfile.TemporaryDirectory() as tmp:
        root = _fixture(Path(tmp))
        run(root, write=True, lang="en")
        first = {f["id"]: f["hash"] for f in json.loads(
            (root / SPECS / INDEX).read_text(encoding="utf-8"))["frs"]}
        _edit(root, f05, "**Status**: Confirmed", "**Status**: Draft")
        _edit(root, f05, "- [ ] AC-02.1", "- [x] AC-02.1")
        _edit(root, f05, "**Priority**: Should", "**Priority**: Should\n**Issue**: #12")
        run(root, write=True, lang="en")
        idx = {f["id"]: f for f in json.loads((root / SPECS / INDEX).read_text(encoding="utf-8"))["frs"]}
        if idx["FR-02"]["hash"] != first["FR-02"]:
            bad.append("fr-hash: Status, Issue or a tick box moved the hash")
        if idx["FR-02"].get("issue") != "#12":
            bad.append("issue: **Issue** did not reach index.json")
        _edit(root, f05, "access is denied", "access is refused")
        run(root, write=True, lang="en")
        idx = {f["id"]: f for f in json.loads((root / SPECS / INDEX).read_text(encoding="utf-8"))["frs"]}
        if idx["FR-02"]["hash"] == first["FR-02"] or idx["FR-01"]["hash"] != first["FR-01"]:
            bad.append("fr-hash: an edited criterion did not move exactly its own FR's hash")
        task = root / "docs/tasks/active/TASK-001-reject.md"
        task.write_text(FIXTURE_TASK + f"\nbuilt against FR-01@{first['FR-01']}\n", encoding="utf-8")
        if "fr-hash" in run(root, write=True, lang="en").warn_codes():
            bad.append("fr-hash: a record of the CURRENT hash warned")
        task.write_text(FIXTURE_TASK + "\nbuilt against FR-01@00000000\n", encoding="utf-8")
        rep = run(root, write=True, lang="en")
        if "fr-hash" not in rep.warn_codes() or rep.errors:
            bad.append(f"fr-hash: a stale record was not listed as a warning ({rep.warnings})")
        (root / "tests/test_status.py").write_text(FIXTURE_TEST + "# FR-02@00000000\n", "utf-8")
        if not any("test_status.py" in w and "fr-hash" in w for w in run(
                root, write=True, lang="en").warnings):
            bad.append("fr-hash: a stale record in a test file was not listed")

    # -- evidence: opt-in, per criterion, tests or the task's evidence section
    ev_cases = {
        "evidence (no test)": ("tests/test_status.py", "ac_02_2", "ac_09_9"),
        "evidence (not in the evidence table)": ("docs/tasks/done/TASK-002-status.md",
                                                 "| AC-02.1 | screenshot", "| AC-09.9 | screenshot"),
    }
    for label, (rel, old, new) in ev_cases.items():
        with tempfile.TemporaryDirectory() as tmp:
            root = _fixture(Path(tmp))
            if not _edit(root, rel, old, new):
                bad.append(f"{label}: mutation anchor not found")
                continue
            if "evidence" in run(root, write=True, lang="en").codes():
                bad.append(f"{label}: --evidence is opt-in but fired without the flag")
            if "evidence" not in run(root, write=True, lang="en", evidence=True).codes():
                bad.append(f"{label}: planted defect not detected")
    with tempfile.TemporaryDirectory() as tmp:           # the criteria list is not evidence
        root = _fixture(Path(tmp))
        _edit(root, "docs/tasks/done/TASK-002-status.md", "| AC-02.1 | screenshot", "| x | screenshot")
        if "evidence" not in run(root, write=True, lang="en", evidence=True).codes():
            bad.append("evidence: a criterion ID in the task's criteria list counted as evidence")
    with tempfile.TemporaryDirectory() as tmp:           # a Draft FR or an unfinished task is exempt
        root = _fixture(Path(tmp), extras=True)
        (root / "docs/tasks/done/TASK-002-status.md").rename(
            root / "docs/tasks/done/TASK-002-status.txt")
        (root / "tests/test_status.py").unlink()
        if "evidence" in run(root, write=True, lang="en", evidence=True).codes():
            bad.append("evidence: a Confirmed FR with no Done task was held to it")

    # -- issue link
    with tempfile.TemporaryDirectory() as tmp:
        root = _fixture(Path(tmp))
        _edit(root, f05, "**Priority**: Should", "**Priority**: Should\n**Issue**: soon")
        if "issue" not in run(root, write=True, lang="en").codes():
            bad.append("issue: a malformed **Issue** was accepted")

    # -- recorded answers
    elicit_cases = {
        "assumed, ref missing": ('"ref": "AS-01"', '"ref": "AS-77"'),
        "answered, no answer": ('"answer": "the line manager"', '"answer": ""'),
        "a date": ('"id": "Q-02"', '"id": "Q-02", "date": "x"'),
        "duplicate id": ('"id": "Q-03"', '"id": "Q-02"'),
    }
    for label, (old, new) in elicit_cases.items():
        with tempfile.TemporaryDirectory() as tmp:
            root = _fixture(Path(tmp))
            if not _edit(root, elicit, old, new):
                bad.append(f"elicitation ({label}): mutation anchor not found")
                continue
            if "elicitation" not in run(root, write=True, lang="en").codes():
                bad.append(f"elicitation ({label}): planted defect not detected")
    with tempfile.TemporaryDirectory() as tmp:
        root = _fixture(Path(tmp))
        rep = run(root, write=True, lang="en")
        text = "\n".join(elicitation_summary(rep.elicitation, rep.spec))
        if "1 answered, 1 assumed, 1 open" not in text or "AS-01" not in text:
            bad.append(f"elicitation: the answered-against-assumed summary is wrong: {text!r}")

    # -- the HTML sheet and the reply block
    with tempfile.TemporaryDirectory() as tmp:
        root = _fixture(Path(tmp))
        _edit(root, f05, "Requesters see the status of their requests",
              "Requesters see </script><img src=x onerror=alert(1)> status")
        run(root, write=True, lang="en", html=True)
        page = (root / SPECS / SHEET_HTML).read_text(encoding="utf-8")
        blob = page.split('id="spec-data">', 1)[1].split("</script>", 1)[0]
        if "</script><img" in page or "<img" in page:
            bad.append("html: spec text reached the page unescaped")
        if json.loads(blob)["frs"][1]["statement"] != "Requesters see </script><img src=x " \
                                                      "onerror=alert(1)> status":
            bad.append("html: the embedded data does not round-trip")
        if re.search(r"innerHTML|outerHTML|insertAdjacentHTML|document\.write|https?://", page):
            bad.append("html: the page carries an HTML sink or a network address")
        if "stale" in run(root, write=False, lang=None).codes():
            bad.append("html: a fresh page reads as stale")
        _edit(root, f05, "**Priority**: Should", "**Priority**: Must")
        if "stale" not in run(root, write=False, lang=None).codes():
            bad.append("html: a page older than the spec did not read as stale")
        run(root, write=True, lang=None)
        block = "spec-check replies\nFR-02 | change | add SSO\nOI-01 | in-app\nAS-01 | yes | ok\n"
        rep = run(root, write=True, lang=None, reply_block=block)
        sheet_text = (root / SPECS / SHEET).read_text(encoding="utf-8")
        if rep.errors or "| change | add SSO |" not in sheet_text or "| in-app |" not in sheet_text:
            bad.append(f"replies: the pasted block did not reach the sheet ({rep.errors})")
        again = json.loads((root / SPECS / INDEX).read_text(encoding="utf-8"))
        if again["frs"][1]["decision"] != "change":
            bad.append("replies: the pasted decision did not reach index.json")
        for broken in ("FR-02 | maybe | x\n", "FR-88 | yes |\n", "rubbish\n"):
            if "decision" not in run(root, write=False, lang=None, reply_block=broken).codes():
                bad.append(f"replies: {broken.strip()!r} was accepted")

    # -- sheet languages from a labels file
    with tempfile.TemporaryDirectory() as tmp:
        root = _fixture(Path(tmp))
        try:
            run(root, write=True, lang="de")
            bad.append("labels: an unknown language with no labels file was accepted")
        except CheckError as e:
            if "no labels for --lang de" not in str(e):
                bad.append(f"labels: the missing-file message does not say what to write: {e}")
        (root / SPECS / LABEL_DIR).mkdir()
        (root / SPECS / LABEL_DIR / "de.json").write_text(
            json.dumps({"title": "Bestaetigungsblatt", "reqs": "Anforderungen"}), encoding="utf-8")
        rep = run(root, write=True, lang="de", html=True)
        text = (root / SPECS / SHEET).read_text(encoding="utf-8")
        if rep.errors or "# Bestaetigungsblatt" not in text or "## Anforderungen" not in text \
                or "Open questions" not in text or "lang=de" not in text:
            bad.append("labels: a labels/<lang>.json did not drive the sheet")
        if "Anforderungen" not in (root / SPECS / SHEET_HTML).read_text(encoding="utf-8"):
            bad.append("labels: the HTML sheet ignored the labels file")
        run(root, write=True, lang=None)
        if "lang=de" not in (root / SPECS / SHEET).read_text(encoding="utf-8"):
            bad.append("labels: the chosen language was not kept")
        (root / SPECS / LABEL_DIR / "de.json").write_text(json.dumps({"req_head": ["x"]}), "utf-8")
        try:
            run(root, write=True, lang="de")
            bad.append("labels: a header list of the wrong length was accepted")
        except CheckError:
            pass

    # -- change impact: the pure part everywhere, the git part when git exists
    with tempfile.TemporaryDirectory() as tmp:
        old_root = _fixture(Path(tmp) / "a")
        new_root = _fixture(Path(tmp) / "b")
        _edit(new_root, f05, "then its status is Rejected", "then its status is Refused")
        old_rep, new_rep = Report(), Report()
        old_spec, new_spec = read_spec(old_root, old_rep), read_spec(new_root, new_rep)
        refs: dict[str, list[str]] = {}
        (new_root / "docs/tasks/active/TASK-001b-refuse.md").write_text(
            FIXTURE_TASK.replace("TASK-001", "TASK-001b"), encoding="utf-8")
        read_tasks(new_root, new_spec["frs"], new_rep, None, refs)
        (new_root / "tests").mkdir(exist_ok=True)
        (new_root / "tests/test_reject.py").write_text("# covers AC-01.2\n", encoding="utf-8")
        (new_root / "tests/test_flow.py").write_text("# the FR-01 flow\n", encoding="utf-8")
        rows = impact_rows(old_spec["frs"], new_spec["frs"], scan_tests(new_root), refs)
        if [r["id"] for r in rows] != ["FR-01"] or rows[0]["change"] != "changed":
            bad.append(f"impact: wrong FRs listed: {[(r['id'], r['change']) for r in rows]}")
        elif rows[0]["tasks"] != ["TASK-001", "TASK-001b"] \
                or sorted(rows[0]["tests"]) != ["tests/test_flow.py", "tests/test_reject.py"] \
                or rows[0]["criteria"] != ["AC-01.1", "AC-01.2"]:
            bad.append(f"impact: tasks, criteria or tests missing: {rows[0]}")
        if impact_rows(old_spec["frs"], old_spec["frs"], TestScan(), {}):
            bad.append("impact: an unchanged spec listed FRs")
        gone = {k: v for k, v in old_spec["frs"].items() if k != "FR-02"}
        if [(r["id"], r["change"]) for r in impact_rows(gone, old_spec["frs"], TestScan(), {})] \
                != [("FR-02", "new")]:
            bad.append("impact: a new FR was not listed as new")

        git = shutil.which("git")
        if git:
            def g(*args: str) -> None:
                subprocess.run([git, "-C", str(new_root), "-c", "user.name=t", "-c",
                                "user.email=t@t", "-c", "commit.gpgsign=false", *args],
                               check=True, capture_output=True)
            try:
                text_fixed = (new_root / f05).read_text(encoding="utf-8")
                (new_root / f05).write_text(text_fixed.replace("Refused", "Rejected"), "utf-8")
                g("init", "-q")
                g("add", "-A")
                g("commit", "-q", "-m", "base")
                (new_root / f05).write_text(text_fixed, encoding="utf-8")
                rep = run(new_root, write=True, lang="en")
                with tempfile.TemporaryDirectory() as old_tmp:
                    old_spec_from_git(new_root, "HEAD", Path(old_tmp))
                    got = read_spec(Path(old_tmp), Report())
                rows = impact_rows(got["frs"], rep.spec["frs"], rep.scan, rep.refs)
                if [r["id"] for r in rows] != ["FR-01"]:
                    bad.append(f"impact: git ref comparison listed {[r['id'] for r in rows]}")
                for ref in ("no-such-ref", "--output=x"):
                    try:
                        old_spec_from_git(new_root, ref, Path(old_tmp))
                        bad.append(f"impact: ref {ref!r} was accepted")
                    except CheckError as e:
                        if ref.startswith("-") != ("needs a git ref" in str(e)):
                            bad.append(f"impact: ref {ref!r} was refused for the wrong reason: {e}")
            except (subprocess.CalledProcessError, OSError) as e:
                bad.append(f"impact: the git fixture failed: {e}")
    return bad


def self_test() -> list[str]:
    """Every detector must fire on a planted defect, and the clean fixture must pass."""
    failures: list[str] = []
    f05 = "docs/specs/05-functional-requirements.md"
    f11 = "docs/specs/11-assumptions-constraints.md"
    mutations = {
        "dup-id": (f05, "## FR-02 Show status {#fr-02}", "## FR-01 Show status {#fr-01}"),
        "dup-id (table row)": (f11, "| OI-00 | Email", "| OI-01 | Email"),
        "anchor": (f05, "## FR-02 Show status {#fr-02}", "## FR-02 Show status"),
        "priority": (f05, "**Priority**: Should", "**Priority**: High"),
        "status": (f05, "**Status**: Confirmed", "**Status**: Approved"),
        "no-criteria": (f05, "- [ ] AC-02.1 Done when the requester's list shows the status "
                             "of every request they own.\n- [ ] AC-02.2 Given another user's "
                             "request, when the requester opens its URL, then access is denied.\n",
                        ""),
        "negative-case": (f05, "- [ ] AC-02.2 Given another user's request, when the requester "
                               "opens its URL, then access is denied.\n", ""),
        "criterion-id": (f05, "AC-02.2 Given", "AC-03.2 Given"),
        "criterion-form": (f05, "AC-01.1 Given a pending request, when",
                           "AC-01.1 The approver can reject, when"),
        "undefined-ref": (f05, "| [FR-02](#fr-02) | Requesters", "| [FR-07](#fr-07) | Requesters"),
        "owner": (f11, "[FR-01](05-functional-requirements.md#fr-01) | PO |",
                  "[FR-01](05-functional-requirements.md#fr-01) |  |"),
        "task-ref": ("docs/tasks/active/TASK-001-reject.md", "fr: FR-01", "fr: FR-09"),
    }
    with tempfile.TemporaryDirectory() as tmp:
        root = _fixture(Path(tmp))
        rep = run(root, write=True, lang="en")
        if rep.errors:
            failures.append(f"clean fixture reports {rep.errors}")
        idx = json.loads((root / SPECS / INDEX).read_text(encoding="utf-8"))
        fr1 = idx["frs"][0]
        if (fr1["criteria"], fr1["open_issues"], fr1["tasks"]) != (2, ["OI-01"], ["TASK-001"]):
            failures.append(f"index row for FR-01 is wrong: {fr1}")
        if idx["frs"][1]["criteria_form"] != ["done-when", "gwt"]:
            failures.append("criterion forms are not recorded")

        # A human reply survives regeneration and reaches the index.
        sheet = root / SPECS / SHEET
        text = sheet.read_text(encoding="utf-8")
        row = next(ln for ln in text.split("\n") if ln.startswith("| [FR-02]"))
        if not row.endswith("|  |  |"):
            failures.append(f"sheet row has no empty reply cells: {row}")
        sheet.write_text(text.replace(row, row[:-len("|  |  |")] + "| yes | fine |"),
                         encoding="utf-8")
        _, replies = read_replies(sheet, Report())
        if replies.get("FR-02", [""])[0] != "yes":
            failures.append(f"reply not parsed back: {replies.get('FR-02')}")
        run(root, write=True, lang=None)
        idx = json.loads((root / SPECS / INDEX).read_text(encoding="utf-8"))
        if idx["frs"][1]["decision"] != "yes":
            failures.append("a sheet decision did not survive regeneration")

        # The sheet follows the spec: a changed statement makes it stale until --write.
        p = root / f05
        p.write_text(p.read_text(encoding="utf-8").replace("Approvers can reject",
                                                           "Approvers may reject"), "utf-8")
        if "stale" not in run(root, write=False, lang=None).codes():
            failures.append("stale: an edited spec did not make the sheet stale")
        run(root, write=True, lang=None)

        sheet.write_text(sheet.read_text(encoding="utf-8").replace("| yes |", "| maybe |"),
                         encoding="utf-8")
        if "decision" not in run(root, write=False, lang=None).codes():
            failures.append("decision: an invalid reply was accepted")

    with tempfile.TemporaryDirectory() as tmp:
        if "stale" not in run(_fixture(Path(tmp)), write=False, lang="en").codes():
            failures.append("stale: a spec set with no sheet and no index passed")

    for label, (rel, old, new) in mutations.items():
        code = label.split()[0]
        with tempfile.TemporaryDirectory() as tmp:
            root = _fixture(Path(tmp))
            p = root / rel
            src = p.read_text(encoding="utf-8")
            if old not in src:
                failures.append(f"{label}: mutation anchor not found in fixture")
                continue
            p.write_text(src.replace(old, new, 1), encoding="utf-8")
            got = run(root, write=True, lang="en").codes()
            if code not in got:
                failures.append(f"{label}: planted defect not detected (got {sorted(got)})")
    return failures + self_test_new()


def main() -> int:
    ap = argparse.ArgumentParser(description="Check a spec set and keep its confirmation sheet "
                                             "and agent index in sync with it.")
    ap.add_argument("--target", type=Path, default=Path("."), help="repo root (default: .)")
    ap.add_argument("--write", action="store_true",
                    help="regenerate docs/specs/confirmation.md and index.json, then check")
    ap.add_argument("--lang", default=None,
                    help="sheet language: en, ja, or any code with docs/specs/labels/<lang>.json; "
                         "kept on later runs once chosen")
    ap.add_argument("--html", action="store_true",
                    help="also write confirmation.html (kept in sync once it exists)")
    ap.add_argument("--replies", metavar="FILE",
                    help="fold the reply block from confirmation.html (FILE, or - for stdin) "
                         "into confirmation.md; implies --write")
    ap.add_argument("--evidence", action="store_true",
                    help="every criterion of a Confirmed FR with a Done task must be named in a "
                         "test or in that task's evidence section")
    ap.add_argument("--impact", metavar="REF",
                    help="list the FRs whose content changed since this git ref, with the "
                         "criteria, tasks and tests that cite them; writes nothing")
    ap.add_argument("--elicitation", action="store_true",
                    help="print the recorded answers against the recorded assumptions")
    ap.add_argument("--self-test", action="store_true", help="run only the self-test")
    args = ap.parse_args()
    if args.lang is not None and not LANG_CODE.match(args.lang):
        ap.error(f"--lang {args.lang!r}: use a two or three letter code such as en or ja")

    failures = self_test()
    if failures:
        print("spec-check: SELF-TEST FAILED - the checker cannot be trusted:", file=sys.stderr)
        for f in failures:
            print(f"  {f}", file=sys.stderr)
        return 2
    print("spec-check: self-test ok (every detector fires, clean fixture passes)")
    if args.self_test:
        return 0

    block = None
    if args.replies:
        block = (sys.stdin.read() if args.replies == "-"
                 else read_utf8(Path(args.replies)))
    root = args.target.resolve()
    write = args.write or block is not None
    rep = run(root, write and not args.impact, args.lang, html=args.html,
              evidence=args.evidence, reply_block=block)

    if args.impact:
        with tempfile.TemporaryDirectory() as tmp:
            old_spec_from_git(root, args.impact, Path(tmp))
            old = read_spec(Path(tmp), Report())
        for line in format_impact(args.impact, impact_rows(old["frs"], rep.spec["frs"],
                                                          rep.scan, rep.refs)):
            print(line)
        return 0
    if args.elicitation:
        for line in elicitation_summary(rep.elicitation, rep.spec):
            print(line)
    for w in rep.warnings:
        print(f"  warn  {w}")
    for code, msg in rep.errors:
        print(f"  FAIL  [{code}] {msg}")
    print(f"spec-check: {len(rep.errors)} error(s), {len(rep.warnings)} warning(s)"
          + (" - confirmation.md and index.json written" if write else ""))
    return 1 if rep.errors else 0


def cli() -> int:
    """main() with one-line errors: an agent reads stderr, and a traceback is noise to it."""
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        return main()
    except KeyboardInterrupt:
        return 130
    except (CheckError, OSError, ValueError) as e:
        print(f"spec-check: error: {' '.join(str(e).split())}", file=sys.stderr)
        return 2
    except Exception as e:  # noqa: BLE001 - one line; the traceback is opt-in
        if os.environ.get("SPEC_BUILDER_DEBUG"):
            raise
        print(f"spec-check: error: unexpected {type(e).__name__}: {' '.join(str(e).split())} "
              f"(set SPEC_BUILDER_DEBUG=1 for the traceback)", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(cli())
