#!/usr/bin/env python3
"""Gate that the roster is what the flags say, and that a seat the lean roster dropped left nothing
behind and lost nothing.

Since 2.0 a code harness installs one seat, the independent `reviewer`. The seats it used to get
(orchestrator, spec-guardian, debugger, devops, ba-analyst, qa-test, data-modeler, merge-manager)
are the opt-in `team_pack`. Five things have to stay true, and none of them shows up as a crash:

  seats      Each purpose and flag combination in ROSTERS installs exactly the seats listed there,
             the pack restores the roster of 1.25, and every contradiction in REFUSED is refused.
  names      No Markdown file of a harness names a pack seat it did not install. harness-check has
             the backticked cases; this one reads plain prose too.
  homes      What a dropped seat was responsible for is in a file the lean harness installs
             (HOMES): the phrase that carries the duty, not only the file. A module with no
             dev seat to own it still gets its CLAUDE.md.
  review     A security, schema or dependency change still requires a review gate, and the seat
             `/review-changes` sends it to is installed and cannot write.
  upgrade    A harness bootstrapped before 2.0 (its vars.json has no `team_pack`) keeps every seat
             and every edit on a re-run, a repo with its own `debugger.md` and no harness is not
             mistaken for one, and `--prune team_pack` moves to lean without deleting an edit.

Stdlib only. A self-test runs first: each detector must fire on a planted defect. A DEAD CHECK
fails the run.

    python scripts/check_roster.py
"""
from __future__ import annotations

import json
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from check_integration import SKILL, base_vars, validate  # noqa: E402

PACK = ("orchestrator", "spec-guardian", "debugger", "devops", "ba-analyst", "qa-test",
        "data-modeler", "merge-manager")
SPLIT = {"code-reviewer", "security-reviewer"}
CORE = {"orchestrator", "spec-guardian", "debugger", "devops", "ba-analyst"}

# (flags, the seats installed). The `team_pack` rows are the 1.25 roster for the same flags.
ROSTERS: tuple[tuple[list[str], set[str]], ...] = (
    ([], {"reviewer"}),
    (["purpose_code", "tests", "unit", "db", "ai", "ddd", "ui"], {"reviewer"}),
    (["purpose_code", "solo_review", "light"], {"reviewer"}),
    (["purpose_code", "split_review", "tests", "unit", "db"], SPLIT),
    (["purpose_code", "db", "db_engineer", "db_seeder"], {"reviewer", "db-engineer", "db-seeder"}),
    (["purpose_code", "long"], {"reviewer", "researcher", "strategist", "history-tracker"}),
    (["purpose_code", "audit"], {"reviewer", "history-tracker"}),
    (["purpose_code", "purpose_docs", "tests", "unit"], {"reviewer", "writer", "checker"}),
    (["purpose_research"], {"researcher", "checker"}),
    (["purpose_strategy"], {"strategist", "researcher", "checker"}),
    (["purpose_docs"], {"writer", "checker"}),
    (["team_pack"], CORE | SPLIT),
    (["team_pack", "purpose_code", "solo_review", "tests", "unit"], CORE | {"reviewer", "qa-test"}),
    (["team_pack", "purpose_code", "tests", "unit", "db", "db_engineer", "db_seeder", "long",
      "merge_gate"], CORE | SPLIT | {"qa-test", "data-modeler", "db-engineer", "db-seeder",
                                     "researcher", "strategist", "history-tracker",
                                     "merge-manager"}),
    (["team_pack", "purpose_research"], {"orchestrator", "researcher", "checker"}),
    (["team_pack", "purpose_docs"], {"orchestrator", "writer", "checker"}),
)
REFUSED = ((["merge_gate"], "requires 'team_pack'"),
           (["solo_review", "split_review"], "contradict"),
           (["purpose_docs", "split_review"], "purpose_code"))

# Lines allowed to name a pack seat that is not there: the command that offers the pack.
NAMES_OK = {("harness-update.md", "orchestrator")}

