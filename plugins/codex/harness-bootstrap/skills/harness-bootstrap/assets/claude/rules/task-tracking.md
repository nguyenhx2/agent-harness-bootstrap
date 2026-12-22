# Task tracking

## Task files are the source of truth

This covers registered work - {{#IF_PURPOSE_CODE}}an FR through `/implement-fr`, {{/IF_PURPOSE_CODE}}work that must survive a compacted
session, {{#IF_TEAM_PACK}}a mission the orchestrator runs, {{/IF_TEAM_PACK}}and anything the user asked to track. Other work, at any
tier of the `AGENTS.md` table, has no task file: its record is the commit, the gate results and the
report.

- `docs/tasks/master-plan.md` - the board, one row per task.
- `docs/tasks/active/`, `pending/`, `done/` - one file per task: scope, acceptance criteria,
  checkpoint, session log. The five states are defined once, in `docs/templates/TASK.md`.

## One command changes state

`{{PY}} .claude/scripts/task.py` is the only way task state changes: each subcommand writes the
frontmatter, the folder, the board row and the session-log row together. Never hand-edit a
`status:` field or a Status cell. Verbs: `new`, `move TASK-NNN <state> --note "..."`, `attempt`,
`log`, `checkpoint`, `resume`, `check`; `task.py <verb> --help` lists the flags.
Before you stop or hand a task off, write a checkpoint with the next step:
`task.py checkpoint TASK-NNN --next "..."`.

Log one row per completed unit - a dispatch outcome, a gate run, a decision, a status change - not
per tool call. **A gate counts as passed only when a log row records the run**; anything else is a
claim.

## What earns a task

A task is work the user asked for, and tasks are few and large: a feature, an investigation, a
migration. Executing a task never creates more tasks - steps go in its plan - and no agent,
subagents included, opens one on its own: `/new-task` asks the user first. A discovery that blocks
the task in hand: `move` it to `Blocked`, name what would unblock it, escalate.
