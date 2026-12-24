# harness-graph.json - schema contract (version 1)

**English** · [日本語](HARNESS-GRAPH-SCHEMA.ja.md)

`.claude/state/harness-graph.json` is the machine-readable map of a harnessed repo's control plane:
every agent, rule, review checklist, command, hook, script, skill, instruction file, code module and task, and the
typed edges between them.

```mermaid
flowchart LR
    HV["harness-view scan"] --> J[/"harness-graph.json"/]
    J --> V["Harness View"]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class HV det
    class J art
    class V hum
```

- **Writer**: Harness View only (`scan`, `watch` and the app's "Write the harness graph"
  operation). The Python scanner a harness used to ship was removed in 2.0.0; the scaffolder reports
  a leftover copy and never deletes it. The expected graphs are committed under
  `tools/harness-view/tests/golden/` and `cargo test` compares them byte for byte.
- **Readers**: the Harness View viewer (the graph on its Harness page). No agent, hook or command of a
  generated harness reads the file, so a machine without Harness View loses nothing it needs: agents
  read the sources (`AGENTS.md`, agent frontmatter, `.claude/settings.json`) and `harness-check.py`
  reports links that do not resolve.
- **Contract**: a reader tolerates unknown extra keys; a writer keeps every guarantee below.

The edges that carry the most meaning, as the viewer draws them:

```mermaid
%%{init: {"flowchart": {"rankSpacing": 35, "nodeSpacing": 25}}}%%
flowchart TD
    HU(["Human"]) -->|"invokes"| CM["Command"]
    CM -->|"delegates"| AG["Agent"]
    ST["settings.json"] -->|"triggers"| HK["Hook"]
    HK -->|"enforces"| RU["Rule"]
    RU -->|"gates"| AG
    AG -->|"owns"| MO["Module"]
    AG -->|"reviews"| GT["Merge request"]
    GT -->|"escalates"| HU

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class HU hum
    class CM,AG mod
    class ST,HK,RU,GT gate
    class MO art
```