# seat -> (duty, file, the words that carry it). Checked on a lean harness with `tests` and `db`.
HOMES: tuple[tuple[str, str, str, str], ...] = (
    ("spec-guardian", "lock scope and criteria before code", ".claude/commands/spec-lock.md",
     "Every acceptance criterion by ID"),
    ("spec-guardian", "an FR runs the lock", ".claude/commands/implement-fr.md", "Run `/spec-lock`"),
    ("spec-guardian", "met / not met / drifted, after", ".claude/agents/reviewer.md",
     "`met` / `not met` / `drifted`"),
    ("spec-guardian", "unrequested behaviour is a finding", ".claude/agents/reviewer.md",
     "no criterion asks for is unreviewed scope"),
    ("spec-guardian", "the spec check has a reader", ".claude/commands/review-changes.md",
     "`reviewer`, criterion by criterion"),
    ("debugger", "reproduce, bisect, prove", ".claude/skills/debug/SKILL.md",
     "Reproduce or bound the failure"),
    ("debugger", "cause and evidence before the fix", ".claude/skills/debug/SKILL.md",
     "Before the fix, state"),
    ("debugger", "a failing test leads there", ".claude/commands/test.md", "`debug` skill"),
    ("devops", "never edit CI to pass", ".claude/rules/ci.md", "Never edit CI to make a check pass"),
    ("devops", "deploy only through the gate", ".claude/rules/ci.md", "gated deploy command"),
    ("devops", "secrets and env files", ".claude/rules/ci.md", "env-read.py"),
    ("devops", "the deploy itself", ".claude/commands/deploy.md", "This command is GATED"),
    ("ba-analyst", "never invent a requirement", ".claude/commands/new-spec-section.md",
     "Never hand-invent a"),
    ("ba-analyst", "writes inside docs/, logs the change", ".claude/commands/new-spec-section.md",
     "docs/specs/13-revision-history.md"),
    ("qa-test", "the criterion is the oracle", ".claude/rules/testing.md",
     "The criterion is the oracle"),
    ("qa-test", "runs the layers a diff needs", ".claude/commands/test.md", "verify-plan.py"),
    ("qa-test", "never edit a test to pass", ".claude/commands/test.md",
     "Never edit a test to make it pass"),
    ("data-modeler", "one unit: migration, dictionary, seed", ".claude/commands/db-migration.md",
     "the data dictionary in the same"),
    ("data-modeler", "stop on data loss", ".claude/commands/db-migration.md",
     "a DROP of a populated column"),
    ("orchestrator", "restore state", ".claude/commands/task-resume.md", "task.py"),
    ("orchestrator", "attempt cap and failure classes", "docs/templates/TASK.md",
     "--reason <infra|scope|env>"),
    ("orchestrator", "find orphaned work", ".claude/commands/board-audit.md",
     "Unlogged completions"),
    ("orchestrator", "gates once, recorded", ".claude/commands/review-changes.md", "task.py gate"),
    ("orchestrator", "wait for a subagent and check it", "AGENTS.md",
     "wait for the report and check it"),
    ("orchestrator", "blast radius before a change", ".claude/commands/code-graph.md",
     "Before a change to a module"),
    ("merge-manager", "one merger, author never merges", "AGENTS.md",
     "one actor merges at a time"),
    ("merge-manager", "keep both sides, three dots", "AGENTS.md", "keep both additions"),
)

# Paths that make a change risky -> the gate that must be required for them.
RISKY = (("src/auth/session.ts", "security-review"), ("prisma/schema.prisma", "code-review"),
         ("package.json", "security-review"))


