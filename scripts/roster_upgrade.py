"""The upgrade half of check_roster.py: what happens to a harness that is already there.

Every "before" harness is built by the real 1.25.0 scaffolder from its own frozen assets
(scripts/freeze_baseline.py), never by today's: a gate that builds its own past cannot see that the
past was different. Each case is one story - build, change something, re-run, prune, look - and
MUTANTS names, for each safeguard in the scaffolder, the case that must go red without it.

A case is a generator of problem strings. It runs in its own folder, so cases run in parallel.
Stdlib only; imported by check_roster.py, which runs it.
"""
from __future__ import annotations

import concurrent.futures
import itertools
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import threading

from check_integration import SKILL, base_vars, load_checker
import freeze_baseline

CORE = {"orchestrator", "spec-guardian", "debugger", "devops", "ba-analyst"}
SPLIT = {"code-reviewer", "security-reviewer"}
RECORD = ".claude/harness.json"
CODE = ["purpose_code", "tests", "unit"]
SPEC_BUILDER = SKILL.parent / "spec-builder"

# What a 1.25 intake wrote: a roster row and a routing row for every seat. (seat, model, effort,
# work, the flag it needs)
SEATS = (("orchestrator", "opus", "high", "Planning a mission", ""),
         ("spec-guardian", "sonnet", "medium", "Scope lock", ""),
         ("debugger", "opus", "xhigh", "Failures", ""),
         ("devops", "sonnet", "medium", "CI and deploys", ""),
         ("ba-analyst", "sonnet", "high", "Specs and PRDs", ""),
         ("code-reviewer", "opus", "high", "", ""),
         ("security-reviewer", "opus", "high", "", ""),
         ("app-dev", "sonnet", "medium", "Billing", ""),
         ("qa-test", "sonnet", "medium", "", "tests"),
         ("data-modeler", "opus", "high", "Schema", "db"),
         ("researcher", "sonnet", "medium", "Evidence", "long"),
         ("strategist", "opus", "high", "Options", "long"),
         ("history-tracker", "haiku", "low", "Run archive", "long"),
         ("merge-manager", "sonnet", "medium", "Merges", "merge_gate"))


def tables(flags: list[str]) -> dict[str, str]:
    rows = [r for r in SEATS if not r[4] or r[4] in flags]
    return {
        "AGENT_ROSTER_TABLE": "| Agent | Model | Effort |\n|---|---|---|\n" + "\n".join(
            f"| `{s}` | {m} | {e} |" for s, m, e, _, _ in rows),
        "ROUTING_TABLE": "| Work | Agent |\n|---|---|\n| Review | `code-reviewer`, "
                         "`security-reviewer` |\n| Tests | `app-dev`, `qa-test` |\n" + "\n".join(
                             f"| {work} | `{s}` |" for s, _, _, work, _ in rows if work)}


OWN_SEAT = ("---\nname: {0}\ndescription: d\ntools: Read, Edit\nmodel: sonnet\neffort: medium\n"
            "maxTurns: 9\n---\nOurs.\n")
_CHECKER = load_checker()
_LOCK = threading.Lock()


def old_skill(work: pathlib.Path) -> pathlib.Path:
    """The whole 1.25.0 skill, unpacked from the two frozen files."""
    root = work / "skill-1.25"
    texts = dict(freeze_baseline.load(freeze_baseline.FIXTURE))
    base = freeze_baseline.load(freeze_baseline.BASELINE)
    texts.update({f"assets/{k}": v for k, v in base["text"].items()})
    for rel, text in texts.items():
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(text.encode("utf-8"))
    return root


