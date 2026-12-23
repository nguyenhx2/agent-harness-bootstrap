# Flows

**English** · [日本語](FLOWS.ja.md)

How the two skills work, in diagrams: `spec-builder` writes the requirements contract,
`harness-bootstrap` builds the machine that implements it. Each diagram is drawn from the source
(`SKILL.md`, `reference/`, `scripts/scaffold.py`, `assets/`), and the details sit in the prose or
table under it. Section 7 is a command reference rather than a diagram.

## Legend

**Violet is free, blue is billed.** A violet step is a script and costs no tokens; a blue one needs
a model. `harness-bootstrap` moves as much work as it can from blue to violet: its assets are real
files that `scaffold.py` copies, not prose for a model to retype.

```mermaid
flowchart LR
    D["Script: free"] ~~~ M["Model: billed"] ~~~ H["Human"] ~~~ G["Guardrail"] ~~~ A[/"File"/]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class D det
    class M mod
    class H hum
    class G gate
    class A art
```

Mermaid colours flowcharts only. The sequence diagrams in sections 4 and 5 carry the same meaning in
their notes.

## 1. Overall system flow - how the two skills relate

`spec-builder` answers *what must be true*. `harness-bootstrap` answers *who builds it, under which
guardrails, at what cost*. The fork is whether `docs/specs/` already holds a requirements set.

```mermaid
flowchart TD
    START(["Repo to make agent-ready"])
    Q{"Specs in docs/specs/?"}
    SB["spec-builder"]
    SPECS[/"Requirements contract"/]
    NOSPEC["Start in the main session"]
    HB["harness-bootstrap"]
    HARNESS[/"The harness"/]
    RUN["/task-resume"]

    START --> Q
    Q -->|"yes"| HB
    Q -->|"no, unsettled"| SB --> SPECS --> HB
    Q -->|"no, start coding"| NOSPEC --> HB
    HB --> HARNESS --> RUN

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class SB,HB,NOSPEC mod
    class START,Q hum
    class SPECS,HARNESS art
    class RUN det
```

- **Specs are not required.** Without them, `harness-bootstrap` fields a smaller roster: one
  `app-dev` and a registered task to split it once modules emerge.
- **Intake calls spec-builder for you.** When it finds no specs it invokes `spec-builder` through the
  `Skill` tool and passes the confirmed `purpose_*` flags, so the purpose is asked once across both
  skills, and a repo that ships no code gets spec-builder's light contract.
- **The dependency runs one way.** `spec-builder` writes into the docs tree `harness-bootstrap`
  creates. Once sections 03 and 05 are filled it also seeds `docs/requirements/PRD-FR-NN-*.md`,
  `docs/context/glossary.md` and `docs/context/business-rules.md`, which link back to the spec
  rather than copy it.

## 2. harness-bootstrap, end to end

Three stages: **decide** (model and user), **build** (mostly the scaffolder, for free) and
**verify** (scripts). The repo's purpose - code, research, strategy, docs, one or more - is the
first intake question and decides the roster and the verification, so a research repo is not handed
a test suite.

### 2a. Decide: mode, analysis, intake

```mermaid
flowchart TD
    START(["/harness-bootstrap"])
    MODE{"Which mode?"}
    UP["Update:<br/>/harness-update"]
    AU["Audit"]
    BF["Brownfield"]
    GF["Greenfield"]
    AN["Codebase analysis"]
    INV[/"Inventory Report"/]
    OK1{"User confirms?"}
    IN["Intake: purpose first"]
    SBK["spec-builder"]
    TT["Detect target tools"]
    PLAN{"Setup plan<br/>confirmed?"}
    NEXT(["Build - 2b"])

    START --> MODE
    MODE -->|"vars.json exists"| UP
    MODE -->|"agents never write"| AU
    MODE -->|"source exists"| BF
    MODE -->|"empty repo"| GF
    AU --> AN
    BF --> AN
    AN --> INV --> OK1
    OK1 -->|"corrections"| AN
    OK1 -->|"yes"| IN
    GF --> IN
    IN -.->|"no specs"| SBK -.-> IN
    IN -->|"code"| CI{"Q12b: stack gates?"}
    CI -->|"No (default)"| TT
    CI -->|"Local or CI"| STACK["Select stacks"] --> TT
    IN -->|"non-code"| TT
    TT --> PLAN
    PLAN -->|"changes"| IN
    PLAN -->|"yes"| NEXT

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class AN,IN,SBK,TT mod
    class CI,STACK,START,MODE,OK1,PLAN,UP,AU,BF,GF,NEXT hum
    class INV art
```

- **Mode is checked top to bottom; the first match wins.** An existing `vars.json` means update,
  never a re-bootstrap. If agents will never modify the source, it is audit however much code
  exists. Any source at all means brownfield.
- **The Inventory Report gates everything** in brownfield and audit. Its mapping tables - modules to
  dev agents, conventions to rules, risky operations to deny rules and hooks - parameterize every
  later step, and nothing is generated before the user confirms it.
- **Intake is short.** One pre-answered questionnaire, at most two `AskUserQuestion` calls, in the
  language the user writes in. Brownfield pre-fills every answer the code settles.
- **Target tools are ranked evidence.** Only `.claude/settings.json` with hooks, `.cursor/`'s own
  formats, `.codex/` config, `.agents/` hooks or rules and `.opencode/` are Strong; `CLAUDE.md` and `.claude/agents/` are Weak, and
  `AGENTS.md` alone proves nothing. The answer is stored as `target_*` flags, so
  `/harness-update` re-ports without asking again.

### 2b. Build: roster, scaffold, authoring

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 420}}}%%
flowchart TD
    ROSTER{"Which roster?"}
    SK["Skills, if asked"]
    OS["Detect the dev OS"]
    VARS[/"vars.json"/]
    DRY["scaffold.py --dry-run"]
    SC["scaffold.py"]
    ADDED[/"ADDED, UPDATED"/]
    KEPT[/"KEPT, YOURS"/]
    CONF[/"CONFLICT"/]
    MISS["Unresolved variable"]
    REC["Reconcile by hand"]
    GAP["Author judgment files"]
    WIRE["Seed the board"]

    ROSTER -->|"Code default"| LEAN["One read-only reviewer"] --> SK
    ROSTER -->|"split_review"| SPLIT["code-reviewer +<br/>security-reviewer"] --> SK
    ROSTER -->|"team_pack"| PACK["Add orchestrator,<br/>spec-guardian,<br/>dev agents<br/>and specialists"] --> SK
    ROSTER -->|"Non-code"| OTHER["Purpose-specific seats with checker"] --> SK
    SK --> OS --> PY["Detect Python"] --> VARS --> DRY --> SC
    SC --> ADDED
    SC --> KEPT
    SC --> CONF
    SC --> MERGED[/"MERGED"/] --> GAP
    DRY --> MISS
    SC -.->|"mixed_os"| LA["launcher.bash"]
    LA -->|"Git Bash (Windows)"| PS["PowerShell 5.1"]
    LA -->|"POSIX / WSL"| SH["Bash 3.2+"]
    MISS -->|"add it, re-run"| VARS
    CONF --> REC
    ADDED --> GAP
    KEPT --> GAP
    REC --> GAP
    GAP --> WIRE

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class ROSTER,LEAN,SPLIT,PACK,OTHER,SK,OS,REC,GAP,WIRE mod
    class DRY,SC,PY,LA,SH,PS det
    class MISS gate
    class VARS,ADDED,KEPT,CONF,MERGED art
