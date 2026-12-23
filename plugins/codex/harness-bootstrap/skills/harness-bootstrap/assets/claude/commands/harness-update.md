---
description: Re-run the harness bootstrap on this repo to pick up new assets, add or retire agents, or re-derive scopes after the codebase changed - reconciling, never clobbering.
allowed-tools: {{^IF_PLUGIN}}Read, Grep, Glob, Write, Edit, Bash({{PY}}:*), Bash(git diff:*), Bash(git status), AskUserQuestion{{/IF_PLUGIN}}{{#IF_PLUGIN}}Read, Grep, Glob, Write, Edit, Bash(python:*), Bash(python3:*), Bash(git diff:*), Bash(git status), AskUserQuestion{{/IF_PLUGIN}}
---

{{^IF_PLUGIN}}Update an already-bootstrapped harness in place. Safe to run any number of times: the scaffolder
replaces only files nobody edited since it wrote them, so everything you or your team changed
survives as a `CONFLICT` for you to merge deliberately.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}Update an already-bootstrapped harness in place, in the repo you are currently in. Safe to run any
number of times: the scaffolder replaces only files nobody edited since it wrote them, so everything
you or your team changed survives as a `CONFLICT` for you to merge deliberately.

**Preflight.** Two things must exist:

- `.claude/` in this repo. If it is absent, this is a first bootstrap, not an update - run the
  `harness-bootstrap` skill instead and stop here.
- the recorded `vars.json` from the original bootstrap (commonly `.claude/state/vars.json` or the
  repo root). If it is gone, say so: the scaffolder needs it, and re-deriving the answers is an
  intake, not an update.

The scaffolder ships with this plugin. Invoke it by its plugin path so it works regardless of the
current directory:

`python ${CLAUDE_PLUGIN_ROOT}/scripts/scaffold.py --target . --vars <vars.json>`
{{/IF_PLUGIN}}
Procedure:

1. **Re-read reality first.** If the codebase changed since bootstrap (new modules, renamed paths,
   new integrations), re-run the codebase analysis for the changed areas and update the module→agent
   mapping. A dev agent scoped to a path that no longer exists is a seat pointing at nothing.
   With no `.claude/harness.json` yet (a harness from before 2.0), do step 2 once with `vars.json`
   exactly as it is, before you change a value in it: that run records the files. Changed first, every
   file holding the old value comes back as a `CONFLICT`.
2. **Re-run the scaffolder** with the existing `vars.json` (update variables first if intake answers
{{^IF_PLUGIN}}   changed):
   `{{PY}} <skill>/scripts/scaffold.py --target . --vars vars.json`
   Read the report: `ADDED` are new assets from a newer skill version, `UPDATED` had not been edited
   and got the new text, `KEPT` are unchanged, `YOURS` are edits with nothing new to merge, and
   `CONFLICT` is the reconciliation queue - resolve each by hand (keep / adapt / take-new), never
   in bulk with `--force`. What was written is recorded in `.claude/harness.json`: commit it.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}   changed). Read the report: `ADDED` are new assets from a newer skill version, `UPDATED` had not
   been edited and got the new text, `KEPT` are unchanged, `YOURS` are edits with nothing new to
   merge, and `CONFLICT` is the reconciliation queue - resolve each by hand (keep / adapt / take-new),
   never in bulk with `--force`. What was written is recorded in `.claude/harness.json`: commit it.
{{/IF_PLUGIN}}   **`settings.json` is the one edited file it writes to, and only additively:** when it differs, the scaffolder registers every hook this version ships that the file does not yet
   register (reported as `MERGED`), makes a shipped hook that an older version registered with a
   relative path start from the project root, keeps every entry you wrote, re-registers nothing listed in
   `.claude/disabled.json`, and adds nothing on a second run. The rest of the file's differences
   stay in the CONFLICT queue for you.
