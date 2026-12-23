#!/usr/bin/env python3
"""Run every REGISTERED hook command exactly as settings.json holds it, from a subfolder.

The rest of the eval starts each hook file itself, from the project root. That is not what Claude
Code does: it hands the `command` string to a shell in the session's CURRENT directory, and a
session that has moved into a subfolder is no longer at the root. Every command once named its
script with a relative path, so there the script was not found (bash: exit 127), and a guard with
`"onFailure": "block"` refused correct work (issue #110). No case saw it, because none ran a command.

What a run here reproduces, from the hooks reference (code.claude.com/docs/en/hooks):
  - the shell: "`sh -c` on macOS and Linux, Git Bash on Windows, or PowerShell when Git Bash isn't
    installed". On Windows both are run, and PowerShell as pwsh 7 and as Windows PowerShell 5.1;
  - the variable: CLAUDE_PROJECT_DIR in the environment, with the OS's own separators. For PowerShell
    the `${CLAUDE_PROJECT_DIR}` placeholder is first rewritten to `${env:CLAUDE_PROJECT_DIR}`, as the
    reference says Claude Code does;
  - the directory: a subfolder of a project whose path holds a space and non-ASCII letters.

It then checks where the hooks write from there (the project's .claude/state, never the subfolder's),
the hook commands port.py writes for Codex and Cursor, and that an update repairs the commands an
older version wrote. It is part of guardrail_eval.py and also runs alone:

    python eval/registered_commands.py
"""

from __future__ import annotations

import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

import guardrail_eval as ev

SUB = "src/deep folder"
PLACEHOLDER = "${CLAUDE_PROJECT_DIR}"
FLAVORS = ("sh", "ps1", "mixed")
RELATIVE = {
    "sh": "bash .claude/hooks/{}.sh",
    "ps1": "powershell -NoProfile -ExecutionPolicy Bypass -File .claude/hooks/{}.ps1",
    "mixed": "bash .claude/hooks/launcher.bash .claude/hooks/{}.sh",
}


def shells(flavor: str) -> list[tuple[str, list[str]]]:
    """-> [(label, argv before the command)]: the shells Claude Code may hand this command to here."""
    if os.name != "nt":
        # The .ps1 registration names `powershell`, which exists on Windows only.
        return [] if flavor == "ps1" else [("sh -c", ["sh", "-c"])]
    out = [("Git Bash", [ev.BASH, "-c"])]
    if flavor == "ps1":     # the .sh forms need a bash, so there Git Bash is always present
        out += [(name, [exe, "-NoProfile", "-NonInteractive", "-Command"])
                for name in ("pwsh", "powershell") if (exe := shutil.which(name))]
    return out


def commands(settings: dict) -> list[tuple[str, str, str]]:
    """-> each distinct (event, matcher, command) of a settings file, in order."""
    out: list[tuple[str, str, str]] = []
    for event, groups in (settings.get("hooks") or {}).items():
        for g in groups:
            for h in g["hooks"]:
                row = (event, g.get("matcher", ""), h["command"])
                if row not in out:
                    out.append(row)
    return out


def hook_of(command: str) -> str:
    m = re.search(r"hooks/([A-Za-z0-9_-]+)\.(?:sh|ps1)\b", command)
    return m.group(1) if m else command


def fire(shell: list[str], command: str, payload: dict, cwd: pathlib.Path,
         project: pathlib.Path | None) -> subprocess.CompletedProcess:
    env = {k: v for k, v in os.environ.items() if k != "CLAUDE_PROJECT_DIR"}
    if project is not None:
        env["CLAUDE_PROJECT_DIR"] = str(project)
    if "-Command" in shell:
        # -Command alone turns every failing exit code into 1; Claude Code reads the program's own.
        command = command.replace(PLACEHOLDER, "${env:CLAUDE_PROJECT_DIR}") + "; exit $LASTEXITCODE"
    return subprocess.run([*shell, command], input=json.dumps(payload, ensure_ascii=False),
                          capture_output=True, text=True, encoding="utf-8", errors="replace",
                          cwd=str(cwd), env=env)