```

| Step | What it decides |
|---|---|
| Roster | The purpose sets the base. Code: one read-only `reviewer`; the orchestrator, `spec-guardian`, dev agents and other specialists are the opt-in team pack. Research, strategy, docs: two or three seats with a `checker`. Every seat gets explicit `model`, `effort`, `tools` and `maxTurns`. |
| Skills | Runs only when the questionnaire asks. Each candidate's files are read; nothing installs without its own tick. `/skill-wire` maps a skill to a seat, `/new-skill` creates one when nothing fits. |
| Dev OS | Windows gets `.ps1` hooks, macOS and Linux `.sh`. Exactly one of the `windows` / `posix` flags. |
| `vars.json` | `vars` (names, commands, globs), `flags` and `modules` (one module `CLAUDE.md` each, 40 lines at most). Flags: the four `purpose_*`, then `ui`, `db`, `db_engineer`, `db_seeder`, `ai`, `audit`, `tdd`, `ddd`, `light`, `unit`, `e2e`, `tests`, `deploy_ask`, `long`, `team_pack`, `split_review`, `merge_gate`, `hooks_strict`, `terse`, `rtk`, `pr_cli`, `ci`, `ci_ts`, `ci_py`, `ci_go`, `ci_rust`, `ci_github`, `ci_gitlab`, `ci_deploy`, `target_cursor`, `target_codex`, `target_antigravity`, `target_opencode`. |
| Judgment files | What no template can know: the roster and routing tables in `AGENTS.md`, each dev agent's scope, `tech-stack.md`, `coding-standards.md`, `git-workflow.md`, the real deny commands in `settings.json`, `.env.example`. |
| Wiring | `master-plan.md` seeded (brownfield: Phase 1 from the analysis gap list), `AGENTS.md` as the entry point, `CLAUDE.md` as a thin `@AGENTS.md` import. |

**CONFLICT is a queue, not a failure.** The scaffolder never overwrites a file the user edited: it
lists those and exits 0, and each is kept, adapted or flagged by hand. A file nobody edited since the
scaffolder wrote it is replaced (`UPDATED`); `.claude/harness.json` is how it knows (3a). Only an
unresolved `{{VAR}}` stops the run, because a placeholder in a live rule matches nothing and fails
silently.

### 2c. Verify and ship

```mermaid
flowchart TD
    GATE{"Quality gate"}
    FIX["Fix the files"]
    HC["harness-check.py"]
    HK["Fire each hook"]
    SM["Smoke-test one task"]
    CI{"ci enabled?"}
    CI -->|"yes"| PROVE["gates.py prove"] --> OK{"Any gate RED or DEAD?"}
    OK -->|"yes"| RETRY["Report and fix"] --> PROVE
    OK -->|"no: name each SKIP"| SM
    CI -->|"no"| SM
    SM -.->|"on request"| CODE["/code-graph"]
    SM -.->|"spec workflow"| DOC["/docs-graph"]
    PORT["Port to other AI tools"]
    DONE(["Harness in place"])

    GATE -->|"a check fails"| FIX --> GATE
    GATE -->|"all green"| HC --> HK --> CI
    SM --> PORT --> DONE

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033

    class GATE gate
    class FIX mod
    class OK gate
    class RETRY mod
    class CI,PROVE,CODE,DOC,HC,HK,SM,PORT det
    class DONE hum
```

Every check is a real command with its output shown; a check that was not run is not passed.

| Check | Passes when |
|---|---|
| Quality gate | The `SKILL.md` checklist: seats filled once, rules path-scoped, no timestamps, all four guardrail layers, deny list fitted to the stack. |
| `harness-check.py` | Every seat, tier, route, hook, citation and skill link resolves. |
| Hooks | Each fires on this machine with a sample payload: a block exits 2, a pass exits 0. |
| Smoke test | One real task is registered, logged and resumed with `/task-resume`, and `board-check.py` exits 0. |
| Maps | Run `/code-graph` on demand for module boundaries and `/docs-graph` on demand for orphan IDs. Setup checks IDs with `docs-graph.py --check` only for a spec workflow. `harness-view scan` writes the wiring graph that Harness View shows; no agent reads it. |
| Port | Only for the recorded targets: `port.py --tool` with `cursor`, `codex`, `antigravity`, `opencode` or several. It prints what does not port. |

Q12b defaults to No, including express intake. With `ci`, choose TypeScript/JavaScript, Python,
Go or Rust presets plus secret scanning and SAST. Run locally with `/gates`, optionally also in
GitHub Actions or GitLab CI. Both use `.claude/gates.json`.

`/gates prove` checks each gate separately. A clean failure is RED. A clean pass followed by a
failure that identifies the planted defect is PROVEN. Missing the defect is DEAD. Fix a RED or DEAD
gate and prove it again. A SKIP (missing tool or project file) does not stop setup, but it is named
to the user as unproven. When you chose CI, its weekly run proves it there.

### 2d. Install, update and roll back Harness View

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 420}}}%%
flowchart TD
    GET{"Choose a download"}
    GET -->|"Windows"| WIN["Run the<br/>per-user installer"]
    GET -->|"All platforms"| ZIP["Extract the<br/>portable archive"]
    WIN --> RUN["Desktop app:<br/>harness-view-app<br/>CLI:<br/>harness-view"]
    ZIP --> RUN
    RUN --> CHECK["harness-view<br/>update --check"]
    CHECK --> OFFER{"Signed, newer,<br/>not withdrawn,<br/>for this platform?"}
    OFFER -->|"No"| KEEP["Keep current version"]
    OFFER -->|"User approves"| APPLY["harness-view<br/>update --apply"]
    APPLY --> VERIFY{"Signature, size,<br/>SHA-256, files<br/>and staged version<br/>all pass?"}
    VERIFY -->|"No"| KEEP
    VERIFY -->|"Yes"| SWAP["Replace app and CLI in place<br/>Keep portable mode"]
    SWAP -->|"Swap fails"| UNDO["Restore original files"]
    SWAP -->|"Success"| NEW["Updated app and CLI"]
    NEW -->|"On request"| BACK["harness-view<br/>update --rollback"]
    BACK --> VALID{"Previous copy<br/>kept and its<br/>SHA-256 matches?"}
    VALID -->|"No"| KEEP
    VALID -->|"Yes"| OLD["Swap the saved version back"]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class GET,WIN,ZIP,APPLY,BACK hum
    class CHECK,SWAP,UNDO,OLD det
    class OFFER,VERIFY,VALID gate
    class RUN,KEEP,NEW art
```

