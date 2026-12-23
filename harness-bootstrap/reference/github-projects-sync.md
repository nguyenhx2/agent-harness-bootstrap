# GitHub Projects sync

Read this when intake question 12a is answered Yes, when `/harness-tune` turns sync on or off, or
when a scaffolded repo's `gh-sync.py` reports something you need to explain. It describes what the
scaffolded `.claude/scripts/gh-sync.py` does; the script's `--help` and its exit codes are the
contract.

```mermaid
flowchart TD
    Q{"Setup 12a or /harness-tune"}
    Q -->|"Off by default"| OFF["No sync files or context"]
    Q -->|"gh_sync"| S["gh-sync.py setup"]
    S --> T["Copy nguyenhx2 project 7"]
    S --> E["Use an existing project"]
    T --> PLAN["gh-sync.py plan"] --> P["Approve the first push"]
    E --> PLAN
    P --> R[/"docs/tasks/"/]
    R -->|"Phases, details, dependencies"| G[/"GitHub Issues + Projects"/]
    R <-->|"Task titles and status"| G

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class Q,P hum
    class S,T,E,PLAN det
    class OFF,R,G art
```

## Off means absent

Sync is opt-in per repository and the default answer is No. With the `gh_sync` flag unset, the
scaffolded tree has no sync script, command, workflow, config, map or outbox, and no line about
sync in any always-loaded file, rule, hook or setting. The one permitted trace is dial 8 in
`.claude/commands/harness-tune.md`, because that is the switch. Even with sync on, `AGENTS.md`,
`CLAUDE.md` and `task-tracking.md` carry no sync text: the cost is paid only inside `/board-sync`,
`/task-resume`, `/review-changes` and `/board-audit`.

Flags: `gh_sync` (needs `pr_cli` on GitHub) and `gh_sync_ci` (needs `gh_sync`).

## What is mirrored

| Repo | GitHub | Direction |
|---|---|---|
| a row of the Phases table | a parent issue, label `phase`, title `Phase <n>: <goal>` | repo to GitHub |
| a task file | a sub-issue of its phase's issue, label `task`, title `TASK-NNN: <title>` | both |
| `status:` | the project's Status option and the issue's open or closed state | both, three-way |
| the title after `TASK-NNN: ` | the issue title | both, repo wins a conflict |
| goal, acceptance criteria, owner, priority, phase, FR, deps | the managed block of the issue body | repo to GitHub |
| `priority:`, `owner:`, the task code | the Priority, Owner seat and Task ID fields | repo to GitHub |
| `deps:` | the issue's blocked-by relationships | repo to GitHub |
| `human_gate:` | label `needs-human` | repo to GitHub |
| - | assignees, comments, reactions, milestones, other fields and labels | GitHub only, never read or written |

The session log, the checkpoint and the Result section are not published. Task titles, goals and
acceptance criteria are: intake says so before the user answers.

## Files

| File | Committed | What it is |
|---|---|---|
| `.claude/gh-sync.json` | yes | owner, project number, repository, which side wins a status conflict, field, option and label names. No token, no ids |
| `docs/tasks/.github-map.json` | yes | the merge base: per phase and task the issue number, node and item ids, a revision counter and hashes of what both sides last agreed. One line per entry, no timestamp, so it diffs and merges |
| `.claude/state/gh-outbox.jsonl` | no | the write-ahead journal of remote changes not yet confirmed |

Every managed issue body starts with a marker line that repeats the base and the revision. When
the map is stale (a bot PR not merged yet) or lost, the marker is the recovery path:
`gh-sync.py pull --rebuild-map` rebuilds the map from the markers alone.

## Intake (question 12a)

Asked only when question 11 gave `pr_cli` on GitHub, with `gh` installed and authenticated. No is
first and the default, and the express path takes it. Yes asks six follow-ups in one call:

| | Follow-up | Default | Goes to |
|---|---|---|---|
| a | project owner | `@me` (`setup` stores the login) | `.claude/gh-sync.json` |
| b | project: create from the template, or an existing project number | the template | `.claude/gh-sync.json` |
| c | repository for the issues | this one | `.claude/gh-sync.json` |
| d | which side wins a status changed on both | the repo | `.claude/gh-sync.json` |
| e | milestones for phases | No (the only answer this version implements) | `.claude/gh-sync.json` |
| f | also sync from CI | No | flag `gh_sync_ci`, var `{{BOARD_REPO}}` |

`{{BOARD_REPO}}` is the owner/name of this repository (from `git remote get-url origin`): the
workflow runs only there, never in a fork, wherever the issues live. CI needs a secret the user
creates (see Tokens).

## Setup

