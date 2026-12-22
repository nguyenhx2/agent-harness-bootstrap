# Roster detail - read only to change a seat's frontmatter, field `merge-manager`, or grow the roster

The allocation table in [`roster.md`](roster.md) is what the scaffolder installs. This file is the
reasoning behind each frontmatter field, the optional merge gate, and how the roster grows.

## Frontmatter, field by field - what each seat sets and why

Each further field ([sub-agents reference](https://code.claude.com/docs/en/sub-agents#supported-frontmatter-fields))
is set only where it earns its place:

| Field | Where it is set | Why there, and not elsewhere |
|---|---|---|
| `disallowedTools: Edit, Write, NotebookEdit` | every read-only seat: the reviewers, `spec-guardian` (also `Bash`), `debugger`, `merge-manager`, `devops`, `history-tracker`, `checker` | Beside `tools:`, so a later `/agent-permissions` grant cannot turn a judge into an author. Writers omit it |
| `Agent` in `tools:` | `orchestrator` only | The single dispatch point; `scaffold.py` refuses a second holder, bare or as `Agent(a, b)`. The allowlist form is unused: ignored in a subagent, and `guard-agent-spawn` already enforces the roster |
| `memory: project` | `researcher`, `writer`, the dev agents | Seats that improve at THIS repo across sessions (sources, house style, a module's pitfalls). Never on a read-only seat - memory grants Write and Edit, and `scaffold.py` refuses it. Never task state |
| `permissionMode: dontAsk` | the code review seats, `spec-guardian`, `history-tracker` | A gate must not stall on a prompt; anything not pre-approved is denied. Other seats inherit the session's mode (`/harness-tune`). `bypassPermissions` is refused on any seat |
| `omitClaudeMd: true` | the review seats, `spec-guardian`, `history-tracker`, `checker` | Seats that take everything from their brief and cited rules skip `CLAUDE.md` and `AGENTS.md` on every dispatch. Older Claude Code ignores the field |
| `initialPrompt` | `orchestrator` | Applies only if a user starts a session as it: the session opens on the board restore instead of a blank prompt. Not recommended - an always-orchestrator session paid the full planning and dispatch cost even for a one-line fix (CHANGELOG, 1.23.0) |
| `experimental.cacheTtl: 1h` | `orchestrator` | It waits on children past the 5-minute cache window; otherwise its prefix is re-written after every child |
| `isolation: worktree` | none in frontmatter | It branches from the default branch, not HEAD. The orchestrator sets it per dispatch when parallel writers would collide |
| `skills:` | none by default | A preload injects the whole skill on every dispatch. `/skill-wire` adds one where a seat always needs it |
| `hooks:` | none by default | Hooks for every seat live in `settings.json`; an agent-scoped hook is for a rule binding one seat |
| `mcpServers`, `background` | unset | MCP access is granted per project through `/agent-permissions`; `background` would hide a seat the caller is waiting on |

Classify a seat not in the allocation table with the decision rule in
[`cost-model.md`](cost-model.md), never by analogy to a similar name, and record the pick in
`docs/context/tool-changelog.md`.

### Tool grants: the two rules that matter

- **Reviewers never get `Edit` or `Write`.** It is what makes their findings trustworthy.
- **Never omit `tools:`.** Omitting inherits every MCP server on the machine, schema and all, on
  every request. Use `disallowedTools` for servers a seat should not touch.

## `merge-manager` - the optional delegated merge gate (flags `team_pack` and `merge_gate`)

Field it when parallel dev agents produce a steady stream of PRs and manual merging is the
bottleneck; skip it on a solo or low-volume project. What makes it safe:

- **Read-only on product code, plus Bash.** It runs git and CI queries and it merges. Never authors.
- **A merge passes only if ALL hold:** CI green (polled to a terminal state, not presumed) · no
  conflict with the *live* mainline tip · the required reviews verified in the task file's session
  log, not claimed in the PR body · the secret scan clean on the diff · the diff touches no rule
  file, agent file, hook, settings file, or Accepted ADR - a governance-file diff escalates to the
  owner, never self-merged.
- **Dispatched only by the orchestrator, one PR at a time, serialized.** Never two merges in flight
  against the same mainline.
- **Never touches a branch with a live worktree**, and never merges a change it authored (it authors
  nothing).

## Growth path

- **One reviewer to two**: add `split_review` and re-run. Back to one: take it out and run with
  `--prune split_review`.
- **Lean to pack**: add `team_pack` and re-run. The review gate stays as it is.
- **Pack to lean**: `--prune team_pack` after a `--dry-run`. `/harness-update` has the steps. A
  harness from before 2.0 keeps its seats until somebody asks for this.
- A roster change is applied whole or not at all: when it would leave a file naming a seat that is not
  there, nothing is written and the run lists what to resolve first.
- **Split a dev agent** when its scope spans two domains changing for different reasons. Splitting =
  new agent file + routing-table row + AGENTS.md roster row + moved module ownership, in one MR.
- **Add the planning pair** at the first contested technical decision - "we argued about a library
  in chat" should have been a `/brainstorm` → ADR.
- **Never grow reviewers' tools.**
- Batch roster changes: every `tools:` change invalidates that seat's prompt cache.