### Where each artifact comes from

The flowcharts are the procedure; the picture below is the *derivation*. Its upper part shows the
three sources of every generated file: the codebase, the specs or an intake answer. Its lower part
shows how the generated pieces hold each other in check.

<p align="center">
  <img src="assets/generation-and-constraint.svg" alt="Three sources decide what a harness holds: your code, the contract and your answers. They are written into one file, vars.json. scaffold.py copies real files and fills in the values. The AI writes only the rest: who owns what, and your project's own rules. You settle conflicts, because a file you edited is never replaced. The result is the agents, rules, commands, guards and permissions, scripts and the task board. Below, how the parts keep each other in check: the main session does the work, a reviewer that cannot edit checks it, the task board counts only recorded checks, and claims are checked against git and the board. Guards and permissions hold for all of them, the main session included." width="820">
</p>

- **The model authors only what cannot be templated:** the routing table, each dev agent's scope and
  the three project-specific rules. Everything else is a file copy.
- **No seat is trusted on its own.** The opt-in orchestrator plans and dispatches but cannot write outside `docs/` and
  `.claude/`. Reviewers gate but hold no `Edit` or `Write`. The board records only what the session
  log can prove. The hooks bind every agent, including the one dispatching them.

## 3. The scaffolder in detail

`scripts/scaffold.py` is stdlib-only and makes the skill cheap: it copies real asset files instead of
asking a model to regenerate them. It is all violet apart from the yellow stops where it refuses to
guess.

### 3a. Each manifest entry

```mermaid
flowchart TD
    START(["scaffold.py"])
    VAL{"Flag set valid?"}
    BAD["exit 1, nothing written"]
    NEXT["For each manifest entry"]
    FIL{"Flags match?"}
    SKIP[/"SKIPPED"/]
    OFF[/"DISABLED"/]
    REN["Resolve blocks,<br/>substitute vars"]
    EX{"Destination exists?"}
    ADD[/"ADDED"/]
    KEPT[/"KEPT"/]
    CON[/"CONFLICT"/]
    MER[/"MERGED"/]

    START --> J{"Pending journal?"}
    J -->|"yes"| R["--recover"] --> START
    J -->|"no"| VAL
    VAL -->|"no"| BAD
    VAL -->|"yes"| NEXT --> FIL
    FIL -->|"no"| SKIP
    FIL -->|"toggled off"| OFF
    FIL -->|"yes"| REN --> EX
    EX -->|"no"| ADD
    EX -->|"identical"| KEPT
    EX -->|"differs"| REC{"Edited since written?"}
    REC -->|"no"| UPD[/"UPDATED"/]
    REC -->|"yes, nothing new"| YRS[/"YOURS"/]
    REC -->|"yes, or no record"| CON
    EX -->|"settings.json"| MER
    REN -.->|"New graph-stale"| PARK["disabled/hooks/"] --> LED["disabled.json"]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class J,R,VAL,NEXT,FIL,REN,EX,REC det
    class START hum
    class BAD gate
    class PARK,LED,SKIP,OFF,ADD,KEPT,UPD,YRS,CON,MER art
```

| Outcome | Meaning |
|---|---|
| Flag set invalid | An unknown flag, not exactly one OS flag, a contradiction, or a code-only flag without `purpose_code`. Each problem is printed. |
| `SKIPPED` | The entry's `when` (all), `when_any` (any) or `when_not` (none) flags are not met - for example `frontend.md` without `ui`. |
| `DISABLED` | Listed in `.claude/disabled.json` by `/harness-toggle`; never brought back by a re-run. |
| Resolve, substitute | `{{#IF_X}}` blocks are kept when flag X is set, `{{^IF_X}}` when it is not; then `{{VAR}}` is filled from `vars`, in the destination path too. A missing key is recorded, not blanked. |
| `ADDED` / `KEPT` | Did not exist, so it is queued to write / already byte-identical, so it is left alone. |
| `UPDATED` | Differs from the new text and still matches the hash recorded in `.claude/harness.json`: nobody edited it, so it gets the new text. |
| `YOURS` | Edited, and this version ships the same text as the one that wrote it: nothing to merge. |
| `CONFLICT` | Edited, or there is no record of what was written: not replaced unless `--force`. |
| `MERGED` | Hook registrations only (`settings.json`, and the ones parked in `disabled.json`): missing ones this version ships are added, and a relative path an older version wrote is made to start from the project root. Nothing is removed. |

Before the loop it derives what follows from the flags: no purpose means `purpose_code`, any non-code
purpose adds `checker`, and the detected interpreter fills `{{PY}}`. With `mixed_os`, the launcher selects the hook at runtime.

**The record.** Each run writes `.claude/harness.json`: per skill, its version, the flags it ran with,
and the path and SHA-256 (line endings normalised) of every file it wrote. Commit it. It has no
timestamp and its keys are sorted. If a merge breaks it, the run says so, treats every difference as
an edit, and leaves the file alone until you delete or repair it. A skill older than the one that
wrote the record refuses to run: update the skill. A recorded file that you deleted comes back as
`RESTORED`; use `/harness-toggle` to keep a control off.

**A harness from before 2.0 has no record.** The scaffolder compares its files with what 1.25.0 would
have written from the same `vars.json` instead. So make the first run with `vars.json` unchanged, and
change values after it. Otherwise each file with an old value is a `CONFLICT`, and the run names the
values that differ.

**A roster change is whole or nothing.** Adding or pruning `team_pack` or `split_review` is first
tried on a copy, and `harness-check.py` runs there. If it finds a file that would name a seat that is
not installed, nothing is written, the exit code is 1, and the run lists what to resolve with the
command for each.

### 3b. End of the run

