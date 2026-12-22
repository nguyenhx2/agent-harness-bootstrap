---
description: Grant or revoke one tool on one roster seat, keeping reviewers read-only and {{^IF_PLUGIN}}{{#IF_TEAM_PACK}}spawning with the orchestrator.{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}spawning out of every seat.{{/IF_TEAM_PACK}}{{/IF_PLUGIN}}{{#IF_PLUGIN}}spawning with the orchestrator, if there is one.{{/IF_PLUGIN}}
allowed-tools: Read, Grep, Glob, Edit, AskUserQuestion, Bash(git diff:*)
---

{{^IF_PLUGIN}}Change one seat's `tools:` grant. Usage: `/agent-permissions <agent> grant|revoke <Tool>`.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}Change one seat's `tools:` grant in the repo you are currently in.
Usage: `/harness-bootstrap:agent-permissions <agent> grant|revoke <Tool>`.

**Preflight.** If `.claude/agents/` does not exist, stop: this repo has no roster to permission.
Point at the `harness-bootstrap` skill. If it exists but the named seat does not, list the seats
that do rather than guessing which one was meant.
{{/IF_PLUGIN}}
Procedure:

1. Read `.claude/agents/<agent>.md` and show the current frontmatter.
2. Check the change against the invariants below. If it violates one, refuse with the reason and
   the sanctioned alternative - do not ask for confirmation to break an invariant.
3. Show the exact frontmatter diff, get a yes, apply, and record it in
   `docs/context/tool-changelog.md` (seat, tool, direction, why, date).

Invariants (refusals, not warnings):

{{^IF_PLUGIN}}- **Reviewers never gain `Edit` or `Write`.** The review seats - {{#IF_PURPOSE_CODE}}{{#IF_TEAM_PACK}}`code-reviewer`, `security-reviewer`, `reviewer`, `spec-guardian`{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}{{#IF_SOLO_REVIEW}}`reviewer`{{/IF_SOLO_REVIEW}}{{^IF_SOLO_REVIEW}}`code-reviewer`, `security-reviewer`{{/IF_SOLO_REVIEW}}{{/IF_TEAM_PACK}}{{/IF_PURPOSE_CODE}}{{#IF_CHECKER}}{{#IF_PURPOSE_CODE}}, {{/IF_PURPOSE_CODE}}`checker`{{/IF_CHECKER}} -
  are gates; a gate that edits is a dev agent that lost its independence. If review
{{/IF_PLUGIN}}{{#IF_PLUGIN}}- **Reviewers never gain `Edit` or `Write`.** `code-reviewer`, `security-reviewer`, `reviewer`, and
  `spec-guardian` are gates; a gate that edits is a dev agent that lost its independence. If review
{{/IF_PLUGIN}}  findings should be auto-applied, that is a dev agent's task, dispatched with the findings.
{{^IF_PLUGIN}}{{#IF_TEAM_PACK}}- **Only the orchestrator holds `Agent`.** A second spawner is a second uncontrolled dispatch point;
  the scaffolder itself fails the build on it.
{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}- **No seat holds `Agent`.** The main session is the only dispatch point here; a seat that can spawn
  is a second, uncontrolled one.
{{/IF_TEAM_PACK}}{{/IF_PLUGIN}}{{#IF_PLUGIN}}- **Only the orchestrator holds `Agent`, and no seat does where it is not installed.** A second
  spawner is a second uncontrolled dispatch point; the scaffolder itself fails the build on it.
{{/IF_PLUGIN}}- **`model:` and `effort:` are not permissions.** Changing them is a roster/cost decision - point
{{^IF_PLUGIN}}  the user at the roster file and `.claude/rules/model-tiers.md`, and require the change to be recorded.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}  the user at the roster file and the skill's `reference/cost-model.md`, and require the change to
  be recorded.
{{/IF_PLUGIN}}- **No wildcard grants.** A seat lists exact tools; "give it everything" recreates the default-agent
  problem the roster exists to prevent.

Revocations apply immediately with no invariant check - narrowing is always safe.
