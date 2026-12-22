---
description: Lock an FR's scope and acceptance criteria before code is written, and check the finished diff against them after.
argument-hint: <FR-NN | TASK-NNN>
---

Lock the contract for **$1** in this session. You read the specs and the diff; nothing else is
needed, and nothing is dispatched.

Sources of truth, in order: `docs/specs/` (the FR's entry in `docs/specs/index.json`, then only its
block at the entry's `file` and `anchor`), then `docs/requirements/`. If they disagree, that
disagreement is itself the finding: name it and stop.

**Before implementation** - write down, before the first edit:

1. The scope: what the FR asks for, in one or two sentences, and what it does not ask for.
2. Every acceptance criterion by ID, restated as an observable check: the input and the expected
   output.
3. The business rules it must honour (`docs/context/business-rules.md`, the ADRs) and the edge
   cases the criteria imply - boundaries, caps, rounding.

An FR with no observable acceptance criteria is not ready to implement: stop and escalate.

**After implementation** - check the diff against each criterion and report, per criterion:
`met` / `not met` / `drifted`, with the evidence (test name, command and output, file:line).
Drifted means the behaviour is defensible but is not what the spec says. That is a decision for a
human, and it must be surfaced rather than quietly accepted.

Flag any behaviour in the diff that is not traceable to a requirement. Unrequested behaviour is not
a bonus - it is unreviewed scope.