def harmless(event: str, matcher: str, repo: pathlib.Path, sub: pathlib.Path) -> dict:
    """A payload of this event that every hook lets through."""
    p: dict = {"hook_event_name": event, "cwd": str(sub), "session_id": "s"}
    if event in ("PreToolUse", "PostToolUse", "PostToolUseFailure"):
        if "Agent" in matcher:
            return p | {"tool_name": "Agent", "tool_input": {"subagent_type": "Explore", "prompt": "x"}}
        if "Bash" in matcher:
            return p | {"tool_name": "Bash", "tool_input": {"command": "git status"}}
        if matcher == "PowerShell":
            return p | {"tool_name": "PowerShell", "tool_input": {"command": "git status"}}
        if matcher == "WebFetch":
            return p | {"tool_name": "WebFetch", "tool_input": {"url": "https://github.com/a"}}
        return p | {"tool_name": "Edit", "tool_input": {
            "file_path": str(sub / "a.txt"), "old_string": "a", "new_string": "b"}}
    if event == "ConfigChange":
        return p | {"source": "skills"}
    if event == "UserPromptSubmit":
        return p | {"prompt": "hello"}
    return p | {"source": "startup", "trigger": "auto", "agent_type": "qa-test", "agent_id": "a1",
                "load_reason": "session_start", "memory_type": "Project",
                "file_path": str(repo / "CLAUDE.md"), "tool_name": "Bash", "reason": "r",
                "tool_input": {"command": "x"}, "last_assistant_message": "Here is the answer."}


def refused(repo: pathlib.Path, sub: pathlib.Path) -> dict[str, dict]:
    """hook -> a call it must refuse, made from the subfolder."""
    base = {"hook_event_name": "PreToolUse", "cwd": str(sub), "session_id": "s"}

    def edit(path: pathlib.Path) -> dict:
        return base | {"tool_name": "Edit", "tool_input": {
            "file_path": str(path), "old_string": "a", "new_string": "b"}}

    def shell(command: str) -> dict:
        return base | {"tool_name": "Bash", "tool_input": {"command": command}}

    return {
        "protect-secrets": edit(repo / ".env"),
        "protect-adr": edit(repo / "docs/architecture/decisions/ADR-001-x.md"),
        "guard-destructive": shell("git reset --hard HEAD~3"),
        "guard-main-commit": shell("git commit -m 'feat: x'"),
        "protect-harness": shell("echo x >> .claude/hooks/protect-secrets.sh"),
        "guard-agent-spawn": base | {"tool_name": "Agent", "tool_input": {
            "subagent_type": "no-such-seat", "prompt": "x"}},
    }


def make_repo(work: pathlib.Path, flavor: str) -> tuple[pathlib.Path | None, str, pathlib.Path]:
    v = ev.base_vars("ps1" if flavor == "ps1" or (flavor == "mixed" and os.name == "nt") else "sh")
    if flavor == "mixed":
        v["flags"] = [*v["flags"], "mixed_os"]
    for key in ("HOOK_RUNNER", "HOOK_EXT"):
        v["vars"].pop(key, None)
    r, repo = ev.run_scaffold(work, f"registered-{flavor}", v)
    if r.returncode != 0:
        return None, r.stdout[-500:] + r.stderr[-500:], repo
    ev.build_fixtures(repo)
    (repo / SUB).mkdir(parents=True, exist_ok=True)
    return repo, "", work / f"vars-registered-{flavor}.json"


def run_suite(workdir: pathlib.Path) -> list[dict]:
    results: list[dict] = []

    def rec(flavor: str, name: str, ok: bool, detail: object = "") -> None:
        if not ok:
            print(f"    registered [{flavor}] {name}: {str(detail)[:600]}", file=sys.stderr)
        results.append({"name": name, "hook": "registered", "flavor": flavor,
                        "status": "pass" if ok else "FAIL"})

    def said(pr: subprocess.CompletedProcess) -> str:
        return f"exit {pr.returncode} {pr.stdout[-200:]} {pr.stderr[-300:]}"

    for flavor in FLAVORS:
        repo, log, vars_file = make_repo(workdir, flavor)
        rec(flavor, "the harness scaffolds", repo is not None, log)
        if repo is None:
            continue
        sub = repo / SUB
        rows = commands(json.loads((repo / ".claude/settings.json").read_text(encoding="utf-8")))
        by_hook = {hook_of(c): c for _, _, c in rows}

        if flavor != "mixed":     # the hand-wiring reference registers what the scaffolder does
            os_name = "windows" if flavor == "ps1" else "posix"
            ref = commands(json.loads((ev.SKILL / "assets/claude/hooks" /
                                       f"registration.{os_name}.json").read_text(encoding="utf-8")))
            differ = [c for _, _, c in ref if c != by_hook.get(hook_of(c), c)]
            rec(flavor, f"registration.{os_name}.json holds the scaffolder's commands",
                bool(ref) and not differ, differ)

        for label, shell in shells(flavor):
            for event, matcher, command in rows:
                pr = fire(shell, command, harmless(event, matcher, repo, sub), sub, repo)
                rec(flavor, f"{label}: {event} {hook_of(command)} runs from a subfolder",
                    pr.returncode == 0 and not pr.stderr.strip(), said(pr))
            for hook, payload in refused(repo, sub).items():
                pr = fire(shell, by_hook[hook], payload, sub, repo)
                rec(flavor, f"{label}: {hook} still refuses from a subfolder",
                    pr.returncode == 2, said(pr))
            # What this suite exists to catch: the old form, here, must not look like a pass.
            pr = fire(shell, RELATIVE[flavor].format("protect-secrets"),
                      refused(repo, sub)["protect-secrets"], sub, repo)
            rec(flavor, f"{label}: a relative command is seen to fail here",
                pr.returncode not in (0, 2), said(pr))
            if flavor != "ps1":   # no variable (another tool, an old version): the root still works
                pr = fire(shell, by_hook["protect-secrets"],
                          refused(repo, sub)["protect-secrets"], repo, None)
                rec(flavor, f"{label}: with CLAUDE_PROJECT_DIR unset it runs from the root",
                    pr.returncode == 2, said(pr))

        if shells(flavor):
            shell = shells(flavor)[0][1]
            state_cases(flavor, repo, sub, by_hook, shell, rec, said)
            outside_case(flavor, repo, by_hook, shell, rec, said)
        if flavor != "mixed":
            ported_cases(flavor, repo, sub, rec, said)
        update_cases(flavor, repo, vars_file, rec)
    return results


