<!-- Unconditional: commit messages are not files, so no `paths:` glob can trigger this rule.
Keep it short. -->

# Conventional commits

Format: `<type>(<scope>): <subject>`, then an optional body, then optional footers.

- **type**: feat, fix, docs, style, refactor, perf, test, build, ci, chore, revert.
- **scope**: one of {{COMMIT_SCOPES}}. A new scope is added to this list in the same change that
  first uses it.
- **subject**: imperative, English, lowercase first letter, no trailing period, **72 characters
  maximum**. The length limit is hook-enforced and is the rule generated commits break most.
- **breaking change**: `!` after the scope, plus a `BREAKING CHANGE:` footer explaining the break.
- **footers**: reference the requirement and task IDs, e.g. `Refs: FR-12, TASK-034`.

No AI-attribution trailer, emoji or em dash (`AGENTS.md`). Enforced by the `check-commit-msg`
hook, then code review, then optional CI lint.