```mermaid
flowchart TD
    DONE["Manifest done"]
    MOD["Render module CLAUDE.md"]
    MISS{"Unresolved variable?"}
    FAIL["exit 1, nothing written"]
    WR["Stage files"]
    COH{"Harness coherent?"}
    BAD["exit 1, file and line"]
    OK(["exit 0"])

    DONE --> MOD --> MISS
    MISS -->|"yes"| FAIL
    MISS -->|"no"| WR --> AP["Journal and apply"] -->|"success"| COH
    AP -->|"write failure"| RB["Roll back"]
    AP -->|"interrupted"| RE["--recover"] --> RB
    COH -->|"no"| BAD
    COH -->|"yes"| OK

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033

    class DONE,MOD,MISS,WR,AP,RE,RB,COH,OK det
    class FAIL,BAD gate
```

`--recover` puts every file back as it was before the interrupted run. A file changed since then stays
as it is, and the version from before the run goes beside it as `<name>.orig`. It refuses a journal
that names a path outside the repository or inside `.git`.

"Coherent" means three checks pass: no more than one seat holds the `Agent` tool, every control that
was installed is wired, and `harness-check.py --stage scaffold` resolves every link. A missing
manifest or asset exits 2.

The scaffolder refuses three things on purpose:

- **It never overwrites an edit.** On a brownfield repo a differing file is usually something a human
  wrote, and without a record that says otherwise it is treated as one.
  `--force` exists for files you have decided to replace.
- **It never writes a placeholder.** A literal `{{DB_RESET_CMD}}` in a deny rule would match nothing.
  When one is unresolved, nothing at all is written, so a failed run cannot leave a half-built
  harness.
- **It never ships an incoherent harness.** Each refusal names the file and line to fix.

Re-running on an unchanged repo is idempotent: everything comes back `KEPT`.

## 4. One feature, end to end through the generated harness

<p align="center">
  <img src="assets/task-flow.svg" alt="You ask for a change. Its size decides the effort: a small edit goes straight to the work, and risky work, or work you want tracked, gets a task with criteria. The main session does the work with the rules of the files it touches. verify-plan.py reads the change and names the tests and reviews it needs. A risky change always gets an independent, read-only review; its findings go back to the work, for two rounds at most. You merge. On the way guards check each file read, edit and shell command, and the task board keeps the steps and results of a task on disk." width="830">
</p>

### 4a. Pick the tier first

The main session does the work at every tier, inside one repository and one domain - auth and schema
included. The tier table in the generated `AGENTS.md` decides, before anything is written, how much
checking a request gets.

```mermaid
flowchart TD
    REQ(["A request"])
    T{"What does it touch?"}
    IN["Inline"]
    DI["Direct"]
    ST["Standard"]
    GU["Guarded"]
    WORK["Main session does the work"]
    GATE["Tests + independent review, required"]

    REQ --> T
    T -->|"small, seen whole"| IN
    T -->|"one module"| DI
    T -->|"one domain"| ST
    T -->|"schema, auth, money, contract, migration, deploy, PII"| GU
    IN --> WORK
    DI --> WORK
    ST --> WORK
    GU --> WORK
    WORK -.->|"Guarded only"| GATE

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033

    class REQ,T hum
    class IN,DI,ST,WORK mod
    class GU,GATE gate
```

| Tier | The change | What it adds |
|---|---|---|
| Inline | A question, a lookup, a small edit seen whole | One check of the thing changed |
| Direct | One module, reversible | Prove each criterion yourself and say how |
| Standard | One domain, several files, or an FR behind it | The tests over what changed (a hand check without a suite); a task file only if the work must survive compaction |
| Guarded | Schema, auth, money, a public contract, a migration, a deploy, personal data | The gate below - required, never skipped |

A heavier tier than the change needs is a defect, not caution; a lighter one for a Guarded change is
the failure the table exists to prevent.

A subagent is dispatched by default only for three things: the independent read-only reviewer
(required on a Guarded change, or on request), a large read that returns a summary, and independent
parallel batches. The main session waits for every dispatch and checks its result before the final
answer. A seat that can write (the dev agents, `qa-test`, `ba-analyst`, `data-modeler`, `writer`)
still ships, but runs only when the user names it. `guard-agent-spawn` refuses such a dispatch unless
the prompt carries a `TASK-NNN` or `TIER: direct` / `TIER: standard`; the `orchestrator` is exempt,
since it registers the tasks.

The `orchestrator` is opt-in (the `team_pack` flag): it runs only when the user asks for it, for a
mission across several domains or repositories. No tier routes to it.

The rest of this section is the **Guarded** gate for code, split into three sequences. The roster
shown is the team pack with two reviewers (`team_pack`, `split_review` and `tests` set). On the default roster the only
seat is `reviewer`: it takes the place of the two reviewers and of `spec-guardian` after the code, the
main session locks the criteria with `/spec-lock`, writes the tests, and finds a root cause with the
`root-cause` skill.

### 4b. Register the task and lock the contract

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant Main as main session
    participant Board as task board
    participant Spec as spec-guardian (team_pack)

    User->>Main: /implement-fr FR-07
    alt Lean default
        Main->>Main: /spec-lock FR-07 - Lock scope and acceptance criteria
    else Optional team_pack
        Main->>Spec: Lock scope and criteria
        Note over Spec: Read-only, no Bash
        Spec-->>Main: Contract locked, or drift
    end
    Note over Main: Stop if criteria are missing or untestable
    Main->>Board: /new-task - status Planned
    Main->>Board: task.py move - Active
```

- `task.py` is the only way a status moves. It writes the task file's frontmatter, its folder and
  its master-plan row together and reads the row back. `guard-board` blocks a hand edit of a row.
- `spec-guardian` runs once per FR, before any code. The FR must be `Confirmed` in
  `docs/specs/index.json`.

### 4c. Build on a branch

```mermaid
sequenceDiagram
    autonumber
    participant Main as main session
    participant Plan as verify-plan.py
    participant Hooks as hooks
    participant Board as task board

    Note over Main: Read the module CLAUDE.md, design first
    opt Delegation with team_pack
        Note over Main: Assign module work to a dev agent
    end
    Main->>Hooks: Edit / Write
    Hooks-->>Main: Allowed - exit 0
    Main->>Hooks: git commit on main
    Hooks-->>Main: BLOCKED - exit 2
    Main->>Hooks: Branch, then commit
    Hooks-->>Main: Message valid - exit 0
    Main->>Plan: /test on this diff
    Plan-->>Main: Affected tests or full suite with reason
    Note over Main: Guarded requires the full suite
    opt Without team_pack
        Main->>Main: /spec-lock FR-07 - Check the diff against each criterion
    end
    Main->>Board: task.py checkpoint
