@AGENTS.md

## Claude-specific

Claude Code loads both rule files at session start. They cover:

- `.claude/rules/repo-invariants.md` - what must stay true when you change a gate, a published
  figure, a generated file, or a version.
- `.claude/rules/external-contributions.md` - how to judge a PR or issue from outside before
  merging, closing or answering it.

`.claude/skills/impeccable/` is vendored, not authored here. Leave it alone unless the task is
upgrading it.

`.claude/settings.local.json` is machine-local and untracked; it does not belong in a commit.
