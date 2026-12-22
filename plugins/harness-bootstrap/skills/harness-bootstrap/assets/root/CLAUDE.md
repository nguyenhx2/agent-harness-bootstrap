# CLAUDE.md - {{PROJECT_NAME}}

@AGENTS.md

`AGENTS.md` above is the contract. This file adds only the Claude Code surface and never restates it.

## Dispatch

{{#IF_TEAM_PACK}}A write-capable seat runs only when the user names it: put `TIER: direct` or `TIER: standard` in
the prompt, or a registered TASK-NNN (`guard-agent-spawn` refuses a write dispatch with neither).
{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}`guard-agent-spawn` refuses a seat that can write unless the prompt carries `TIER: direct`,
`TIER: standard` or a registered TASK-NNN. {{/IF_TEAM_PACK}}{{#IF_TEAM_PACK}}When the `orchestrator` answers `Verdict: no orchestration needed`, do the work here. {{/IF_TEAM_PACK}}Nesting depth
and fan-out are capped in `.claude/settings.json` `env`.

## Hooks

The hooks in `.claude/hooks/` (listed in its `README.md`) enforce what `AGENTS.md` states. A hook
that blocks you is a rule you were about to break: fix the action, never route around it, disable
it, or reach for a shell equivalent.