class Lab:
    """One harness and the commands a user runs on it."""

    def __init__(self, work: pathlib.Path, old: pathlib.Path, scripts: pathlib.Path):
        self.root = work / "repo"
        self.root.mkdir(parents=True)
        self.old, self.scripts = old, scripts
        self.vars = base_vars()
        self.vars["vars"].update(PY="python3", REPO_DIR_LIST="repos/app", WORKSPACE_ROOT=".")
        for k in ("HOOK_RUNNER", "HOOK_EXT"):
            self.vars["vars"].pop(k, None)
        self.flags: list[str] = []
        self.log = ""

    def _run(self, *cmd: str) -> int:
        r = subprocess.run([sys.executable, *cmd], capture_output=True, text=True,
                           encoding="utf-8", errors="replace")
        self.log = r.stdout + r.stderr
        return r.returncode

    def _scaffold(self, script: pathlib.Path, assets: pathlib.Path, *extra: str) -> int:
        self.vars["flags"] = self.flags
        vf = self.root.parent / "vars.json"
        vf.write_text(json.dumps(self.vars), encoding="utf-8")
        return self._run(str(script), "--target", str(self.root), "--vars", str(vf),
                         "--assets", str(assets), *extra)

    def bootstrap(self, *flags: str, dev: bool = True) -> None:
        """Build the harness with 1.25.0 itself, with one dev seat the team wrote."""
        self.flags = ["posix", *flags] if not {"windows", "mixed_os"} & set(flags) else list(flags)
        if dev:
            self.vars["vars"] = {**tables(flags), **{k: v for k, v in self.vars["vars"].items()
                                                     if len(v) > 40 or "_TABLE" not in k}}
            self.write(".claude/agents/app-dev.md", OWN_SEAT.format("app-dev"))
        if self._scaffold(self.old / "scripts/scaffold.py", self.old / "assets"):
            raise RuntimeError(f"1.25.0 did not scaffold: {self.log[-400:]}")

    def run(self, *extra: str) -> int:
        return self._scaffold(self.scripts / "scaffold.py", SKILL / "assets", *extra)

    def toggle(self, *args: str) -> int:
        return self._run(str(self.root / ".claude/scripts/harness-toggle.py"), *args,
                         "--target", str(self.root))

    def read(self, rel: str) -> str:
        return (self.root / rel).read_text(encoding="utf-8")

    def write(self, rel: str, text: str) -> None:
        p = self.root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8", newline="\n")

    def edit(self, rel: str) -> None:
        self.write(rel, self.read(rel) + "\nTeam note: check the queue first.\n")

    def files(self) -> dict[str, bytes]:
        return {p.relative_to(self.root).as_posix(): p.read_bytes()
                for p in self.root.rglob("*") if p.is_file() and "__pycache__" not in p.parts}

    def seats(self) -> set[str]:
        return {p.stem for p in (self.root / ".claude/agents").glob("*.md")}

    # ---- expectations: each yields problems
    def expect(self, ok: bool, what: str):
        if not ok:
            yield f"{what} | {' '.join(self.log.split())[-260:]}"

    def expect_seats(self, want: set[str], when: str):
        got = self.seats()
        if got != want:
            yield f"{when}: seats missing {sorted(want - got)}, extra {sorted(got - want)}"

    def expect_same(self, before: dict[str, bytes], when: str, but: tuple[str, ...] = ()):
        now = self.files()
        diff = sorted(k for k in now.keys() | before.keys()
                      if now.get(k) != before.get(k) and k not in but)
        if diff:
            yield f"{when}: changed {diff[:5]}"

    def expect_clean(self, when: str):
        """No finding at the full stage: the tables name every seat and only those."""
        with _LOCK:
            found = [f for f in _CHECKER.run(self.root, "full") if f.check not in _CHECKER.WARN_CHECKS]
        for f in found[:4]:
            yield f"{when}: harness-check: {f.file}:{f.line} {f.message}"

    def expect_no_conflict(self, when: str):
        if " 0 conflict" not in self.log or "CONFLICT (" in self.log:
            named = re.findall(r"^  (\S+)  - no record", self.log, re.M)
            yield f"{when}: CONFLICT on files nobody edited: {named[:5]}"


LEAN_FLAGS = [*CODE, "db"]


def pristine(lab: Lab, flags: list[str], pack: set[str], lean: set[str]):
    """Nobody edited anything: re-run, dry run, prune, re-run, opt back in - never a conflict."""
    lab.bootstrap(*flags)
    yield from lab.expect_seats(pack | {"app-dev"}, "1.25.0")
    yield from lab.expect(lab.run() == 0 and "Roster kept:" in lab.log, "the re-run")
    yield from lab.expect_no_conflict("the re-run")
    yield from lab.expect_seats(pack | {"app-dev"}, "the re-run")
    yield from lab.expect_clean("the re-run")
    before = lab.files()
    yield from lab.expect(lab.run() == 0 and " 0 written, 0 updated" in lab.log, "a second re-run")
    yield from lab.expect_same(before, "a second re-run")
    yield from lab.expect(lab.run("--prune", "team_pack", "--dry-run") == 0, "the prune dry run")
    yield from lab.expect_same(before, "the prune dry run")
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "the prune")
    yield from lab.expect_no_conflict("the prune")
    yield from lab.expect_seats(lean | {"app-dev"}, "the prune")
    yield from lab.expect_clean("the prune")
    before = lab.files()
    yield from lab.expect(lab.run() == 0, "the re-run after the prune")
    yield from lab.expect_same(before, "the re-run after the prune")


