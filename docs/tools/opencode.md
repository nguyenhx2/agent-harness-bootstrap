# The harness in OpenCode

**English** · [日本語](opencode.ja.md)

**Nothing blocks a call in OpenCode.** The harness's guards do not run there: OpenCode has no hook
file, only plugins, and the porter writes none. What carries over is the instruction file, the agents
with part of their limits, the skills and the commands. Use this where advice is enough, and keep work
that needs a guard in Claude Code, Codex, Cursor or Antigravity.

Built to the published pages of OpenCode. It has not been run in OpenCode itself.

## Setup

Scaffold the Claude harness first, then port it from the repo root:

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --target . --tool opencode
```

Requires Python 3 for the porter only. Add `--plan` to see every file first; nothing is written then.

## What lands

<p align="center">
  <img src="../assets/harness-ports.svg" alt="A table of seven parts of a harness and five AI tools. Claude Code: Instructions works, Rules by file works, Guards works, Deny rules works, Agents works, Skills works, Commands works. Codex: Instructions works, Rules by file no, Guards in part, Deny rules no, Agents in part, Skills in part, Commands in part. Antigravity: Instructions works, Rules by file works, Guards in part, Deny rules no, Agents in part, Skills in part, Commands in part. OpenCode: Instructions works, Rules by file no, Guards no, Deny rules no, Agents in part, Skills works, Commands in part. Cursor: Instructions works, Rules by file works, Guards in part, Deny rules no, Agents in part, Skills works, Commands no." width="830">
</p>

| Path | What it does |
|---|---|
| `AGENTS.md` | Already generated. OpenCode reads it itself |
| `.opencode/agents/*.md` | One per `.claude/agents/*.md`: description, `mode: subagent`, its limits as permissions, and the instruction to read that file |
| `.opencode/commands/*.md` | One per `.claude/commands/*.md`, pointing at the original and passing `$ARGUMENTS` on |

OpenCode reads `.claude/skills/` itself, so skills get no file. `opencode.json` is yours and is not
touched.

What was written is recorded in `.claude/harness.json`. Run the porter again after a change: it
updates its own files, removes the ones whose source is gone, and leaves a file you edited alone
(`CONFLICT`). `--check` exits 1 when something is out of date.

## What enforces vs. what is advice-only

| Control | Effect in OpenCode |
|---|---|
| Agent tools | An agent without a tool for editing, for the shell, for other agents, for fetching or for searching the web is denied that action by OpenCode |
| Agent turn limit | `maxTurns` becomes `steps` |
| Every guard | Does not run. Secrets, commits to `main`, destructive commands and Accepted ADRs are not protected |
| Rules | Advice. OpenCode has no rules that attach by path; `AGENTS.md` names the files |

## Honest limits

- **The session itself has no limits from the harness.** Permissions go on the ported agents, not on
  the agent you talk to. You can add rules of your own under `permissions` in `opencode.json`.
- **An agent's model and tool patterns are not carried over.** `Bash(git *)` counts as the shell.
- **Some names are taken.** OpenCode has agents of its own, for example `build` and `plan`. An agent
  of the harness with such a name is skipped, and the porter says so.
- **A shell command inside a Claude Code command does not run by itself.** The model is told to run it.

## See also

- [Main README](../../README.md)
- [AGENTS.md contract](../../harness-bootstrap/assets/root/AGENTS.md)
