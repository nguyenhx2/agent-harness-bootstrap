# Hooks

What blocks or warns, at a glance. One flavor ships per project (`.sh` on macOS and Linux, `.ps1`
on Windows), registered in `.claude/settings.json`; the two behave the same.{{#IF_MIXED_OS}} This team
works on more than one OS, so both ship and every registration runs `launcher.bash`: the `.ps1`
twin under Git Bash on Windows, the `.sh` file everywhere else.{{/IF_MIXED_OS}} Each command starts
from the project root (`${CLAUDE_PROJECT_DIR}`), because a hook runs wherever the session has moved to;
write your own the same way. A block's message says
what to do instead. Full behaviour, the contract, failure modes, latency, the env-file policy and
the gotchas: [`REFERENCE.md`](REFERENCE.md).

| Hook | Ships | Blocks (B) or warns (W) on |
|---|---|---|
| `protect-secrets` | always | B: reading `.env*` (not `.env.example`), keys, secret dirs, a shell read of them, `{{DB_RESET_PATTERN}}` |
| `protect-harness` | always | asks before an edit to `.claude/settings*.json`, `.claude/hooks/` or the hooks `port.py` wrote for another tool; B: a shell write or a Codex patch there |
| `guard-agent-spawn` | always | B: a seat outside the roster and allowlist, a model override, a write seat with no task or tier, repeated verification |
| `guard-main-commit` | always | B: `git commit` or `push` on `{{DEFAULT_BRANCH}}` |
| `check-commit-msg` | always | B: a subject outside Conventional Commits, an AI-attribution trailer |
| `guard-destructive` | always | B: `rm -rf` on a root, a force push to a protected branch, `reset --hard`, `git clean -x`, a remote DROP |
| `protect-adr` | always | B: an edit to an Accepted ADR |
| `guard-task-scope` | always | B: a new task file without `requested_by:` or two criteria |
| `guard-board` | always | B: a hand edit of a board row - use `task.py move` |
| `guard-agent-scope`, `specs-reminder` | always | W: a write outside the active task's modules; a spec change without its revision row |
| `agent-history` | always | archives each finished subagent run |
| `graph-stale` | parked | W: a cross-module import the module map does not list |
| `guard-large-file`, `guard-egress`, `guard-deps`, `guard-config`, `secret-guard`, `stop-evidence` | `hooks_strict` | B: a large or binary file into history; an upload to an unlisted host; a lockfile edit or unpinned install; a settings change that weakens a guard; a prompt holding a key; a "done" with no evidence (once) |
| `guard-migration` | `db` | B: an edit to a migration already on `{{DEFAULT_BRANCH}}` |
| `retry-budget`, `compact-checkpoint`, `session-context`, `agent-trace` | `long` | W then B: the fourth identical failing call; the rest only record or inject state |
| `research-sources`, `docs-links`, `rtk-rewrite`, `protect-repos` | a purpose, `rtk` or `audit` | W: an unsourced note, a broken link; `rtk` rewrite; B: a write into a product repo (audit) |

## Activity log

Off by default. While `.claude/state/hook-log.on` exists, every hook appends one line per decision
to `.claude/state/hook-log.jsonl`: its name, the event, the decision and a reason code, never the
command, a path or the payload. harness-view's Activity setting creates and deletes that file;
`touch .claude/state/hook-log.on` does the same by hand. Detail: [`REFERENCE.md`](REFERENCE.md),
"Activity log".

## Disabling a hook

Never delete a hook file or hand-edit its `settings.json` registration to silence it. The sanctioned
path is `/harness-toggle` (`{{PY}} .claude/scripts/harness-toggle.py disable hook/<name>`): it moves
both flavor files to `.claude/disabled/hooks/`, removes the registration objects and saves them
verbatim in `.claude/disabled.json` so `enable` restores them exactly, and scaffold re-runs respect
the list instead of resurrecting the hook. `protect-secrets` and `guard-agent-spawn` are
HARD-protected - the script refuses without a literal user-typed confirmation phrase. If a `--force`
scaffold or a hand edit brings a disabled hook back, `harness-toggle.py reapply` is the repair verb.