def case_pristine(lab: Lab):
    yield from pristine(lab, LEAN_FLAGS, CORE | SPLIT | {"qa-test", "data-modeler"}, {"reviewer"})
    agents = lab.read("AGENTS.md")
    yield from lab.expect("| `reviewer` | opus | high |" in agents, "no `reviewer` roster row")
    yield from lab.expect("| Review | `reviewer` |" in agents and "| Failures | main session |"
                          in agents, "the routing rows were not re-pointed")
    yield from lab.expect("CRITERIA_SEATS" in lab.read(".claude/scripts/verify-plan.py")
                          and "command/spec-lock" in lab.read(".claude/scripts/harness-toggle.py"),
                          "a script stayed at 1.25")
    lab.flags = [*lab.flags, "team_pack"]
    pack = CORE | {"qa-test", "data-modeler", "app-dev"}
    yield from lab.expect(lab.run() == 0, "opting back in")
    yield from lab.expect_no_conflict("opting back in")
    yield from lab.expect_seats(pack | {"reviewer"}, "opting back in")
    yield from lab.expect_clean("opting back in")
    lab.flags = [*lab.flags, "split_review"]
    yield from lab.expect(lab.run() == 0, "splitting the review")
    yield from lab.expect_no_conflict("splitting the review")
    yield from lab.expect_seats(pack | SPLIT, "splitting the review")
    yield from lab.expect_clean("splitting the review")
    lab.flags = [f for f in lab.flags if f not in ("team_pack", "split_review")]
    yield from lab.expect(lab.run() == 0 and "Roster kept:" in lab.log, "dropping the flags")
    yield from lab.expect_seats(pack | SPLIT, "dropping the flags alone")
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "back to lean")
    yield from lab.expect_seats({"reviewer", "app-dev"}, "back to lean")


def case_pristine_windows(lab: Lab):
    yield from pristine(lab, ["windows", *CODE], CORE | SPLIT | {"qa-test"}, {"reviewer"})


def case_pristine_mixed_os(lab: Lab):
    yield from pristine(lab, ["mixed_os", "posix", *CODE, "hooks_strict", "long"],
                        CORE | SPLIT | {"qa-test", "researcher", "strategist", "history-tracker"},
                        {"reviewer", "researcher", "strategist", "history-tracker"})


def case_prune_first(lab: Lab):
    """The prune without the re-run before it: there is no record at all yet."""
    lab.bootstrap(*CODE)
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "the prune")
    yield from lab.expect_no_conflict("the prune")
    yield from lab.expect_seats({"reviewer", "app-dev"}, "the prune")
    yield from lab.expect_clean("the prune")


def case_edited(lab: Lab):
    """Edits survive a re-run; the move to lean waits for them, then ends clean."""
    lab.bootstrap(*CODE)
    edits = (".claude/agents/code-reviewer.md", ".claude/commands/review-changes.md",
             ".claude/scripts/verify-plan.py")
    for rel in edits:
        lab.write(rel, lab.read(rel) + "\n# Team note: check the queue first.\n")
    mine = {rel: lab.read(rel) for rel in edits}
    yield from lab.expect(lab.run() == 0, "the re-run")
    for rel, text in mine.items():
        yield from lab.expect(lab.read(rel) == text, f"the re-run overwrote the edit in {rel}")
        yield from lab.expect(f"  {rel}  - no record" in lab.log, f"{rel} is not a CONFLICT")
    before = lab.files()
    for extra in (("--dry-run",), ()):
        rc = lab.run("--prune", "team_pack", *extra)
        yield from lab.expect(rc == 1 and "NOTHING CHANGED" in lab.log, "the prune was not refused")
        yield from lab.expect_same(before, "the refused prune")
    yield from lab.expect("git rm .claude/agents/code-reviewer.md" in lab.log,
                          "the edited seat is not in the list")
    yield from lab.expect("--only claude/commands/review-changes.md --force" in lab.log,
                          "the edited command is not in the list")
    yield from lab.expect(".claude/scripts/verify-plan.py:1" in lab.log,
                          "a verify-plan.py that skips the criteria is not in the list")
    # Do what the list says.
    (lab.root / edits[0]).unlink()
    for rel in edits[1:]:
        lab.run("--only", rel.removeprefix(".claude/").join(("claude/", "")) if "commands" in rel
                else rel.removeprefix(".claude/"), "--force")
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "the prune after the list")
    yield from lab.expect_seats({"reviewer", "app-dev"}, "the prune after the list")
    yield from lab.expect_clean("the prune after the list")