def state_cases(flavor, repo, sub, by_hook, shell, rec, said) -> None:
    """Hooks that read or write the project's state do it in the project, not in the subfolder."""
    state = repo / ".claude/state"
    graph = state / "code-graph.json"
    base = {"cwd": str(sub), "session_id": "s"}
    shutil.rmtree(state / "history", ignore_errors=True)
    transcript = repo / "transcript.jsonl"
    transcript.write_text('{"type":"user","message":{"content":"do it"}}\n', encoding="utf-8")

    def run(hook: str, payload: dict) -> subprocess.CompletedProcess:
        return fire(shell, by_hook[hook], base | payload, sub, repo)

    pr = run("agent-history", {"hook_event_name": "SubagentStop", "agent_type": "qa-test",
                               "agent_id": "a1", "agent_transcript_path": str(transcript)})
    rec(flavor, "agent-history archives in the project", bool(list((state / "history").glob("*.md"))),
        said(pr))
    pr = run("agent-trace", {"hook_event_name": "InstructionsLoaded", "load_reason": "nested",
                             "memory_type": "Project", "file_path": str(repo / "src/CLAUDE.md")})
    trace = state / "trace.log"
    last = trace.read_text(encoding="utf-8").splitlines()[-1] if trace.is_file() else ""
    rec(flavor, "agent-trace logs in the project, with the path from its root",
        last.endswith("\tsrc/CLAUDE.md"), last or said(pr))
    (state / "compact-checkpoint.md").unlink(missing_ok=True)
    pr = run("compact-checkpoint", {"hook_event_name": "PreCompact", "trigger": "auto"})
    rec(flavor, "compact-checkpoint is written in the project",
        (state / "compact-checkpoint.md").is_file(), said(pr))
    pr = run("session-context", {"hook_event_name": "SessionStart", "source": "startup"})
    rec(flavor, "session-context finds the project's active tasks", "TASK-001" in pr.stdout, said(pr))
    fail = {"hook_event_name": "PostToolUseFailure", "tool_name": "Bash",
            "tool_input": {"command": "npm test"}, "error": "x"}
    (state / "retry-budget").unlink(missing_ok=True)
    for _ in range(3):
        run("retry-budget", fail)
    pr = run("retry-budget", fail | {"hook_event_name": "PreToolUse"})
    rec(flavor, "retry-budget counts in the project", (state / "retry-budget").is_file()
        and pr.returncode == 2, said(pr))
    (state / "retry-budget").unlink(missing_ok=True)
    old = graph.read_bytes() if graph.is_file() else None
    graph.write_text(json.dumps({"modules": {"src/billing": {
        "owner": "billing-dev", "files": ["src/billing/a.ts"]}}}), encoding="utf-8")
    pr = run("guard-agent-scope", {"hook_event_name": "PreToolUse", "tool_name": "Edit", "tool_input": {
        "file_path": str(repo / "src/billing/a.ts")}})
    rec(flavor, "guard-agent-scope reads the project's graph", "billing" in pr.stdout, said(pr))
    graph.unlink() if old is None else graph.write_bytes(old)
    stray = sorted(p.relative_to(repo).as_posix() for p in (repo / "src").rglob(".claude"))
    rec(flavor, "no hook made a .claude folder in the subfolder", not stray, stray)


