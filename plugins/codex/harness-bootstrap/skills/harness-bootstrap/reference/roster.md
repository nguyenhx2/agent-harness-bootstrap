# Roster - which agents to field, and how to configure each one

Decides the formation ("đội hình") and each seat's configuration; the scaffolder copies the agent
bodies. Why the `model:`/`effort:` columns: [`cost-model.md`](cost-model.md). The roster appears 1:1
in the AGENTS.md roster and routing tables: no orphan seats, no unrouted work.

**What the roster is for.** The main session does the work at every tier, inside one repository
and one domain - auth and schema included. A single agent loop with skills matched or beat routing
work to writing seats in every case an external benchmark measured (CHANGELOG, 1.23.0), at a
fraction of the cost and wall time. So a code harness installs **one seat by default: the read-only
`reviewer`**, required on Guarded changes. This repo's own fold eval compared that roster with the
eight-seat one it replaced: 36 of 39 passes against 35 of 39, with the duties of the folded seats
moved into a command, a skill, a rule and the reviewer's brief
([results](https://github.com/nguyenhx2/agent-harness-bootstrap/blob/main/benchmark/results/fold-v1.24.0.md)).

**The team pack** (flag `team_pack`) is everything else, opt-in: `orchestrator`, `spec-guardian`,
`debugger`, `devops`, `ba-analyst`, `qa-test` (with `tests`), `data-modeler` (with `db`),
`merge-manager` (with `merge_gate`), and the dev agents you instantiate. Offer it for a mission that
spans several domains or repositories, or parallel work the user wants run by named seats. The eval
measured neither, so say that it is a preference, not a measured gain. A pack seat that writes is
dispatched only when the user names it or the `orchestrator` runs a mission.

## Purpose profiles - which seats a repo gets

One or more purpose flags (intake Q0); none means `purpose_code`.

| Purpose | Seats by default | With `team_pack` | Verification | What it never gets |
|---|---|---|---|---|
| `purpose_code` | `reviewer` (or `code-reviewer` + `security-reviewer` with `split_review`), + `db-engineer` / `db-seeder` (their own flags) | + `orchestrator`, `spec-guardian`, `debugger`, `devops`, `ba-analyst`, `qa-test` (`tests`), `data-modeler` (`db`), `merge-manager` (`merge_gate`), dev agent(s); the review gate is split unless `solo_review` | tests, code + security review, `/secret-scan` at the branch boundary | - |
| `purpose_research` | `researcher`, `checker` | + `orchestrator` | every claim traced to a source that says it; primary over secondary; dates current | unit tests, code or security review |
| `purpose_strategy` | `strategist`, `researcher` (evidence for the matrix), `checker` | + `orchestrator` | assumptions that flip the recommendation, genuinely distinct options, criteria fixed before scoring | unit tests, code or security review |
| `purpose_docs` | `writer`, `checker` | + `orchestrator` | accuracy against the source, links and anchors, one fact in one place, house style | unit tests, code or security review |

Purposes combine: `purpose_code` + `purpose_docs` adds `writer` and `checker`, which covers the
non-code deliverables while the code review gate keeps the code. **One `checker` serves every
non-code purpose** (one body section per purpose), so research + strategy + docs is four seats, not
seven. Code-only flags are refused without `purpose_code`.

## Where a folded seat's work went

A lean code harness has no seat for these duties and still does them. `scripts/check_roster.py`
fails when one loses its home.

| Seat (now `team_pack`) | What it did | Where that is in the lean harness |
|---|---|---|
| `spec-guardian` | Lock scope and criteria before code; check the diff against each criterion after; flag unrequested behaviour | `/spec-lock`, run by `/implement-fr` step 2; the reviewer's Criteria section, run by the spec check of `/review-changes`. `verify-plan.py` holds the review seat to that gate |
| `debugger` | Root cause with evidence before a fix | the `debug` skill, named by `/test` and `ci.md` |
| `devops` | Never edit CI to pass, deploy only through the gate, secrets and env files | `.claude/rules/ci.md`, loaded with pipeline files; `/deploy` |
| `ba-analyst` | Requirements inside `docs/`, nothing invented, changes logged | `/new-spec-section`, `docs-workflow.md`, the `spec-builder` skill |
| `qa-test` | Tests from the criteria, not from the code | `testing.md`, `/test`, `verify-plan.py` |
| `data-modeler` | Migration, dictionary and seed as one unit; stop on data loss | `data-model.md`, `/db-migration` |
| `<domain>-dev` | Knowing its module | the module's `CLAUDE.md` and the routing table |
| `orchestrator` | Restoring state, the attempt cap, recording gates, waiting for subagents | `/task-resume`, `task.py`, `/board-audit`, `/review-changes`, `AGENTS.md`. Decomposing a multi-domain mission and parallel worktrees have no lean home: that is what the pack is for |
| `merge-manager` | Serialized merges that drop nothing | the user merges; the Git section of `AGENTS.md` |

## The models

The `model:` column below takes these aliases. Prices and ids come from
[`assets/references/pricing.json`](../assets/references/pricing.json); the reasoning is in
[`cost-model.md`](cost-model.md). `fable` is on no seat: a human may field it for one hard,
multi-hour mission, never as a default.

<!-- pricing:begin roster -->
| Alias | Model id | Input / output $ per 1M | Context |
|---|---|---|---|
| `fable` | `claude-fable-5-2` | $8.00 / $40.00 | 1M |
| `opus` | `claude-opus-5-6` | $4.00 / $20.00 | 1M |
| `sonnet` | `claude-sonnet-5-6` | $2.00 / $10.00 | 1M |
| `haiku` | `claude-haiku-5-5` | from $0.10 / from $0.50 | 1M |
<!-- pricing:end -->

## The allocation table

Every seat carries `model:`, `effort:`, `tools:` and `maxTurns:`; `scaffold.py` refuses a seat
missing any of them.

| Agent | model | effort | tools | maxTurns | Why |
|---|---|---|---|---|---|
| `orchestrator` (pack) | `opus` | `high` | `Read, Grep, Glob, Bash, Write, Edit, Agent, AskUserQuestion, TaskCreate, TaskUpdate, TaskList, TaskOutput` | 60 | Opt-in: plans, decomposes and judges a mission across several domains or repositories, only when the user asks for it. Write/Edit is for the board only - it never does a seat's work |
| `debugger` (pack) | `opus` | `xhigh` | `Read, Grep, Glob, Bash` | 30 | Root-cause under incomplete information: the hardest, lowest-volume task, so the one seat on `xhigh`. Read-only: it diagnoses, the owner fixes |
| `code-reviewer` (`split_review`, or the pack) | `opus` | `high` | `Read, Grep, Glob, Bash` | 25 | The safety net. Read-only forever - a reviewer that edits has lost its independence |
| `security-reviewer` (`split_review`, or the pack) | `opus` | `high` | `Read, Grep, Glob, Bash` | 25 | Secrets/PII/authz gate. Read-only |
| `reviewer` (default for code) | `opus` | `high` | `Read, Grep, Glob, Bash` | 25 | The code, security and acceptance-criteria gate in one pass. Replaces the two seats above |
| `merge-manager` (pack, flag `merge_gate`) | `opus` | `medium` | `Read, Grep, Glob, Bash` | 20 | A gate checking a fixed list, so `medium`. The merge gate: [`roster-detail.md`](roster-detail.md) |
| `<domain>-dev` / `app-dev` (pack) | `sonnet` | `medium` | `Read, Write, Edit, Grep, Glob, Bash` | 60 | Implementation against locked criteria; a third attempt escalates effort ([`cost-model.md`](cost-model.md)). Raise to `high` or `xhigh` for a known-hard refactor, not by default |
| `frontend-ui-dev` (pack) | `sonnet` | `medium` | `Read, Write, Edit, Grep, Glob, Bash` | 60 | As above, scoped to UI |
| `data-modeler` (pack, `db`) | `sonnet` | `high` | `Read, Write, Edit, Grep, Glob, Bash` | 40 | Schema design follows the ERD; judgment is bounded by the data dictionary |
| `db-engineer` (`db_engineer`) | `sonnet` | `medium` | `Read, Write, Edit, Grep, Glob, Bash` | 40 | Operations, not design. Forward migrations only |
| `qa-test` (pack, `tests`) | `sonnet` | `medium` | `Read, Write, Edit, Grep, Glob, Bash` | 40 | Tests map to stated acceptance criteria - a settled contract, so `medium` suffices |
| `spec-guardian` (pack) | `sonnet` | `medium` | `Read, Grep, Glob` | 15 | Checks a diff against written criteria. Read-only, no Bash - it has nothing to run |
| `ba-analyst` (pack) | `sonnet` | `high` | `Read, Write, Edit, Grep, Glob` | 40 | Prose quality matters; writes only inside `docs/` |
| `devops` (pack) | `sonnet` | `medium` | `Read, Grep, Glob, Bash` | 40 | Pipelines and environments. Never edits CI to skip a check |
| `researcher` (`purpose_research`, `purpose_strategy` or `long`) | `sonnet` | `medium` | `Read, Write, Edit, Grep, Glob, WebSearch, WebFetch` | 40 | Cited synthesis under `docs/`; under `purpose_code` also evaluates libraries and providers against the constraints |
| `strategist` (`purpose_strategy` or `long`) | `opus` | `high` | `Read, Write, Edit, Grep, Glob` | 30 | Frames a decision, scores distinct options, writes the memo as a file. Judgment under incomplete information, hence `opus` |
| `writer` (`purpose_docs`) | `sonnet` | `medium` | `Read, Write, Edit, Grep, Glob` | 40 | Documentation from a stated source. Writing to a settled source is `medium` work |
| `checker` (any non-code purpose) | `opus` | `high` | `Read, Grep, Glob, WebFetch, WebSearch` | 25 | The non-code review gate: sources, red team, or docs accuracy. Read-only, like every reviewer |
| `history-tracker` | `haiku` | `low` | `Read, Grep, Glob, Bash` | 10 | Summarizes an append-only archive. High volume, no judgment |
| `db-seeder` | `haiku` | `low` | `Read, Write, Edit, Grep, Glob, Bash` | 15 | Runs a deterministic script against a schema. Synthetic data only, local/dev targets only |
| `<repo>-auditor` (audit mode) | `opus` | `high` | `Read, Grep, Glob, Bash` | 30 | Manual analysis that must catch what the scanners miss. Same role as a reviewer |
| `perf-reviewer` (audit mode) | `opus` | `high` | `Read, Grep, Glob, Bash` | 25 | As above, for performance |
| `sast-runner` (audit mode) | `haiku` | `low` | `Read, Grep, Glob, Bash` | 15 | Runs a pinned scanner suite and normalizes output. Explicitly never judges severity |

## Tiers - what to field

### Tier 0 - core (every `purpose_code` project, no exceptions)

The independent read-only review a Guarded change requires: one `reviewer`, or `code-reviewer` +
`security-reviewer` with `split_review`. The security **checklist** never disappears; it is
`.claude/review/security-review.md` for both shapes. Offer the split on a large codebase or a
regulated one: two passes with one lens each. The eval compared rosters under the merged reviewer
only, so nothing here measures the split against it.

### Tier 1 - the team pack (flag `team_pack`; decline by default)

The seats named above. With the pack, field at least one dev agent: every module has one owner.
`merge-manager` also needs `merge_gate` and the gate in `roster-detail.md`; without it the human
merges, which is the right default for almost every team.

### Tier 2 - conditional by stack

`db-engineer` (flag `db_engineer`) and `db-seeder` (flag `db_seeder`), when migrations and seeding
are real work; intake Q19 asks exactly this. With the pack: `frontend-ui-dev` (project has UI),
`data-modeler` (flag `db` alone), a shared-layer agent such as `llm-integration-dev` (an external
provider layer that *multiple* domains call - shared layers get an owner so ownership is
unambiguous), and one `<domain>-dev` per feature domain.

### Tier 3 - planning and audit (multi-week projects; flag `long`)

`strategist` + `researcher` (structured decisions feeding ADRs, with cited evidence) ·
`history-tracker` (curates the run archive written by the `agent-history` hook). The same pair is
the base of the strategy and research purposes. In a code repo they ship only with `long` (intake's
roster-shape question); a short project would pay for seats it never uses.

## Presets

Pick the closest, then adjust with the tiers.

- **S - script / CLI / library, or any one-domain app (1 seat).** `reviewer`. The default.
- **M - web/API app with a DB (1-4).** The same, `split_review` when two passes are worth the second
  dispatch, `db_engineer` / `db_seeder` as DB work grows.
- **L - AI product / multi-domain platform.** Preset M + the `long` flag (the planning pair +
  `history-tracker`). Offer `team_pack` here, with one dev agent per FR cluster and a shared
  provider-layer agent, when the user wants missions run across domains.

## Deriving the module map

The routing table lists every area with its paths and what to read first, on every roster: it is the
ownership map. With `team_pack` its owner column names a dev agent, derived as below; without the
pack, write the area and leave seats out - a row that sends work to a seat with no file is refused.

**Brownfield:** from the module mapping in the Inventory Report. Every module has exactly one owning
dev agent; every dev agent's scope names real paths that exist. Without the pack: every module has
exactly one row.

**Greenfield with specs:** cluster the FR list into feature domains - FRs sharing data entities, a
pipeline stage, or an external provider are one domain. One dev agent per cluster, scoped to the
*planned* module path (`src/lib/<domain>/`), so the first `/implement-fr` already has an owner.

**Greenfield with no specs:** one row for `src/` (with the pack, a single `app-dev` scoped to it),
split by domain once modules emerge. Never invent domain agents for code that does
not exist.

**When the specs carry a module axis** (`docs/specs/modules/<module>/` exists), the module's dev
agent (or, without the pack, its routing row) owns that folder as well as its code paths, and spec
questions about the module go there first. Its `description:` FR list (`FR-BLG-01`), the routing table and the folder name
use the same module code. A module folder with no owner is the same defect as a code module with
none.

Each module also gets its own `CLAUDE.md` (the `modules` list in `vars.json`): owner, scope, local
invariants and commands.

Rule of thumb: a dev agent owns something describable in one sentence ("the scoring engine"). More
than ~5 dev agents at bootstrap is speculative splitting; fewer than one per 2-3 FRs on a large
product produces a future grab-bag.

## Roster completeness check

Every seat of the Guarded gate is filled by exactly one agent. The table is the code flow; a
non-code flow is the brief, the main session drafting (with `researcher` / `strategist` / `writer`
on the roster), and `checker`. A seat is one the flow can call, not one every change passes
through:

| Flow step | Seat | Filled by |
|---|---|---|
| Lock scope + criteria | requirement gate | `/spec-lock` in the main session (`spec-guardian` with the pack) |
| Implement (per the chosen methodology) | owner | the main session, following the area's rules and module `CLAUDE.md` |
| Tests | quality | the main session, in the same change (or manual verification when testing was declined - say so) |
| Review diff + criteria | code gate | `reviewer` (or `code-reviewer`; `spec-guardian` takes the criteria with the pack) |
| Review secrets/data | security gate | `reviewer` (or `security-reviewer`) |
| Open PR/MR, CI | pipeline | the main session under `ci.md` (`devops` with the pack) |
| Failure diagnosis | root cause | the `debug` skill (`debugger` with the pack) |
| Decide + record | planning | `strategist`/`researcher` → ADR (or the user) |
| Route, supervise, record | control | the main session (the `orchestrator` only on a multi-domain mission the user opted into) |

With the pack, an intentionally unfilled seat is named in AGENTS.md with who covers it; an unnamed
one is a gate silently skipped.
