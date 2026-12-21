# GitHub Projects sync

Read this when intake question 12a is answered Yes, when `/harness-tune` turns sync on or off, or
when a scaffolded repo's `gh-sync.py` reports something you need to explain. It describes what the
scaffolded `.claude/scripts/gh-sync.py` does; the script's `--help` and its exit codes are the
contract.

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

The template project (owned by the skill's maintainer) has Status options Planned, Active,
Blocked, Pending, Done; Priority P0, P1, P2; text fields Task ID and Owner seat; and the views
Task board, Kanban, By phase, In progress, Blocked and pending, Done, Phases.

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

## Turning sync off

`/harness-tune`, dial 8. It asks whether to keep the map and whether to strip the markers from the
issues first (`gh-sync.py unlink --all`, default no), removes the flags, runs
`scaffold.py --prune gh_sync,gh_sync_ci` (a file is deleted only when it is exactly what the
scaffolder wrote; an edited one is reported as `CONFLICT` and left), deletes the config, the
outbox and the map unless kept, and re-renders the commands. It never touches GitHub unless the
user chose `unlink --all`, and it reminds the user to delete the CI secret themselves.

## Limits

- 100 sub-issues per parent: a phase with more tasks links the first 100 by code and reports
  `phase-overflow`.
- About 25 of the 5,000 hourly GraphQL points read a 200-task board. A run stops before writing
  when fewer than 200 points remain, and creates at most 400 issues per run.
- Milestones for phases are not in this version.