def case_edit_kept(lab: Lab):
    """With a record, an edit is a CONFLICT only when there is something new to merge."""
    lab.bootstrap(*CODE)
    lab.run()
    lab.edit(".claude/rules/testing.md")
    mine = lab.read(".claude/rules/testing.md")
    yield from lab.expect(lab.run() == 0 and "YOURS" in lab.log, "an edited file is not listed")
    yield from lab.expect_no_conflict("an edit with nothing to merge")
    lab.flags = [*lab.flags, "tdd"]                       # changes the text of testing.md
    yield from lab.expect(lab.run() == 0 and "  .claude/rules/testing.md" in
                          lab.log.partition("CONFLICT (")[2], "an edit with news is no CONFLICT")
    yield from lab.expect(lab.read(".claude/rules/testing.md") == mine, "the edit was overwritten")
    yield from lab.expect("UPDATED (" in lab.log,
                          "the unedited files did not follow the flag")


def case_trimmed(lab: Lab):
    """A roster cut by hand stays cut, on a re-run and through the move."""
    lab.bootstrap(*CODE)
    gone = {"devops", "ba-analyst", "spec-guardian"}
    for s in gone:
        (lab.root / f".claude/agents/{s}.md").unlink()
    keep = CORE - gone | SPLIT | {"qa-test", "app-dev"}
    for n in ("first", "second"):
        lab.run()
        yield from lab.expect_seats(keep, f"the {n} re-run")
        yield from lab.expect("SEATS LEFT OUT" in lab.log, f"the {n} re-run does not say so")
    lab.run("--only", "claude/agents/devops.md")
    yield from lab.expect_seats(keep | {"devops"}, "--only for one seat")
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "the prune")
    yield from lab.expect_seats({"reviewer", "app-dev"}, "the prune")
    yield from lab.expect_clean("the prune")


def case_parked(lab: Lab):
    """A parked seat stays parked: no run brings it back or deletes it."""
    lab.bootstrap(*CODE)
    yield from lab.expect(lab.toggle("disable", "agent/qa-test", "--yes", "--reason", "x") == 0,
                          "1.25's own toggle")
    keep = CORE | SPLIT | {"app-dev"}
    lab.run()
    yield from lab.expect_seats(keep, "the re-run")
    lab.run("--prune", "team_pack")
    yield from lab.expect_seats({"reviewer", "app-dev"}, "the prune")
    yield from lab.expect((lab.root / ".claude/disabled/agents/qa-test.md").is_file(),
                          "the prune deleted a parked seat")
    yield from lab.expect_clean("the prune")


def case_merge_gate(lab: Lab):
    lab.bootstrap(*CODE, "merge_gate")
    before = lab.files()
    yield from lab.expect(lab.run("--prune", "team_pack") == 1, "pruned with merge_gate still set")
    yield from lab.expect_same(before, "the refused prune")
    yield from lab.expect(lab.run() == 0, "the re-run")
    yield from lab.expect_no_conflict("the re-run")
    lab.flags = [f for f in lab.flags if f != "merge_gate"]
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "the prune")
    yield from lab.expect_seats({"reviewer", "app-dev"}, "the prune")
    yield from lab.expect_clean("the prune")


