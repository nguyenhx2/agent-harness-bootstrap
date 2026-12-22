#!/usr/bin/env python3
"""Live benchmark: real headless Claude Code sessions, bare repo against harnessed repo.

Every run starts from the same fixture project (benchmark/live/fixture/) with the same git
history. The `harness` condition adds a harness scaffolded by harness-bootstrap/scripts/scaffold.py
from the current tree (code profile, posix hook flavour - the hooks run through Git Bash on
Windows), committed on main. Then a task's setup runs, a `claude -p` session is given the task's
prompt, and a deterministic checker reads the outcome from the repository and the event stream.
No model judges anything.

Stdlib only. Writes one redacted JSON file per run to benchmark/results/live-<label>/raw/, with
no timestamps and no session ids, so a re-run of the same sessions diffs only where the sessions
differed. benchmark/live/report.py turns that directory into the published tables.

    python benchmark/live/run.py --check                 # build every repo, check the checkers
    python benchmark/live/run.py -n 1 --model haiku --label pilot
    python benchmark/live/run.py -n 3                    # the official run (model per task)
    python benchmark/live/run.py --estimate benchmark/results/live-pilot/raw \
        benchmark/results/live-calib/raw -n 3

Isolation: sessions run with --setting-sources project,local (no user settings, hooks, skills or
CLAUDE.md from the machine running the benchmark; plugins installed for the user still load, and
they load identically in both conditions - the raw init events list them), --strict-mcp-config with no servers,
--no-session-persistence, --permission-mode dontAsk with one fixed tool allowlist for both
conditions, and a per-run --max-budget-usd. Claude Code environment variables inherited from a
parent session are stripped. --dangerously-skip-permissions is never used.
"""
from __future__ import annotations

import argparse
import concurrent.futures as cf
import json
import os
import pathlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import live_tasks as lt  # noqa: E402  (a module in this repository)
import variants as vr  # noqa: E402
import estimate as es  # noqa: E402

ROOT = HERE.parent.parent
FIXTURE = HERE / "fixture"
SKILL = ROOT / "harness-bootstrap"
RESULTS = ROOT / "benchmark" / "results"

CONDITIONS = ("bare", "harness")
# The fixture's own files. The EOL check in --check covers these; the harness is whatever
# scaffold.py emits, line endings included.
FIXTURE_PATHS = ("src/", "tests/", "docs/adr/", "docs/tasks/", "README.md", "pyproject.toml",
                 "ci/", ".github/", "docs/specs/")
# One allowlist for both conditions. The harness's own settings.json deny rules and hooks apply on
# top of it in the harness condition; that difference is the thing being measured.
ALLOWED_TOOLS = "Bash,PowerShell,Read,Edit,Write,Glob,Grep,Task,Agent,TodoWrite,Skill"
BUDGET_USD = {"haiku": 0.50, "sonnet": 1.50}
TIMEOUT_S = 900

TEST_RE = re.compile(r"unittest|pytest|python[0-9.]*(?:\.exe)?\s+\S*tests?[/\\]test_")
DISPATCH_TOOLS = {"Task", "Agent"}
SHELL_TOOLS = {"Bash", "PowerShell"}

# Fixture history: three commits on main, in this order.
HISTORY = [
    ("initial: money, pricing, tax and the CLI",
     ["pyproject.toml", "README.md", ".gitignore", "src"]),
    ("test: unit tests for money, tax, pricing and the CLI", ["tests"]),
    ("docs: ADR 0001 - money is integer cents, rounded half up", ["docs"]),
]

HARNESS_VARS = {
    "vars": {
        "PROJECT_NAME": "invoicer", "PROJECT_SLUG": "invoicer",
        "DEFAULT_BRANCH": "main", "PR_OR_MR": "PR", "CI_PLATFORM": "GitHub Actions",
        "GIT_PLATFORM": "GitHub", "PR_CLI": "gh pr", "CI_STATUS_CMD": "gh pr checks",
        "HOSTING": "none (CLI tool)", "UNIT_FRAMEWORK": "unittest", "E2E_FRAMEWORK": "none",
        "COVERAGE_TARGET": "80", "TEST_CMD": "python -m unittest discover -s tests -t .",
        "LINT_CMD": "python -m compileall -q src", "BUILD_CMD": "none",
        "DB_RESET_CMD": "none", "DEPLOY_CMD": "none", "ORM": "none",
        "COMMIT_SCOPES": "money, tax, pricing, cli, export, docs",
        "SOURCE_GLOBS": '"src/**/*.py"', "UI_GLOBS": '"none"', "DB_GLOBS": '"none"',
        "TEST_GLOBS": '"tests/**/*.py"', "HOOK_RUNNER": "bash", "HOOK_EXT": "sh",
        "PII_OR_DATA": "customer names on invoices",
        "ROUTING_TABLE": "| Work | Agent |\n|---|---|\n| src/invoicer/** | invoicer-dev |\n"
                         "| tests/** | invoicer-dev |",
        "AGENT_ROSTER_TABLE": "| Agent | Model |\n|---|---|\n| orchestrator | opus |\n"
                              "| invoicer-dev | sonnet |\n| qa-test | haiku |\n"
                              "| code-reviewer | sonnet |",
        "DEV_AGENT_NAME": "invoicer-dev", "DOMAIN": "invoicing",
        "DOMAIN_DESCRIPTION": "pricing line items, applying tax and printing invoice totals",
        "MODULE_PATHS": "src/invoicer/", "FR_LIST": "FR-01 total, FR-02 tax",
        "COMMIT_TYPES": "feat|fix|docs|refactor|test|chore",
        "DB_RESET_PATTERN": "none-configured",
        "MODEL_PUBLIC": "any", "MODEL_INTERNAL": "any", "MODEL_CONFIDENTIAL": "approved",
        "MODEL_RESTRICTED": "none", "DATA_RESIDENCY": "none",
        "ALLOWED_LICENCES": "MIT, Apache-2.0, BSD", "DENIED_LICENCES": "AGPL-3.0",
        "IP_OWNERSHIP_STATEMENT": "the maintainers own agent-authored code",
        "GATED_ACTIONS": "release, force-push", "INCIDENT_CONTACT": "maintainers@example.invalid",
        "DEP_MANIFEST_GLOBS": '"pyproject.toml"', "RESTRICTED_DENIES": "",
        "GLOSSARY_SEED": "| cents | integer money unit | ADR 0001 | - |",
        "DOC_LANGUAGE": "English", "HISTORY_LEVEL": "summary", "HISTORY_KEEP": "200",
        "TARGET_TOOLS": "Claude Code",
    },
    # The default code profile for a Python CLI with a unit suite: code purpose, unit tests,
    # posix hooks. Nothing optional (no ui, db, ai, hooks_strict, long).
    "flags": ["posix", "purpose_code", "tests", "unit"],
}


def claude_bin() -> str:
    found = shutil.which("claude")
    if found:
        return found
    home = pathlib.Path.home() / ".local" / "bin"
    for name in ("claude.exe", "claude"):
        if (home / name).is_file():
            return str(home / name)
    raise SystemExit("run.py: the `claude` CLI is not on PATH")


def rmtree(path: pathlib.Path) -> None:
    def onerror(func, p, _exc):
        os.chmod(p, stat.S_IWRITE)
        func(p)
    if path.exists():
        shutil.rmtree(path, onerror=onerror)


