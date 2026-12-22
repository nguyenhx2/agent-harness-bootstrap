---
description: {{^IF_PLUGIN}}Turn individual rules, commands, hooks, or agent seats off or back on at runtime - reversibly, with the change recorded and the harness graph refreshed.{{/IF_PLUGIN}}{{#IF_PLUGIN}}Turn one rule, command, hook, or agent seat off or back on in the current repo - reversibly, with the reason recorded and the harness graph refreshed.{{/IF_PLUGIN}}
allowed-tools: {{^IF_PLUGIN}}Read, Grep, Glob, AskUserQuestion, Bash({{PY}} .claude/scripts/harness-toggle.py:*){{/IF_PLUGIN}}{{#IF_PLUGIN}}Read, Grep, Glob, AskUserQuestion, Bash(python .claude/scripts/harness-toggle.py:*), Bash(python3 .claude/scripts/harness-toggle.py:*), Bash(py -3 .claude/scripts/harness-toggle.py:*){{/IF_PLUGIN}}
---

Enable or disable a single rule, command, hook, or agent seat without deleting anything. The script is the
only mutator - never move files or edit `settings.json` by hand for this.
{{#IF_PLUGIN}}
**Preflight.** This command operates on the repo you are currently in. If
`.claude/scripts/harness-toggle.py` is not there, stop and say so: either this repo has not been
bootstrapped (run the `harness-bootstrap` skill first), or it was bootstrapped by a version older
than the one that shipped the script (run `/harness-bootstrap:harness-update`). Do not fall back
to moving files yourself.
{{/IF_PLUGIN}}
Procedure:

1. Run `{{PY}} .claude/scripts/harness-toggle.py list` and show the active/disabled inventory.
2. Ask what to change (AskUserQuestion built from the list). For a disable, ask for a one-line
   reason - it lands in `.claude/disabled.json` and is what a teammate reads six weeks later.
3. Show the exact invocation and what it will do (which files move, which `settings.json`
   registrations are removed) BEFORE running it. One item per confirmation.
4. Run it. The script updates `.claude/disabled.json` (committed - the team shares it, and
   scaffold re-runs respect it), moves the files under `.claude/disabled/`, and regenerates
   `harness-graph.json` so disabled items render greyed out in harness-view.
   Each run holds `.claude/state/toggle.lock` and journals what it changes in
   `.claude/state/toggle-journal.json` first; a run that was killed half way is rolled back
   by the next one ("rolled back an interrupted change"), and the toggle is simply repeated.
   It never writes through a symbolic link (a linked `settings.json` is refused, not replaced),
   moves a linked item file as the link, and never moves onto an existing file. If recovery
   finds both ends of a move occupied it keeps the journal and names the two files: compare
   them, remove the one you do not want, and run again.
{{^IF_PLUGIN}}5. Record the change in `docs/context/tool-changelog.md` (what, why, who asked).
{{/IF_PLUGIN}}{{#IF_PLUGIN}}5. Record the change in `docs/context/tool-changelog.md` (what, why, who asked), if that file
   exists in this repo.
{{/IF_PLUGIN}}
Safety tiers the script enforces (do not try to route around them):

- **HARD** (`protect-secrets`, `guard-agent-spawn`, `security-privacy`, `agent-guardrails`,
  `review-changes`): the script exits 2 unless `--confirm "disable <name>"` carries that exact
  phrase. Relay the phrase ONLY if the user typed it themselves in this conversation - never
  compose it for them, never paraphrase it into the flag.
- **SOFT** (`guard-main-commit`, `check-commit-msg`, `protect-adr`, `ai-governance`): pass
  `--yes` only after the user explicitly confirmed.
{{^IF_PLUGIN}}- **Agents** park like anything else, but every seat is at least SOFT - the `AGENTS.md`
  routing table still lists it, so a parked seat leaves a dispatch pointing at nothing. Fix the
  routing row in the same change. {{#IF_TEAM_PACK}}`orchestrator` and the review seats{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}The review seats{{/IF_TEAM_PACK}}
  ({{#IF_PURPOSE_CODE}}{{#IF_TEAM_PACK}}`code-reviewer`, `security-reviewer`, `reviewer`, `spec-guardian`{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}{{#IF_SOLO_REVIEW}}`reviewer`{{/IF_SOLO_REVIEW}}{{^IF_SOLO_REVIEW}}`code-reviewer`, `security-reviewer`{{/IF_SOLO_REVIEW}}{{/IF_TEAM_PACK}}{{/IF_PURPOSE_CODE}}{{#IF_CHECKER}}{{#IF_PURPOSE_CODE}}, {{/IF_PURPOSE_CODE}}`checker`{{/IF_CHECKER}}) are HARD: {{#IF_TEAM_PACK}}only the orchestrator spawns, and the review
  seats ARE the review gate.{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}the review
  seats ARE the review gate.{{/IF_TEAM_PACK}} Parking a seat is reversible; ADDING or RETIRING one
  is still `/harness-update`.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}- **Agents** park like anything else, but every seat is at least SOFT: the `AGENTS.md` routing
  table still lists it, so fix the routing row in the same change. `orchestrator` and the reviewer
  seats (`code-reviewer`, `security-reviewer`, `reviewer`, `spec-guardian`) are HARD. Parking is
  reversible; ADDING or RETIRING a seat is still `/harness-bootstrap:harness-update`, and tool
  grants are `/harness-bootstrap:agent-permissions`.
{{/IF_PLUGIN}}
If a scaffold re-run or hand edit resurrected something that should be off, run
`{{PY}} .claude/scripts/harness-toggle.py reapply` instead of disabling it again.
{{#IF_PLUGIN}}
The same toggles are available without a model in the loop from `harness-view` (the optional
native viewer): select a node, use the button in the detail panel.
{{/IF_PLUGIN}}