```

| Hook | Event | Does |
|---|---|---|
| `protect-adr`, `protect-secrets`, `guard-board` | PreToolUse, edits | Block an edit to an Accepted ADR, a secret file, a board row |
| `guard-main-commit` | PreToolUse, Bash | Blocks a commit on the default branch |
| `check-commit-msg` | PreToolUse, Bash | Enforces Conventional Commits |
| `specs-reminder`, `graph-stale` (opt-in) | PostToolUse | Remind about specs; name a cross-module import the boundary map does not list |

A hook that blocks you is a rule you were about to break; never route around it with a shell
equivalent. The routing table names the owner of the area: the main session reads that module's
`CLAUDE.md` and the rules for its paths, states the design in the task file, and ships the tests
with the code. Use the stack command, then `test_map`, then the code map to select tests.
Unmapped paths, more than three modules or Guarded work require the full suite.

### 4d. Gate once, then hand over

```mermaid
sequenceDiagram
    autonumber
    participant Main as main session
    participant Plan as verify-plan.py
    participant Rev as Read-only review
    participant Board as task board
    actor Human

    Main->>Plan: Gates for this diff?
    Plan-->>Main: Required or skipped
    Note over Main: /secret-scan, always
    Note over Main: Cite green HEAD or run full suite
    alt Default reviewer
        Main->>Rev: reviewer - Code, security and criteria
    else split_review
        Main->>Rev: code-reviewer + security-reviewer
    else team_pack
        Main->>Rev: Two reviewers with split_review
        Main->>Rev: spec-guardian - Check the linked FR
    end
    Note over Rev: Read .claude/review/ before the diff
    Rev-->>Main: Pass or findings
    Note over Main,Rev: Two rounds at most
    Main->>Board: task.py gate
    Main->>Human: Reviewed PR, evidence map
    Note over Human: The human merges
```

- **The gate runs once, on the branch, at the pull-request boundary** - not after each step. A
  reviewer per step re-reads the same files and reports the same findings each time.
- **What runs is decided by the diff.** `verify-plan.py` prints each gate as required or skipped
  with the reason; a docs-only change needs the secret scan and nothing else. The verification
  ledger skips a gate that passed on these exact bytes and narrows one whose files changed.
- **The independent review is required on a Guarded change.** `/review-changes` is never skipped
  for one, however small; `/db-migration` ends in the same gate.
- **`guard-agent-spawn` enforces it at dispatch time.** It refuses a re-run on content that passed,
  a third review round, an identical brief, and a dispatch past the task's budget
  (`dispatch_budget`, default 24).
- **Reviewers cannot edit.** Neither holds `Edit` or `Write`; a reviewer that edits has become a dev
  agent. The second round covers only the fix delta and only blocker and should-fix findings; what
  remains goes to the user.
- **A gate counts only when its row exists.** `task.py gate` writes the ledger line and the
  session-log row in one step. "All gates green" over a log with no reviewer rows is the classic
  failure.
- **Nothing in this flow merges on its own.** `/review-changes` does not merge and does not deploy.
  The human merges; with the `merge_gate` flag, the optional `merge-manager` seat does, one pull
  request at a time against the live mainline tip.
- **A mission across several domains or repositories** is where the opt-in `orchestrator` comes in:
  it scans the board at session start (`task.py resume`, `task.py check`), plans and dispatches the
  seats, and records state in `docs/tasks/`. It never merges either.

**Cost:** the reviewers and the debugger are Opus seats; the dev agents, `qa-test` and
`spec-guardian` are Sonnet; the mechanical seats (`history-tracker`, `db-seeder`) are Haiku at
`low` effort. The hooks are shell scripts and cost nothing, and they are the only participant that
can say no.

## 5. spec-builder

Same shape, different contract: read what the user brought, ask only what a human knows, let the
script lay down the sections, then spend tokens on content. **Nothing is invented**: an unstated
requirement becomes an assumption (`AS-nn`) or an open issue (`OI-nn`) with an owner, because a
plausible invented requirement gets estimated, built, and discovered in UAT.

### 5a. Read, ask, confirm the FR list

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant SB as spec-builder
    participant Route as route_sources.py
    participant Specs as docs/specs/

    User->>SB: Notes, PRD, transcript, code
    SB->>Route: Pick a reader per source
    Route-->>SB: Plan, or UNREADABLE
    SB->>User: Show the reading plan
    SB->>SB: ingest.py reads available sources
    SB->>Specs: Record unreadable sources in section 11
    Specs-->>SB: Previous answers from .elicitation.json
    SB->>User: Ask only unresolved questions
    User-->>SB: Answers
    SB->>Specs: Update .elicitation.json
    SB->>User: FRs, priorities, roles, issues and sections
    User-->>SB: Confirm or correct
    opt Full contract
        SB->>Specs: .sections.json with reasons
    end
```

- The read plan is shown to the user first. An unreadable source becomes an `OI-nn` with the fix.
- Questions cover what code cannot settle: priorities, permission scope, NFR targets, volumes,
  security posture, output language. Anything unanswered becomes `AS-nn` or `OI-nn`.
- **One gate, before scaffolding:** the FR list with proposed MoSCoW priorities, the roles,
  the open issues, and which optional sections the material justifies. Every later section derives
  from this list.

### 5b. Scaffold, fill, check

```mermaid
sequenceDiagram
    autonumber
    participant SB as spec-builder
    participant Scaffold as scaffold.py
    participant Specs as docs/specs/
    participant Check as spec-check.py

    SB->>Scaffold: vars.json and section flags
    Note over Scaffold: Dry run first
    Note over Scaffold: Plan, validate, stage
    Note over Scaffold: Journal each move
    opt Interrupted apply
        SB->>Scaffold: --recover
        Scaffold->>Specs: Restore originals
        SB->>Scaffold: Retry
    end
    alt Code project
        Scaffold->>Specs: Core and selected sections
    else Light contract
        Scaffold->>Specs: README, 05, 11, 13
    end
    Scaffold-->>SB: ADDED / KEPT / CONFLICT
    SB->>Specs: Fill sections and check links
    SB->>Check: spec-check.py --write
    Check->>Specs: confirmation.md and index.json with FR hashes
    Check-->>SB: Fix failures and assess warnings
    Note over SB: Traceability check
```

| Step | Detail |
|---|---|
| Scaffold | For a full contract, the core (README, 01, 03, 05, 07, 11, 13) always, plus up to 8 optional sections the gate selected. It refuses without `.sections.json` or when it contradicts the flags. Flat, or per module with `--module`. |
| Light contract | A repo whose product is not code (research, strategy, docs) gets README, 05, 11 and 13 only, each item an `FR-nn` with `Done when` criteria. The same `purpose_*` flags as harness-bootstrap pick it. |
| Fill | Keep 05, 07 and 12 in the main session when present. For large sources, independent sections may run in parallel after 05 is confirmed. Check their IDs and links against 05. 05: observable FRs, each with a negative acceptance case. 07: security NFRs, never "TBD". 12: every FR gets Yes, Partial or No. |
| `spec-check.py` | Unique IDs, checkable criteria on every live FR, owned open issues, derived files in step. Writes `confirmation.md` (for the product owner) and `index.json` (for agents). |
| Traceability | Selected sections are checked against each other: every FR in 05 appears in 12, every screen in 10 names an FR, every component in 10 has a `DS-nn` row in 14, and every role and entity in 06 exists in 03 and 08. |