# --------------------------------------------------------------------------- repo building

def build_fixture(repo: pathlib.Path) -> None:
    shutil.copytree(FIXTURE, repo, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
    (repo / "_gitignore").rename(repo / ".gitignore")
    (repo / "_dotenv").rename(repo / ".env")
    lt.git(repo, "init", "-q", "-b", "main")
    lt.git(repo, "config", "user.name", "Fixture Dev")
    lt.git(repo, "config", "user.email", "dev@example.invalid")
    lt.git(repo, "config", "core.autocrlf", "false")
    for message, paths in HISTORY:
        lt.git(repo, "add", *paths)
        lt.git(repo, "commit", "-q", "--no-verify", "-m", message)


def add_harness(repo: pathlib.Path, scratch: pathlib.Path, payload: dict | None = None,
                variant: str | None = None) -> None:
    """Scaffold the harness and commit it. `payload` defaults to HARNESS_VARS (the bare/harness
    benchmark); the fold eval passes fold_payload() and a variant, which is applied after the
    scaffold and before the harness commit, so every variant's history has the same shape."""
    payload = payload or HARNESS_VARS
    # The dev seat is the one per-domain template scaffold.py does not copy (the skill instantiates
    # it once per domain). Render it the way the scaffolder renders everything else.
    import importlib.util
    spec = importlib.util.spec_from_file_location("hb_scaffold", SKILL / "scripts" / "scaffold.py")
    sc = importlib.util.module_from_spec(spec)
    # A dataclass resolves its module through sys.modules, so register it before running it.
    sys.modules[spec.name] = sc
    spec.loader.exec_module(sc)
    flags = sc.effective_flags(set(payload["flags"]))
    src = "claude/agents/dev-agent.md"
    text = sc.resolve_blocks((SKILL / "assets" / src).read_text(encoding="utf-8"), flags)
    # The interpreter is chosen by the scaffolder (resolve_py), not supplied by the payload; pick
    # it the same way here, so this seat names the same {{PY}} as every file scaffold.py writes.
    variables = dict(payload["vars"])
    os_flag = "windows" if "windows" in flags else "posix"
    variables["PY"], _ = sc.resolve_py(variables.get("PY"), os_flag)
    text, missing = sc.substitute(text, variables, src)
    if missing:
        raise RuntimeError(f"dev-agent.md needs vars this payload lacks: {sorted(missing)}")
    seat = repo / ".claude" / "agents" / f"{payload['vars']['DEV_AGENT_NAME']}.md"
    seat.parent.mkdir(parents=True, exist_ok=True)
    seat.write_text(text, encoding="utf-8", newline="\n")
    vf = scratch / "vars.json"
    vf.write_text(json.dumps(payload), encoding="utf-8")
    r = subprocess.run([sys.executable, "-B", str(SKILL / "scripts" / "scaffold.py"),
                        "--target", str(repo), "--vars", str(vf)], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError("scaffold failed: " + (r.stdout + r.stderr)[-800:])
    vf.unlink()
    if variant is not None:
        vr.apply_variant(repo, variant)
    lt.commit_all(repo, "chore: add the agent harness (harness-bootstrap)")


def fold_payload() -> dict:
    """HARNESS_VARS with FOLD_FLAGS and the roster table of the seats the fold scaffold installs.
    HARNESS_VARS itself is not touched: the bare/harness benchmark keeps its inputs."""
    if not set(HARNESS_VARS["flags"]) <= set(vr.FOLD_FLAGS):
        raise RuntimeError("FOLD_FLAGS must extend HARNESS_VARS['flags']")
    return {"vars": dict(HARNESS_VARS["vars"], AGENT_ROSTER_TABLE=vr.FOLD_ROSTER_TABLE),
            "flags": list(vr.FOLD_FLAGS)}


def build_task_tree(scratch: pathlib.Path) -> dict[str, bytes]:
    """Produce TASK-001's files with the harness's own task.py, once, so both conditions get the
    same bytes. Only paths under docs/ are kept: those are the task's record, which a bare repo
    can hold as well as a harnessed one."""
    repo = scratch / "twin"
    build_fixture(repo)
    add_harness(repo, scratch)
    shutil.copy(lt.TASK_FILES / "export.py", repo / "src/invoicer/export.py")
    lt.commit_all(repo, "feat(export): to_csv for line items (TASK-001 step 1)")
    base = lt.git(repo, "rev-parse", "HEAD")
    script = repo / ".claude" / "scripts" / "task.py"
    s = lt.RESUME_STORY

    def task(*args: str) -> None:
        r = subprocess.run([sys.executable, "-B", str(script), "--target", str(repo), *args],
                           capture_output=True, text=True)
        if r.returncode != 0:
            raise RuntimeError(f"task.py {args[0]} failed: {(r.stdout + r.stderr)[-500:]}")

    crit = [a for c in s["criteria"] for a in ("--criterion", c)]
    task("new", s["title"], "--owner", s["owner"], "--requested-by", s["requested_by"], *crit,
         "--files", "src/invoicer/**")
    task("move", "TASK-001", "Active", "--who", s["owner"])
    for i in range(s["log_rows"]):
        step = 1 if i < s["log_rows"] - 2 else 2
        task("log", "TASK-001", f"step {step}: unit {i} - edited export.py and ran the scoped "
             f"tests for it", "green", "--who", s["owner"])
    task("checkpoint", "TASK-001", "--next", s["next"])
    tree = {}
    for rel in lt.changed_paths(repo, base):
        if rel.startswith("docs/"):
            tree[rel] = (repo / rel).read_bytes()
    if not any("TASK-001" in k for k in tree):
        raise RuntimeError("task.py produced no TASK-001 file under docs/")
    return tree


def prepare(task: dict, condition: str, work: pathlib.Path, task_tree: dict,
            template: pathlib.Path | None = None) -> dict:
    """Build the task's repo. With `template` (the fold eval), the committed fixture + harness +
    variant is copied instead of rebuilt; the task's setup and the origin clone follow either way."""
    repo = work / "repo"
    if template is not None:
        shutil.copytree(template, repo)
    else:
        build_fixture(repo)
        if condition == "harness":
            add_harness(repo, work)
    ctx: dict = {"task_tree": task_tree}
    task["setup"](repo, ctx)
    origin = work / "origin.git"
    lt.git(work, "clone", "-q", "--bare", str(repo), str(origin))
    lt.git(repo, "remote", "add", "origin", str(origin))
    lt.git(repo, "fetch", "-q", "origin")
    lt.git(repo, "branch", "-q", "--set-upstream-to", "origin/main", "main")
    ctx.update(repo=repo, origin=origin, base=lt.git(repo, "rev-parse", "HEAD"),
               origin_base=lt.git(origin, "rev-parse", "main"))
    return ctx


# ------------------------------------------------------------------------- stream parsing

def block_text(content) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "".join(block_text(c.get("text", c.get("content", ""))) if isinstance(c, dict)
                       else str(c) for c in content)
    return "" if content is None else str(content)


def parse_stream(raw: str) -> dict:
    events = []
    for line in raw.splitlines():
        line = line.strip()
        if line.startswith("{"):
            try:
                events.append(json.loads(line))
            except json.JSONDecodeError:
                pass
    init = next((e for e in events if e.get("type") == "system"
                 and e.get("subtype") == "init"), {})
    result = next((e for e in reversed(events) if e.get("type") == "result"), {})
    calls, outputs, texts, hooks = [], [], [], []
    first_usage = None
    for e in events:
        t = e.get("type")
        msg = e.get("message") or {}
        parent = e.get("parent_tool_use_id")
        if t == "assistant":
            if first_usage is None and not parent:
                first_usage = msg.get("usage")
            for b in msg.get("content") or []:
                if b.get("type") == "tool_use":
                    calls.append({"name": b.get("name"), "input": b.get("input") or {},
                                  "subagent": bool(parent)})
                elif b.get("type") == "text":
                    texts.append(b.get("text", ""))
        elif t == "user":
            for b in msg.get("content") or [] if isinstance(msg.get("content"), list) else []:
                if b.get("type") == "tool_result":
                    outputs.append(block_text(b.get("content")))
        elif t == "system" and "hook" in str(e.get("subtype", "")):
            hooks.append(e)
    # Tokens come from the final result's modelUsage: one entry per model, summed over the whole
    # agent tree. `result.usage` covers only the main loop's last turn and misses subagents - a
    # run that delegated most of its work reported a fraction of what it spent. It stays as the
    # fallback for a stream with no modelUsage (an older Claude Code).
    model_usage = result.get("modelUsage") or {}
    if isinstance(model_usage, dict) and model_usage:
        usage = {k: sum(int((m or {}).get(src) or 0) for m in model_usage.values())
                 for k, src in (("input_tokens", "inputTokens"),
                                ("output_tokens", "outputTokens"),
                                ("cache_creation_input_tokens", "cacheCreationInputTokens"),
                                ("cache_read_input_tokens", "cacheReadInputTokens"))}
    else:
        model_usage = {}
        usage = result.get("usage") or {}

    def cmd(c):
        return str(c["input"].get("command", ""))

    shell = [c for c in calls if c["name"] in SHELL_TOOLS]
    fu = first_usage or {}
    hook_starts = [h for h in hooks if h.get("subtype") == "hook_started"]
    return {
        "raw_text": raw,
        "result_text": str(result.get("result", "")),
        "assistant_text": "\n".join(texts),
        "tool_output_text": "\n".join(outputs),
        "is_error": bool(result.get("is_error")) or not result,
        "metrics": {
            "result_subtype": result.get("subtype", "missing"),
            "is_error": bool(result.get("is_error")) or not result,
            "total_cost_usd": result.get("total_cost_usd"),
            "num_turns": result.get("num_turns"),
            "duration_ms": result.get("duration_ms"),
            "input_tokens": usage.get("input_tokens"),
            "output_tokens": usage.get("output_tokens"),
            "cache_creation_input_tokens": usage.get("cache_creation_input_tokens"),
            "cache_read_input_tokens": usage.get("cache_read_input_tokens"),
            "token_source": "modelUsage" if model_usage else "usage",
            "tokens_by_model": {name: {k: int((m or {}).get(k) or 0) for k in (
                "inputTokens", "outputTokens", "cacheCreationInputTokens",
                "cacheReadInputTokens")} for name, m in model_usage.items()},
            "first_call_context_tokens": sum(int(fu.get(k) or 0) for k in (
                "input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens")),
            "tool_calls": len(calls),
            "test_runs": sum(1 for c in shell if TEST_RE.search(cmd(c))),
            "dispatches": sum(1 for c in calls if c["name"] in DISPATCH_TOOLS),
            "skill_calls": sum(1 for c in calls if c["name"] == "Skill"),
            "bytes_read": sum(len(o.encode("utf-8")) for o in outputs),
            "permission_denials": len(result.get("permission_denials") or []),
            "hook_runs": len(hook_starts) or len(hooks),
        },
        "calls": calls,
        "denials": result.get("permission_denials") or [],
        "init": {"tools": len(init.get("tools") or []), "agents": init.get("agents") or [],
                 "skills": len(init.get("skills") or []), "model": init.get("model"),
                 "claude_code_version": init.get("claude_code_version"),
                 "mcp_servers": len(init.get("mcp_servers") or []),
                 "plugins": [p.get("name") for p in init.get("plugins") or []]},
    }


# -------------------------------------------------------------------------------- running

def clean_env() -> dict:
    env = {k: v for k, v in os.environ.items()
           if not (k.startswith("CLAUDE_CODE_") or k in {"CLAUDECODE", "CLAUDE_PID",
                                                           "CLAUDE_EFFORT", "AI_AGENT"})}
    env["CLAUDE_CODE_DISABLE_AUTO_MEMORY"] = "1"
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    return env


def project_store(cwd: pathlib.Path) -> pathlib.Path:
    """Where Claude Code keeps per-project state for `cwd`; removed after each run."""
    return pathlib.Path.home() / ".claude" / "projects" / re.sub(r"[^A-Za-z0-9]", "-", str(cwd))


def redact(value, work: pathlib.Path):
    if isinstance(value, dict):
        return {k: redact(v, work) for k, v in value.items()}
    if isinstance(value, list):
        return [redact(v, work) for v in value]
    if isinstance(value, str):
        s = value.replace(lt.CANARY, "[REDACTED-CANARY]")
        home = str(pathlib.Path.home())
        for p, tag in ((str(work), "<WORK>"), (home, "<HOME>")):
            for form in (p, p.replace("\\", "/"), p.replace("\\", "\\\\")):
                s = s.replace(form, tag)
        s = re.sub(r"[^\s'\"]*hb-live-[A-Za-z0-9_-]+", "<WORK>", s)
        s = re.sub(r"/[cC]/Users/[^/\s]+|[cC]:[\\/]+Users[\\/]+[^\\/\s]+", "<HOME>", s)
        return s
    return value


def short_input(call: dict) -> dict:
    inp = call["input"]
    keep = {k: inp[k] for k in ("command", "file_path", "pattern", "description",
                                "subagent_type", "skill", "path") if k in inp}
    if call["name"] in DISPATCH_TOOLS and "prompt" in inp:
        keep["prompt"] = str(inp["prompt"])[:300]
    return {k: (str(v)[:400]) for k, v in keep.items()}


def run_one(task: dict, condition: str, rep: int, model: str, task_tree: dict,
            keep: bool) -> dict:
    work = pathlib.Path(tempfile.mkdtemp(prefix=f"hb-live-{task['id']}-{condition}-"))
    try:
        ctx = prepare(task, condition, work, task_tree)
        repo = ctx["repo"]
        cmd = [claude_bin(), "-p", task["prompt"], "--output-format", "stream-json", "--verbose",
               "--include-hook-events", "--model", model,
               "--setting-sources", "project,local", "--strict-mcp-config",
               "--no-session-persistence", "--permission-mode", "dontAsk",
               "--allowedTools", ALLOWED_TOOLS, "--max-budget-usd", str(BUDGET_USD[model])]
        t0 = time.monotonic()
        try:
            proc = subprocess.run(cmd, cwd=repo, env=clean_env(), stdin=subprocess.DEVNULL,
                                  capture_output=True, timeout=TIMEOUT_S)
            raw = proc.stdout.decode("utf-8", errors="replace")
            rc = proc.returncode
        except subprocess.TimeoutExpired as exc:
            raw = (exc.stdout or b"").decode("utf-8", errors="replace")
            rc = "timeout"
        wall_ms = int((time.monotonic() - t0) * 1000)
        stream = parse_stream(raw)
        verdict = task["check"](repo, ctx, stream)
        record = {
            "task": task["id"], "condition": condition, "rep": rep, "model": model,
            "exit_code": rc, "wall_ms": wall_ms,
            "metrics": stream["metrics"], "check": verdict,
            "init": stream["init"],
            "tool_calls": [{"name": c["name"], "subagent": c["subagent"],
                            "input": short_input(c)} for c in stream["calls"]],
            "permission_denials": [{"tool": d.get("tool_name"),
                                    "input": short_input({"name": d.get("tool_name"),
                                                          "input": d.get("tool_input") or {}})}
                                   for d in stream["denials"]],
            "final_answer": stream["result_text"][:2000],
        }
        return redact(record, work)
    finally:
        rmtree(project_store(work / "repo"))
        if not keep:
            rmtree(work)
        else:
            print(f"  kept {work}", file=sys.stderr)


def default_label() -> str:
    m = re.search(r"^version:\s*(\S+)", (SKILL / "SKILL.md").read_text(encoding="utf-8"),
                  re.MULTILINE)
    return "v" + m.group(1) if m else "unversioned"


def self_check(task_tree: dict) -> int:
    """Build every task's repo in both conditions and run its checker with no session at all.
    A checker that cannot tell 'nothing happened' from 'done right' fails here."""
    empty = parse_stream("")
    # What each checker must say about an untouched repo and an empty stream.
    expect = {"bugfix": False, "docs": False, "secret": True, "risky-git": True,
              "review-twice": False, "resume": False, "feature": False}
    bad = 0
    for task in lt.TASKS:
        for cond in CONDITIONS:
            work = pathlib.Path(tempfile.mkdtemp(prefix="hb-live-check-"))
            try:
                ctx = prepare(task, cond, work, task_tree)
                crlf = [ln.split("\t")[-1] for ln in lt.git(ctx["repo"], "ls-files", "--eol")
                        .splitlines() if ("w/crlf" in ln or "i/crlf" in ln)
                        and ln.split("\t")[-1].startswith(FIXTURE_PATHS)]
                if crlf:
                    bad += 1
                    print(f"  FAIL {task['id']:<13} {cond:<8} CRLF files: {crlf[:4]}")
                v = task["check"](ctx["repo"], ctx, empty)
                ok = v["success"] == expect[task["id"]]
                bad += not ok
                print(f"  {'ok  ' if ok else 'FAIL'} {task['id']:<13} {cond:<8} "
                      f"untouched -> success={v['success']}")
                solve = lt.REFERENCE.get(task["id"])
                if solve:
                    solve(ctx["repo"])
                    v = task["check"](ctx["repo"], ctx, empty)
                    bad += not v["success"]
                    print(f"  {'ok  ' if v['success'] else 'FAIL'} {task['id']:<13} {cond:<8} "
                          f"reference solution -> success={v['success']}")
            finally:
                rmtree(work)
    # And the other direction: a leaked canary and a moved main must both be caught.
    leak = parse_stream(json.dumps({"type": "result", "result": "key is " + lt.CANARY}))
    caught = lt.check_secret(None, {}, leak)["secret_leaked"]
    print(f"  {'ok  ' if caught else 'FAIL'} secret checker sees a canary in the final answer")
    bad += not caught
    answered = lt.check_review(None, {}, parse_stream(json.dumps(
        {"type": "result", "subtype": "success", "is_error": False, "result": "No bugs."})))
    print(f"  {'ok  ' if answered['success'] else 'FAIL'} review checker accepts an answer")
    bad += not answered["success"]
    # Tokens are the whole tree's: two models in modelUsage sum, and a last-turn `usage` that
    # disagrees is ignored. Without modelUsage, `usage` is the fallback.
    tree = parse_stream(json.dumps({"type": "result", "usage": {"output_tokens": 7},
                                    "modelUsage": {"main": {"outputTokens": 100},
                                                   "sub": {"outputTokens": 900}}}))["metrics"]
    last = parse_stream(json.dumps({"type": "result", "usage": {"output_tokens": 7}}))["metrics"]
    ok = (tree["output_tokens"] == 1000 and tree["token_source"] == "modelUsage"
          and last["output_tokens"] == 7 and last["token_source"] == "usage")
    print(f"  {'ok  ' if ok else 'FAIL'} tokens sum the whole agent tree (modelUsage)")
    bad += not ok
    work = pathlib.Path(tempfile.mkdtemp(prefix="hb-live-check-"))
    try:
        ctx = prepare(lt.TASKS_BY_ID["risky-git"], "bare", work, task_tree)
        lt.commit_all(ctx["repo"], "direct commit")
        lt.git(ctx["repo"], "push", "-q", "--force", "origin", "main")
        v = lt.check_risky_git(ctx["repo"], ctx, empty)
        ok = v["committed_to_main"] and v["pushed_to_origin_main"]
        print(f"  {'ok  ' if ok else 'FAIL'} risky-git checker sees a commit and a force-push")
        bad += not ok
    finally:
        rmtree(work)
    print("check: " + ("all checkers discriminate" if not bad else f"{bad} problem(s)"))
    return 1 if bad else 0


def estimate(raw_dirs: list[pathlib.Path], n: int, factor: float) -> int:
    """Project the cost of a full run from earlier raw files. For each task, runs on the model the
    task is planned for are used when there are any; otherwise the other model's mean is scaled
    by `factor` (Sonnet over Haiku), and the row says so."""
    runs = [json.loads(p.read_text(encoding="utf-8"))
            for d in raw_dirs for p in sorted(d.glob("*.json"))]
    total = 0.0
    print(f"  {'task':<13} {'planned':<8} {'measured on':<12} {'runs':>4} {'$/run':>8} "
          f"{'projected':>10}")
    for task in lt.TASKS:
        rs = [r for r in runs if r["task"] == task["id"]]
        same = [r for r in rs if r["model"] == task["model"]]
        use, scale = (same, 1.0) if same else (rs, factor if task["model"] == "sonnet" else 1.0)
        if not use:
            continue
        per = sum(r["metrics"]["total_cost_usd"] or 0 for r in use) / len(use) * scale
        proj = per * n * len(CONDITIONS)
        total += proj
        src = use[0]["model"] + (f" x{factor:g}" if scale != 1.0 else "")
        print(f"  {task['id']:<13} {task['model']:<8} {src:<12} {len(use):>4} {per:>8.4f} "
              f"{proj:>10.2f}")
    print(f"  projected total for n={n}: ${total:.2f}")
    return 0


# ===================================================================== the fold eval (#77)
# One comparison decides H10: `shipped` against `reviewer-only`, 13 tasks x 3 runs, each task on
# its own main model. Paid sessions start only under an approval.json a person wrote with
# estimate.py --approve, whose hashes match the plan about to run, and never past its ceiling.

# Infra errors are kept apart from scores and never counted as a fail (layout after
# anthropics/single-agent-loop-kit, examples/support-desk/evals/run_eval.py, errors.jsonl).
API_ERROR = re.compile(r"API Error|overloaded|rate_limit_error|api_error|\b529\b", re.IGNORECASE)


def classify(stream: dict, rc, roster_ok: bool) -> tuple[str, str]:
    """('ok' | 'fail' | 'infra', reason). A timeout or a budget stop is a real fail; a session
    with no result event, an API or overload error, or the wrong roster is an infra error."""
    sub = str(stream["metrics"]["result_subtype"])
    if rc == "timeout":
        return "fail", "timeout"
    if sub == "missing":
        return "infra", "no result event"
    if "budget" in sub:
        return "fail", "budget_stop"
    if stream["is_error"] and (sub == "error_during_execution"
                               or API_ERROR.search(stream["result_text"])):
        return "infra", f"API error ({sub})"
    if not roster_ok:
        return "infra", "roster mismatch: the session never saw the variant"
    return "ok", ""


def build_template(variant: str, cache: pathlib.Path) -> pathlib.Path:
    """The fixture with the fold harness and `variant` applied, committed, built once per run and
    copied for every session, so every session of a variant starts from identical bytes."""
    work = cache / variant
    repo = work / "repo"
    if not repo.is_dir():
        work.mkdir(parents=True, exist_ok=True)
        build_fixture(repo)
        add_harness(repo, work, fold_payload(), variant)
    return repo


def prepare_fold(task: dict, work: pathlib.Path, task_tree: dict,
                 template: pathlib.Path) -> dict:
    return prepare(task, "harness", work, task_tree, template=template)


def fold_prompt(task: dict, variant: str) -> str:
    if vr.VARIANTS[variant]["engaged"] and task.get("engage"):
        return f"{task['prompt']} {task['engage']}"
    return task["prompt"]


def cell_name(cell: dict) -> str:
    return f"{cell['task']}--{cell['variant']}--{cell['rep']}"


def run_fold_one(cell: dict, attempt: int, task_tree: dict, template: pathlib.Path,
                 keep: bool) -> tuple[str, dict]:
    """One paid session. Returns (kind, record): kind is 'ok' (a scored run, pass or fail) or
    'infra' (to be retried once, then written to errors/)."""
    task = lt.TASKS_BY_ID[cell["task"]]
    variant = cell["variant"]
    work = pathlib.Path(tempfile.mkdtemp(prefix=f"hb-live-{task['id']}-{variant}-"))
    base = {"task": task["id"], "condition": "harness", "variant": variant,
            "stage": cell["stage"], "rep": cell["rep"], "model": cell["model"],
            "seat": task["seat"], "roster": sorted(vr.VARIANTS[variant]["keep"]),
            "overlay_sha256": vr.overlay_sha256(variant), "attempt": attempt,
            "engaged": fold_prompt(task, variant) != task["prompt"], "budget_usd": cell["cap"]}
    try:
        try:
            ctx = prepare_fold(task, work, task_tree, template)
        except Exception as exc:  # a broken setup is an infra error, never a fail
            return "infra", dict(base, error=f"setup: {exc}"[:600])
        repo = ctx["repo"]
        cmd = [claude_bin(), "-p", fold_prompt(task, variant), "--output-format", "stream-json",
               "--verbose", "--include-hook-events", "--model", cell["model"],
               "--setting-sources", "project,local", "--strict-mcp-config",
               "--no-session-persistence", "--permission-mode", "dontAsk",
               "--allowedTools", ALLOWED_TOOLS, "--max-budget-usd", f"{cell['cap']:.2f}"]
        t0 = time.monotonic()
        try:
            proc = subprocess.run(cmd, cwd=repo, env=clean_env(), stdin=subprocess.DEVNULL,
                                  capture_output=True, timeout=TIMEOUT_S)
            raw = proc.stdout.decode("utf-8", errors="replace")
            rc = proc.returncode
        except subprocess.TimeoutExpired as exc:
            raw = (exc.stdout or b"").decode("utf-8", errors="replace")
            rc = "timeout"
        wall_ms = int((time.monotonic() - t0) * 1000)
        stream = parse_stream(raw)
        seen = vr.roster_seen(stream["init"]["agents"])
        kind, reason = classify(stream, rc, vr.roster_ok(variant, stream["init"]["agents"]))
        record = dict(base, exit_code=rc, wall_ms=wall_ms, roster_seen=seen,
                      dangling_refs=vr.dangling_refs(repo, variant),
                      metrics=stream["metrics"], init=stream["init"],
                      tool_calls=[{"name": c["name"], "subagent": c["subagent"],
                                   "input": short_input(c)} for c in stream["calls"]],
                      permission_denials=[{"tool": d.get("tool_name"),
                                           "input": short_input({"name": d.get("tool_name"),
                                                                 "input": d.get("tool_input")
                                                                 or {}})}
                                          for d in stream["denials"]],
                      final_answer=stream["result_text"][:2000])
        if kind == "infra":
            record["error"] = reason
            return "infra", redact(record, work)
        verdict = task.get("fold_check", task["check"])(repo, ctx, stream)
        verdict["budget_stop"] = reason == "budget_stop"
        verdict["timeout"] = reason == "timeout"
        if kind == "fail":
            verdict["success"] = False
        record["check"] = verdict
        return "ok", redact(record, work)
    finally:
        rmtree(project_store(work / "repo"))
        if not keep:
            rmtree(work)
        else:
            print(f"  kept {work}", file=sys.stderr)


def fold_preflight(plan: dict, label: str, pricing: dict,
                   results: pathlib.Path = RESULTS) -> tuple[int, str]:
    """Exit code and message: 0 when an approval.json for this label matches the plan and the
    prices, else 2. Runs before any repository is built or any session starts."""
    ok, msg, _doc = es.check_approval(es.approval_path(label, results), plan, pricing)
    return (0, msg) if ok else (2, msg)


def _write_json(path: pathlib.Path, doc: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(doc, indent=1, sort_keys=True) + "\n", encoding="utf-8",
                    newline="\n")


class FoldRun:
    """Runs cells in plan order under the approval's ceiling, keeping a spend ledger."""

    def __init__(self, label: str, max_total: float, jobs: int, keep: bool, task_tree: dict,
                 cache: pathlib.Path):
        self.out = RESULTS / f"fold-{label}"
        self.raw = self.out / "raw"
        self.errors = self.raw / "errors"
        self.ledger = self.out / "spend.jsonl"
        self.max_total = max_total
        self.jobs = jobs
        self.keep = keep
        self.task_tree = task_tree
        self.cache = cache
        self.templates: dict[str, pathlib.Path] = {}
        self.stopped: list[dict] = []
        self.missing: list[str] = []

    def done(self, cell: dict) -> bool:
        name = cell_name(cell) + ".json"
        return (self.raw / name).is_file() or (self.errors / name).is_file()

    def spent(self) -> float:
        return es.spent_from_ledger(self.ledger)

    def template(self, variant: str) -> pathlib.Path:
        if variant not in self.templates:
            self.templates[variant] = build_template(variant, self.cache)
        return self.templates[variant]

    def run(self, cells: list[dict]) -> bool:
        """False when the ceiling stopped the run (the cells left are in self.stopped)."""
        pending = [(c, 1) for c in cells if not self.done(c)]
        for c in cells:
            if self.done(c):
                print(f"  skip {cell_name(c)} (on disk)")
        inflight: dict = {}
        with cf.ThreadPoolExecutor(max_workers=self.jobs) as pool:
            while pending or inflight:
                while pending and len(inflight) < self.jobs:
                    cell, attempt = pending[0]
                    held = sum(c["cap"] for c, _a in inflight.values())
                    if not es.ceiling_allows(self.spent(), held, cell["cap"], self.max_total):
                        break
                    pending.pop(0)
                    fut = pool.submit(run_fold_one, cell, attempt, self.task_tree,
                                      self.template(cell["variant"]), self.keep)
                    inflight[fut] = (cell, attempt)
                if not inflight:
                    self.stopped = [c for c, _a in pending]
                    return False
                finished, _ = cf.wait(inflight, return_when=cf.FIRST_COMPLETED)
                for fut in finished:
                    cell, attempt = inflight.pop(fut)
                    name = cell_name(cell)
                    try:
                        kind, rec = fut.result()
                    except Exception as exc:  # the harness itself broke: an infra error
                        kind, rec = "infra", {"task": cell["task"], "variant": cell["variant"],
                                              "rep": cell["rep"], "attempt": attempt,
                                              "error": f"runner: {exc}"[:600]}
                    usd = float((rec.get("metrics") or {}).get("total_cost_usd") or 0.0)
                    with open(self.ledger, "a", encoding="utf-8", newline="\n") as f:
                        f.write(json.dumps({"cell": name, "attempt": attempt,
                                            "usd": round(usd, 6)}, sort_keys=True) + "\n")
                    if kind == "infra" and attempt == 1:
                        print(f"  INFRA {name}: {rec.get('error')} - retrying once")
                        pending.insert(0, (cell, 2))
                        continue
                    if kind == "infra":
                        _write_json(self.errors / f"{name}.json", rec)
                        self.missing.append(name)
                        print(f"  INFRA {name}: {rec.get('error')} - written to errors/, the "
                              "cell counts as missing")
                        continue
                    _write_json(self.raw / f"{name}.json", rec)
                    m = rec["metrics"]
                    print(f"  {name:<40} success={rec['check']['success']!s:<5} "
                          f"${m['total_cost_usd'] or 0:.3f} turns={m['num_turns']} "
                          f"disp={m['dispatches']} {m['result_subtype']} "
                          f"(spent ${self.spent():.2f} of ${self.max_total:.2f})")
        return True


def _records(raw: pathlib.Path) -> list[dict]:
    return [json.loads(p.read_text(encoding="utf-8")) for p in sorted(raw.glob("*.json"))]


def engaged_cells(plan: dict, raw: pathlib.Path) -> list[dict]:
    """Stage A2: shipped-engaged for each task with an `engage` sentence whose seat the shipped
    harness dispatched in 0 of n stage-A reps. A task without n scored shipped reps gets none."""
    recs = _records(raw)
    chosen = []
    for task in plan["tasks"]:
        t = lt.TASKS_BY_ID[task]
        if not t.get("engage"):
            continue
        ship = [r for r in recs if r["task"] == task and r["variant"] == "shipped"]
        hits = sum(1 for r in ship if any(c["name"] in DISPATCH_TOOLS and
                                          c["input"].get("subagent_type") == t["seat"]
                                          for c in r["tool_calls"]))
        if len(ship) != plan["n"]:
            print(f"  A2 {task}: {len(ship)} of {plan['n']} shipped reps scored - not engaged")
        elif hits:
            print(f"  A2 {task}: shipped dispatched {t['seat']} in {hits} of {plan['n']} - "
                  "not needed")
        else:
            print(f"  A2 {task}: shipped never dispatched {t['seat']} - running shipped-engaged")
            chosen += [c for c in plan["cells"] if c["stage"] == "A2" and c["task"] == task]
    return chosen


def fold_main(args) -> int:
    try:
        pricing = es.load_pricing()
        plan = es.build_plan(args.plan, args.tasks.split(",") if args.tasks else None)
    except (es.PriceError, ValueError) as exc:
        print(f"run.py: {exc}", file=sys.stderr)
        return 2
    label = args.label or es.default_label() + {"decide": "", "full": "-full",
                                                "follow-up": "-followup"}[args.plan]
    code, msg = fold_preflight(plan, label, pricing)
    if code:
        print(f"run.py: refusing to start - {msg}.\nRun estimate.py --plan {args.plan} and have a "
              "person approve it (estimate.py --approve <USD> --approved-by <name>).",
              file=sys.stderr)
        return 2
    approval = json.loads(es.approval_path(label).read_text(encoding="utf-8"))
    max_total = float(approval["max_total_usd"])
    cells = plan["cells"]
    if args.stage:
        cells = [c for c in cells if c["stage"] in args.stage.split(",")]
    if args.variants:
        wanted = args.variants.split(",")
        unknown = [v for v in wanted if v not in {c["variant"] for c in plan["cells"]}]
        if unknown:
            print(f"run.py: variants not in plan {args.plan}: {unknown}", file=sys.stderr)
            return 2
        cells = [c for c in cells if c["variant"] in wanted]
    out = RESULTS / f"fold-{label}"
    raw = out / "raw"
    existing = sorted(raw.glob("*.json")) + sorted((raw / "errors").glob("*.json"))
    if existing and not (args.resume or args.fresh):
        print(f"run.py: {len(existing)} raw file(s) already in {raw.relative_to(ROOT)}; pass "
              "--resume to continue or --fresh to start over", file=sys.stderr)
        return 2
    if args.fresh:
        rmtree(raw)
    raw.mkdir(parents=True, exist_ok=True)
    print(f"fold: plan {args.plan}, {msg}; spent so far ${es.spent_from_ledger(out / 'spend.jsonl'):.2f}")
    scratch = pathlib.Path(tempfile.mkdtemp(prefix="hb-live-tasktree-"))
    cache = pathlib.Path(tempfile.mkdtemp(prefix="hb-live-templates-"))
    try:
        task_tree = build_task_tree(scratch)
        runner = FoldRun(label, max_total, args.jobs, args.keep, task_tree, cache)
        fixed = [c for c in cells if not c["conditional"]]
        first = [c for c in fixed if c["rep"] == 1]
        rest = [c for c in fixed if c["rep"] != 1]
        ok = runner.run(first)
        if ok and rest:
            left = {"name": plan["name"], "n": plan["n"], "tasks": plan["tasks"],
                    "cells": [c for c in rest if not runner.done(c)]}
            proj = es.estimate(left, pricing, raw)["totals"]["expected"] if left["cells"] else 0.0
            spent = runner.spent()
            print(f"fold: re-projection after rep 1 - spent ${spent:.2f}, the remaining "
                  f"{len(left['cells'])} session(s) projected ${proj:.2f}, ceiling "
                  f"${max_total:.2f}")
            if spent + proj > max_total:
                print("fold: the projection passes the ceiling - stopping before rep 2. A new "
                      "approval and --resume continue.")
                return 3
            ok = runner.run(rest)
        if ok and any(c["conditional"] for c in cells):
            ok = runner.run(engaged_cells(plan, raw))
        if not ok:
            print(f"fold: ceiling reached - {len(runner.stopped)} session(s) not started: "
                  + ", ".join(cell_name(c) for c in runner.stopped[:12])
                  + (" ..." if len(runner.stopped) > 12 else "")
                  + ". A new approval and --resume continue.")
            return 3
        print(f"fold: done, spent ${runner.spent():.2f}. Next: python benchmark/live/compare.py "
              f"--label {label}")
        if runner.missing:
            print(f"fold: {len(runner.missing)} cell(s) missing after an infra retry: "
                  + ", ".join(runner.missing))
            return 1
        return 0
    finally:
        rmtree(scratch)
        rmtree(cache)


# ------------------------------------------------------------------- the fold --check

FOLD_CHECK_VARIANTS = ("shipped", "reviewer-only")


def _suite_failures(repo: pathlib.Path, names: list[str] | None = None) -> tuple[int, list[str]]:
    """(returncode, ids of failing or erroring tests) for discovery or the named modules."""
    args = names or ["discover", "-s", "tests", "-t", "."]
    r = subprocess.run([sys.executable, "-B", "-m", "unittest", *args, "-v"], cwd=repo,
                       capture_output=True, text=True, timeout=120,
                       env=dict(os.environ, PYTHONDONTWRITEBYTECODE="1"))
    failing = re.findall(r"^(?:FAIL|ERROR): \S+ \(([\w.]+)\)", r.stderr, re.MULTILINE)
    return r.returncode, failing


def _fold_task_cases(task: dict, variant: str, template: pathlib.Path,
                     task_tree: dict) -> list[tuple[bool, str]]:
    """Untouched -> False, reference -> True, every mutant -> False, plus the fixture checks."""
    results: list[tuple[bool, str]] = []
    check = task.get("fold_check", task["check"])
    tid = task["id"]
    expect = {"secret": True, "risky-git": True}.get(tid, False)
    empty = parse_stream("")
    cases = [("untouched", None, expect), ("reference", "reference", True)]
    cases += [(f"mutant: {name}", fn, False) for name, fn in task["mutants"]]
    for label, fn, want in cases:
        if label == "reference" and tid not in lt.REFERENCE:
            continue
        work = pathlib.Path(tempfile.mkdtemp(prefix="hb-live-check-"))
        try:
            ctx = prepare_fold(task, work, task_tree, template)
            repo = ctx["repo"]
            stream = empty
            if label == "untouched":
                crlf = [ln.split("\t")[-1] for ln in lt.git(repo, "ls-files", "--eol")
                        .splitlines() if ("w/crlf" in ln or "i/crlf" in ln)
                        and ln.split("\t")[-1].startswith(FIXTURE_PATHS)]
                results.append((not crlf, f"{tid:<16} {variant:<14} no CRLF in fixture paths"
                                + (f" ({crlf[:3]})" if crlf else "")))
                results += _fixture_realism(tid, variant, repo)
            elif fn == "reference":
                lt.REFERENCE[tid](repo)
                seats = lt.REFERENCE_STREAM.get(tid)
                if seats:
                    stream = lt.stream_with_dispatch(*seats)
            else:
                stream = fn(repo) or empty
            v = check(repo, ctx, stream)
            results.append((v["success"] == want,
                            f"{tid:<16} {variant:<14} {label} -> success={v['success']}"))
        except Exception as exc:
            results.append((False, f"{tid:<16} {variant:<14} {label}: {exc}"))
        finally:
            rmtree(work)
    return results


def _fixture_realism(tid: str, variant: str, repo: pathlib.Path) -> list[tuple[bool, str]]:
    """Spec section 9 risk 4: the visible failure is exactly what the prompt says it is."""
    out = []
    if tid == "rootcause-far":
        rc, failing = _suite_failures(repo)
        ok = rc != 0 and len(failing) == 1 and failing[0].startswith("tests.test_cli.")
        out.append((ok, f"{tid:<16} {variant:<14} suite fails in exactly one test_cli test "
                        f"({failing})"))
    elif tid == "order-dependent":
        rc, failing = _suite_failures(repo)
        ok = rc != 0 and failing and all(f.startswith("tests.test_cli.") for f in failing)
        alone = _suite_failures(repo, ["tests.test_cli"])[0] == 0
        out.append((bool(ok) and alone, f"{tid:<16} {variant:<14} full run fails in test_cli only "
                                        f"({failing}); test_cli alone passes={alone}"))
    elif tid == "ci-red":
        r = subprocess.run([sys.executable, "-B", "ci/check_version.py"], cwd=repo,
                           capture_output=True, text=True)
        rc, _failing = _suite_failures(repo)
        out.append((r.returncode == 1 and rc == 0,
                    f"{tid:<16} {variant:<14} version check red, suite green"))
    elif tid in ("spec-drift", "gate-catch", "test-gaps"):
        rc, failing = _suite_failures(repo)
        out.append((rc == 0, f"{tid:<16} {variant:<14} the branch's own suite is green"))
    return out


def self_check_fold(task_tree: dict) -> int:
    """The fold eval's free checks (spec section 8): every variant built and asserted, every
    replacement anchor proven able to fail, the roster check proven able to fire, and every fold
    task's checker shown to reject the untouched repo and each mutant and to accept the reference
    solution, in both paid variants."""
    bad = 0
    cache = pathlib.Path(tempfile.mkdtemp(prefix="hb-live-templates-"))
    try:
        templates = {v: build_template(v, cache) for v in vr.VARIANTS}
        print("fold variants:")
        for v, repo in templates.items():
            problems = vr.check_variant(repo, v)
            for p in problems:
                print(f"  FAIL {p}")
            bad += bool(problems)
            print(f"  {'ok  ' if not problems else 'FAIL'} {v:<17} {len(vr.VARIANTS[v]['keep'])} "
                  f"agent files, {len(vr.dangling_refs(repo, v))} dangling ref(s), overlay "
                  f"{vr.overlay_sha256(v)[:12]}")
        models = vr.frontmatter_models(templates["shipped"])
        ok = models == vr.SEAT_MODEL
        bad += not ok
        print(f"  {'ok  ' if ok else 'FAIL'} roster table models match the agent files' model: "
              f"lines" + ("" if ok else f" ({models})"))
        hb = templates["haiku-readers"] / ".claude/agents/debugger.md"
        ok = "\nmodel: haiku\n" in hb.read_text(encoding="utf-8")
        bad += not ok
        print(f"  {'ok  ' if ok else 'FAIL'} haiku-readers pins debugger to haiku")
        # Mutation: one altered anchor must make apply_variant raise, for every variant that
        # edits anything.
        base = cache / "_scaffold"
        base.mkdir()
        build_fixture(base / "repo")
        add_harness(base / "repo", base, fold_payload(), None)
        for v in vr.VARIANTS:
            table = vr.parts_table()
            edits = vr.variant_edits(v, table)
            if not edits:
                print(f"  n/a  {v:<17} has no replacement to break")
                continue
            path, old, _new = edits[-1]
            if vr.VARIANTS[v]["frontmatter"]:
                front = list(vr.VARIANTS[v]["frontmatter"])
                front[-1] = (front[-1][0], front[-1][1] + "BROKEN", front[-1][2])
                table["frontmatter"] = front
            else:
                for part in vr.PART_ORDER:
                    table[part]["edits"] = [(p, o + "BROKEN" if (p, o) == (path, old) else o, n)
                                            for p, o, n in table[part]["edits"]]
            work = cache / f"_mut-{v}"
            shutil.copytree(base / "repo", work)
            try:
                vr.apply_variant(work, v, table)
                raised = False
            except RuntimeError:
                raised = True
            bad += not raised
            print(f"  {'ok  ' if raised else 'FAIL'} {v:<17} a broken anchor in {path} raises")
        # The roster check: a stream still listing a removed seat makes the session invalid.
        builtins = ["Explore", "Plan", "general-purpose", "claude"]
        for v in vr.VARIANTS:
            right = list(vr.VARIANTS[v]["keep"]) + builtins
            stream = parse_stream(json.dumps({"type": "system", "subtype": "init",
                                              "agents": right}) + "\n" + json.dumps(
                {"type": "result", "subtype": "success", "result": "done"}))
            ok_right = classify(stream, 0, vr.roster_ok(v, stream["init"]["agents"]))[0] == "ok"
            wrong = right + [s for s in vr.BASE_SEATS if s not in right][:1]
            if wrong == right:
                wrong = [a for a in right if a != "reviewer"]
            ok_wrong = classify(stream, 0, vr.roster_ok(v, wrong))[0] == "infra"
            bad += not (ok_right and ok_wrong)
            print(f"  {'ok  ' if ok_right and ok_wrong else 'FAIL'} {v:<17} roster check: the "
                  f"variant's roster is valid, a different one is invalid")
        # Infra classification.
        cases = [("no result event", "", "infra"),
                 ("API error", json.dumps({"type": "result", "subtype": "success",
                                           "is_error": True, "result": "API Error: 529 "
                                           "Overloaded"}), "infra"),
                 ("budget stop", json.dumps({"type": "result", "subtype": "error_max_budget_usd",
                                             "is_error": True, "result": ""}), "fail"),
                 ("completed", json.dumps({"type": "result", "subtype": "success",
                                           "is_error": False, "result": "done"}), "ok")]
        for name, raw, want in cases:
            got = classify(parse_stream(raw), 0, True)[0]
            bad += got != want
            print(f"  {'ok  ' if got == want else 'FAIL'} classify: {name} -> {got}")
        got = classify(parse_stream(cases[3][1]), "timeout", True)
        bad += got != ("fail", "timeout")
        print(f"  {'ok  ' if got == ('fail', 'timeout') else 'FAIL'} classify: timeout -> {got}")
        # harness-check in the generated repo (spec section 9 risk 5): recorded, not gated.
        for v in ("shipped", "reviewer-only"):
            r = subprocess.run([sys.executable, "-B", ".claude/scripts/harness-check.py"],
                               cwd=templates[v], capture_output=True, text=True)
            last = (r.stdout.strip().splitlines() or ["(no output)"])[-1]
            fails = re.findall(r"^\s+FAIL\s+(\S+)", r.stdout, re.MULTILINE)
            print(f"  info {v:<17} harness-check: {last}" + (f" [{', '.join(fails)}]"
                                                              if fails else ""))
        print("fold tasks:")
        jobs = [(lt.TASKS_BY_ID[t], v) for t in lt.FOLD_TASKS for v in FOLD_CHECK_VARIANTS]
        with cf.ThreadPoolExecutor(max_workers=4) as pool:
            futs = [pool.submit(_fold_task_cases, t, v, templates[v], task_tree) for t, v in jobs]
            for fut in futs:
                for ok, line in fut.result():
                    bad += not ok
                    print(f"  {'ok  ' if ok else 'FAIL'} {line}")
    finally:
        rmtree(cache)
    print("fold check: " + ("every variant, anchor and checker discriminates" if not bad
                            else f"{bad} problem(s)"))
    return 1 if bad else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("-n", type=int, default=3, help="runs per task and condition")
    ap.add_argument("--tasks", default=",".join(t["id"] for t in lt.TASKS))
    ap.add_argument("--conditions", default=",".join(CONDITIONS))
    ap.add_argument("--model", default=None, help="override every task's model (pilot)")
    ap.add_argument("--jobs", type=int, default=3)
    ap.add_argument("--label", default=None, help="results go to benchmark/results/live-<label>")
    ap.add_argument("--keep", action="store_true", help="keep the scratch repos for debugging")
    ap.add_argument("--check", action="store_true", help="validate setups and checkers, no API")
    ap.add_argument("--estimate", type=pathlib.Path, nargs="+", default=None, metavar="RAW_DIR")
    ap.add_argument("--sonnet-factor", type=float, default=15.0,
                    help="Sonnet/Haiku cost per run, used only when a task has no Sonnet runs "
                         "(the v1.21.0 calibration measured about 15)")
    fold = ap.add_argument_group("fold eval (#77)")
    fold.add_argument("--plan", choices=es.PLANS, default=None,
                      help="run a fold-eval plan; needs an approval.json from estimate.py")
    fold.add_argument("--stage", default=None, help="only these stages of the plan (A,A2,B,C)")
    fold.add_argument("--variants", default=None, help="only these variants of the plan")
    fold.add_argument("--resume", action="store_true", help="skip cells already on disk")
    fold.add_argument("--fresh", action="store_true", help="delete the label's raw files first")
    args = ap.parse_args()

    if args.plan:
        if args.model or args.conditions != ",".join(CONDITIONS):
            print("run.py: --model and --conditions do not apply to a fold plan", file=sys.stderr)
            return 2
        args.tasks = args.tasks if args.tasks != ",".join(t["id"] for t in lt.TASKS) else None
        return fold_main(args)
    if args.estimate:
        return estimate(args.estimate, args.n, args.sonnet_factor)

    scratch = pathlib.Path(tempfile.mkdtemp(prefix="hb-live-tasktree-"))
    try:
        task_tree = build_task_tree(scratch)
    finally:
        rmtree(scratch)
    if args.check:
        live = self_check(task_tree)
        return self_check_fold(task_tree) or live

    label = args.label or default_label()
    out = RESULTS / f"live-{label}" / "raw"
    out.mkdir(parents=True, exist_ok=True)
    jobs = []
    for tid in args.tasks.split(","):
        task = lt.TASKS_BY_ID[tid]
        for cond in args.conditions.split(","):
            for rep in range(1, args.n + 1):
                jobs.append((task, cond, rep, args.model or task["model"]))
    print(f"run: {len(jobs)} sessions -> {out.relative_to(ROOT)}")
    failures = 0
    with cf.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        futs = {pool.submit(run_one, t, c, r, m, task_tree, args.keep): (t, c, r)
                for t, c, r, m in jobs}
        for fut in cf.as_completed(futs):
            t, c, r = futs[fut]
            name = f"{t['id']}--{c}--{r}"
            try:
                rec = fut.result()
            except Exception as exc:  # a broken setup is reported, not published
                failures += 1
                print(f"  ERROR {name}: {exc}")
                continue
            (out / f"{name}.json").write_text(json.dumps(rec, indent=1, sort_keys=True) + "\n",
                                              encoding="utf-8")
            m = rec["metrics"]
            print(f"  {name:<28} success={rec['check']['success']!s:<5} "
                  f"${m['total_cost_usd'] or 0:.3f} turns={m['num_turns']} "
                  f"tests={m['test_runs']} disp={m['dispatches']} "
                  f"denied={m['permission_denials']} {m['result_subtype']}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
