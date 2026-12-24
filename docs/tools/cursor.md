# The harness in Cursor

**English** · [日本語](cursor.ja.md)

Cursor does not run the skills. It runs the harness the skills produce: it reads `AGENTS.md` and
`.cursor/rules/*.mdc`, and enforcement runs through `.cursor/hooks.json` and a generated adapter
that translates Cursor's hook payload into the shape `.claude/hooks/` expect, then translates the
exit code back.

## Setup

Scaffold the Claude harness first (the repo needs `.claude/rules/` and `.claude/hooks/`), then port
it from the repo root:

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --target . --tool cursor
```

Requires Python 3 and the interpreter of your hook flavour on `PATH`: `bash` for `.sh` hooks, `pwsh`
or `powershell` for `.ps1`. The porter ships with the skill.

## How a call is checked

```mermaid
flowchart TD
    E["Cursor hook event"]
    A["cursor-adapter.py"]
    H["Matching .claude/hooks"]
    D["deny + hook message"]
    OK["allow"]

    E -->|"payload"| A
    A -->|"Claude payload"| H
    H -->|"exit 2"| D
    H -->|"exit 0"| OK
    A -->|"no interpreter"| D

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    class E,A,OK det
    class H,D gate
```

| Cursor event | Hooks the adapter runs |
|---|---|
| `beforeShellExecution` | `guard-main-commit`, `check-commit-msg`, `protect-secrets`, `guard-destructive`, `protect-harness` |
| `beforeReadFile` | `protect-secrets` |
| `afterFileEdit` | `protect-adr`, `protect-secrets` (observational: Cursor cannot undo the edit) |

Cursor runs a project hook from the project root. The adapter finds the hooks from its own place in the
project, so a session that works in a subfolder is guarded too.

A guard that cannot execute answers **deny**, never allow: it does not know the answer.

## What lands

<p align="center">
  <img src="../assets/harness-ports.svg" alt="A table of seven parts of a harness and five AI tools. Claude Code: Instructions works, Rules by file works, Guards works, Deny rules works, Agents works, Skills works, Commands works. Codex: Instructions works, Rules by file no, Guards in part, Deny rules no, Agents in part, Skills in part, Commands in part. Antigravity: Instructions works, Rules by file works, Guards in part, Deny rules no, Agents in part, Skills in part, Commands in part. OpenCode: Instructions works, Rules by file no, Guards no, Deny rules no, Agents in part, Skills works, Commands in part. Cursor: Instructions works, Rules by file works, Guards in part, Deny rules no, Agents in part, Skills works, Commands no." width="830">
</p>

| Path | What it does |
|---|---|
| `.cursor/rules/*.mdc` | One per `.claude/rules/*.md`. No `paths:` becomes `alwaysApply: true`; `paths: [glob]` becomes `globs: glob` |
| `.cursor/hooks.json` | Registers the adapter on `beforeShellExecution`, `beforeReadFile` and `afterFileEdit` |
| `.cursor/hooks/cursor-adapter.py` | Normalises the payload to `{cwd, tool_name, tool_input}`, runs the hooks, emits `{"permission": "allow"\|"deny", ...}` |
| `AGENTS.md` | Already generated; Cursor reads it natively |

What was written is recorded in `.claude/harness.json`. Run the porter again after a change: it
updates its own files, removes the ones whose source is gone, and leaves a file you edited alone
(`CONFLICT`). `--plan` shows every file first and writes nothing; `--check` exits 1 when something is
out of date.

## What enforces vs. what is advice-only

| Control | Effect in Cursor |
|---|---|
| `protect-secrets` | Blocks a secret read, by shell or by file read |
| `guard-main-commit` | Blocks a direct commit to the default branch |
| `check-commit-msg` | Blocks a non-conventional or AI-attributed commit message |
| `guard-destructive` | Blocks a destructive command |
| `protect-harness` | Blocks a shell command that writes to the guards or their registration |
| `protect-adr` | Flags an edit to an Accepted ADR after the fact (see limits) |
| `.cursor/rules/*.mdc` | Advice only |
| Every other hook | Not ported: the board guards, `guard-agent-spawn` and its ledger, the strict hooks stay Claude Code only |

## Honest limits

- **The ADR guard fires late.** `afterFileEdit` is observational, so an edit to an Accepted ADR is
  flagged after it happens rather than blocked. Cursor now exposes `preToolUse`, with a payload close
  enough to Claude Code's that wiring the guard there would restore pre-hoc blocking. It has not been
  done.
- **Two sets of guards can run.** Cursor's setting "Include Third-Party Plugins, Skills, and Other
  Configs" is on by default, and with it Cursor also runs the hooks in `.claude/settings.json`. Its
  page says that every matching hook from every source runs and that any `deny` wins, regardless of
  source. A call is then checked twice, and a refusal by either set stops it. It costs time, and with the setting on an edit is also checked before it
  happens. The porter keeps its own set, because the setting belongs to each user and is not in the
  repository. `protect-harness` can answer "ask" for an edit of a guard; Cursor's page accepts that
  answer from `preToolUse` and says it is not enforced.
- **A hook that cannot start lets the call through.** Cursor goes on when a hook command fails, for
  example when `python3` is not on `PATH`.
- **The spawn boundary does not travel yet.** Cursor ships `subagentStart` and `subagentStop`, able
  to allow or deny a subagent. What is missing is a payload match: the hook's central check (does
  `.claude/agents/<type>.md` exist) depends on Cursor surfacing the seat's own name, which is
  unverified. Reachable, not yet equivalent.
- **Two controls have no Cursor equivalent.** Per-seat `tools:` allowlists (Cursor offers only
  `readonly`) and `maxTurns`. Neither is recoverable by wiring.

## Verify it works

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --self-test    # expect 34/34
```

Per hook flavour it checks the write contract, the adapter wiring, and six behaviour cases: deny
`cat .env`, deny a commit to `main`, allow `npm test`, deny reading `.env`, allow reading `src`,
and deny an edit event on an Accepted ADR. CI
runs the same test. In the tool itself, try to read `.env` or commit to `main` and confirm each is
denied.

## See also

- [Main README](../../README.md)
- [AGENTS.md contract](../../harness-bootstrap/assets/root/AGENTS.md)
