# Installing as a plugin

**English** · [日本語](PLUGIN.ja.md)

Both skills, `harness-bootstrap` and `spec-builder`, install as plugins in Claude Code, Codex,
Cursor and any other client that reads the [Agent Plugins](https://agent-plugins.org/) standard.
This is the recommended route: updates arrive through the client's own update command, and the
installed version is always identifiable. The zip from GitHub Releases stays supported as the
offline, pinned alternative.

```mermaid
flowchart LR
    SK["harness-bootstrap/<br/>spec-builder/"] --> MK["marketplace.json"]
    SK --> BP["build_plugins.py"]
    E["shared/scaffold_engine.py"] --> BP
    BP --> GEN["Commands and engine copies"]
    GEN --> PC["plugins/codex/"]
    GEN --> PA["plugins/"]
    MK --> CC(["Claude Code"])
    PC --> CX(["Codex"])
    PA --> CU(["Cursor and others"])

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class SK,MK,PC,PA,E,GEN art
    class BP det
    class CC,CX,CU hum
```

The skill folders are the single source. Claude Code reads them directly; `build_plugins.py`
copies them into the two generated trees, and CI fails if a copy drifts (`--check`).

| Client | Reads | Where it lives here |
|---|---|---|
| Claude Code | `.claude-plugin/plugin.json` in the skill folder, `SKILL.md` at its root | the skill folders, listed by `.claude-plugin/marketplace.json` |
| Codex | `.codex-plugin/plugin.json` | `plugins/codex/<skill>/`, listed by `.agents/plugins/marketplace.json` |
| Cursor, VS Code, Copilot, Kiro, ChatGPT | Agent Plugins `plugin.json` at the plugin root | `plugins/<skill>/` |

**Why Codex has its own tree.** Codex validates a root `plugin.json` when one is present and
rejects the `$schema` key that Agent Plugins requires. Dropping `$schema` would ship a manifest the
standard calls non-conformant, so each skill gets two roots. Pointing Codex at a `skills` path
outside its root does not work either: Codex copies only the plugin root into its cache.

## Claude Code

```bash
/plugin marketplace add nguyenhx2/agent-harness-bootstrap
/plugin install harness-bootstrap@agent-harness-bootstrap
/plugin install spec-builder@agent-harness-bootstrap
```

Install either plugin, or both. No further configuration is needed.

Each skill folder is also a complete plugin for the Claude plugin directory:
`.claude-plugin/plugin.json` and `icon.png`, a `README.md` that says what the plugin runs, sends and
fetches, and the AGPL licence named in the manifest. `claude plugin validate ./harness-bootstrap
--profile directory --strict` passes for both. `build_plugins.py` writes the manifest and
`make_icons.py` renders the icon, so neither is edited by hand.

## Any agent, through the `skills` CLI

```bash
npx skills add nguyenhx2/agent-harness-bootstrap --skill harness-bootstrap --skill spec-builder
```

[skills.sh](https://skills.sh)'s CLI copies the two skill folders into the agent's skills
directory (`.claude/skills/` for Claude Code; `-a codex`, `-a cursor` and others pick the agent,
`-g` installs for every project). Name both skills: without `--skill` it also lists this
repository's vendored `impeccable` skill. The skills route does not install the plugin commands
(`/harness-update` and the rest), because they resolve their scripts through
`${CLAUDE_PLUGIN_ROOT}`; use the plugin route when you want them.

## Codex

```bash
codex plugin marketplace add nguyenhx2/agent-harness-bootstrap
```

Then open `/plugins` in Codex CLI and install `harness-bootstrap`, `spec-builder`, or both.

## Cursor and other Agent Plugins clients

Each directory under `plugins/` is an Agent Plugins 1.1.0 package: `plugin.json` at the root, the
skill under `skills/`. Cursor loads a local plugin by folder:

```bash
git clone https://github.com/nguyenhx2/agent-harness-bootstrap
cp -r agent-harness-bootstrap/plugins/harness-bootstrap ~/.cursor/plugins/local/
```

Then reload the window. Any other Agent Plugins client consumes the same directories.

## Invoking the skills

```
/harness-bootstrap:harness-bootstrap
/spec-builder:spec-builder
```

Each skill also triggers on the phrases in its `SKILL.md` description, as it does from the zip.

## Updating

```bash
/plugin update harness-bootstrap@agent-harness-bootstrap
/plugin update spec-builder@agent-harness-bootstrap
```

Whether an update is offered depends on the `version` in each skill's `.claude-plugin/plugin.json`
and in its `.claude-plugin/marketplace.json` entry. `build_plugins.py` writes the first from the
skill version and refuses to run when the second disagrees, and `validate_release.py` fails a
release that forgets either (see [`RELEASING.md`](RELEASING.md)).

## Plugin route or zip route

| | Plugin | Zip |
|---|---|---|
| Install | the client's plugin command | unzip into `.claude/skills/` |
| Updates | on demand, through the client | replace the files by hand |
| Network | needs access to this repository | works offline |
| Version | the marketplace entry | pinned to the archive's `VERSION` file |

Neither route is being deprecated.

`tools/harness-view`, the Rust binary, is not a plugin. Download it for your platform from GitHub
Releases.

## How far this was verified

All three routes were exercised against the real clients when the layout was introduced:

- **Claude Code** (`claude` 2.x): both plugins installed, the client reported the skill loaded.
- **Codex** (`codex-cli` 0.148.0): both plugins installed, and `SKILL.md` confirmed inside
  `~/.codex/plugins/cache/.../skills/<skill>/`, the part an earlier layout had silently lost.
- **Cursor** (`cursor-agent` 2026.08.11): the generated tree loaded with `--plugin-dir`, using a
  uniquely named copy so the globally installed skills could not answer instead.

That round found three defects, all fixed: `policy.installation` must be `AVAILABLE`; the
marketplace source path resolves from the repository root (`./plugins/...`); and
`.codex-plugin/plugin.json` needs an explicit `skills` path and an `interface` block.
