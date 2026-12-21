---
description: Compare the task board with its GitHub Project, explain every conflict, and sync only when asked.
argument-hint: [sync]
allowed-tools: Bash(python .claude/scripts/gh-sync.py:*), Bash(python3 .claude/scripts/gh-sync.py:*), Read
---

Bring the task board and its GitHub Project together. The repo owns task content and the state
rules; GitHub owns assignees and discussion. Everything goes through `.claude/scripts/gh-sync.py`,
which changes a task only through `task.py`.

1. Run `python .claude/scripts/gh-sync.py plan`. It reads both sides and changes nothing. Show the
   output as it is: one line per action, then the summary line.
2. Explain each line that needs a person, from the line itself:
   - `CONFLICT` - the field changed on both sides since the last sync. The line names which side
     won and what GitHub was reset to.
   - `REJECT` - GitHub asked for a move `task.py` refuses (for example Done with unchecked
     acceptance criteria). The quoted reason is what to fix in the repo.
   - `finding` - the line ends with the command that resolves it (`push --recreate`,
     `push --readd`, `unlink`, `pull --rebuild-map`). Name it; do not run it unasked.
3. Run `python .claude/scripts/gh-sync.py sync` only when the user asked for it, or `$1` is `sync`.
   Report its summary line and its exit code: `0` in sync, `1` something above needs a person,
   `2` configuration (the message names the fix), `3` GitHub unreachable or not authenticated -
   nothing is lost, the actions wait in the outbox for the next run.

Never resolve a conflict by editing a task file or the board by hand: change status with
`task.py move`, titles with `task.py retitle`, criteria by ticking them in the task file, then sync
again.
