# The harness in Antigravity

**English** · [日本語](antigravity.ja.md)

Antigravity does not run the skills. It runs the harness the skills produce. It reads `AGENTS.md`
itself; rules, agents, skills and commands get a file of its own format in `.agents/`, and the guards
run through `.agents/hooks.json` and a generated adapter.

Built to the published pages of Antigravity and tested here with their sample payloads. It has not
been run in Antigravity itself, so try one real action in yours.

## Setup

Scaffold the Claude harness first, then port it from the repo root:

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --target . --tool antigravity
```

Add `--plan` to see every file first; nothing is written then. On each machine:

- **Trust every folder of the project.** Until then Antigravity blocks `.agents/hooks.json` and
  `.agents/agents/`.
- **Python 3 on `PATH`**, and the interpreter of your hook flavour: bash for `.sh` hooks (Git for
  Windows has one), `pwsh` or `powershell` for `.ps1`.

## What lands

<p align="center">
  <img src="../assets/harness-ports.svg" alt="A table of seven parts of a harness and five AI tools. Claude Code: Instructions works, Rules by file works, Guards works, Deny rules works, Agents works, Skills works, Commands works. Codex: Instructions works, Rules by file no, Guards in part, Deny rules no, Agents in part, Skills in part, Commands in part. Antigravity: Instructions works, Rules by file works, Guards in part, Deny rules no, Agents in part, Skills in part, Commands in part. OpenCode: Instructions works, Rules by file no, Guards no, Deny rules no, Agents in part, Skills works, Commands in part. Cursor: Instructions works, Rules by file works, Guards in part, Deny rules no, Agents in part, Skills works, Commands no." width="830">
</p>

| Path | What it does |
|---|---|
| `AGENTS.md` | Already generated. Antigravity reads it itself |
| `.agents/rules/*.md` | One per `.claude/rules/*.md`: its text, with `trigger: glob` and the rule's paths, or `trigger: always_on` |
| `.agents/agents/*.md` | One per `.claude/agents/*.md`: name, description, and the instruction to read that file |
| `.agents/skills/*/SKILL.md` | One per skill and one per command, pointing at the original. Antigravity replaced its workflows with skills |
| `.agents/hooks.json` | Registers the adapter for `run_command`, `read_file`, `write_file` and `edit_file` |
| `.agents/hooks/harness-adapter.py` | Turns the payload into the shape `.claude/hooks/` expect, runs them, and answers with a decision |

What was written is recorded in `.claude/harness.json`. Run the porter again after a change: it
updates its own files, removes the ones whose source is gone, and leaves a file you edited alone
(`CONFLICT`). `--check` exits 1 when something is out of date. An `.agents/hooks.json` of your own is
such a conflict; the porter does not merge the two.

`.agents/skills/` is a shared place: Codex, Cursor, OpenCode, Copilot and Gemini CLI read it too.
`--no-pointers` leaves the folder out, and is remembered.

## What enforces vs. what is advice-only

| Antigravity tool | Guards that run before it |
|---|---|
| `run_command` | `guard-main-commit`, `check-commit-msg`, `protect-secrets`, `guard-destructive`, `protect-harness` |
| `read_file` | `protect-secrets` |
| `write_file`, `edit_file` | `protect-adr`, `protect-secrets`, `protect-harness` |

A guard that wants a person to decide makes Antigravity ask, even where a permission was given before.
Everything else is advice: the rules, the agents' limits, and the hooks that are not ported (the board
guards, `guard-agent-spawn` and its ledger, the strict hooks).

## Honest limits

- **Antigravity goes on when a hook fails.** A hook that exits with an error, or answers with
  something else than JSON, does not stop the call. The adapter therefore answers "deny" itself when a
  guard cannot run, crashes or takes longer than 45 seconds, and the registered command answers "deny"
  when there is no Python. If Antigravity ends the hook for running longer than 60 seconds, the call
  goes through.
- **Without Python 3 nothing works.** Every shell command, file read and file edit is refused until it
  is installed.
- **An agent's model, tool list and turn limit are not carried over.** Tools have other names in
  Antigravity, and its page says that a name it does not know can make an agent hang.
- **A rule longer than 24,000 bytes is cut** by Antigravity. The porter warns about it.

## Verify it works

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --self-test
```

It starts the registered command as it stands in the file, with the documented payload, from the root,
from a subfolder and from another folder. In the tool itself, try to read `.env` or commit to `main`
and confirm each is refused.

## See also

- [Main README](../../README.md)
- [AGENTS.md contract](../../harness-bootstrap/assets/root/AGENTS.md)
