---
description: Run lint and the test layers this change needs, and report each failure with {{#IF_TEAM_PACK}}its owning agent{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}the area that owns it{{/IF_TEAM_PACK}}.
allowed-tools: Bash({{TEST_CMD}}:*), Bash({{LINT_CMD}}:*), Bash({{PY}}:*), Read, Grep, Glob
---

1. `{{PY}} .claude/scripts/verify-plan.py` says which layers this diff needs. If it says a green
   run is already logged at HEAD, cite that run and stop.
2. Run `{{LINT_CMD}}`, then the tests the plan selects: `tests-affected` prints its `run:` line
   (or the test files to pass to `{{TEST_CMD}}`). The whole `{{TEST_CMD}}` ({{UNIT_FRAMEWORK}} for
   the unit suite) only when the plan requires `full-suite`, or when the user asks. Run the
   {{E2E_FRAMEWORK}} end-to-end suite only for the critical flows the plan names, or when the user
   asks.
3. Every external provider is mocked. A test that makes a real network call is a defect, not a
   passing test: report it as a failure even when it is green.
4. Report each failure with the {{#IF_TEAM_PACK}}agent that owns the code per the routing table{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}area that owns the code per the routing table{{/IF_TEAM_PACK}}, and with the
   acceptance criterion it breaks.{{^IF_TEAM_PACK}} When the cause is not in the file that failed, use the `root-cause`
   skill (`.claude/skills/root-cause/SKILL.md`) before changing anything.{{/IF_TEAM_PACK}}
5. Log the run (`task.py log`); when the full suite is green, `task.py checkpoint TASK-NNN --green`
   records the commit, so the same commit is never run twice.

Never edit a test to make it pass. A failing test is either a real defect in the code or a wrong
expectation, and deciding which one is the point of the exercise.
