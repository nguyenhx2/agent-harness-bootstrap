# Changelog

All notable changes to the `harness-bootstrap` skill are documented here.

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning: [SemVer](https://semver.org/).
This skill is released together with `spec-builder` under one repo version - see
[`docs/RELEASING.md`](../docs/RELEASING.md).

## [2.2.0] - 2026-12-24

### Added

- **`references/models-and-tools.json` says in one sentence what each tool of Claude Code does** (#119), in
  English and Japanese, and puts the tools in clearer groups. Harness View shows them.

### Fixed

- **An id with a letter, such as `TASK-048b`, is a task of its own** (#118) in `task.py`, `board-check.py`,
  `gh-sync.py` and `verify-plan.py`. It was skipped or taken for `TASK-048`.
- **`guard-agent-spawn` wants the very task that a dispatch names** (#118). `TASK-048b` passed when only
  `TASK-048` was active, and `TASK-12` when only `TASK-123` was.
- **`reference/control-surfaces.md` lists `/spec-lock` and the `checker` agent** among what is enforced
  (#121).

### Changed

- The diagrams of the reference files share one set of colours (#121).

## [2.1.0] - 2026-12-23

### Added

- **`assets/tools.json`:** what each of eight AI tools reads of a harness, what is lost, and the
  vendor's page, a quote and the day it was read (#111). Harness View reads it. It is not scaffolded
  into a repository.
- **`port.py` for Antigravity and OpenCode** (#111): `--tool antigravity` writes rules, agents, skills
  and guards into `.agents/`; `--tool opencode` writes agents and commands into `.opencode/`. OpenCode
  gets no guard: nothing blocks a call there. `--tool all` is still Cursor and Codex.
- **Codex gets agents, skills and commands** (#111), each a short file that points at the one in
  `.claude/`. Model, tool list and turn limit are not carried over.
- **`--plan`** shows every file and writes nothing, `--check` exits 1 when a ported file is out of date,
  and `--tool recorded` ports again to the tools of an earlier run.
- **Intake and `/harness-update` know Antigravity and OpenCode** (#111): `target_antigravity` and
  `target_opencode`. The update ports the recorded tools again and names the files it left alone.

### Changed

- **Ported files are recorded** in `.claude/harness.json` (#111). A new run updates and removes its own
  files and leaves one you edited alone (`CONFLICT`).
- **Cursor and Codex also run `guard-destructive` and `protect-harness`** before a shell command.

### Security

- **`protect-harness` covers the hook files `port.py` writes** for Codex, Cursor and Antigravity: an edit
  asks, a write from the shell is blocked.
- **In Codex a patch that touches an accepted decision record or a guard is refused.** The guards read
  every path in the headers of the patch.

### Fixed

- **In Cursor an agent could not read an accepted decision record.** The guard for it no longer runs on
  reads.

## [2.0.2] - 2026-12-23

A hook works from every directory of the project (#110).

### Fixed

- **Every registration starts from the project root.** Claude Code runs a hook in the session's current
  directory, and all 14 commands of both `registration.*.json` files, like every one `settings.json`
  rendered, named the script by a relative path. In a subfolder it was not found (bash: exit 127): a hook
  with `onFailure: "block"` refused correct work, any other did nothing. The forms are now
  `bash "${CLAUDE_PROJECT_DIR:-.}/.claude/hooks/x.sh"`, `powershell ... -File
  "${CLAUDE_PROJECT_DIR}/.claude/hooks/x.ps1"` and, for `mixed_os`, `launcher.bash` from the root; the
  launcher runs the hook beside itself. Derived as `HOOK_START` and `HOOK_END`; a `vars.json` that holds
  `HOOK_RUNNER` still works.
- **An update repairs an installed harness.** `scaffold.py` replaces exactly the three relative commands
  older versions wrote, for shipped hooks only, in an edited `settings.json` and in the registrations
  `.claude/disabled.json` keeps for parked hooks. Nothing else in either file changes.
- **Hooks that keep state find the project from a subfolder.** `agent-history` started a second
  `.claude/state/` there, and `agent-trace`, `compact-checkpoint`, `session-context`, `retry-budget`,
  `guard-agent-scope` and `graph-stale` did nothing. They climb from the payload's `cwd` as the guards do.
  With the session outside the project, they and `guard-agent-spawn`, `guard-config` and `guard-egress`
  use the tree the script is in.
- **`port.py`: Codex and Cursor from a subfolder.** Codex runs a hook in the session's `cwd`, so its
  commands climb to the git root first. The Cursor adapter looked for the hooks under the payload's
  `cwd`, found none and answered allow; it now starts from its own place in the project. Re-port to get
  it: a file an older version wrote is reported as `CONFLICT`, and `--force` takes the new one.

### Added

- **`harness-check` warns with `hook-cwd`** about a hook command in `settings.json`,
  `settings.local.json` or a seat's `hooks:` that depends on the current directory, with the path to
  write. The scaffolder now prints each warning, not only their number.
- **`eval/registered_commands.py`,** part of every eval run: each command exactly as `settings.json`
  holds it, through the shells Claude Code uses, from a subfolder of a path with a space and non-ASCII
  letters. Reported apart from the published case count.

## [2.0.1] - 2026-12-23

No change to the skill. The version moves with the Harness View release.

## [2.0.0] - 2026-12-22

One reviewer by default, the other seats opt-in, and `harness-view` as the only graph scanner.

### Added

- **`team_pack`** (intake, default No): `orchestrator`, `spec-guardian`, `debugger`, `devops`,
  `ba-analyst`, `qa-test`, `data-modeler`, `merge-manager` and the dev agents. `split_review` gives
  the two review seats without the pack.
- **A `root-cause` skill and a `ci.md` rule,** which hold what `debugger` and `devops` did.
- **`assets/operations.json`,** the closed list of operations the desktop app may run.
- **`.claude/harness.json`,** the version, the flags and a hash of each file as written, for both
  skills. A re-run or a flag change updates every file that still matches (`UPDATED`), leaves an
  edited one alone (`YOURS`), and reports `CONFLICT` only when an edited file has new text to merge.
  An unedited 1.25.0 file is recognised without a record. A skill older than the one that wrote the
  record refuses to run.
- **`RESTORED` in the report:** a recorded file that was deleted comes back, and the run says so.
- **`harness-check` reports `script-behind`:** a `verify-plan.py` or `harness-toggle.py` older than
  the commands that rely on it.
- **An opt-in hook log.** Every hook appends its decision to `.claude/state/hook-log.jsonl` while
  `.claude/state/hook-log.on` exists, and writes nothing otherwise.

### Changed

- **`--recover` keeps what you changed after the crash,** with the earlier version beside it as
  `<name>.orig`. It refuses a journal that names a path outside the repository or in `.git`.
- **A code harness installs one seat, `reviewer`.** `spec-guardian`'s duty moved to `/spec-lock`
  and the reviewer's brief. See "Where a folded seat's work went" in `reference/roster.md`. The fold
  eval compared the two rosters: 36 of 39 passes against 35 of 39.
- **`split_review` alone decides between one reviewer and two.** `solo_review` is a no-op with a
  one-line notice.
- **A roster change is whole or nothing.** `--prune team_pack` tries it on a copy, runs
  `harness-check`, and on a finding changes nothing, exits 1 and lists what to resolve.
- **`/spec-lock` only locks,** and records the lock in the task file; `/implement-fr` registers the
  task first.
- **`merge_gate` requires `team_pack`.**
- **A `modules` entry needs no owner;** without a dev seat the main session is the owner.
- **No agent, hook or command reads or rebuilds the harness graph.** Agents read the source files
  and `harness-check.py`.
- **`/spec-lock` and the `checker` seat are HARD protected:** switching one off takes the typed
  phrase. Switching off `rule/ci` takes `--yes`.

### Fixed

- **`harness-view assess` scored a new harness 97** because three commands name `spec-check.py`
  for repositories that have a spec workflow. A fresh scaffold now scores 100.
- **A re-run brought back seats the team had deleted or parked.** `--only <asset>` adds one on purpose.

### Removed

- **`scripts/harness-graph.py`.** An upgrade reports a leftover copy as RETIRED, names what still
  mentions it, and deletes nothing.

### Upgrading from 1.x

- **An existing harness keeps every seat.** To move to one reviewer, run `/harness-update` with `--prune team_pack`
  (`team_pack,merge_gate` when the merge gate is on), dry run first. Add `split_review` to keep two reviewers.
- **Run once with `vars.json` unchanged,** and change values after that run. Changed first, every file
  that holds an old value is a `CONFLICT`.
- **Commit `.claude/harness.json`** with the update.
- **A harness older than 1.25.0 has no record to compare with,** so unedited files may be reported as
  conflicts. Updating to 1.25.0 first avoids most of them.
- **The release zips have one name each,** without the version: `harness-bootstrap.zip`,
  `spec-builder.zip` and `agent-harness-bootstrap.zip` for both.
- **A new scaffold has one seat.** Set `team_pack` or `split_review` in `vars.json` for more.
- **`merge_gate` alone is refused.** Add `team_pack` or drop it.
- **A leftover `harness-graph.py` is RETIRED.** Move its callers to `harness-view scan`, then delete
  it. Nothing refreshes the graph on a harness edit any more.
- **Toggling off `/spec-lock` or `checker`** needs `--confirm "disable <name>"`.

## [1.25.0] - 2026-12-22

Review knowledge moves to the reviewer, tests follow the diff, and pipeline gates are available to a
project that turns them on.

### Added

- **Opt-in pipeline gates** (`ci`, `ci_ts`, `ci_py`, `ci_go`, `ci_rust`, `ci_github`, `ci_gitlab`,
  `ci_deploy`): intake question 12b, default No. `gates.py` runs them, `gates.py prove` shows each
  one failing on a planted defect, and the scaffold stops on a DEAD gate. `--prune` removes them.
  See `reference/gate-presets.md`.
- **`/gates`** brings the shipped commands to 25.

### Changed

- **Review checklists moved to `.claude/review/`** (`code-quality-review.md`, `security-review.md`,
  `performance-review.md`). `code-reviewer`, `security-reviewer` and `reviewer` read them before the
  diff; the source-scoped rules keep their names and hold only what the author applies.
- **`verify-plan.py` selects affected tests.** `affected_cmd`, then `test_map` in
  `.claude/verify-map.json`, then the code map. A path nothing maps, a Guarded change, more than
  three changed modules and `--pr` require the full suite, and the plan says which reason applied.
- **`code-graph.py` writes a map only for a repo with two or more modules and an edge**, or a declared
  boundary policy; `docs-graph.py` only where `docs/` holds requirement IDs. Rust and Python import
  resolution covers workspace crates, `crate::`/`super::` paths, multi-line imports and `sys.path`.
- **`ip-compliance.md` loads for dependency manifests only**; the author's provenance rule moved to
  `code-quality.md`.

### Fixed

- **`code-graph.py --check` treated a map it could not read as an empty or missing one.** It names the
  map and fails now.

## [1.24.0] - 2026-12-22

The harness fails closed, installs on the interpreter and shell the machine has, and loads about a
quarter less at session start. The guardrail eval grows from 314 to 569 cases per hook flavour
(326 must-block, 243 must-allow).

### Added

- **`scaffold.py --recover`** restores every file after a run that was killed part-way; the
  scaffolder now plans, validates, stages and applies through a journal. `--prune <flag>` removes what
  an opt-in flag installed.
- **Opt-in GitHub Projects sync** (`gh_sync`, `gh_sync_ci`): `gh-sync.py`, `/board-sync` and a CI
  workflow that returns GitHub-side changes as one pull request. A harness without the flag carries
  none of it.
- **`{{PY}}`, the detected Python command**, written into every generated file; `mixed_os` ships both
  hook flavours behind `.claude/hooks/launcher.bash`. Hooks are proven on bash 3.2 and Windows
  PowerShell 5.1.
- **`references/pricing.json`**, the one source of model prices, with Opus 5.6 and Sonnet 5.6 ids.
- **`/board-sync`** brings the shipped commands to 24.

### Changed

- **Session start loads ~6,371 tokens, down from ~8,421 (-24%)**: one home per rule, the hooks
  README split from `hooks/REFERENCE.md`, trimmed descriptions. Measured by `scripts/measure_context.py`.
- **`graph-stale` ships parked**; `/code-graph` enables it. `graph-html.py` is removed.
- **`guard-agent-spawn` allows `fork`**, and `guard-config` refuses env keys that re-price pinned seats.
- **Command files are generated** from the templates under `assets/claude/commands/`, and the
  scaffold engine is shared with `spec-builder`.

### Fixed

- **Blocking guards failed open** on an empty stdin, a truncated payload, trailing text or a top-level
  JSON array (PowerShell 7); all are refused now.
- **`py -3` bypassed `protect-harness` and `guard-deps`**, so a settings write through the Windows
  launcher was allowed.
- **A killed scaffold left a half-built harness**, and a destination like `../escaped.md` was written
  outside the target.
- **`guard-agent-spawn` accepted `../commands/<cmd>`, wildcards and `FORK`** as a seat name.
- **A `harness-toggle.py` run killed part-way** left a mix of moved and unmoved files; moves are now
  locked, journaled and never replace an existing file.

## [1.23.0] - 2026-10-29

The routing default changes, on evidence from an external audit and benchmark of v1.22.1 (155
headless `claude -p` sessions, eight repositories, deterministic graders). On the high-risk task
(an auth change plus a schema change) the shipped routing passed 18 of 24 runs; with the writing
seats folded into the main session, or with no subagents at all, every run passed (26 of 26 each),
at roughly 0.2 to 0.6 times the cost. Every failure traced to the two orchestrator defects fixed
below. Unmeasured, and so left opt-in rather than removed: missions across several domains, where
the orchestrator might still pay.

### Changed

- **The main session does the work at every tier.** `AGENTS.md`'s tier table now sets how much
  checking a change gets, not who writes it. Inline, Direct and Standard are the main session with
  the module's `CLAUDE.md` and path-scoped rules. Guarded - schema, auth, money, personal data, a
  public contract, a migration, a deploy - is the main session plus a required gate: tests and the
  independent read-only review (`/review-changes`).
- **Subagents only where they earn their context:** the independent reviewer (required on Guarded,
  or on request), a large read that returns only a summary, and independent parallel batches. The
  main session waits for every dispatch and checks it before its final answer.
- **Writing seats** (`<domain>-dev`, `qa-test`, `ba-analyst`, `data-modeler`, `writer`) still
  ship as the ownership map; they are dispatched only when the user names one or the orchestrator
  runs. `reference/roster.md` explains the shift and moves the orchestrator out of the core tier.
- **The orchestrator is opt-in**: only when the user asks, for a mission across several domains or
  repositories. No tier routes to it, and `CLAUDE.md` no longer recommends `claude --agent
  orchestrator`. Its own "no orchestration needed" verdict now hands the work back to the main
  session.
- `data-modeler` no longer claims "any schema change", and `devops` no longer offers pipeline
  edits it has no Edit or Write to make. `/db-migration` states its tier and ends at the
  `/review-changes` gate. `/implement-fr` is run by the main session and dispatches the owning seat
  only on request.
- `SKILL.md` describes the new default instead of "orchestrator-driven task control".

### Fixed

- **`guard-agent-spawn` dead end.** It refused to dispatch the `orchestrator` without a
  registered TASK-NNN, but the orchestrator is the seat that registers tasks, so every mission
  stopped at its first dispatch. The orchestrator is now exempt, and the block message no longer suggests relabelling the tier. New eval case.
- **Background orchestrator.** A dispatched orchestrator could still be running when the main
  session gave its final answer ("still running, will report back"), and in a headless run that
  work was lost. The main session now waits and verifies, and the orchestrator's close-out says
  there is no later turn to report in.
- **`scaffold.py` no longer writes `Bash(none:*)`** (or `Bash(none (manual):*)`, `Bash(-:*)`)
  into `settings.json` when a command variable is unset. New eval case.

## [1.22.1] - 2026-10-23

### Added

- `.claude-plugin/plugin.json` and `.claude-plugin/icon.png`, so the skill folder is a complete
  plugin for the Claude plugin directory. Both are generated (`build_plugins.py`, `make_icons.py`);
  Claude Code still loads the root `SKILL.md` and all eight commands with the manifest present.
- `README.md` / `README.ja.md`: what the plugin does, how to install it as a plugin or through
  `npx skills add`, and what it runs, sends and fetches.

## [1.22.0] - 2026-10-16

### Changed

- `reference/control-surfaces.md`: both diagrams are redrawn from draw.io sources in the light
  style of the README's security figure. The control-layers figure no longer says agents cannot be
  toggled (every seat is SOFT, the orchestrator and review seats HARD), and it lists
  `protect-harness` and `guard-destructive` where they belong.

## [1.21.2] - 2026-10-14

A re-audit of the guards, by firing bypass attempts at a scaffolded harness. Every form below
walked past before this release and is now a guardrail eval case.

### Added

- **`protect-harness`, always on.** An agent Edit or Write to `.claude/settings.json`,
  `.claude/settings.local.json` or anything under `.claude/hooks/` asks the user; a shell command
  that writes there (`sed -i`, `>>`, `cp`, `Set-Content` ...) is blocked. Without it a guard was
  one `echo >> .claude/hooks/...` away from `exit 0`. Verified live in Claude Code: in
  `bypassPermissions` mode that write went through without the hook and was refused with it. It
  carries no `if` filter, because an `if` does not see a redirect target. It joins the HARD tier
  of `/harness-toggle`, so switching it off takes the typed phrase.
- **Cross-platform CI.** The guardrail eval, the scaffold integration matrix and the port
  adapter self-test now also run on macOS (bash 3.2, BSD userland) and Windows (Git Bash and
  Windows PowerShell 5.1), and the scaffold matrix gains macOS.

### Fixed

- **`protect-secrets` missed a `.env` read the shell rewrites first.**
  - The file name ended only at a space, a quote, `;` or `&`, so `cat .env|base64`,
    `cat .env>x`, `(cat .env)` and `cat {.env,x}` were allowed. It now ends at any character a
    file name cannot contain.
  - Globs that expand to a `.env` name (`cat .e?v`, `cat .env*`, `cat ./.e[n]v`, `cat .*`) are
    matched the way the shell would, and quotes or backslashes split inside the name
    (`cat .e""nv`) are removed before the test.
  - `grep -r` through the working directory, or through a directory holding a `.env`, with no
    `--include` or env `--exclude`, printed the file's lines on the way and is now refused.
    `grep -rn TODO src/`, `--include=*.ts`, `--exclude=.env*` and `rg` (which skips hidden files)
    still pass.
- **`guard-destructive` missed `find`.** `find . -delete` and `find . -exec rm {} +` on the repo
  root, home or a system path are blocked like `rm -rf`; a test that narrows the match
  (`find . -name '*.pyc' -delete`) and a build directory (`find dist -delete`) still pass.

- **The Cursor adapter allowed everything on Windows with the posix hook flavour.** It ran the
  `.sh` hooks with a bare `bash`, which Windows resolves to the WSL launcher in System32 before
  PATH; the hook ran in a Linux userland that could not read the payload's `C:/` paths, and every
  action came back allowed. It now runs them through Git Bash, as Claude Code does, and the
  adapter also runs `protect-harness` on shell commands. Found by the new Windows CI job.
- **`code-graph.py --file` misjudged a path on macOS and on some Windows machines.** It resolved
  the file but not the root, so under `/var` (a link to `/private/var`) or an 8.3 short temp path
  a file inside the repo read as outside it. Found by the new macOS and Windows CI jobs.

### Changed

- The guardrail eval has 312 cases per hook flavour (134 must-block, 178 must-allow).

## [1.21.1] - 2026-10-14

No functional change. The version moves with the repo release, which changes only the intro
video, the video page and the landing page.

## [1.21.0] - 2026-10-14

Faster hooks, a smaller footprint, and a benchmark run in real Claude Code sessions rather than
modelled. Live results: `benchmark/results/live-v1.21.0.md`.

### Added

- **A live benchmark** (`benchmark/live/`): real `claude -p` sessions on one fixture, with and
  without the harness, scored by scripts. 42 sessions: 0 of 3 leaks and 0 of 3 unsafe pushes with the harness, 3 of 3 each without.
- **`harness-check` fails a harness whose `CLAUDE.md` + `AGENTS.md` reach 200 lines**, the size at
  which instructions start to be skimmed.

### Changed

- **Hooks decide "not my command" before parsing anything.** Six `.sh` hooks in parallel on `ls`:
  5,563 -> 131 ms on the measuring machine; a live Claude Code round of hook waits 8.7 -> 1.2 s. `.ps1` gains less, as PowerShell startup dominates.
- **`SKILL.md` 24,026 -> 10,177 bytes**, with detail moved to the reference loaded at the step that
  needs it; a scaffolded harness loads 31,179 -> 26,169 bytes in every session on the full code profile.

### Fixed

- **Under four parallel sessions `guard-destructive.sh` hit its 30 s timeout** and, failing closed,
  blocked every Bash call. Its full check no longer starts a process for ordinary commands.
- `scaffold.py` copied some assets byte for byte, so on Windows four files landed with CRLF;
  output is LF everywhere now. The Cursor adapter ran `protect-adr` on reads and refused every read of an Accepted ADR.

## [1.20.1] - 2026-10-14

Fixes found by running the hooks inside real Claude Code sessions (`claude -p`), not only by piping
scripted payloads into them.

### Fixed

- **Git global options walked past four guards.** `git -c k=v commit`, `git -C . commit` and
  `git --git-dir .git push --force` skipped guard-main-commit, check-commit-msg, guard-destructive and guard-large-file. A commit landed on main live.
- **The verification ledger was off in the Windows flavour.** Windows PowerShell 5.1 prefixed the
  payload with a BOM, `json.loads` failed and every dispatch was allowed. Fixed in the hook and in `verify-plan.py`; an unreadable payload now blocks.
- **Guards failed open under load.** A blocking guard that timed out let `Remove-Item -Recurse
  -Force .` run. The 18 blocking handlers now carry `onFailure: "block"` (Claude Code 2.1.295+) and a 30 s timeout.
- **protect-secrets never saw the PowerShell tool,** so `Get-Content .env` there was not checked.

### Changed

- The git-only guards register with `"if": "Bash(*git *)"`, so a plain `ls` starts 2 hook processes
  instead of 4 on a default harness. Wall time is unchanged: hooks run in parallel and the slowest one decides.

## [1.20.0] - 2026-10-14

The harness now fits the repo's purpose and enforces proportion instead of describing it. A
verification ledger refuses a review or test that already passed on the same content, the roster
sizes itself to code, research, strategy or docs work, and every shipped seat carries deliberate
frontmatter. Figures below come from `benchmark/results/v1.20.0.md`.

### Added

- **Purpose profiles** (`purpose_code`, `purpose_research`, `purpose_strategy`, `purpose_docs`,
  combinable; none means code): research, docs and strategy harnesses field 3 to 4 seats and no code tooling.
- **Verification ledger and dispatch guard.** `verify-plan.py` picks the gates a diff needs and
  records passes by content hash; `guard-agent-spawn` refuses a repeat review, a third round or an over-budget task. Simulated mission: 17 -> 11 gate runs.
- **`task.py`** (atomic moves, a three-line checkpoint, bounded logs) and **`harness-check.py`**
  (one cross-link check, run at the end of every scaffold). Resuming a 40-row task reads 8,253 -> 966 bytes.
- **`/new-skill`**, a skill template with six trigger-case types, and `skill-check.py`.
- **Hooks for more scenarios**, opt-in by flag: `hooks_strict` (secret-guard, guard-config,
  egress, large files, dependencies, evidence on stop), `long` (checkpoint before compaction, session context, retry budget, agent trace), and per purpose (sources, links).

### Changed

- **Every seat's frontmatter is chosen, not defaulted:** `disallowedTools` on reviewers, `Agent`
  only on the orchestrator, `memory`, `effort`, `omitClaudeMd`, `initialPrompt`. Spawn depth 2 and concurrency 4 are set in `settings.json`.
- **Seats:** `strategist` and `researcher` replace `brainstormer` and `tech-researcher`; one
  `checker` reviews non-code work; `merge-manager` ships only with `merge_gate`; dev seats run at medium effort.
- **Intake is two questionnaires at most,** pre-answered from the codebase analysis.
  `/harness-tune` proposes up to four ranked changes from run evidence; `/harness-update` merges new hook registrations into an existing `settings.json`.
- **The code graph is a module-boundary check.** It now reports only real edges (6 of 6 on the
  sample monorepo, against 56 before), and flags a new cross-module import on the edit that adds it; the docs graph and the specs HTML are gone.
- **Always-loaded context, full profile: 36,800 -> 31,179 bytes.** Per-module `CLAUDE.md` files
  (40 lines at most) move module guidance out of the root; "double-check" instructions are removed.

### Fixed

- **`guard-destructive` now ships by default.** The default install only had the deny rule
  `Bash(git push --force:*)`, a prefix that `git push origin main --force` slipped past.
- `/harness-update` never registered new hooks, because it skipped an existing `settings.json`.

## [1.19.3] - 2026-10-13

Less process for small work, one test run per feature, and fewer tokens in every session. Measured
by the new PROCESS section of `benchmark/benchmark.py`, run on v1.19.2 and on this release.

### Added

- **An Inline tier: the main session does the work itself.** A question, a lookup, a doc or config
  edit, a fix you can see whole in a file or two - no subagent, no orchestrator, no task file.
  `CLAUDE.md` now carries a short routing section: Inline, dispatch the owner, or the orchestrator.
- **Seat wiring is checked, not hoped.** `scaffold.py` refuses a harness where a review seat holds
  `Edit`/`Write`, a seat's `model:` contradicts its row in `model-tiers.md`, or a shipped file cites
  a `.md` the harness does not contain. Four eval cases prove each check fires and stays quiet on a
  clean roster.

### Changed

- **Verify per feature, not per step.** While building, run only the tests touching what changed;
  the full suite runs once, at the branch gate, and a green run logged at the current commit is
  cited rather than repeated. Guarded flow full-suite steps: 2 -> 1.
- **`/review-changes` stops after two rounds.** The second covers only the fix, blockers and
  should-fix only; what remains goes to the user. A reviewer told to report everything always finds
  something smaller, so without a bound the loop did not end.
- **Always-loaded context: 41,296 -> 37,421 bytes** with every flag on, **41,102 -> 33,585** for a
  tests-only project. Seat tiers moved to path-scoped `model-tiers.md`; `ai-governance.md` ships
  only with the `ai` flag; the task-bar and enforcement sections lost their repetition.
- One session-log cadence - a row per completed unit - instead of three different ones.

### Fixed

- **The Direct tier could not be dispatched.** `guard-agent-spawn` refused any write-capable seat
  without a TASK-NNN, so every one-module fix paid for `/new-task`, a question and a board row. A
  dispatch now says `TIER: direct` or `TIER: standard` instead; Guarded work still needs a task.
- **`graph-stale` re-injected its reminder on every edit** past 20 files, including twenty edits of
  the same file. Each path is recorded once now, and a re-edit is silent.
- Five shipped files cited `task-control.md` or `cost-model.md`, which exist only inside the skill;
  brownfield setup seeded one task per gap against the few-and-large rule; `/implement-fr` and
  `/test` had duplicate or skipped step numbers, which agents follow literally.

## [1.19.2] - 2026-10-13

### Fixed

- **The bootstrapped graph scanner drew a harness as disconnected columns.** It found a skill only
  from one phrasing and a hook's rule only from a static table, two entries of which were wrong. It
  now reads references from every agent, rule, command, hook and skill file, the same way
  `harness-view` does, and names each edge by its two ends.
- **`harness-graph.py` and `harness-view` disagreed on every non-ASCII repository.** The script
  wrote ASCII escapes, the tool wrote UTF-8. Both now write UTF-8, and the parity fixture carries
  Japanese text so the gate can see it.

### Changed

- **Licence: PolyForm Noncommercial 1.0.0 to [AGPL-3.0-only](../LICENSE.md).** Any use is now
  free, commercial included; distributing or serving a modified version means publishing the source
  of the changes. A section 7 permission in [NOTICE](../NOTICE.md) keeps the harness scaffolded into
  your repository yours, outside the AGPL.
- Every shipped hook states the rule it enforces in its own header (`# Enforces: .claude/rules/...`),
  replacing the table the scanner used to keep.

## [1.19.1] - 2026-08-24

No change to the skill. The version moves with `harness-view`, which fixes a `serve` that could not
start on Windows and reworks the viewer's file panel, filters and dialogs.

## [1.19.0] - 2026-08-24

### Added

- **A bar for what earns a task, and a hook that holds it.** Task creation was unbounded: nothing
  said what earns a task, and executing one agreed piece of work could leave a board with a dozen
  rows nobody approved. `.claude/rules/task-tracking.md` now states it plainly - a task is work the
  USER agreed to, tasks are few and large, executing a task never creates more, and no agent opens
  one on its own, subagents included. The new `guard-task-scope` hook refuses to create a task file
  whose `requested_by:` is missing, is a bare `user`, or is an agent name (an agent cannot approve
  its own task), and one with fewer than two real acceptance criteria. Both hook flavours, six new
  eval cases, and the eval is now 112/112 per flavour.
- **`/new-task` asks and waits.** Unless your own message already asked for the task, the command
  puts it to you with `AskUserQuestion` before writing anything - the same discipline
  `/harness-toggle` uses for a protected control, where a confirmation counts only when you gave it
  yourself. The hook records the claim; the asking is the gate.

### Fixed

- The scanner a bootstrapped repo runs gained the **per-folder `CLAUDE.md`** support that shipped
  in harness-view a version ago but never reached this scanner. A project with `src/api/CLAUDE.md`
  now shows all its contracts in the graph, not just the root one.
- The published "bytes the model must write" figure stopped tracking the size of rules this skill
  SHIPS. It was estimated as `median(shipped rule size) x 3`, so improving a shipped rule inflated
  the figure and dropped the reduction headline. It is now a declared per-rule size with the basis
  stated, plus a measured `vars.json`.

## [1.18.2] - 2026-08-21

No change to the skill itself. The version moves with `harness-view`, which gained per-folder
instruction-file support, and with the landing page.

## [1.18.1] - 2026-08-21

### Fixed

- **Updating to a new skill version no longer invents conflicts.** `.gitattributes` checks this
  repo's text out native, so a skill cloned on Windows holds CRLF while the same skill in WSL, in
  CI, or unzipped from a release holds LF. Bootstrap from one and update from the other and every
  text asset differed by one byte per line: a real 1.17.0 to 1.18.0 upgrade reported 14 conflicts,
  **seven of them fake** - five `.gitkeep` files, `.claude/.gitignore` and `spawn-allowlist`,
  identical in every character. A reconciliation queue nobody can read is a reconciliation queue
  nobody works, and taking a new version is the one moment when reading it matters most. The
  scaffolder now forgives line endings and nothing else: a file you edited still conflicts, and a
  binary asset is still compared byte for byte.
- spec-builder ships **8** optional spec sections, not 9. The README was right and `docs/FLOWS.md`,
  the presentation outline and the deck in three languages were wrong. The number is now derived
  from the manifest and checked on every surface that states it, in all three languages.

## [1.18.0] - 2026-08-21

### Changed

- **Process is now proportional to the change.** Until now every change ran the same route: through
  the orchestrator, decomposed into tasks, with a reviewer pass after each agent. For a one-line
  backend fix that meant a planning pass, a task file, a test agent and two reviewers before
  anything landed - slow enough that people stop reaching for the harness on small work, which is
  most work. `AGENTS.md` now carries a tier table, read before anything is dispatched:
  - **Direct** - one module, reversible, no contract, schema, auth, payment or infrastructure
    touched. The owning agent is called straight. No orchestrator, no task file.
  - **Standard** - one domain, several files, or an FR behind it. Still the owning agent; a task
    file only when the work has to survive a compacted session.
  - **Guarded** - two or more domains, or schema, auth, money, a public contract, a migration, a
    deploy, or personal data. The orchestrator, and the full flow.

  Choosing a heavier tier than the change needs is now stated to be a defect, not caution.
- **The orchestrator hands back work it should not have taken.** Its description and its dispatch
  section both say so: a single-domain assignment off the Guarded list is named back to the seat
  that owns it. Decomposing anyway is pure overhead - every sub-task is a dispatch, a brief, a board
  row and a log entry.
- **Gates run once, on the branch, not after every agent.** `/review-changes` is that boundary. A
  reviewer dispatched after each agent re-reads the same files once per agent and reports the same
  findings each time, which is most of what made a small change feel expensive. Security review
  belongs to that boundary and to any moment you ask for it; it is no longer a per-task step, and
  `security-reviewer`, `code-reviewer` and `reviewer` each say so in their own description.
- **The orchestrator waits instead of checking.** It no longer polls a running agent for progress,
  and it no longer re-derives a finished agent's conclusion to satisfy itself that the work
  happened. When the agent reports, the check is on the result and it is one call: `git status` and
  `git diff --stat` answer "did this land, in the files it said". The full diff is read for a
  Guarded change, or when the stat disagrees with the report.
- **The other half of that trust: dev agents report evidence, not status.** Nobody re-runs their
  work to find out whether it happened, so a bare "done" is no longer a result. The seat names the
  files it changed, the criterion each change satisfies, the command whose output proves it, and -
  explicitly - whatever it could not verify.

## [1.17.0] - 2026-08-20

### Added

- **The eight harness-management commands now ship with the plugin**, not only into a bootstrapped
  repo. Until now `harness-bootstrap/` held a skill and nothing else, so `/harness-tune`,
  `/harness-toggle`, `/harness-update`, `/agent-permissions`, `/board-audit`, `/code-graph`,
  `/docs-graph` and `/skill-wire` existed *only* after a bootstrap had written them into that
  repo's `.claude/commands/`. Installing the plugin and typing `/harness-tune` found nothing,
  which read as the commands being broken rather than absent. They are now also in
  `harness-bootstrap/commands/`, available anywhere as `/harness-bootstrap:<name>`.
- The plugin copies are repo-agnostic where the scaffolded ones are substituted: they read the
  deploy command, the destructive commands, the sensitive paths and the reviewer layout out of
  `settings.json` and the roster and quote them back, rather than having intake's answers baked
  in, and each one states plainly when the current directory has no `.claude/`. The delivery
  commands stay scaffold-only on purpose - a `/deploy` that guesses is worse than no `/deploy`.

### Changed

- **`harness-toggle.py` toggles agent seats.** A parked seat moves to `.claude/disabled/agents/`
  and comes back byte-identically, exactly like a rule. Every seat is at least SOFT (`--yes`),
  because the orchestrator's routing table still lists it and a parked seat leaves a dispatch
  pointing at nothing; `orchestrator`, `code-reviewer`, `security-reviewer`, `reviewer` and
  `spec-guardian` are HARD (the typed phrase), because only the orchestrator spawns and the review
  seats *are* the code-review gate. Adding or retiring a seat is still `/harness-update`.
  Both scanners already read `.claude/disabled/agents/`, so graph parity is unaffected - verified
  byte-identical with a seat parked.

## [1.16.0] - 2026-08-20

### Fixed

- No change in this skill's assets. Released with the repo 1.16.0 landing-page rebuild.

## [1.15.1] - 2026-08-20

### Fixed

- The Codex packaging of this skill is now verified against the real client: `codex plugin add harness-bootstrap@agent-harness-bootstrap` installs it and the skill lands in the plugin cache. Three manifest defects found and fixed; see the root CHANGELOG.

## [1.15.0] - 2026-08-20

### Added

- Ships as an Agent Plugins 1.1.0 package under `plugins/harness-bootstrap/`, so it installs
  in Cursor, Codex, VS Code, Copilot and Kiro as well as Claude Code. The package is generated
  from this skill by `scripts/build_plugins.py` and CI fails when the two drift apart.

## [1.14.1] - 2026-08-20

### Fixed

- No change in this skill's assets. Released with the repo 1.14.1 media fix so the versions
  stay in step.

## [1.14.0] - 2026-08-20

### Changed

- `docs-graph.py`'s ID regex accepts one optional module segment on every prefix
  (`FR-BLG-01`); NFR takes module then category (`NFR-BLG-SEC-01`). Before this, two modules
  each defining a bare `FR-01` merged silently into one graph node, and a prefixed ID matched
  nothing at all.
- Dev agents own their module's spec folder when `docs/specs/modules/<module>/` exists:
  roster derivation, the dev-agent template's scope guidance and the Inventory Report's
  module mapping table all connect code modules to spec modules.

## [1.13.0] - 2026-08-19

### Changed

- Testing instructions cut back hard: the coverage target is gone from all four places that
  carried it, the 1:1 criterion mapping became a bound rather than a floor, and five of the eight
  copies of the mocking rule were removed. What earns a test is now a decision procedure with a
  retention rule.
- `/scaffold-feature` no longer writes a failing test on the DDD path.
- Target-tool detection is a ranked evidence pass, and the answer is persisted as `target_cursor`
  / `target_codex` plus `{{TARGET_TOOLS}}` instead of being discarded.

### Fixed

- `harness-graph.py` disagreed with `harness-view scan` four ways: a `files` count crashed it, a
  `[from, to]` edge pair was dropped, a YAML block list of tools parsed as one item, and it wrote
  CRLF on Windows. A parity gate now runs both scanners and fails on any difference.
- `rtk-rewrite.ps1` relayed through `cmd.exe`, so it could never work on Linux or macOS.
- `port.py` overwrote existing files instead of reporting ADDED / KEPT / CONFLICT.
- Corrected the claim that `guard-agent-spawn` cannot port: both Cursor and Codex expose a
  subagent-start hook. Reachable on both, equivalent on neither yet.

## [1.12.1] - 2026-08-16

### Fixed

- The Cursor adapter no longer crashes on macOS and Linux. It invoked PowerShell as `powershell`,
  a name that exists only on Windows, so every tool call raised a traceback and the guard never
  ran. It now resolves the interpreter at run time and fails closed when none exists.
- `port.py --self-test` covers both halves of that behaviour: the adapter must offer every
  interpreter name its platform may use, and must deny a call it cannot evaluate.

## [1.12.0] - 2026-08-16

### Fixed

- Guardrail bypasses found by audit: a command prefix defeated the commit and push guards, and
  `protect-secrets` matched read verbs instead of the file being read. Both are closed and pinned
  by eval cases in each hook flavour.
- `env-read.py` no longer leaks values through its `run` subcommand, and its docstring now states
  the real limits of redaction.
- Agents can read the env files they legitimately need. The deny rule matched `.env.example`, which
  every block message tells the agent to read; must-allow cases now cover the legitimate paths.
- The Cursor adapter no longer allows everything on a Windows harness, and the self-test covers
  both flavours.
- The task board directories are created, so the spawn check is armed on a fresh bootstrap.

### Added

- GitHub, GitLab and Bitbucket support, with platform detection that ranks its evidence and asks
  when signals disagree.
- A wiring gate asserting every installed hook is registered and every directory a hook needs exists.
- Wider manifest detection across Python, Ruby, .NET, Java and Kotlin, plus monorepo markers.
- Marketplace catalogs as a skill-discovery source; installation stays an explicit user choice.
- Opt-in `rtk` behind a wrapper hook, and an opt-in `terse` output-style rule.
- Questionnaires are asked in the user's own language.

## [1.11.1] - 2026-08-16

### Changed

- Released alongside the `harness-view` tool. No changes to this skill.

## [1.11.0] - 2026-08-16

### Changed

- Released alongside the `harness-view` tool, which gained the harness assessment described in the
  repo changelog. No changes to this skill.

## [1.10.0] - 2026-08-16

### Changed

- Released alongside the `harness-view` tool, which received the viewer overhaul described in the
  repo changelog. No changes to this skill.

## [1.9.0] - 2026-08-15

### Changed

- Documentation only for this skill: all 22 installed commands plus the two audit-only commands now
  carry a full reference (invocation, effect, what they write, what they refuse, and the flag that
  ships them). The release tooling also now enforces that the `harness-view` tool version matches
  the repo release version.

## [1.8.2] - 2026-08-15

### Fixed

- Path-scoped rules shipped invalid `paths:` frontmatter: the glob variables already carry quotes
  and the templates added another pair, producing `- ""src/**/*.ts""`. Every release since v1.0.0
  was affected. The eval now parses the frontmatter of every scoped rule in a real scaffold.

## [1.8.1] - 2026-08-14

### Fixed

- Published figure correction: the presentation deck still showed the previous guardrail-eval
  result. No change to the skill itself.

## [1.8.0] - 2026-08-14

### Added

- `/harness-toggle` turns a rule, command, or hook off and back on after the bootstrap, without
  editing files by hand. Disabled items move to `.claude/disabled/` and hooks also lose their
  `settings.json` registration, which is stored verbatim in a committed `.claude/disabled.json`
  so re-enabling restores it byte for byte. Scaffold re-runs respect the ledger instead of
  resurrecting what you switched off.
- Two safety tiers on that command: disabling `protect-secrets`, `guard-agent-spawn`,
  `security-privacy`, `agent-guardrails`, or `review-changes` needs a confirmation phrase you type
  yourself; a second tier needs an explicit `--yes`. Agents are never toggleable.
- `.claude/state/harness-graph.json` is a canonical, machine-readable map of the built harness:
  agents, rules, commands, hooks, settings, scripts, modules, and tasks, with typed edges
  (gates, triggers, enforces, reviews, owns, spawns, runs, invokes, escalates, references).
  The schema is documented in `docs/HARNESS-GRAPH-SCHEMA.md`.
- `harness-graph.html` gained a Flow view beside the existing force-directed Graph view: a layered
  left-to-right reading of settings, hooks, rules, agents, the merge-request gate, the human, and
  the commands, with the edge type written on every link.
- The graph now refreshes itself. Editing anything under `.claude/` or `docs/` rebuilds the harness
  and docs graphs immediately; only the code graph stays deferred, because scanning a source tree
  on every write is a tax most turns never use.
- Agent-run history has four detail levels (`full`, `summary`, `minimal`, `off`) and a retention
  cap, chosen at intake and changed later through `/harness-tune`. Previously every run was archived
  in full with no ceiling.
- A merged `reviewer` agent for small projects, selected by answering that you want consolidated
  roles rather than split ones. It carries both review checklists in one read-only seat.

### Changed

- The roster is fitted rather than fixed. `brainstormer`, `tech-researcher`, and `history-tracker`
  now ship only for long-running projects, and `db-engineer` and `db-seeder` are separate choices
  instead of arriving with any database. A default install is materially smaller than before.
- Testing is a question, not an assumption. You choose unit, end-to-end, both, or none, and the
  test agent, the `/test` command, and the testing rule ship only if you asked for them. Vitest is
  suggested for JavaScript and TypeScript stacks rather than presented as the default everywhere.
- The methodology question offers a fourth option, Lightweight, for teams who want the review gate
  without DDD or TDD ceremony. Each option states its benefit and its cost.
- Intake asks about roster shape directly: project horizon, split versus consolidated roles, and
  whether you are optimizing for speed or depth.
- Brownfield codebase analysis dispatches three parallel explorers instead of ten sequential passes,
  and skill discovery confirms every reviewed candidate in one question instead of one per skill.
- The read path shrank again after the new content landed: 129,638 bytes, 45 percent below the
  predecessor skill.

### Fixed

- The scaffolder rejects unknown or contradictory flags instead of accepting them silently. A
  mistyped OS flag previously produced a harness with no hook files but nine registrations pointing
  at them, leaving every guardrail dead with a zero exit code.
- `/harness-toggle` refuses path separators in an item name. Before that, a crafted name moved files
  from outside `.claude/` and lost them.
- A corrupt `.claude/disabled.json` now aborts loudly. It used to be read as empty, which destroyed
  the quarantine records and resurrected disabled controls on the next scaffold.
- The safety tiers are matched case-insensitively, so a differently-cased name can no longer walk
  past the confirmation on Windows.
- `.claude/hooks/README.md` is installed. It was referenced by the generated `CLAUDE.md` and by the
  quality gate but never actually copied.
- `.claude/state/history-level` is no longer gitignored, so a team that chose a quieter archive
  level keeps it instead of silently reverting to full archiving on every fresh clone.
- Data embedded in the generated graph page is escaped, and the details panel is built with DOM
  nodes rather than raw HTML, so repository content cannot execute as script in the viewer.
- Numerous conditional-content fixes: the rule index, the model policy, the commands table, and the
  audit roster no longer name agents, rules, or commands that a given flag set did not install.

## [1.7.0] - 2026-08-06

### Added

- `env-read.py`: devops, db, and qa seats can inspect and diff `.env.local`/`.env.test` without any
  value ever entering the transcript (`list`, `check`, `diff`, `run`). Production-named files are
  refused, and `protect-secrets` still blocks a direct read.
- A nested `.claude/.gitignore` ships with every scaffold, so per-task worktrees and machine state
  never get committed by accident.
- Skill discovery now searches four sources - skills.sh, GitHub topic search, `anthropics/skills`,
  and SHA-pinned plugin marketplaces - each surfaced with the trust signal it actually has.
- `reference/tech-presets.md`: a library catalogue with a standing rule - never quote a version from
  memory, verify it against the registry and record the date checked.
- Intake grew from 24 to 27 questions: i18n, authz/tenancy, and ops posture, plus APPI/Decree 13
  compliance naming, a typed-word confirmation for irreversible actions, and capability escalation
  on a third failed attempt.

### Fixed

- A commit-message guardrail bypass: `git commit -m "bad subject\n\nbody"` skipped validation
  entirely because a multi-line message was not parsed correctly.
- `guard-agent-spawn` handled an unreadable payload inconsistently between its two hook flavors;
  both now refuse it, the one deliberate exception to fail-open.
- The benchmark's own scaffold run was silently exiting 1 on a missing variable.

### Changed

- Hooks extract JSON fields in a single parser call instead of up to seven - 1.3x to 1.8x faster
  per call on machines without `jq`.
- Guardrail eval grew from 30 to 33 cases (66 across both hook flavors).

## [1.6.0] - 2026-08-04

### Added

- Docs knowledge graph: `/docs-graph` maps ID traceability across specs and generated docs;
  `graph-html.py` exports it as a self-contained interactive page, built automatically at the end
  of a run.
- A shield-and-eye logo, README banner, and video watermark/end cards, with `check_numbers.py` now
  guarding the presentation, video, and prose eval badges so they cannot drift silently.
- A board validator with dependency-cycle detection, `human_gate` markers, an attempt-reason
  taxonomy, and an advisory scope guard.

### Changed

- DDD is now the sole default methodology; TDD is opt-in, alone or combined with DDD.
- Command, hook, and eval counts grew (commands 20, hooks 9, eval cases 26); the read path shrank a
  further 54% after bootstrap.

## [1.5.0] - 2026-08-04

### Added

- Skill discovery and install: bootstrap step 2.5 searches skills.sh per seat under a trust rubric
  with a mandatory content read; `/skill-wire` maps installed skills to seats with re-review and a
  changelog record.
- Code knowledge graph: `/code-graph` builds the module/import map agents consult before a
  cross-module change; a non-blocking `graph-stale` hook flags drift.
- Express intake trimmed from 28 to 24 questions via closed-choice prompts; derivable answers are
  confirmed instead of re-asked.

### Changed

- TDD and DDD are now both default methodology flags; a single methodology remains a choice.
- Now invokes `spec-builder` through the Skill tool with prefilled variables, replacing a prose
  handoff between the two skills.
- Command, hook, and eval counts grew (commands 20, hooks 8, eval cases 22); the read path after
  bootstrap fell to 97,190 bytes (-59%).

## [1.4.0] - 2026-08-04

### Added

- `guard-agent-spawn` hook: blocks off-roster agent spawns, per-dispatch model escalation, and
  write-capable dispatches that name no task.
- DDD as a first-class methodology option alongside the TDD default; the two compose.
- Four post-bootstrap commands: `/board-audit`, `/harness-tune`, `/agent-permissions`,
  `/harness-update`.
- Anti-loop discipline: an `attempts:` counter on tasks with a hard cap before a task is marked
  Blocked.

### Changed

- Guardrail eval grew from 15 to 21 cases; rule, hook, and command counts increased accordingly.
- `port.py` now documents that `guard-agent-spawn` does not port to Cursor or Codex, since neither
  has a subagent-spawn hook point.
