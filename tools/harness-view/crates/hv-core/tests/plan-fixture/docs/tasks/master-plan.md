---
title: "Master plan - example"
---

# Master plan

The board. Every task in the project has exactly one row here, and that row's Status must always
equal the `status:` in the task file's frontmatter. See [the task template](../templates/TASK.md)
and the [harness docs](https://github.com/nguyenhx2/agent-harness-bootstrap).

## Phases

| Phase | Goal | Status |
|-------|------|--------|
| 1 | Sign-in works end to end, behind the review gate | Active |
| 2 | Billing | Planned |

## Task index

| Task | Title | Owner | Deps | Priority | Phase | Status |
|------|-------|-------|------|----------|-------|--------|
| TASK-01 | Wire the login flow | app-dev | - | P0 | 1 | Active |
| TASK-02 | Session store with a 30-minute idle timeout | app-dev | TASK-01 | P1 | 1 | Done |
| TASK-03 | Billing provider adapter | app-dev | TASK-02 | P2 | 2 | Blocked |

## Checks before a merge

- [x] every row has a task file
- [ ] `python .claude/scripts/task.py check` is green
- [ ] the review gate signed off

> Never edit the Status column by hand: `task.py move TASK-NNN <state>` changes it together with
> the task file.

<!-- A comment a reader never sees, and raw <b>HTML</b> that stays text. -->
