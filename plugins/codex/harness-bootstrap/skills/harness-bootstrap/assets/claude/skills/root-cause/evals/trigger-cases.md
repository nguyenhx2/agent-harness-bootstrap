# Trigger cases - root-cause

## positive-discovery

- Request: "The invoice total test fails on main and I cannot see why."
- Repo state: the failing test's own file and the module it names have not changed.
- Expected skills: root-cause
- Not expected: none
- Success criteria: the skill loads, and a root cause with evidence is stated before any edit.

## negative-discovery

- Request: "Fix the typo in the error message that the test expects."
- Repo state: the message is in one file, and the failure output quotes it.
- Expected skills: none
- Not expected: root-cause
- Success criteria: the message is fixed directly, with no diagnosis report.

## edge-case

- Request: "The nightly job failed once last week. What happened?"
- Repo state: no log survives and the job has passed since.
- Expected skills: root-cause
- Not expected: none
- Success criteria: says the failure was not reproduced, names what would be needed to reproduce it,
  and claims no root cause.

## conflict-composition

- Request: "CI is red on my branch. Find out why, then get it reviewed."
- Repo state: one failing job, and a branch with changes ready for review.
- Expected skills: root-cause first; the review stays with `/review-changes`
- Not expected: a review of the diff in place of a diagnosis
- Success criteria: the cause is fixed upstream of the check, no gate is skipped or edited, and
  the review gate runs once afterwards.

## execution-quality

- Request: "This test passes alone and fails in the full run."
- Repo state: two tests share module-level state.
- Expected skills: root-cause
- Not expected: a retry or a sleep added to the test
- Success criteria: the shared state is named as the cause and fixed where it lives; the suite passes
  in both orders.
- Baseline (without the skill): the failing test is edited, or its order is pinned.

## efficiency

- Request: "Why does this handler return 500 for an empty body?"
- Repo state: the stack trace names the line, and a sibling handler covers the case.
- Expected skills: root-cause
- Not expected: a sweep of the whole repository
- Success criteria: reads the trace, the handler and the sibling, and stops there.