3. **Roster changes.**
{{^IF_PLUGIN}}   - Adding an agent: {{#IF_PURPOSE_CODE}}instantiate `dev-agent.md` (or copy the closest seat){{/IF_PURPOSE_CODE}}{{^IF_PURPOSE_CODE}}copy the closest seat{{/IF_PURPOSE_CODE}}, give it explicit
{{/IF_PLUGIN}}{{#IF_PLUGIN}}   - Adding an agent: instantiate `dev-agent.md` (or copy the closest seat), give it explicit
{{/IF_PLUGIN}}     `model`, `effort`, `tools`, `maxTurns`, and a real path scope, then add it to the
     routing table in `AGENTS.md` in the same change - a seat outside the routing table is
     unreachable, a routing row without a seat is a dispatch to nowhere.
   - Retiring an agent: remove the routing row first, confirm no Active task names it as owner
{{^IF_PLUGIN}}     (`/board-audit`), then delete the seat file.
{{/IF_PLUGIN}}{{#IF_PLUGIN}}     (`/harness-bootstrap:board-audit`), then delete the seat file. To park a seat reversibly
     instead of deleting it, use `/harness-bootstrap:harness-toggle` - it quarantines the file
     under `.claude/disabled/agents/` and records why.
{{/IF_PLUGIN}}   - **Team pack or lean.** Since 2.0 {{^IF_PLUGIN}}{{#IF_PURPOSE_CODE}}a code harness installs only the reviewer by default{{/IF_PURPOSE_CODE}}{{^IF_PURPOSE_CODE}}the orchestrator is opt-in{{/IF_PURPOSE_CODE}}{{/IF_PLUGIN}}{{#IF_PLUGIN}}a code harness installs only the reviewer by default{{/IF_PLUGIN}}; the seats an
     older harness got are the opt-in `team_pack` flag. When step 2 prints `Roster kept:`, no seat
     was changed. Ask once which roster to record; keeping it is the default, and no answer means keep:
     - **Keep**: add the flags that message names to `vars.json`. Nothing else changes.
     - **Move to lean**: check that no Active task names a pack seat as owner, take `merge_gate`
       out of `vars.json`, then run step 2's command with `--prune team_pack`, first with
       `--dry-run`, and show the list. The move happens whole or not at all: `NOTHING CHANGED` is
       followed by what to resolve first (a seat file somebody edited, a row in `vars.json`), each with
       its command. Work through that list with the user and run it again. Seats the team wrote are
       never touched.
{{^IF_PLUGIN}}{{#IF_PURPOSE_CODE}}{{/IF_PLUGIN}}     - **Two review seats, no pack**: the same move with `split_review` added to `vars.json` first.
{{^IF_PLUGIN}}{{/IF_PURPOSE_CODE}}{{/IF_PLUGIN}}     - **Change it later**: add `team_pack`{{^IF_PLUGIN}}{{#IF_PURPOSE_CODE}}{{/IF_PLUGIN}} or `split_review`{{^IF_PLUGIN}}{{/IF_PURPOSE_CODE}}{{/IF_PLUGIN}} and run step 2; to go back, take the flag out
       and run it with `--prune <flag>`.
4. **Respect the toggle state.** If `.claude/disabled.json` exists, run
   `{{PY}} .claude/scripts/harness-toggle.py reapply` after resolving conflicts - a `--force`
   overwrite or a hand edit can resurrect a deliberately disabled control; `reapply` re-quarantines
   it and re-strips its `settings.json` registration.
5. **Re-port to the RECORDED targets** - do not ask again, and do not re-scan the tree. Intake wrote
   the answer in two places that must agree: the `target_cursor` / `target_codex` flags in
   `vars.json`, and the "Target AI tools" line in `docs/context/tool-changelog.md`. Read them and run
   the matching command - nothing at all when neither flag is set:
{{^IF_PLUGIN}}   `{{PY}} <skill>/scripts/port.py --target . --tool cursor|codex|all`
{{/IF_PLUGIN}}{{#IF_PLUGIN}}   `python ${CLAUDE_PLUGIN_ROOT}/scripts/port.py --target . --tool cursor|codex|all`
{{/IF_PLUGIN}}   Re-detecting instead would be a guess: Cursor reads `.claude/agents/`, `.claude/skills/` and
   `CLAUDE.md` natively and all three tools read `AGENTS.md`, so the tree does not name its own tool.
{{^IF_PLUGIN}}   Adding or dropping a target is an edit to those two places plus this step, never a re-bootstrap.
{{/IF_PLUGIN}}   Every file the porter emits carries `generated by port.py`; a `.cursor/` or `.codex/` file
   WITHOUT that marker was written by a human, so the porter reports `CONFLICT` and leaves it. Resolve
   those by hand exactly like step 2's queue - `--force` there discards work nobody asked you to discard.
6. **Verify**: the scaffolder's spawn-boundary lint passed (exit 0), the `AGENTS.md` routing table covers every
   seat, and the hooks still fire (run one known-bad payload by hand). Record what changed in
   `docs/context/tool-changelog.md`. If the scaffolder listed a file as `RETIRED`, tell the user:
   it deleted nothing, and the file goes once nothing still mentions it.
7. **Final step:** `{{PY}} .claude/scripts/harness-check.py` must exit 0; every finding names file:line and the fix.

What this never does: rewrite `tech-stack.md`, `coding-standards.md`, scopes, or any authored
content from a template. Those were derived from your code and your answers; the update touches
them only through the CONFLICT queue with you deciding.