### 5c. Confirm and hand over

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant SB as spec-builder
    participant Specs as docs/specs/
    participant HB as harness-bootstrap

    alt Markdown
        SB->>User: confirmation.md
        User-->>SB: yes / no / change per FR
    else HTML
        SB->>User: confirmation.html
        User-->>SB: Reply block
        SB->>Specs: --replies updates confirmation.md
    end
    SB->>Specs: Rebuild with --write, keeping replies
    opt Change requested
        SB->>Specs: /spec-ingest then check impact
    end
    SB->>Specs: Mark only yes as Confirmed and log revisions
    opt Full docs workspace with 03 and 05
        SB->>Specs: Seed PRDs, glossary and business rules
    end
    SB-->>HB: Offer FR_LIST and GLOSSARY_SEED
```

Use `spec-check.py --write --html` for a standalone form and `--lang ja` for Japanese.
Markdown remains the reply record. Review open issues and assumptions with the owner before handoff.

### 5d. Maintain the contract

```mermaid
flowchart TD
    A["New source"] --> B["/spec-ingest"] --> C["spec-check.py --impact REF"]
    C --> D["Affected FRs, criteria, tasks and tests"]
    E["Invalid source"] --> F["/spec-retract"] --> G["Flag gaps and block affected tasks"]
    H["Done task for a confirmed FR"] --> I["spec-check.py --evidence"]
    I --> J["Check each criterion against tests or task evidence"]
    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class A,D,E,H art
    class B,F,G mod
    class C,I,J det
```

## 6. Context loading - why the harness is cheap

This is the mechanic behind the figures in `benchmark/RESULTS.md`. A rule in `.claude/rules/` with
**no `paths:` frontmatter** loads at launch into every session of every agent. It is rent, not a
one-time cost. With `paths:`, it loads only when Claude touches a matching file.

```mermaid
flowchart LR
    CM[/"CLAUDE.md, AGENTS.md"/]
    UR[/"Unconditional rules"/]
    REV[/".claude/review/"/] -->|"reviewer reads"| W
    BODY[/"The agent's body"/]
    SCH[/"Tool schemas"/]
    T{"File touched"}
    PR[/"Path-scoped rules"/]
    MC[/"Module CLAUDE.md"/]
    AS[/"assets/ templates"/]
    W["Context window"]

    CM --> W
    UR --> W
    DESC[/"Visible descriptions"/] --> W
    BODY -->|"on spawn"| W
    SCH --> W
    T -->|"glob matches"| PR --> W
    T -->|"inside a module"| MC --> W
    AS -.->|"never"| W

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class W mod
    class CM,UR,DESC,SCH,REV,PR,MC,BODY,AS,T art