def scaffold(target: pathlib.Path, flags: list[str], *extra: str,
             script: pathlib.Path | None = None, roster: str | None = None,
             modules: list[dict] | None = None) -> tuple[int, str]:
    v = json.loads(json.dumps(base_vars()))
    v["flags"] = ["posix", *flags]
    v["vars"].update(HOOK_RUNNER="bash", HOOK_EXT="sh", PY="python3")
    v["vars"].setdefault("REPO_DIR_LIST", "repos/app")
    v["vars"].setdefault("WORKSPACE_ROOT", ".")
    if roster is not None:
        v["vars"]["AGENT_ROSTER_TABLE"] = roster
    if modules is not None:
        v["modules"] = modules
    target.mkdir(parents=True, exist_ok=True)
    vf = target.parent / f"{target.name}.vars.json"
    vf.write_text(json.dumps(v), encoding="utf-8")
    r = subprocess.run([sys.executable, str(script or SKILL / "scripts" / "scaffold.py"),
                        "--target", str(target), "--vars", str(vf),
                        "--assets", str(SKILL / "assets"), *extra],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    return r.returncode, r.stdout + r.stderr


def seats(target: pathlib.Path) -> set[str]:
    return {p.stem for p in (target / ".claude" / "agents").glob("*.md")}


def seat_problems(target: pathlib.Path, want: set[str]) -> list[str]:
    got = seats(target)
    return [] if got == want else [f"seats: missing {sorted(want - got)}, extra {sorted(got - want)}"]


def name_problems(target: pathlib.Path) -> list[str]:
    out = []
    absent = set(PACK) - seats(target)
    pat = re.compile(r"(?<![\w-])(" + "|".join(sorted(absent)) + r")(?![\w-])") if absent else None
    for p in sorted(target.rglob("*.md")) if pat else []:
        for i, line in enumerate(p.read_text(encoding="utf-8").splitlines(), 1):
            for name in set(pat.findall(line)):
                if (p.name, name) not in NAMES_OK:
                    out.append(f"names: {p.relative_to(target).as_posix()}:{i} names `{name}`, "
                               "which is not installed")
    return out


def home_problems(target: pathlib.Path) -> list[str]:
    out = []
    for seat, duty, rel, words in HOMES:
        f = target / rel
        text = " ".join(f.read_text(encoding="utf-8").split()) if f.is_file() else ""
        if " ".join(words.split()) not in text:
            out.append(f"homes: {seat} - {duty}: {rel} no longer says {words!r}")
    return out


def review_problems(target: pathlib.Path) -> list[str]:
    out = []
    table = (target / ".claude/commands/review-changes.md").read_text(encoding="utf-8")
    for path, gate in RISKY:
        r = subprocess.run([sys.executable, str(target / ".claude/scripts/verify-plan.py"),
                            "--files", path, "--json"], cwd=target, capture_output=True, text=True,
                           encoding="utf-8", errors="replace")
        try:
            data = json.loads(r.stdout)
        except ValueError:
            out.append(f"review: verify-plan.py gave no JSON for {path}: {r.stderr[-200:]}")
            continue
        rows = data["gates"] if isinstance(data, dict) else data
        if not any(g["gate"] == gate and g["required"] for g in rows):
            out.append(f"review: {path} does not require {gate}")
        row = re.search(rf"^\s*\| {gate.replace('-', ' ')} \|.*\| `([\w-]+)` \|$", table, re.M)
        seat = target / ".claude/agents" / f"{row.group(1) if row else '?'}.md"
        if not seat.is_file():
            out.append(f"review: {gate} goes to {seat.stem}, which is not installed")
            continue
        tools = re.search(r"^tools:(.*)$", seat.read_text(encoding="utf-8"), re.M)
        if not tools or re.search(r"\b(Edit|Write|NotebookEdit)\b", tools.group(1)):
            out.append(f"review: {seat.stem} can write, so it is not an independent review")
    return out


def module_problems(target: pathlib.Path, script: pathlib.Path | None = None) -> list[str]:
    """A lean repo has no dev seat to name, so a module without an owner must still get its file."""
    rc, log = scaffold(target, ["purpose_code"], script=script, modules=[{"path": "src/billing"}])
    f = target / "src/billing/CLAUDE.md"
    if rc or not f.is_file():
        return [f"modules: an entry with no owner was refused (exit {rc}): {log[-200:]}"]
    ok = "Owner: `main session`" in f.read_text(encoding="utf-8")
    return [] if ok else ["modules: an entry with no owner names a seat"]


def files(target: pathlib.Path) -> dict[str, bytes]:
    return {p.relative_to(target).as_posix(): p.read_bytes() for p in target.rglob("*")
            if p.is_file()}


def upgrade_problems(work: pathlib.Path, script: pathlib.Path | None = None) -> list[str]:
    """Re-run, then prune, a harness that has the seats and a vars.json that cannot say so."""
    out: list[str] = []
    old = ["purpose_code", "tests", "unit", "db", "merge_gate"]
    want = CORE | SPLIT | {"qa-test", "data-modeler", "merge-manager"}
    table = "| Agent | Model |\n|---|---|\n" + "\n".join(
        f"| `{s}` | x |" for s in sorted(want | {"app-dev"}))
    t = work / "upgrade"
    dev = t / ".claude/agents/app-dev.md"
    dev.parent.mkdir(parents=True)
    dev.write_text("---\nname: app-dev\ndescription: d\ntools: Read, Edit\nmodel: sonnet\n"
                   "effort: medium\nmaxTurns: 9\n---\nOurs.\n", encoding="utf-8")
    rc, log = scaffold(t, ["team_pack", *old], roster=table, script=script)
    if rc:
        return [f"upgrade: the pack did not scaffold (exit {rc}): {log[-300:]}"]
    seat = t / ".claude/agents/debugger.md"
    seat.write_text(seat.read_text(encoding="utf-8") + "\nTeam note: check the queue first.\n",
                    encoding="utf-8")
    before = files(t)

    rc, log = scaffold(t, old, roster=table, script=script)
    if "Roster kept:" not in log:
        out.append("upgrade: the re-run did not say it kept the roster")
    if files(t) != before:
        a = files(t)
        out.append("upgrade: the re-run changed "
                   f"{sorted(k for k in a.keys() | before.keys() if a.get(k) != before.get(k))[:6]}")

    rc, log = scaffold(t, old, "--prune", "team_pack", roster=table, script=script)
    if rc == 0:
        out.append("upgrade: --prune team_pack went ahead with merge_gate still set")
    lean = [f for f in old if f != "merge_gate"]
    rc, log = scaffold(t, lean, "--prune", "team_pack,merge_gate", "--dry-run", roster=table,
                       script=script)
    if files(t) != before:
        out.append("upgrade: a dry-run prune wrote something")
    rc, log = scaffold(t, lean, "--prune", "team_pack,merge_gate", roster=table, script=script)
    if rc:
        return out + [f"upgrade: prune exited {rc}: {log[-300:]}"]
    out += [f"upgrade, after prune: {p}" for p in
            seat_problems(t, {"reviewer", "debugger", "app-dev"})]
    for rel in (".claude/agents/debugger.md", ".claude/agents/app-dev.md"):
        if files(t).get(rel) != before[rel]:
            out.append(f"upgrade: prune touched {rel}, which the team wrote")
    if "CONFLICT .claude/agents/debugger.md" not in log:
        out.append("upgrade: prune did not name the edited seat it kept")
    seat.unlink(missing_ok=True)
    out += [f"upgrade, after prune: {p}" for p in home_problems(t) + name_problems(t)]
    after = files(t)
    rc, log = scaffold(t, lean, roster=table, script=script)
    if rc or files(t) != after or "conflict" not in log or " 0 conflict" not in log:
        out.append(f"upgrade: a re-run after the move is not clean (exit {rc}): {log[-300:]}")

    # A repo's own debugger.md, with no harness around it, says nothing about our roster.
    b = work / "brownfield"
    (b / ".claude/agents").mkdir(parents=True)
    (b / ".claude/agents/debugger.md").write_text(
        "---\nname: debugger\ndescription: d\ntools: Read\nmodel: opus\neffort: high\n"
        "maxTurns: 9\n---\nOurs.\n", encoding="utf-8")
    scaffold(b, ["purpose_code"], script=script)
    out += [f"brownfield: {p}" for p in seat_problems(b, {"reviewer", "debugger"})]
    return out


def self_test(work: pathlib.Path) -> list[str]:
    dead: list[str] = []
    t = work / "self"
    rc, log = scaffold(t, ["purpose_code", "tests", "unit", "db"])
    if rc:
        return [f"self-test could not scaffold (exit {rc}): {log[-300:]}"]
    clean = (seat_problems(t, {"reviewer"}) + name_problems(t) + home_problems(t)
             + review_problems(t))
    if clean:
        dead.append(f"a clean lean harness reports {clean[:3]}")

    def fires(label: str, rel: str, old: str, new: str, check, needle: str) -> None:
        f = t / rel
        text = f.read_text(encoding="utf-8")
        if old not in text:
            dead.append(f"{label}: {old!r} is not in {rel}, so the plant tests nothing")
            return
        f.write_text(text.replace(old, new), encoding="utf-8")
        if not any(needle in p for p in check(t)):
            dead.append(f"{label}: the detector did not fire")
        f.write_text(text, encoding="utf-8")

    if not seat_problems(t, {"reviewer", "writer"}) or not seat_problems(t, set()):
        dead.append("seats: a missing or an extra seat went unreported")
    fires("names", "AGENTS.md", "## Git", "Ask the debugger.\n\n## Git", name_problems, "debugger")
    fires("review write", ".claude/agents/reviewer.md", "tools: Read,", "tools: Read, Edit,",
          review_problems, "can write")
    fires("review seat", ".claude/commands/review-changes.md", "`reviewer`", "`ghost`",
          review_problems, "not installed")
    fires("review gate", ".claude/scripts/verify-plan.py", '"required": bool(files)', '"required": False',
          review_problems, "does not require")
    for seat, duty, rel, words in HOMES:
        f = t / rel
        text = f.read_text(encoding="utf-8")
        f.write_text(" ".join(text.split()).replace(" ".join(words.split()), ""), encoding="utf-8")
        if not any(duty in p for p in home_problems(t)):
            dead.append(f"homes: {seat} - {duty}: removing it went unreported")
        f.write_text(text, encoding="utf-8")

    # The upgrade detectors, against scaffolders with one safeguard taken out each.
    src = (SKILL / "scripts" / "scaffold.py").read_text(encoding="utf-8")
    for label, old, new, needle in (
        ("roster not kept", "    if kept_seats:\n        raw_flags.add", "    if False:\n"
         "        raw_flags.add", "upgrade: the re-run"),
        ("no harness marker", "for m in HARNESS_MARKERS", 'for m in (".",".claude/agents/debugger'
         '.md")', "brownfield:"),
        ("prune deletes edits", "if same_content(existing, before):\n                if entry",
         "if True:\n                if entry", "touched"),
        ("prune adds nothing", "                    new_files.append(dest_rel)\n"
         "                    if not args.dry_run:", "                    if False:", "homes:"),
        ("roster rows kept", "if not (m and m.group(1) in absent):", "if True:", "names:"),
    ):
        if src.count(old) != 1:
            dead.append(f"{label}: the mutation anchor is not unique in scaffold.py")
            continue
        d = work / re.sub(r"\W+", "-", label)
        shutil.copytree(SKILL / "scripts", d / "scripts",
                        ignore=shutil.ignore_patterns("__pycache__"))
        script = d / "scripts" / "scaffold.py"
        script.write_text(src.replace(old, new), encoding="utf-8")
        if not any(needle in p for p in upgrade_problems(d, script)):
            dead.append(f"{label}: the upgrade check did not fire")
    d = work / "module-owner"
    shutil.copytree(SKILL / "scripts", d / "scripts", ignore=shutil.ignore_patterns("__pycache__"))
    need = d / "scripts" / "scaffold.py"
    need.write_text(src.replace('if not path:', 'if not path or not m.get("owner"):', 1),
                    encoding="utf-8")
    if not module_problems(d / "t", need):
        dead.append("modules: an owner made mandatory again went unreported")
    return dead


def main() -> int:
    for s in (sys.stdout, sys.stderr):
        s.reconfigure(encoding="utf-8", errors="replace")
    with tempfile.TemporaryDirectory(prefix="roster-") as tmp:
        work = pathlib.Path(tmp)
        dead = self_test(work / "dead")
        if dead:
            print("DEAD CHECK - check_roster cannot be trusted:")
            for d in dead:
                print(f"  {d}")
            return 1
        bad: list[str] = []
        for n, (flags, want) in enumerate(ROSTERS):
            t = work / f"r{n}"
            label = "+".join(flags) or "default"
            rc, log = scaffold(t, flags)
            if rc:
                bad.append(f"{label}: scaffold exited {rc}: {log[-300:]}")
                continue
            found = seat_problems(t, want) + name_problems(t)
            found += [f"harness-check: {f['file']}: {f['message']}" for f in validate(t)]
            if "reviewer" in want or want & SPLIT:
                found += review_problems(t)
            if not n:
                scaffold(work / "homes", ["purpose_code", "tests", "unit", "db"])
                found += home_problems(work / "homes")
            bad += [f"{label}: {f}" for f in found]
        for flags, needle in REFUSED:
            rc, log = scaffold(work / "refused", flags)
            if rc != 1 or needle not in log:
                bad.append(f"{'+'.join(flags)}: not refused with {needle!r} (exit {rc})")
        bad += upgrade_problems(work / "up")
        bad += module_problems(work / "modules")
    if bad:
        print(f"check_roster: {len(bad)} problem(s)")
        for b in bad:
            print(f"  {b}")
        return 1
    print(f"check_roster: ok - {len(ROSTERS)} rosters, {len(REFUSED)} refusals, {len(HOMES)} "
          "duties with a home, upgrade and move to lean clean; every detector proven to fire")
    return 0


if __name__ == "__main__":
    sys.exit(main())
