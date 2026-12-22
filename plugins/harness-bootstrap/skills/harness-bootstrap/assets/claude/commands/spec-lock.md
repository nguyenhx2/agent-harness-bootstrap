---
description: Lock an FR's scope and acceptance criteria before code is written, and record the lock in the task file.
argument-hint: <FR-NN | TASK-NNN>
---

Lock the contract for **$1** in this session, before the first edit. You read the specs; nothing is
dispatched.

Sources of truth, in order: `docs/specs/` (the FR's entry in `docs/specs/index.json`, then only its
block at the entry's `file` and `anchor`), then `docs/requirements/`. If they disagree, that
disagreement is itself the finding: name it and stop.

Write down:

1. The scope: what the FR asks for, in one or two sentences, and what it does not ask for.
2. Every acceptance criterion by ID, restated as an observable check: the input and the expected
   output.
3. The business rules it must honour (`docs/context/business-rules.md`, the ADRs) and the edge
   cases the criteria imply - boundaries, caps, rounding.

An FR with no observable acceptance criteria is not ready to implement: stop and escalate.

**Record the lock in the task file**, so it survives a compacted session and the reviewer reads the
same contract: the scope and what is out of it under `## Goal`, the criteria under
`## Acceptance criteria`, the rules and edge cases under `## Decisions and blockers`. With no task
file yet, register it first (`/new-task`). Work too small for one keeps the lock in your answer.

The lock changes only when the user changes it. Checking the finished diff against it is the spec
check of `/review-changes`.