def case_noncode(lab: Lab):
    tables = {"AGENT_ROSTER_TABLE": "| Agent | Model |\n|---|---|\n| `orchestrator` | opus |\n"
                                    "| `writer` | sonnet |\n| `checker` | opus |",
              "ROUTING_TABLE": "| Work | Agent |\n|---|---|\n| Docs | `writer` |\n| Checks | "
                               "`checker` |\n| Missions | `orchestrator` |"}
    lab.vars["vars"].update(tables)
    lab.bootstrap("purpose_docs", dev=False)
    yield from lab.expect(lab.run() == 0, "the re-run")
    yield from lab.expect_no_conflict("the re-run")
    yield from lab.expect_seats({"orchestrator", "writer", "checker"}, "the re-run")
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "the prune")
    yield from lab.expect_no_conflict("the prune")
    yield from lab.expect_seats({"writer", "checker"}, "the prune")
    yield from lab.expect_clean("the prune")
    # Lean and non-code has no file that says "lean": only the record tells a hand-made seat here
    # from the pack of a 1.x harness.
    lab.write(".claude/agents/devops.md", OWN_SEAT.format("devops"))
    lab.run()
    yield from lab.expect_seats({"writer", "checker", "devops"}, "a hand-made seat, then a re-run")
    yield from lab.expect("Roster kept" not in lab.log, "a hand-made seat was taken for the pack")


def case_hand_made_seat(lab: Lab):
    """A lean 2.0 harness with a debugger.md the team wrote is not a 1.x harness, even when the
    record is lost (LEAN_MARKER)."""
    lab.vars["vars"].update(AGENT_ROSTER_TABLE="| Agent |\n|---|\n| `reviewer` |",
                            ROUTING_TABLE="| Work | Agent |\n|---|---|\n| Review | `reviewer` |")
    lab.flags = ["posix", *CODE]
    yield from lab.expect(lab.run() == 0, "the first run")
    yield from lab.expect(lab.toggle("disable", "rule/ci", "--reason", "x") != 0,
                          "rule/ci can be switched off without --yes")
    lab.write(".claude/agents/debugger.md", OWN_SEAT.format("debugger"))
    for lost in (False, True):
        if lost:
            (lab.root / RECORD).unlink()
        lab.run()
        when = "without the record" if lost else "with the record"
        yield from lab.expect("Roster kept" not in lab.log, f"{when}: taken for the pack")
        yield from lab.expect_seats({"reviewer", "debugger"}, when)
        yield from lab.expect_no_conflict(when)
    yield from lab.expect((lab.root / RECORD).is_file(), "the lost record was not written again")


def case_merged_reviewer(lab: Lab):
    """1.25 with `solo_review`: one reviewer before, one after."""
    given = tables(CODE)
    lab.vars["vars"]["ROUTING_TABLE"] = given["ROUTING_TABLE"].replace(
        "`code-reviewer`, `security-reviewer`", "`reviewer`")
    lab.vars["vars"]["AGENT_ROSTER_TABLE"] = "\n".join(
        ln for ln in given["AGENT_ROSTER_TABLE"].replace("`code-reviewer`", "`reviewer`").split("\n")
        if "security-reviewer" not in ln)
    lab.bootstrap(*CODE, "solo_review")
    yield from lab.expect(lab.run() == 0 and "`solo_review` does nothing" in lab.log, "the re-run")
    yield from lab.expect_no_conflict("the re-run")
    yield from lab.expect_seats(CORE | {"reviewer", "qa-test", "app-dev"}, "the re-run")
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "the prune")
    yield from lab.expect_no_conflict("the prune")
    yield from lab.expect_seats({"reviewer", "app-dev"}, "the prune")
    yield from lab.expect_clean("the prune")


def case_split_without_pack(lab: Lab):
    lab.bootstrap(*CODE)
    lab.flags = [*lab.flags, "split_review"]
    yield from lab.expect(lab.run("--prune", "team_pack") == 0, "the prune")
    yield from lab.expect_no_conflict("the prune")
    yield from lab.expect_seats(SPLIT | {"app-dev"}, "the prune")
    yield from lab.expect_clean("the prune")


def case_unclear_row(lab: Lab):
    """A routing row that names a leaving seat in running text is for a person to change."""
    row = "| Incidents, after `debugger` has the cause | `app-dev` |"
    lab.vars["vars"]["ROUTING_TABLE"] = tables(CODE)["ROUTING_TABLE"] + "\n" + row
    lab.bootstrap(*CODE)
    before = lab.files()
    yield from lab.expect(lab.run("--prune", "team_pack") == 1 and row in lab.log,
                          "the row is not named")
    yield from lab.expect_same(before, "the refused prune")