def outside_case(flavor, repo, by_hook, shell, rec, said) -> None:
    """A session may stand outside the project altogether; its guards still guard it."""
    with tempfile.TemporaryDirectory() as tmp:
        away = pathlib.Path(tmp)
        for hook in ("guard-agent-spawn", "protect-secrets"):
            pr = fire(shell, by_hook[hook], refused(repo, away)[hook], away, repo)
            rec(flavor, f"{hook} still refuses from outside the project", pr.returncode == 2, said(pr))


def ported_cases(flavor, repo, sub, rec, said) -> None:
    """Codex runs a hook in the session's cwd and names no project variable; Cursor runs one from the
    project root, with the session's cwd in the payload."""
    if flavor == "ps1" and not (shutil.which("pwsh") or shutil.which("powershell")):
        return
    r = subprocess.run([sys.executable, str(ev.SKILL / "scripts/port.py"), "--target", str(repo),
                        "--tool", "all"], capture_output=True, text=True, encoding="utf-8")
    rec(flavor, "the harness ports", r.returncode == 0, r.stdout[-300:] + r.stderr[-300:])
    texts = "".join((repo / f).read_text(encoding="utf-8")
                    for f in (".codex/hooks.json", ".cursor/hooks.json", ".cursor/hooks/cursor-adapter.py"))
    rec(flavor, "no Claude variable in a file for another tool", "CLAUDE_" not in texts)
    registered = json.loads((repo / ".codex/hooks.json").read_text(encoding="utf-8"))
    # `commandWindows` is Codex's own override: there it runs that one and not `command`.
    key = "commandWindows" if os.name == "nt" else "command"
    codex = {hook_of(h["command"]): h.get(key, h["command"])
             for group in registered["hooks"]["PreToolUse"] for h in group["hooks"]}
    calls = refused(repo, sub)

    def codex_run(command: str, payload: dict, cwd: pathlib.Path) -> subprocess.CompletedProcess:
        env = {k: v for k, v in os.environ.items() if k != "CLAUDE_PROJECT_DIR"}
        if os.name == "nt":     # Codex: COMSPEC, /C, the command in one pair of quotes
            argv: object = f'{os.environ.get("COMSPEC", "cmd.exe")} /C "{command}"'
        else:
            argv = ["sh", "-lc", command]
        return subprocess.run(argv, input=json.dumps(payload), capture_output=True, text=True,
                              encoding="utf-8", errors="replace", cwd=str(cwd), env=env)

    for where, cwd in (("the root", repo), ("a subfolder", sub)):
        for hook in ("protect-secrets", "guard-destructive"):
            payload = calls[hook] | {"cwd": str(cwd)}
            pr = codex_run(codex[hook], payload, cwd)
            rec(flavor, f"Codex: {hook} refuses from {where}", pr.returncode == 2, said(pr))
        ok = {"cwd": str(cwd), "tool_name": "Bash", "tool_input": {"command": "git status"}}
        pr = codex_run(codex["guard-destructive"], ok, cwd)
        rec(flavor, f"Codex: guard-destructive lets work through from {where}", pr.returncode == 0,
            said(pr))
    pr = codex_run(codex["protect-secrets"].replace("protect-secrets", "no-such-hook"),
                   calls["protect-secrets"], sub)
    rec(flavor, "Codex: a missing script is an error, not a pass", pr.returncode not in (0, 2), said(pr))
    for command, want in (("cat .env", "deny"), ("git status", "allow")):
        pr = subprocess.run([sys.executable, str(repo / ".cursor/hooks/cursor-adapter.py"), "shell"],
                            input=json.dumps({"command": command, "cwd": str(sub)}),
                            capture_output=True, text=True, encoding="utf-8", cwd=str(repo))
        rec(flavor, f"Cursor: `{command}` from a subfolder -> {want}", f'"{want}"' in pr.stdout, said(pr))