The full sets are in the [Nodes](#nodes) and [Edges](#edges) tables.

## Guarantees

- **Deterministic**: nodes sorted by `id`, edges sorted by `(from, to, type)`, JSON keys
  sorted, 2-space indent, trailing newline, no timestamps. Two scans of the same tree are
  byte-identical.
- **Closed enums**: node `type` and edge `type` only ever use the values listed here. A new value
  is an addition and keeps `version` at 1, as `skill`, `instruction` and `review` did: a reader
  keeps a node or edge of a type it does not know as "other" and never rejects the file for it.
  `version` moves only when an existing field changes shape or meaning.
- **Self-contained**: ids are stable strings derived from file stems, never array indexes.

## Top level

```json
{ "version": 1, "nodes": [ ... ], "edges": [ ... ] }
```

## Nodes

| Field | Type | Notes |
|---|---|---|
| `id` | string | `<prefix>:<name>` - prefixes: `agent:` `rule:` `review:` `cmd:` `hook:` `script:` `mod:` `task:` `gate:` `skill:` `instr:`; plus the bare ids `settings` and `human` |
| `type` | enum | `agent` `rule` `review` `command` `hook` `settings` `script` `module` `task` `gate` `human` `skill` `instruction` |
| `label` | string | ALWAYS present. Commands are `/<name>`; the synthetic nodes are `Merge request` and `Human`; settings is `settings.json`; scripts are `<name>.py`; modules are the module path; everything else the bare name |
| `file` | string? | repo-relative path, absent for synthetic and module nodes. When a hook has both flavors, `file` points at the `.sh` if present, else the `.ps1` (an active flavor beats a disabled one at equal extension) |
| `disabled` | bool | ALWAYS present; `false` when not applicable. True when the item sits under `.claude/disabled/` or is listed in `.claude/disabled.json` |
| `synthetic` | bool? | true only on `gate:merge-request` and `human` (anchors of the graph, no file) |
| `meta` | object? | per-type extras, see below |

`meta` by type:

- `agent`: `model`? (absent when unset; the runtime reads that as inherit), `effort`?,
  `maxTurns`? (int), `tools`? (string list, split on commas outside parentheses, so
  `Agent(a, b)` stays one entry), `description`? (frontmatter `description:`, trimmed, capped
  at 300 chars). Every other subagent frontmatter field is carried when set -
  `permissionMode`, `memory`, `isolation`, `color`, `background`, `omitClaudeMd`,
  `disallowedTools`, `skills`, `mcpServers`, `hooks`, `initialPrompt`, `cacheTtl`, `name` (only
  when it differs from the file name) - plus `spawns` (the names inside `Agent(...)`),
  `spawnAllowlist` (the lines of `.claude/hooks/spawn-allowlist`) and `tier`. The forms are in
  `tools/harness-view/SCHEMA.md` ("Agent meta"). A UTF-8 BOM before the opening `---` is ignored.
- `rule`: `scoped` (bool - has `paths:` frontmatter), `paths`? (first globs, max 8, values
  unquoted - surrounding single/double quotes from the frontmatter are stripped), `description`?
- `review`: `description`? only, and no `meta` without one. A checklist under `.claude/review/`
  (since 2.0.0) that the reviewing agents open before a diff. It is its own type and not a `rule`
  with a marker because nothing loads it into a session: a consumer that adds up unconditional
  rules, or draws `gates` from them, would count it wrongly
- `command`: `description`? only (same rule as the agent one)
- `hook`: `registered` (bool - registered by settings.json or by an agent's own frontmatter
  `hooks:`), `event`? and `matcher`? (the first registration, settings.json first), `events`?
  (every distinct `"<Event> <matcher>"`, when there is more than one), `scope`? (the agents that
  register it, when settings.json does not - it fires only while that agent runs),
  `blocking`? (true when any registration is on `PreToolUse` or `PermissionRequest`, the
  events that gate a tool call), `library`? (true when the hook is not
  registered but a registered hook sources it, like a shared `_lib.sh`; it is a helper, not a
  hook that was switched off)
- `task`: `title`? `status`? `fr`? `owner`? `deps`? `priority`? `phase`? - the board fields from
  the task frontmatter. A trailing YAML comment is stripped, so the template's
  `status: Done # Active | Blocked | Pending | Done` reads as `Done`. Tasks on an
  orchestrator-kit board also carry `mission`?, `attempts`?, `board` and `drift`? - see "Task
  board" in `tools/harness-view/SCHEMA.md`.
- `module`: `files` (int) AND `owner` (agent name from code-graph.json, `"-"` when unowned)
- `skill`: `description`? (frontmatter `description:`, same rule as the agent one), `own_agents`? (int) and `own_scripts`? (int) when the skill ships its own `agents/` or `scripts/` directory. Those files are internal to the skill and are deliberately NOT emitted as harness nodes: they are not agents of the roster.
- `instruction`: `tools` (the tools that read the file), `source` (where that is documented),
  `verified` (bool - whether it is sourced at all) and `note`?; `tiers`? (the "How much process a
  change gets" table, parsed out of whichever instruction file states it) and `edit`? (what the
  viewer may write) sit beside `meta`. The set is a closed, sourced allow-list: `AGENTS.md`,
  `CLAUDE.md`, `GEMINI.md`, `.cursor/rules/*.mdc`, `.kiro/steering/*.md` and the Antigravity rule
  folders. Every per-folder copy of `AGENTS.md` or `CLAUDE.md` below the root (a module's own
  `CLAUDE.md`) is a node too, as `instr:claude/<repo-relative path>`. Fields and evidence:
  "Instruction files" in `tools/harness-view/SCHEMA.md`.
- `settings`: `otherHooks`? only - the registrations that run no `.claude/hooks/` script (an
  inline command, a prompt or http hook), each as `"<Event> [<matcher>] -> <command>"`

Inventory rules:

- **Scripts**: EVERY `*.py`, `*.sh` and `*.ps1` under `.claude/scripts/` is a node, referenced
  or not. One node per name; when two flavors share a name the `.py` wins, then the `.sh`. The
  label is the file name.
  Nodes are strictly the on-disk inventory: a script referenced by a command but missing on
  disk gets NO node - the `runs` edge is kept dangling on purpose, and the HTML viewer renders
  the missing endpoint as a greyed "(missing)" stub so the broken reference is diagnosable.
- **Skills**: EVERY `.claude/skills/<slug>/SKILL.md` is a node. Only INSTALLED skills get an
  edge; an agent declaring a skill that is not installed is reported by `harness-view assess`
  (`skill-wire-missing`), which reads the agent files directly.
- **Tasks**: EVERY `TASK-*.md` under `docs/tasks/**`, and under the task board
  (`.agent-base/tasks/`, or `env.TASK_BOARD_DIR` in settings.json), is a node; a `TASKS.md`
  row with no file is a node without `file`; `references` edges are added
  only where the task body names a module path.

## Content references

Most edges are read out of the files themselves. Every agent, rule, review checklist, command, hook, skill
(`SKILL.md`) and instruction file is scanned for references to the other harness items, and
each reference becomes an edge. There is no table of hook or rule names inside the scanner:
a hook enforces the rule its own text names, not the rule a list says it should.

A name counts only when it is written as a name on purpose:

| Form | Example | Resolves to |
|---|---|---|
| a harness path | `.claude/rules/layering.md`, `.claude/skills/docs-sync/SKILL.md`, `.claude/review/security-review.md`, `.claude/scripts/check-env.sh` | that rule, review checklist, skill, script, agent, command or hook |
| a bare file name, as the whole word | `. "$(dirname "$0")/_lib.sh"` | a hook or script of that name |
| a slash form | `/review` | a command |
| a code or bold span, exact | `` `endpoint-scaffold` ``, `**docs-sync**` | an agent, skill, hook or rule |
| a bare hyphenated slug | `security-privacy-reviewer` | an agent, skill or hook |
| frontmatter `skills:` | `skills: [pdf, docx]` on an agent | each listed skill |

A single dictionary word in prose never counts. That rule is load-bearing: five agents in
one real harness contain the word "performance" ("performance budgets") while the skill of
that name is wired to no agent, so word matching would invent five wires. A path is a harness
path only when its directory sits right after `.claude/` or opens the word, so
`.cursor/rules/x.md` and a skill's private `scripts/` folder resolve to nothing. A bare name
resolves to one kind, agent before skill before hook (before rule, in a span); commands are
reached only by `/name` or a path, because a skill-backed command often shares its skill's
name, and a review checklist only by its path, because `security-review` is as likely a command. A reference resolves only to a node that exists, and a file never references itself.

The edge type is named by what the two ends are:

| From | To | Edge |
|---|---|---|
| hook | rule | `enforces` |
| hook | hook | `sources` |
| any | script | `runs` |
| hook | agent, skill, command, review | `refers` |
| instruction | agent | `briefs` |
| any but hook | rule, review | `cites` |
| any | skill | `uses` |
| rule, review | agent | `refers` |
| command, agent, skill | agent | `delegates` |
| any | command | `invokes` |

## Edges

| Field | Type | Notes |
|---|---|---|
| `from`, `to` | string | node ids; every edge endpoint exists in `nodes` |
| `type` | enum | see table below |
| `refs` | int? | reference count, only on module-to-module edges |

| Edge type | Meaning | Typical direction |
|---|---|---|
| `gates` | an unconditional rule constrains an agent | rule -> agent |
| `triggers` | settings.json, or an agent's own frontmatter, registers a hook | settings -> hook, agent -> hook |
| `enforces` | a hook names the rule it enforces | hook -> rule |
| `reviews` | a review agent gates the merge request: the scaffolder's reviewer names, `checker`, `editor`, or a name ending `reviewer`, `-checker`, `auditor`, `critic` or `verifier` | agent -> gate:merge-request |
| `escalates` | the gate hands the decision to a person | gate:merge-request -> human |
| `invokes` | a human runs a slash command, or a file points at one | human -> command, any -> command |
| `runs` | a file executes a script; from a command, every `.claude/scripts/<name>.py` it references counts even when the file is missing | any -> script |
| `spawns` | an agent can start another: exactly the agents `Agent(a, b)` names, else every other agent for `orchestrator` or a bare `Agent`/`Task` grant | agent -> agent |
| `owns` | a dev agent owns a code module, or owns a task (its `owner:` frontmatter) | agent -> module, agent -> task |
| `references` | module imports module, or a task names a module | module -> module, task -> module |
| `uses` | a file names a skill it reaches for | agent, command, rule, skill, instruction -> skill |
| `cites` | a file points at a rule, or at a review checklist (from an agent: the agent reads it) | any -> rule, any -> review |
| `briefs` | an instruction file names an agent | instruction -> agent |
| `imports` | an instruction file `@`-imports another | instruction -> instruction |
| `routes` | a routing-tier row names the agent that runs it | instruction -> agent |
| `delegates` | a file hands work to an agent (a command starts it, an agent passes to it) | command, agent, skill -> agent |
| `sources` | a hook loads a shared helper | hook -> hook |
| `refers` | any other named reference | hook -> any, rule -> agent, review -> agent |

## Assessment

`harness-view assess --json` grades this graph and is a different document from
it: findings with rule ids, evidence (`file:line`), a fix, a worklist that orders the rules by value,
and a `since` block that diffs two assessments. Its shape is in "Assessment" in
`tools/harness-view/SCHEMA.md` and every rule in `tools/harness-view/RUBRIC.md`.

## Inputs the scanner merges

- `.claude/{agents,rules,review,commands}/*.md`, `.claude/hooks/*.{sh,ps1}`, `.claude/settings.json`
- the instruction files above, from the repo root and below
- `.claude/disabled/**` and `.claude/disabled.json` (runtime toggle state; absent = nothing disabled)
- `.claude/state/code-graph.json` (module nodes, owners, import edges) - optional
- `docs/tasks/**/TASK-*.md` (every task file becomes a node) - optional
- the task board: `<board>/{pending,active,completed,canceled}/TASK-*.md` and `<board>/TASKS.md` - optional
- `.claude/hooks/spawn-allowlist` (built-in agents a spawn guard admits) - optional

## Freshness

The file is as fresh as the last `harness-view scan`, or current while `harness-view watch` runs.
Nothing in a generated harness regenerates it.