def case_broken_record(lab: Lab):
    """A record a merge broke is "unknown": edits stay, nothing crashes, the file is left alone."""
    lab.bootstrap(*CODE)
    lab.run()
    lab.edit(".claude/rules/testing.md")
    bad = "<<<<<<< ours\n" + lab.read(RECORD)
    lab.write(RECORD, bad)
    before = lab.files()
    yield from lab.expect(lab.run() == 0 and "WARNING" in lab.log, "the run")
    yield from lab.expect_same(before, "the run")
    # A record that claims our hash for a file the team changed must not cost them the change.
    good = json.loads(bad.partition("\n")[2])
    good["skills"]["harness-bootstrap"]["files"][".claude/rules/testing.md"] = "0" * 64
    lab.write(RECORD, json.dumps(good))
    lab.run()
    yield from lab.expect(lab.read(".claude/rules/testing.md").endswith("queue first.\n"),
                          "a wrong hash cost the team an edit")


def case_crlf(lab: Lab):
    """git autocrlf rewrites every text file: that is not an edit."""
    lab.bootstrap(*CODE)
    for when in ("without a record", "with a record"):
        for p in (lab.root / ".claude").rglob("*"):
            if p.is_file() and p.name != "disabled.json":
                p.write_bytes(p.read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
        yield from lab.expect(lab.run() == 0, f"the run {when}")
        yield from lab.expect_no_conflict(f"the run {when}")


def case_two_skills(lab: Lab):
    """spec-builder installs into the same .claude: each skill keeps its own section."""
    lab.bootstrap(*CODE)
    lab.run()
    vf = lab.root.parent / "spec.vars.json"
    vf.write_text(json.dumps({"vars": {"PY": "python3", "PROJECT_NAME": "x", "DOC_LANGUAGE": "English",
                                       "PROJECT_SLUG": "x"}, "flags": ["purpose_docs"]}),
                  encoding="utf-8")

    def spec(*extra: str) -> int:
        return lab._run(str(SPEC_BUILDER / "scripts/scaffold.py"), "--target", str(lab.root),
                        "--vars", str(vf), *extra)
    if spec() and "missing variables" in lab.log:
        v = json.loads(vf.read_text(encoding="utf-8"))
        v["vars"].update({k: "x" for k in re.findall(r"\b[A-Z]+(?:_[A-Z]+)+\b", lab.log)})
        vf.write_text(json.dumps(v), encoding="utf-8")
        spec()
    skills = json.loads(lab.read(RECORD))["skills"]
    yield from lab.expect(set(skills) == {"harness-bootstrap", "spec-builder"},
                          f"the record holds {sorted(skills)}")
    if "spec-builder" not in skills:
        return
    lab.run()
    after = json.loads(lab.read(RECORD))["skills"]
    yield from lab.expect(after == skills, "one skill's run changed the other's section")
    rel = next(iter(skills["spec-builder"]["files"]))
    lab.edit(rel)
    mine = lab.read(rel)
    spec()
    yield from lab.expect(lab.read(rel) == mine, f"spec-builder overwrote an edit in {rel}")


def case_options(lab: Lab):
    """--dry-run writes nothing, --only records only what it wrote, --force takes the new text."""
    lab.bootstrap(*CODE)
    before = lab.files()
    lab.run("--dry-run")
    yield from lab.expect_same(before, "--dry-run")
    lab.run("--only", "claude/rules/")
    section = json.loads(lab.read(RECORD))["skills"]["harness-bootstrap"]
    yield from lab.expect(section.get("flags") is None and all(
        k.startswith(".claude/rules/") for k in section["files"]), "--only recorded more")
    yield from lab.expect(lab.run() == 0 and "Roster kept:" in lab.log, "the full run after --only")
    lab.edit(".claude/rules/testing.md")
    lab.run("--force")
    yield from lab.expect("Team note" not in lab.read(".claude/rules/testing.md"), "--force")
    yield from lab.expect(lab.run() == 0 and "YOURS" not in lab.log, "the run after --force")
    lab.flags = [*lab.flags, "terse"]
    lab.run()
    extra = {".claude/rules/output-style.md"}
    yield from lab.expect(extra <= set(lab.files()), "a new flag installed nothing")
    lab.flags.remove("terse")
    lab.run()
    yield from lab.expect("LEFT BEHIND" in lab.log and "--prune terse" in lab.log
                          and extra <= set(lab.files()), "a removed flag is not reported")
    lab.run("--prune", "terse")
    yield from lab.expect(not extra & set(lab.files()), "--prune left the file")


def case_brownfield(lab: Lab):
    """A repo's own debugger.md, with no harness around it, says nothing about our roster."""
    lab.write(".claude/agents/debugger.md", OWN_SEAT.format("debugger"))
    lab.flags = ["posix", "purpose_code"]
    lab.run()
    yield from lab.expect_seats({"reviewer", "debugger"}, "the first run")


CASES = {n.removeprefix("case_"): f for n, f in list(globals().items()) if n.startswith("case_")}

# (what is taken out, file, old, new, the case that must go red)
MUTANTS = (
    ("roster not kept", "scaffold.py", "raw_flags = (given | kept_roster)", "raw_flags = (given)",
     "pristine"),
    ("seat tables as given", "scaffold.py", "variables[key], unclear = fit(text, absent, gate)",
     "unclear = []", "prune_first"),
    ("1.25 text unknown", "roster.py", 'sorted((assets / "baseline").glob("*.json.gz"))', "[]",
     "pristine"),
    ("move not tried first", "scaffold.py", "        if table_rows or found:\n", "        if False:\n",
     "edited"),
    ("unclear row passes", "scaffold.py", "            table_rows += unclear\n", "",
     "unclear_row"),
    ("retired seats return", "scaffold.py", "in retired_seats:\n            continue",
     "in retired_seats:\n            pass", "trimmed"),
    ("parked seats return", "scaffold.py", ', "agent": ".claude/agents/"}', "}", "parked"),
    ("no lean marker", "roster.py", "and not (target / LEAN_MARKER).is_file()", "",
     "hand_made_seat"),
    ("no harness marker", "roster.py", "if not any((target / m).is_file() for m in HARNESS_MARKERS):",
     "if False:", "brownfield"),
    ("record not asked for the roster", "roster.py", "if recorded is not None:", "if False:",
     "noncode"),
    ("everything counts as ours", "scaffold.py", "        wrote = record.wrote(rel, data)\n",
     "        wrote = True\n", "edited"),
    ("line endings count", "scaffold_engine.py", 'data = data.replace(b"\\r\\n", b"\\n")', "pass", "crlf"),
    ("one section for all", "scaffold_engine.py",
     'dict(self.doc["skills"], **{self.skill: mine})', "{self.skill: mine}", "two_skills"),
    ("a broken record is rewritten", "scaffold_engine.py", "        if self.unreadable:\n", "        if False:\n",
     "broken_record"),
    ("the pack splits the review", "scaffold.py", 'if "purpose_code" in out and "split_review" not in out:',
     'if "purpose_code" in out and not out & {"split_review", "team_pack"}:', "merged_reviewer"),
)


def run_case(name: str, work: pathlib.Path, old: pathlib.Path, scripts: pathlib.Path,
             first: bool = False) -> list[str]:
    """`first`: stop at the first problem, which is all a mutant has to show."""
    story = CASES[name](Lab(work, old, scripts))
    try:
        return [f"upgrade, {name}: {p}" for p in itertools.islice(story, 1 if first else None)]
    except Exception as e:  # noqa: BLE001 - a case that crashes is a finding, not a dead gate
        return [f"upgrade, {name}: {type(e).__name__}: {e}"]


def check(work: pathlib.Path) -> tuple[list[str], list[str]]:
    """-> (problems, dead detectors)."""
    work.mkdir(parents=True, exist_ok=True)
    old = old_skill(work)
    jobs, dead = {}, []
    with concurrent.futures.ThreadPoolExecutor(max_workers=min(10, (os.cpu_count() or 2) + 1)) as pool:
        for name in CASES:
            jobs[pool.submit(run_case, name, work / name, old, SKILL / "scripts")] = (None, name)
        for n, (label, file, before, after, name) in enumerate(MUTANTS):
            d = work / f"mutant{n}"
            shutil.copytree(SKILL / "scripts", d / "scripts",
                            ignore=shutil.ignore_patterns("__pycache__"))
            f = d / "scripts" / file
            text = f.read_text(encoding="utf-8")
            if text.count(before) != 1:
                dead.append(f"{label}: the mutation anchor is in {file} {text.count(before)} times")
                continue
            f.write_text(text.replace(before, after), encoding="utf-8")
            jobs[pool.submit(run_case, name, d / "case", old, d / "scripts", True)] = (label, name)
        bad: list[str] = []
        for job, (label, name) in jobs.items():
            found = job.result()
            if label is None:
                bad += found
            elif not found:
                dead.append(f"{label}: the upgrade case `{name}` did not fire")
    return bad, dead