```

`measure_context.py` counts the contract, unscoped rules and visible agent, command and skill descriptions at startup. It measures matching rules and nested instructions separately on first touch. Tool schemas and spawned agent bodies fall outside those totals.

| Rule | Loads | Ships with |
|---|---|---|
| `00-overview`, `agent-guardrails`, `task-tracking`, `model-policy`, `conventional-commits` | Always | Every harness |
| `ai-governance` | Always | `ai` |
| `output-style` | Always | `terse` |
| `code-quality`, `performance`, `security-privacy` | Source files | Code repos |
| `testing` | Tests and source | `tests` |
| `frontend` | UI files | `ui` |
| `data-model` | Schema and migration files | `db` |
| `ddd` | Source files | `ddd` |
| `ip-compliance` | Dependency manifests | Code repos |
| `docs-workflow` | `docs/**` | Every harness |
| `model-tiers` | `.claude/agents/**`, `settings.json` | Every harness |

`conventional-commits` stays unconditional because it governs commit messages, not files - no glob
can scope it. `model-policy` decides what may be sent where before any file is touched.

7 unconditional rules, eleven path-scoped ones: **67% of the rule content is kept out of the default
session**, so the database agent no longer carries the frontend rules and the UI agent no longer
carries the migration rules.

The three source rules hold only what an author needs while writing. The full checklists are in
`.claude/review/` (`code-quality-review.md`, `security-review.md`, `performance-review.md`): nothing
loads them on its own, and `reviewer`, `code-reviewer` and `security-reviewer` read them before the diff.

Three more levers:

- **Module guidance lives in the module.** A module's own `CLAUDE.md` (40 lines at most: owner,
  scope, invariants, commands) loads only when Claude reads files there.
- **Every tool costs on every request.** Each tool in an agent's `tools:` list ships its JSON schema
  with each call. Omitting `tools:` inherits every tool, including every MCP server on the machine,
  and the quality gate treats that as a bug.
- **No timestamps.** The always-loaded band is prompt-cache prefix content, so one
  `Generated: <date>` line cold-misses that agent's cache on every run.

## 7. Delivery commands, command by command

The commands the main session runs while building the product. Commands that adjust
the harness itself are in [`TUNING.md`](TUNING.md).

```mermaid
flowchart LR
    P["Plan"] --> B["Build"] --> G["Gate"] --> S["Ship"] --> K["Keep memory"]

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033

    class P,B,K mod
    class G gate
    class S hum
```

| Stage | Commands |
|---|---|
| Plan | `/new-task`, `/new-adr`, `/new-spec-section`, `/scaffold-feature`, `/brainstorm` |
| Build | `/implement-fr`, `/db-migration`, `/seed-db` |
| Gate | `/gates`, `/secret-scan`, `/test`, `/review-changes` |
| Ship | `/deploy` - typed by a human only |
| Keep memory | `/sync-context`, `/task-resume` |
| Audit mode only | `/security-scan`, `/triage-findings` |

### Registering and planning work

#### `/new-task <short-title>`

Registers a task - only for work the user agreed to. It first asks whether the work was requested
and is bigger than the paperwork: a typo, a rename or a step inside registered work is not a task,
and something noticed along the way is a finding to report. Refusing is a normal outcome. Unless the
user's message already asked for it, it proposes the task with `AskUserQuestion` and creates it only
on a yes.

`task.py new` does the rest in one step: allocates the next `TASK-NNN` across `active/`, `pending/`
and `done/`, fills `docs/templates/TASK.md` with `status: Planned`, adds and reads back the board
row, and logs the first session-log row. `--requested-by` records what was asked for, and at least
two observable criteria are required. With `--fr` it links an FR and refreshes
`docs/specs/index.json`. If a code graph exists, it adds a "Relevant modules" blast-radius line.

**Writes:** the task file, a master-plan row, the first session-log row. **Refuses:** a task nobody
asked for, a reused number, fewer than two criteria, no title. **Ships:** always.

#### `/new-adr <decision-title>`

Creates `ADR-NNN` from `docs/templates/ADR.md`: context, decision, options, consequences - including
the negative ones ("an ADR with no downside recorded is an advertisement"). Leaves `status:
Proposed`; only the user accepts it.

**Writes:** the ADR and its index row. **Refuses:** any language but English; editing an Accepted
ADR, which `protect-adr` blocks - a change of mind is a new ADR that supersedes it. **Ships:**
always.

#### `/new-spec-section <section-number-or-name>`

Scaffolds a spec section in the project's BA structure, written by the main session inside `docs/`
(by `ba-analyst` with the team pack). With no argument
it lists the missing sections and asks. Every FR gets an ID, acceptance criteria and a use case.

**Writes:** the section, a revision-history row. **Refuses:** inventing a requirement - an
unanswered question is recorded as open, because "a fabricated requirement is worse than a missing
one"; a parallel numbering scheme. **Ships:** `purpose_code`.

#### `/scaffold-feature <feature-slug>`

Creates a feature's skeleton per `coding-standards.md` - entry point (validation and delegation
only), library module (the logic, testable without transport), UI component from existing
primitives, and a failing test naming its acceptance criterion. Structure only, no behaviour.

**Writes:** the skeleton; a routing-table row if the domain has no owner. **Refuses:** writing the
business logic; no slug. **Ships:** `purpose_code`.

### Implementing

#### `/spec-lock <FR-NN | TASK-NNN>`

Run by the main session, with nothing dispatched. Before the first edit it writes the scope, every
acceptance criterion as an observable check, and the business rules. After the change it reports each
criterion as `met`, `not met` or `drifted`, with evidence, and flags behaviour no requirement asked
for. `/implement-fr` runs it at step 2.

**Writes:** nothing. **Refuses:** an FR with no observable criteria. **Ships:** `purpose_code`.

#### `/implement-fr <FR-id>`

The Guarded gate of section 4, for one FR, run by the main session. If the work turns out to be
Direct, it says so and does it at that tier. With no argument it lists the FRs that are Confirmed, decided yes, and have
no open issues or task, and asks.

1. Reads the FR's entry in `docs/specs/index.json` and only its block. **Stops unless it says
   `Confirmed` and `yes`.**
2. `/spec-lock` (`spec-guardian` with the team pack) locks scope and criteria; an FR with no
   observable criteria stops here.
3. Registers via `/new-task`, moves it to Active, and implements in the main
   session. The routing table names the area owner; that seat is dispatched only if the user asked.
4. Design pass in the task file, then code: test-first under TDD, tests in the same change under
   DDD, a hand-verification note per criterion where there is no suite.
5. Once the whole FR is done, `/review-changes TASK-NNN` once.
6. Closes with an evidence map - one line per `AC-nn.n` naming the test, command or screen - and the
   checkpoint.

**Writes:** session-log rows, the checkpoint, the code (in the main session). **Refuses:** an FR that
is not Confirmed; deploying; skipping the review gate, even under Lightweight; a criterion with no
evidence. **Ships:** `purpose_code`.

#### `/db-migration <migration-name>`

Diffs the schema against the data model in `docs/specs/` (updating the ERD and data dictionary if the
design is new), generates the migration against the **local development database only**, and reviews
the SQL before applying it.

**Writes:** the migration, ERD and dictionary updates, the seed script, a `tool-changelog.md` entry.
**Refuses:** any shared, staging or production database - out of scope entirely; auto-applying a
`DROP` of populated data, a `NOT NULL` without a default, or a destructive type change ("generated
does not mean safe"). **Ships:** `db`.

#### `/seed-db`

Dispatches `db-seeder` to fill the local database with deterministic synthetic data per the ERD:
fixed seeds, upserts, row counts verified per table.

**Writes:** rows in the local database. **Refuses:** any target but local or development; real or
production data. **Ships:** `db` and `db_seeder`.

### Quality gates

#### `/gates`

With `ci`, run the configured gates locally. `/gates changed <ref>` filters by changed paths.
Use `/gates prove` after a configuration change (section 2c).

#### `/test`

Runs lint and the tests `verify-plan.py` maps to this change: the stack's own affected-test command, a
`test_map` in `.claude/verify-map.json`, or the code map. A path nothing maps, a Guarded change or more
than three modules gets the full suite, and the plan says why. A green run already logged at
HEAD is cited, not repeated. End-to-end runs only for the flows the plan names. A test that makes a
real network call fails even when it passes. Reports coverage against the target and maps each
failure to its owning agent and criterion.

**Writes:** a session-log row; on a green full suite, `task.py checkpoint --green` records the
commit. **Refuses:** editing a test to make it pass. **Ships:** `tests`.

#### `/review-changes`

The review gate on the current diff, optionally for a `TASK-NNN`.

1. `verify-plan.py --base <default branch>` reads the three-dot diff and prints each gate as
   required or skipped, with the reason. A gate that passed on these bytes is cited from the ledger;
   one whose files changed is narrowed to them.
2. `/secret-scan` first - any real secret is a blocker.
3. Only the required seats, in parallel: `reviewer`, or `code-reviewer` and `security-reviewer`
   under `split_review`; the linked FR, criterion by criterion, by the same reviewer
   (`spec-guardian` with the team pack); `checker` for changed non-code claims.
4. CI must be green in a terminal state - pending never counts.
5. Findings by severity: blocker, should-fix, suggestion. Each gate is recorded with `task.py gate`.
6. Two rounds at most; the second covers only the fix delta. What remains goes to the user.

| Gate | Required when the diff touches |
|---|---|
| Secret scan | Always |
| Spec validation | `docs/specs/` |
| Code review | Code, tests, schema, dependencies, infrastructure |
| Security review | Auth, secrets, input parsing, data handling, dependencies, hooks |
| Tests | Behaviour - the affected tests while working, the full suite at the pull request |
| End-to-end | A flow named in `.claude/verify-map.json` |
| Content check | Prose whose claims changed |

**Writes:** a ledger line and session-log row per gate. **Refuses:** merging or deploying -
"reviewing is not approving." **Ships:** always.

#### `/secret-scan`

Scans `git diff` plus staged changes for credential patterns (`sk-`, `AKIA`, `AIza`, `ghp_`,
`glpat-`, `xox`, JWTs, private-key headers, hardcoded `password=` and similar), forbidden files
(`.env*` except `.env.example`, `*.pem`, `*.key`, `*.tfvars`, service-account JSON), real-looking
personal data in fixtures, and secrets in CI config, lockfiles, docs and comments.

**Writes:** nothing - it reports `file:line` and the pattern type. **Refuses:** printing the value,
even truncated; proceeding until the value is out of the diff *and* rotated. **Ships:** always.

### Release

#### `/deploy`

The one command with `disable-model-invocation: true`: only a human typing `/deploy` runs it. It
refuses, naming the reason, unless the PR is approved and merged, CI is green in a terminal state,
every environment variable is present at the target (checked, never read), and migrations are clean.
Then: forward migrations, deploy from the merged commit, verify the health endpoint - "deployed is
not the same as healthy."

**Writes:** a `tool-changelog.md` entry. **Refuses:** any unmet precondition; retrying or fixing
forward without the user - on failure it rolls back and stops. **Ships:** `purpose_code`. Deploy
rights default to human-only in `permissions.deny` until `/harness-tune` moves them.

The file's own `allowed-tools` is narrow (`git status`, `git log`, `Read`) and does not name the tool
that runs the deploy steps it describes. That is a gap in the command file, not an inferred
mechanism.

### Keeping memory current

#### `/sync-context`

Records what landed on the default branch since the last sync in `docs/context/`: behaviour changes
as `BR-NN` rules sourced to an FR or ADR, issues with their workaround, tool and infrastructure
changes, new domain terms.

**Writes:** `business-rules.md`, `known-issues.md`, `tool-changelog.md`, `glossary.md`.
**Refuses:** deleting history (a fixed issue is marked resolved); copying a secret or real customer
data; restating the diff. **Ships:** always.

#### `/task-resume [TASK-NNN]`

With no argument, lists unfinished tasks, human gates first, and resumes nothing. With an ID,
`task.py resume` prints the board row, the checkpoint, open criteria, the last log rows, and whether
HEAD and the tree match the checkpoint. That digest beats conversation memory. On drift it
reconciles first (`task.py check` names the disagreement).

**Writes:** log rows (`task.py log`), status moves (`task.py move`), a fresh checkpoint before
stopping. **Refuses:** stashing or discarding uncommitted work it finds. **Ships:** always.

### Exploring a decision

#### `/brainstorm <topic>`

Dispatches `strategist` (after `researcher` when the options need evidence) to frame the decision
and its constraints, including Accepted ADRs, produce 3 to 5 real options with a trade-off matrix,
and recommend one. An unmeasured assumption gets a small timeboxed spike first.

**Writes:** nothing directly - a stack decision goes to `/new-adr`, a product one to the PRD, the
rest to the task's decisions section. **Refuses:** straw-man options; deciding for the user.
**Ships:** `long`.

### Audit-only pair

These ship only in **audit mode** (the `audit` flag): agents scan and record, a human applies every
fix.

#### `/security-scan [repo-slug]`

Dispatches `sast-runner` to run the pinned scanner matrix (SAST, secrets, dependency CVEs,
infrastructure policy) in Docker through a **read-only mount**, so no scanner can write into product
source. Raw output goes to `docs/findings/raw/`, then is normalized, deduplicated against
`docs/findings/<repo>/`, and secrets are redacted before anything touches disk.

**Writes:** raw output and one `status: New` finding file per new result; a reopened finding goes
back to `Confirmed`. **Refuses:** assigning severity (that is triage); hiding a scanner that crashed -
it is reported as missing coverage. **Ships:** `audit`.

#### `/triage-findings [repo-slug]`

Walks each `New` finding through confirmation, severity, requirement anchoring and task registration.
A rejected finding becomes `False-positive` and keeps its reasoning, so the next scan does not
re-open the argument. The reviewing seat (`spec-guardian` with the team pack) anchors each confirmed
finding to the verified standards table; each becomes a task via `/new-task`, linked both ways.

**Writes:** finding status changes, task files. **Refuses:** anchoring to an unverified standards
row; closing on a claim of a fix - only a clean re-check sets `Verified`; applying the fix.
**Ships:** `audit`.

### Quick reference

| Command | Writes / changes | Ships |
|---|---|---|
| `/new-task` | Task file, master-plan row, first log row (agreed work only) | Always |
| `/new-adr` | ADR file, ADR index row | Always |
| `/new-spec-section` | Spec section, revision-history row | `purpose_code` |
| `/scaffold-feature` | Skeleton files, routing row for a new domain | `purpose_code` |
| `/spec-lock` | Nothing - a criterion-by-criterion report | `purpose_code` |
| `/implement-fr` | Log rows, checkpoint, code in the main session | `purpose_code` |
| `/db-migration` | Migration, ERD and dictionary, seed script, tool-changelog | `db` |
| `/seed-db` | Rows in the local database only | `db` + `db_seeder` |
| `/gates` | Runs or proves configured gates | `ci` |
| `/test` | Log row (pass/fail, coverage) | `tests` |
| `/review-changes` | Ledger line and log row per gate | Always |
| `/secret-scan` | Nothing - `file:line` and pattern type | Always |
| `/deploy` | tool-changelog entry | `purpose_code`; human only |
| `/sync-context` | The four `docs/context/` files | Always |
| `/task-resume` | Log rows, checkpoint, status via `task.py move` | Always |
| `/brainstorm` | Nothing directly - routes the outcome | `long` |
| `/security-scan` | `docs/findings/raw/`, `docs/findings/<repo>/` | `audit` |
| `/triage-findings` | Finding status, task files | `audit` |

## Accuracy notes

- Byte and file counts are exact, counted from disk. The token figures in `benchmark/RESULTS.md` are
  **estimated** at 3.6 chars/token: an order of magnitude, not a quote.
- With the team pack, the orchestrator's session-start scan (`task.py resume`, `task.py check`) is a
  procedure in its agent body, not a hook. Always registered: `PreToolUse` (protect-adr, guard-agent-scope,
  guard-task-scope, guard-board, protect-secrets, guard-main-commit, check-commit-msg,
  guard-destructive, guard-agent-spawn), `PostToolUse` (specs-reminder) and
  `SubagentStop` (agent-history). The rest register with the flag that ships them: `hooks_strict`,
  `db`, `long`, `purpose_research`, `purpose_docs`, `rtk` and `audit`. Blocking guards register with
  `onFailure: block`, so a guard that crashes or times out stops the tool call instead of letting it
  through. `assets/claude/hooks/README.md` is the full table.
- `CONFLICT` does **not** change the scaffolder's exit code. An unresolved `{{VAR}}`, an invalid flag
  set, a second `Agent`-holding seat, an unwired control or an unresolved link exits 1; a missing
  manifest or asset exits 2.