Intake runs, after scaffolding: `gh-sync.py setup`, then `gh-sync.py plan`, shows the plan, and
asks before the first `push` - the first push creates one issue per task and is the only bulk
action anyone sees.

`setup [--create-from-template | --project N] [--owner <login>] [--repo owner/name] [--yes]`:

1. Checks `gh auth status` for the `project` scope; without it, prints
   `gh auth refresh -s project` and stops. It never reads or stores a token.
2. Copies the public template project (`gh project copy`; views, fields and workflows come with
   it, items do not) and links it to the repository, or uses project `N`. When the template is
   not reachable it creates a project, its fields and the filtered views, and prints the one step
   the API cannot do: group the view "By phase" by Parent issue.
3. On an existing project, creates the Priority, Task ID and Owner seat fields when missing, and
   maps the five states to Status options. An existing Status field is only extended after the
   user agrees, with every existing option sent back with its id - the API replaces the whole
   option list, and an option sent without its id loses every item's value.
4. Creates the labels `task`, `phase`, `needs-human` and writes the config and an empty map.

Done when `python .claude/scripts/gh-sync.py --self-test` and `gh-sync.py check` both exit 0. A
task with no issue yet is reported as `info` by `check`, so a board that has not been pushed passes.

The template project (public, owned by the skill's maintainer:
[nguyenhx2 project 7](https://github.com/users/nguyenhx2/projects/7)) has Status options Planned,
Active, Blocked, Pending, Done; Priority P0, P1, P2; text fields Task ID and Owner seat; and the
views Task board, Kanban, By phase (grouped by Parent issue), In progress, Blocked and pending,
Done, Phases.

## Tokens

| Where | Project owner | Token |
|---|---|---|
| local | any | the user's `gh` login with scope `project` (plus `repo`) |
| CI | a user | a classic personal access token, scopes `project` and `repo` (`public_repo` for a public repository) |
| CI | an organization | a fine-grained token with organization permission Projects read/write and repository permissions Issues read/write and Metadata read, or a GitHub App installation token with the same |

`GITHUB_TOKEN` cannot reach Projects at all, so the CI workflow reads its own secret and fails
with a named error when it is missing. Fine-grained tokens and GitHub Apps reach only
organization-owned projects.

## Conflicts, rejects and findings

`gh-sync.py plan` prints one line per action, phases by number, tasks by code:

```
push  TASK-007  status   Active -> Done  (#64)
pull  TASK-009  status   Planned -> Active  (#66)
CONFLICT TASK-011 status  repo=Blocked github=Done base=Active -> repo wins, GitHub reset
REJECT   TASK-012 status  github=Done refused by task.py: 2 acceptance criteria are still unchecked ... -> GitHub reset, comment
info  #101 has label task and no marker: not managed. Register it with /new-task (requested_by: issue #101)
summary: 2 push, 1 pull, 1 conflict, 1 reject, 0 queued
```

- A status changed only on GitHub is applied through `task.py move`, so the board's rules hold:
  Done with unchecked criteria is refused, GitHub is set back, and one comment says why.
- Changed on both sides: the configured winner (default: the repo) is applied and one comment is
  posted on the issue.
- An edit inside the managed block on GitHub is overwritten and reported once. Text after the
  block's end marker belongs to people on GitHub and is kept byte for byte.
- Nothing is ever deleted or closed because a file disappeared, and nothing is recreated because
  an issue disappeared. Each such case is a `finding` that names its fix: `push --recreate`,
  `push --readd`, `unlink`, `pull --rebuild-map`.
- An issue created on GitHub with label `task` is listed, never turned into a task: no agent
  opens a task on its own. `/new-task` with `requested_by: issue #N` registers it.

## Exit codes

`0` in sync or applied cleanly; `1` a conflict, reject or finding needs a person (everything else
was applied); `2` usage or configuration error, the message names the fix; `3` GitHub
unreachable, not authenticated or rate limited - the actions wait in the outbox and the next run
re-validates each one before sending it.

## CI

With `gh_sync_ci`, `.github/workflows/board-sync.yml` runs `gh-sync.py sync` on a push that
touches `docs/tasks/`, nightly, and on demand. It never pushes to the default branch: changes
made on GitHub arrive as one pull request on `board-sync/update`, opened with the workflow token
so it starts no further run. Merging it triggers one more sync, which finds nothing to do.

- **While that PR is open**, each run continues on its branch with the default branch merged in,
  syncs there and adds a commit with a plain push. It never force-pushes over what the PR
  carries. A merge conflict between the two branches stops the run with an error that says so.
- **Only when no board PR is open** is the branch replaced (force-pushed) and a new PR opened:
  whatever the branch held was merged or closed.
- **The default branch is read at run time** and the job refuses to run if it is
  `board-sync/update` itself.

Run locally on the default branch while that PR is open, `gh-sync.py` sees issue markers ahead
of the map. A task whose file still holds what the stale map holds is left alone with the info
line `waits in a board PR not merged yet` until the PR merges, so a change pulled on the PR
branch is never pushed back. A change made in the file since is a real edit and syncs as usual.
If no such PR exists (it was closed), `gh-sync.py pull --rebuild-map` takes the markers as the
base.

## Turning sync off

`/harness-tune`, dial 8. It asks whether to strip the markers from the issues first
(`gh-sync.py unlink --all`, default no), removes the flags and runs
`scaffold.py --prune gh_sync,gh_sync_ci`. A file is deleted only when it is exactly what the
scaffolder wrote; an edited one is reported as `CONFLICT` and left. Before the script goes, the
prune runs `gh-sync.py forget`, which deletes the config, the map and the outbox when each is in
the form the script writes, says how many queued actions were never sent, and reports any it
kept as `KEPT` because a person edited it. The map stays in git history. The prune re-renders
the commands too. It never touches GitHub unless the user chose `unlink --all`, and it reminds
the user to delete the CI secret themselves.

## Limits

- 100 sub-issues per parent: a phase with more tasks links the first 100 by code and reports
  `phase-overflow`.
- About 25 of the 5,000 hourly GraphQL points read a 200-task board. A run stops before writing
  when fewer than 200 points remain, and creates at most 400 issues per run.
- Milestones for phases are not in this version.

## Departures from the design

- **Task base keeps the last agreed Status option (`option`).** The design stored only the agreed
  status. A Pending task whose issue is closed as not planned then read a stale option as a change
  on GitHub and reopened it. The map entry gains `option`; `derive_status` compares the option with
  it when present, and falls back to the state comparison otherwise. `--rebuild-map` leaves it out
  (markers do not carry it), which only costs that fallback.
- **Task file links use `blob/HEAD/`**, not the branch, so the managed body hashes the same offline
  (`status`) and online.
- **`check` reports a task with no map entry as info**, not a finding, and `/harness-tune`'s check
  uses the same level: `check` passes right after `setup`, before the first push.
- **The workflow's job guard is this repository (`{{BOARD_REPO}}`)**, not the issues repository,
  so issues kept in another repository still sync.
- **A removed item keeps its entry with `"removed": true`** (X6), so a later run reports it once
  and does not re-add it.
- **The foreign-project fixture adds Blocked and Pending options**: five states and an unmapped
  option cannot fit the five options recorded by the spike; `setup` adds the two on a real project.
- **A task created directly as Done gets a second marker write** (rev 2) once its close is
  confirmed, so the marker never claims a state GitHub has not reached.
- **`pull` executes the revert operations of a reject**, as `sync` does: leaving GitHub at a state
  `task.py` refused would report the same reject on every run.
- **`--prune` also re-renders a file whose gated blocks change** when the file is exactly what the
  scaffolder wrote, so the design's separate "re-run the scaffolder" step is not needed for those;
  an edited file is reported `CONFLICT` either way.
- **A change waiting in an unmerged board PR holds its task** (see CI). The design trusted the
  marker as the base whenever it was ahead, which pushed such a change back from the default
  branch.
- **NOT_FOUND counts as data only on the reads that expect it** (Discover, where the owner is a
  user or an organization; Resolve, for a deleted issue). Every mutation must return what it
  changed before its state is written or its queued line dropped; otherwise it stays queued.
- **Everything printed is redacted**: token shapes, `Authorization` headers and credentials in a
  URL, including what `gh` itself printed.
- **The workflow detects board changes with `git status --porcelain -- docs/tasks`**, not
  `git diff --quiet`, which misses a file the run created. The token check step reads the secret as
  `TOKEN`, so the secret's name appears exactly three times (the off-state gate counts them).
  When `gh pr create` is refused, the step prints the compare URL.
- **Intake question 12a is one short paragraph** in `intake.md`; its follow-ups live above, so a
  run that answers No reads nothing about sync beyond the question.
- **The off-state gate exempts one string**: `"board-sync"` in `harness-check.py`'s command
  catalog, which `check_integration.py` requires to list every shipped command. It is a name in a
  list no session reads.
- **Not built yet: the live test** (`GH_SYNC_LIVE=1`). It writes to GitHub, so these stay
  unverified until it runs: several field writes in one request (`BATCH_FIELDS`), `createIssue`
  with a parent linking in one call, adding an item already in the project, creating views on a
  user-owned project, copying the template from another account, a fine-grained token on a
  user-owned project, and re-closing an issue with a new reason.
