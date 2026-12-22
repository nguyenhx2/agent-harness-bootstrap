---
description: Tune the harness from evidence - the run archive, blocks, denials, retry hits and the assessment - with a short ranked set of changes, asked once, each re-checked after it is applied.
argument-hint: [focus - e.g. "cost", "too many blocks", "deploy"]
allowed-tools: {{^IF_PLUGIN}}Read, Grep, Glob, Edit, AskUserQuestion, Bash(git diff:*), Bash(git status), Bash(git log:*), Bash({{PY}} .claude/scripts/:*), Bash(harness-view assess:*){{/IF_PLUGIN}}{{#IF_PLUGIN}}Read, Grep, Glob, Edit, AskUserQuestion, Bash(git diff:*), Bash(git status), Bash(git log:*), Bash(python .claude/scripts/:*), Bash(python3 .claude/scripts/:*), Bash(harness-view assess:*){{/IF_PLUGIN}}
---

{{^IF_PLUGIN}}Tune this harness from what actually happened in it, not from a fresh interview. Intake already
{{/IF_PLUGIN}}{{#IF_PLUGIN}}Tune the harness in the repo you are currently in from what actually happened in it, not from a
fresh interview. Intake already
{{/IF_PLUGIN}}decided the shape; this command adjusts it where the record shows friction or risk. If `$1` names a
focus, weight the evidence toward it - never skip step 1.
{{#IF_PLUGIN}}
**Preflight.** If there is no `.claude/` directory, this repo has not been bootstrapped - say so,
point at the `harness-bootstrap` skill, and stop. This plugin copy has no project values baked in:
read the deploy command, the reset command and the review seats out of `.claude/settings.json` and
`ls .claude/agents/` before proposing anything, and quote them back.
{{/IF_PLUGIN}}
## 1. Gather the evidence (read-only, one pass)

Collect each source if it exists; a missing source is a line in the report, not a reason to stop.

| Source | Read | What it can show |
|---|---|---|
| Run archive | `.claude/state/history/` (`index.md` and the per-run files) | seats never dispatched; runs that ended partial at `maxTurns`; one seat dominating the count |
| Blocks and denials | `BLOCKED:` and "denied" lines in the run archive and in task session logs | a guard that fires on legitimate work (false blocks), or a deny entry routed around by hand |
| Retry and attempt caps | `.claude/state/retry-budget`; `{{PY}} .claude/scripts/task.py check`; `attempts:` and `Blocked` notes in `docs/tasks/active/` | loops the caps caught; tasks blocked by the cap rather than by a real blocker |
| Verification | the `log:` lines `verify-plan.py` wrote into task logs (`docs/tasks/**`) | gates that always run and never find anything; gates skipped on changes that later broke |
| Structure | `harness-view assess . --json` when the binary is on PATH; otherwise `{{PY}} .claude/scripts/harness-check.py` and `{{PY}} .claude/scripts/board-check.py` | high and medium findings: orphan seats, unregistered hooks, unscoped rules |
| Recorded intent | `docs/context/tool-changelog.md`, `.claude/disabled.json` | what was tuned or switched off before, and why - never undo a recorded decision silently |

## 2. Propose at most four changes, ranked

Turn the evidence into candidate changes, each one a concrete edit with the evidence that motivates
it ("the review gate ran on 14 docs-only diffs and raised nothing"). Rank by impact: a safety gap
first, then repeated friction, then cost. Keep the top four; drop anything without evidence - a
change nobody's record asks for is a guess.

Each candidate maps to one of these dials, and only these:

{{^IF_PLUGIN}}1. **Deployment rights** - `{{DEPLOY_CMD}}` between `permissions.deny` (human-only), `permissions.ask`
{{/IF_PLUGIN}}{{#IF_PLUGIN}}1. **Deployment rights** - the deploy command you read, between `permissions.deny` (human-only), `permissions.ask`
{{/IF_PLUGIN}}   (agent with approval), or a named non-production variant in `allow`.
2. **Destructive commands** - deny entries for the database reset, force push, `rm -rf` and other
   stack-specific commands. A deny entry is never removed without naming the control that replaces it.
3. **Spawn allowlist** - `.claude/hooks/spawn-allowlist`. Adding a write-capable type runs work
   outside every roster budget; say so.
4. **Caps** - `maxTurns` per seat, the attempt cap in `.claude/rules/task-tracking.md`. Lowering is
   free; raising states the cost.
5. **Model and effort** - a seat's `effort:`, or its tier in `.claude/rules/model-tiers.md` first and
   the seat's `model:` second (the scaffolder refuses a seat that disagrees with its tier).
{{^IF_PLUGIN}}6. **Review gates** - when {{#IF_PURPOSE_CODE}}{{#IF_SOLO_REVIEW}}`reviewer`{{/IF_SOLO_REVIEW}}{{^IF_SOLO_REVIEW}}`security-reviewer`{{/IF_SOLO_REVIEW}}{{/IF_PURPOSE_CODE}}{{#IF_CHECKER}}{{#IF_PURPOSE_CODE}} or {{/IF_PURPOSE_CODE}}`checker`{{/IF_CHECKER}} is dispatched, through the triggers
{{/IF_PLUGIN}}{{#IF_PLUGIN}}6. **Review gates** - when the review seats you found (`security-reviewer`, `reviewer`, `checker`) are
   dispatched, through the triggers
{{/IF_PLUGIN}}   `.claude/scripts/verify-plan.py` reads (`.claude/verify-map.json`). Removing a review gate
   entirely is refused - that is a different repo, not a tuning.
7. **Agent-history detail** - `.claude/state/history-level`. Raising it to `full` puts whole prompts,
   PII included, on disk; say so.
{{^IF_PLUGIN}}8. **GitHub Projects sync** - off unless the `gh_sync` flag is set. Proposed only when the user
   asks for it; turning it on or off is the flag change in the apply table.
9. **Pipeline and gates** - off unless the `ci` flag is set. Proposed only when the user asks for
   it; turning it on or off, or adding a stack, is the flag change in the apply table.
{{/IF_PLUGIN}}
{{^IF_PLUGIN}}Switching a whole rule, command, hook or seat off or on is `/harness-toggle`; adding or retiring a
seat, or a flag change, is `/harness-update`. Name the right command instead of doing it here.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}Switching a whole rule, command, hook or seat off or on is `/harness-bootstrap:harness-toggle`;
adding or retiring a seat, or a flag change, is `/harness-bootstrap:harness-update`. Name the right
command instead of doing it here.
{{/IF_PLUGIN}}
## 3. Ask once

One `AskUserQuestion` call: a multi-select question listing the ranked changes (two to four
options), each label the change and each description its evidence and its cost. If the user picks
nothing, stop and report the evidence. If there were no candidates, say so with the numbers that
show it - "nothing to tune" is a result.

## 4. Apply, then prove each change

For each chosen change: show the exact diff, apply it, and run the check that exercises it - not
the whole eval.

| Change | Check |
|---|---|
| a deny/ask/allow entry | parse `.claude/settings.json` as JSON, then pipe one payload the entry should stop through the hook that guards it and read the exit code |
| spawn allowlist, caps, model or effort | `{{PY}} .claude/scripts/harness-check.py` (it reports a malformed seat); for a tier change, re-read the tier row and the seat line together |
| review-gate triggers | `{{PY}} .claude/scripts/verify-plan.py --files <a path from the evidence>` and confirm it now routes as intended |
| history level | the file's two lines read back as written |
{{^IF_PLUGIN}}| sync on (dial 8): ask the owner, project, repository, status winner and CI follow-ups of the intake sync question; add `gh_sync` (and `gh_sync_ci`) to `vars.json`; re-run the scaffolder as `/harness-update` does, which installs the sync script; run its `setup`, then `plan`; ask before the first `push` | the sync script's `--self-test` and `check` exit 0 (a task not pushed yet is `info`, not a finding) |
| sync off (dial 8): ask "strip the markers from the issues first with `gh-sync.py unlink --all`?" (default: no); remove the flags from `vars.json`; `scaffold.py --prune gh_sync,gh_sync_ci`, which also deletes the sync config, map and outbox and names any it kept because it was edited by hand (the map stays in git history); tell the user to delete the CI token secret themselves | `scaffold.py --prune` reports no `CONFLICT` and no `KEPT`, and no file outside this command names sync |
| gates on (dial 9): ask the pipeline-and-gates question of the intake and its follow-ups; add `ci` and the chosen `ci_*` flags and their variables to `vars.json`; re-run the scaffolder as `/harness-update` does. An existing pipeline file is a `CONFLICT`: merge the jobs by hand | the scaffolder exits 0: it ends by running `gates.py check` and `gates.py prove`, and a gate that cannot be made to fail is DEAD and stops it. Report each SKIP by name |
| gates off (dial 9): remove the `ci` and `ci_*` flags from `vars.json`; run `scaffold.py --prune` with the removed flags, comma separated | `scaffold.py --prune` reports no `CONFLICT`; a gate file edited by hand is kept and named, for the user to delete |
{{/IF_PLUGIN}}
A check that fails reverts that one change and is reported; the others stand.

## 5. Close the loop

`{{PY}} .claude/scripts/harness-check.py` must exit 0; every finding names file:line and the fix. A finding introduced by this tune
is fixed or its change reverted before you report.

## 6. Record

One entry per applied change in `docs/context/tool-changelog.md`: what changed, the evidence, the
check that passed, who asked. Report outcome first: applied, declined, reverted, and what the next
review of this record should look at.

Never edit a hook's logic here - tuning changes data (lists, caps, frontmatter values), and hook
code is a reviewed change like any other.
