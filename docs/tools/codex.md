# The harness in Codex

**English** · [日本語](codex.ja.md)

Codex does not run the skills. It runs the harness the skills produce. Its hook payload is
**identical** to Claude Code's, so the porter registers the existing hooks directly in
`.codex/hooks.json`, with no adapter. Agents, skills and commands become short files that point at
the ones in `.claude/`.

Codex reads `AGENTS.md` natively, root and nested, so no rule conversion runs. Be exact about what
that buys: the scaffolded `AGENTS.md` **points at** `.claude/rules/`, it does not contain them.
Codex has no path-scoped rules (its only scoping is directory placement), so on Codex the rule
bodies are files the model may choose to open, not context that attaches itself on a path match.

## Setup

Scaffold the Claude harness first (the repo needs `.claude/rules/` and `.claude/hooks/`), then port
it from the repo root:

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --target . --tool codex
```

Requires Python 3, and git on `PATH` when the hooks run. `--tool all` sets up Cursor and Codex at
once. Add `--plan` to see every file first; nothing is written then. Complete the two prerequisites
below, or no guard runs.

```mermaid
flowchart TD
    P["port.py --tool codex"]
    J[/".codex/hooks.json"/]
    T{"Trusted?"}
    R{"Reviewed?"}
    I["Inert on disk"]
    ON["Guards run"]

    P --> J --> T
    T -->|"no"| I
    T -->|"yes"| R
    R -->|"no"| I
    R -->|"yes"| ON

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class P,ON det
    class T,R hum
    class I gate
    class J art
```

- **Trust.** A project-local `.codex/` layer loads only when the project is marked trusted
  (`[projects.<path>] trust_level = "trusted"`).
- **Review.** Non-managed hooks need an explicit, hash-pinned review through `/hooks` in the CLI.

Until both are done the guards are present and inert. Check this before concluding the port failed.

## What lands

<p align="center">
  <img src="../assets/harness-ports.svg" alt="A table of seven parts of a harness and five AI tools. Claude Code: Instructions works, Rules by file works, Guards works, Deny rules works, Agents works, Skills works, Commands works. Codex: Instructions works, Rules by file no, Guards in part, Deny rules no, Agents in part, Skills in part, Commands in part. Antigravity: Instructions works, Rules by file works, Guards in part, Deny rules no, Agents in part, Skills in part, Commands in part. OpenCode: Instructions works, Rules by file no, Guards no, Deny rules no, Agents in part, Skills works, Commands in part. Cursor: Instructions works, Rules by file works, Guards in part, Deny rules no, Agents in part, Skills works, Commands no." width="830">
</p>

| Path | What it does |
|---|---|
| `AGENTS.md` | Already generated. Codex reads it natively; the porter does not touch it |
| `.codex/hooks.json` | Registers the existing `.claude/hooks/*` under PreToolUse: `Bash` runs `guard-main-commit`, `check-commit-msg`, `protect-secrets`, `guard-destructive` and `protect-harness`; `apply_patch` runs `protect-adr`, `protect-secrets` and `protect-harness`. A guard your harness does not have is not registered |
| `.codex/agents/*.toml` | One per `.claude/agents/*.md`: name, description, and the instruction to read that file |
| `.agents/skills/*/SKILL.md` | One per skill and one per command, pointing at the original. Codex calls its own custom prompts deprecated and points to skills |

What was written is recorded in `.claude/harness.json`. Run the porter again after a change: it
updates its own files, removes the ones whose source is gone, and leaves a file you edited alone
(`CONFLICT`). `--check` exits 1 when something is out of date.

`.agents/skills/` is a shared place: Antigravity, Cursor, OpenCode, Copilot and Gemini CLI read it
too, so a tool that also reads `.claude/skills/` may list a skill twice. `--no-pointers` leaves the
folder out, and is remembered.

The hooks are the same `.sh` (or `.ps1`) files; nothing is rewritten. Codex registers a bare command
string, so the porter resolves the interpreter (`bash`, `pwsh` or `powershell`) on the machine it
runs on. For `.sh` hooks it adds `commandWindows`, which starts them through git: git runs its own
bash, while a bare `bash` on Windows is often WSL's, or missing. Codex runs a hook in the session's current directory and names no project folder, so each command
first asks git for the way up to the repository root (`git rev-parse --show-cdup`). The harness must
sit at the root of its git repository for that; outside git, start Codex in the project root.

## What enforces vs. what is advice-only

| Control | Codex matcher | Effect |
|---|---|---|
| `guard-main-commit` | `Bash` | Blocks a direct commit to the default branch |
| `check-commit-msg` | `Bash` | Blocks a non-conventional or AI-attributed commit message |
| `protect-secrets` | `Bash` + `apply_patch` | Blocks a secret read, and a patch whose text names a `.env` file |
| `guard-destructive` | `Bash` | Blocks a destructive command |
| `protect-harness` | `Bash` + `apply_patch` | Blocks a shell command or a patch that writes to the guards or their registration, `.codex/hooks.json` included |
| `protect-adr` | `apply_patch` | Blocks a patch that touches an Accepted ADR |
| `AGENTS.md` | read natively | Advice; Codex self-complies with the rules it cannot enforce |
| Agent limits | not carried over | An agent's model, tool list and turn limit. The agent reads its own file and is told to keep to them |
| Every other hook | not ported | The board guards, `guard-agent-spawn` and its ledger, the strict hooks stay Claude Code only |

The Bash guards see the same payload as in Claude Code.

## Honest limits

- **A patch is read as text.** Codex routes file edits through `apply_patch` with the paths inside the
  command. `protect-secrets` finds a `.env` name there: it also refuses a patch that only mentions
  one, and it does not see a key file such as `server.pem`.
- **The ADR and harness guards read the patch's file headers** (`*** Add File:`, `*** Update File:`,
  `*** Delete File:`, `*** Move to:`), every one of them. The hooks page does not describe that
  format; it was taken from Codex's published parser. If Codex changes it, these two guards stop
  seeing the paths. A change to a guard is refused, not asked about: Codex does not support "ask".
- **The spawn boundary does not travel yet.** Codex ships `SubagentStart` and `SubagentStop` with an
  `agent_type` matcher, but its agent types come from an `[agents.<name>]` TOML table rather than
  markdown seats. The hook's roster check has nothing to match against unless the porter emits that
  table too. Reachable, not yet equivalent.

## Verify it works

The payload is shared with Claude Code, so test a hook directly:

```bash
echo '{"cwd":".","tool_name":"Bash","tool_input":{"command":"git commit -m x"}}' \
  | bash .claude/hooks/guard-main-commit.sh ; echo "exit=$?"    # on main, expect exit=2
```

On Windows use the `.ps1` hook and check `$LASTEXITCODE`. In the tool itself, try to read `.env` or
commit to `main` and confirm each is blocked.

## See also

- [Main README](../../README.md)
- [AGENTS.md contract](../../harness-bootstrap/assets/root/AGENTS.md)