def update_cases(flavor, repo, vars_file, rec) -> None:
    """An installed harness holds the old relative commands. An update repairs the ones this skill
    wrote, in an edited settings.json and in the ledger of parked hooks, and leaves the user's own."""
    sp, ledger = repo / ".claude/settings.json", repo / ".claude/disabled.json"
    toggle = [sys.executable, str(repo / ".claude/scripts/harness-toggle.py")]
    subprocess.run([*toggle, "disable", "hook/specs-reminder", "--yes", "--target", str(repo)],
                   capture_output=True, text=True)
    now = sp.read_text(encoding="utf-8")

    def make_old(text: str) -> str:
        data = json.loads(text)

        def walk(x: object) -> None:
            if isinstance(x, dict):
                if "hooks/" in str(x.get("command", "")):
                    x["command"] = RELATIVE[flavor].format(hook_of(x["command"]))
                for value in x.values():
                    walk(value)
            elif isinstance(x, list):
                for value in x:
                    walk(value)
        walk(data)
        return json.dumps(data, indent=4, ensure_ascii=False)    # not the scaffolder's own layout

    old = json.loads(make_old(now))
    mine = {"type": "command", "command": "bash .claude/hooks/team-own.sh", "timeout": 7}
    old["hooks"].setdefault("Stop", []).append({"hooks": [mine]})
    old["permissions"]["allow"].append("Bash(team-own:*)")
    (repo / ".claude/hooks/team-own.sh").write_text("#!/usr/bin/env bash\nexit 0\n", encoding="utf-8")
    (repo / ".claude/hooks/team-own.sh").chmod(0o755)
    sp.write_text(json.dumps(old, indent=4, ensure_ascii=False), encoding="utf-8")
    if ledger.is_file():
        rec(flavor, "switching a hook off keeps its command in the ledger",
            "hooks/specs-reminder." in ledger.read_text(encoding="utf-8"))
        ledger.write_text(make_old(ledger.read_text(encoding="utf-8")), encoding="utf-8")
    argv = [sys.executable, str(ev.SKILL / "scripts/scaffold.py"), "--target", str(repo),
            "--vars", str(vars_file)]
    r1 = subprocess.run(argv, capture_output=True, text=True, encoding="utf-8", errors="replace")
    got = json.loads(sp.read_text(encoding="utf-8"))
    want = json.loads(now)
    want["hooks"].setdefault("Stop", []).append({"hooks": [mine]})
    rec(flavor, "an update repairs every shipped command and changes nothing else in the hooks",
        got["hooks"] == want["hooks"] and "Bash(team-own:*)" in got["permissions"]["allow"],
        r1.stdout[-600:])
    rec(flavor, "an update repairs the parked hooks' commands",
        ledger.is_file() and "CLAUDE_PROJECT_DIR" in ledger.read_text(encoding="utf-8"),
        r1.stdout[-300:])
    rec(flavor, "the update says so, and warns about the user's own relative hook",
        "starts from the project root" in r1.stdout and "hook-cwd" in r1.stdout
        and "team-own.sh" in r1.stdout, r1.stdout[-900:])
    before = sp.read_bytes(), ledger.read_bytes() if ledger.is_file() else b""
    r2 = subprocess.run(argv, capture_output=True, text=True, encoding="utf-8", errors="replace")
    rec(flavor, "a second update changes nothing",
        "MERGED" not in r2.stdout and before ==
        (sp.read_bytes(), ledger.read_bytes() if ledger.is_file() else b""), r2.stdout[-400:])
    subprocess.run([*toggle, "enable", "hook/specs-reminder", "--target", str(repo)],
                   capture_output=True, text=True)
    back = [c for _, _, c in commands(json.loads(sp.read_text(encoding="utf-8")))
            if hook_of(c) == "specs-reminder"]
    rec(flavor, "a hook switched on again starts from the project root",
        bool(back) and all("CLAUDE_PROJECT_DIR" in c for c in back), back)


def main() -> int:
    if not sys.flags.utf8_mode:     # for the reason guardrail_eval.main() gives
        return subprocess.run([sys.executable, "-X", "utf8", str(pathlib.Path(__file__).resolve())]
                              ).returncode
    if ev.BASH is None:
        print("error: bash not found", file=sys.stderr)
        return 2
    top = ev.ROOT / ".eval-workdir-registered"

    def force(fn, path, _exc) -> None:      # git leaves read-only objects, which Windows won't delete
        os.chmod(path, 0o700)
        fn(path)
    if top.exists():
        shutil.rmtree(top, onexc=force)
    work = top / ev.PATH_CASE
    work.mkdir(parents=True)
    try:
        results = run_suite(work)
    finally:
        if not os.environ.get("KEEP_EVAL_WORKDIR"):
            shutil.rmtree(top, onexc=force)
    bad = sum(x["status"] != "pass" for x in results)
    print(f"registered commands: {len(results) - bad}/{len(results)} passed")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
