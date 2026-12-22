---
description: Find orphaned, stale, and loop-suspect work - Active tasks nobody is driving, finished subagent runs nobody logged, worktrees and branches the board does not know about.
allowed-tools: {{^IF_PLUGIN}}Read, Grep, Glob, Bash(git worktree list), Bash(git branch:*), Bash(git log:*), Bash(ls:*), Bash({{PY}}:*){{/IF_PLUGIN}}{{#IF_PLUGIN}}Read, Grep, Glob, Bash(git worktree list), Bash(git branch:*), Bash(git log:*), Bash(ls:*), Bash(python:*), Bash(python3:*){{/IF_PLUGIN}}
---

{{^IF_PLUGIN}}Audit the board against reality. Read-only: report, never fix silently.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}Audit the board against reality in the repo you are currently in. Read-only: report, never fix
silently.

**Preflight.** This needs `docs/tasks/` and, for the first sweep, `.claude/scripts/board-check.py`.
If `docs/tasks/` is missing, stop: there is no board here. If only the script is missing, say so
and run the sweeps below without it, flagging that frontmatter validity was not checked.
{{/IF_PLUGIN}}
Run `{{PY}} .claude/scripts/board-check.py` FIRST, before any sweep below. It checks
every task file's frontmatter enums, `deps:` cycles, and drift - folder vs `status:`, file vs
board row, rows with no file - so no sweep below re-reads files to find those. A non-zero exit
means the board is malformed: report its findings verbatim before continuing.

Then run these sweeps and report each finding as `WHAT | WHERE | SUGGESTED ACTION`:

1. **Stale Active.** Every `docs/tasks/active/*.md` with `status: Active` whose last session-log
   row is older than the rest of the board's activity, or whose owner has no `.claude/state/history/`
   entry since that row. An Active task nobody is driving is an orphan wearing a live status.
2. **Unlogged completions.** Every file in `.claude/state/history/` newer than the last session-log
   row of the task its prompt names. That run finished; nobody collected it. Quote the task code and
   the archive filename.
3. **Board drift.** Covered by `board-check.py` above; do not re-derive it by reading files.
{{^IF_PLUGIN}}4. **Attempt-cap breaches.** Any task with `attempts:` of 3 or more still marked `Active` - by
   the attempt cap ({{#IF_TEAM_PACK}}`orchestrator.md`, Supervise{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}`docs/templates/TASK.md`{{/IF_TEAM_PACK}}) it must be `Blocked` with an escalation note.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}4. **Attempt-cap breaches.** Any task with `attempts:` of 3 or more still marked `Active` - by the
   repo's task-control rule it must be `Blocked` with an escalation note.
{{/IF_PLUGIN}}5. **Unknown worktrees and branches.** `git worktree list` and `git branch --list` entries no
   Active/Planned task references. Work is happening (or died) outside the board.
6. **Blocked with no unblocker.** `status: Blocked` files whose notes name no owner or condition
   that would unblock them - those never resurface on their own.
{{^IF_PLUGIN}}
{{#IF_PURPOSE_CODE}}7. **Unreviewed module edge.** `{{PY}} .claude/scripts/code-graph.py --check` exits 1: the code
{{/IF_PLUGIN}}{{#IF_PLUGIN}}7. **Unreviewed module edge.** `python .claude/scripts/code-graph.py --check` exits 1: the code
{{/IF_PLUGIN}}   imports across a module line that `docs/context/code-graph.md` does not list. Name each edge it
   prints. Fix is a decision per edge - remove the import, or accept it with `/code-graph` - never
   ignoring it. No map at all is not a finding: the map is opt-in, and `--check` exits 0 without one.
{{^IF_PLUGIN}}{{/IF_PURPOSE_CODE}}{{#IF_GH_SYNC}}8. **Board and GitHub.** `{{PY}} .claude/scripts/gh-sync.py check` (no network), then
   `{{PY}} .claude/scripts/gh-sync.py plan`. Report every `CONFLICT`, `REJECT` and `finding` line
   verbatim as `WHAT | WHERE | SUGGESTED ACTION`. Exit 3 means GitHub was not reachable: report
   "not checked", not "clean". The audit never runs `push`, `pull` or `sync`.
{{/IF_GH_SYNC}}
{{/IF_PLUGIN}}{{#IF_PLUGIN}}
{{/IF_PLUGIN}}End with a one-line verdict: `BOARD CLEAN` or `N findings - board needs reconciliation`, and if
findings exist, the single next action that clears the most of them.

Fix nothing yourself. {{^IF_PLUGIN}}{{#IF_TEAM_PACK}}The orchestrator (or the user) reconciles{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}The user, or the main session at the user's word, reconciles{{/IF_TEAM_PACK}}{{/IF_PLUGIN}}{{#IF_PLUGIN}}The user (or the orchestrator, where installed) reconciles{{/IF_PLUGIN}}; this command only sees.
