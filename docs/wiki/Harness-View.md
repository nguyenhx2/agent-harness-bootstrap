# Harness View

**English** · [[日本語|Harness-View-ja]]

A harness you cannot inspect is one you trust on faith. Harness View reads what is on disk,
renders it, scores it, and lets you switch parts of it off.

**No model is involved.** The app and a CI run therefore cannot disagree about the answer.

## Install

Prebuilt binaries for Windows, macOS and Linux, with checksums, are attached to
[every release](https://github.com/nguyenhx2/agent-harness-bootstrap/releases/latest): a Windows
per-user installer and a portable archive per platform. There is no
macOS `.app` bundle and no Linux AppImage. The programs are not code-signed, so the first start
warns. Or build from source:

```bash
cargo install --locked --path tools/harness-view/crates/hv-cli   # harness-view
cargo install --locked --path tools/harness-view/crates/hv-app   # harness-view-app
```

Each release carries two programs: `harness-view-app`, the desktop window (double-click it, or run
`harness-view-app <path>`), and `harness-view`, the command line for scripts and CI. 1.x's
`harness-view serve` was removed in 2.0.0; it prints one line pointing to the app and exits 2.

## Commands

```mermaid
flowchart TD
    R[/".claude/, docs/"/]
    S["scan / watch"]
    G[/"harness-graph.json"/]
    V["harness-view-app"]
    A["assess: score"]
    T["Toggle panel"]
    D[/"disabled.json"/]

    R --> S --> G
    G --> V
    G --> A
    V --> T --> L["Lock and recover"] --> J["toggle-journal.json"] --> D

    classDef det fill:#2D6A4F,stroke:#081C15,stroke-width:1px,color:#D8F3DC
    classDef hum fill:#1D3557,stroke:#0B1B2B,stroke-width:1px,color:#A8DADC
    classDef art fill:#495057,stroke:#212529,stroke-width:1px,color:#F8F9FA
    class S,V,A,L det
    class T hum
    class R,G,J,D art
```

```bash
harness-view scan   .    # write .claude/state/harness-graph.json and exit
harness-view watch  .    # rebuild the graph as files change
harness-view assess .    # score it; exit 1 when a high finding is outstanding
harness-view rubric      # print the rubric every score comes from
```

`assess` exiting non-zero is what makes it usable in a pipeline: the check a reviewer runs in the
app is the one that can fail a build.

## What the views show

- **Graph** draws every part of the harness and how it is wired. Five arrangements: Organized
  (columns by type), Hierarchical, Mind map, Graph and Free, where you drag the nodes yourself. Four
  line styles, zoom, and folding by type sit in the toolbar below it.
- **Key** explains every node colour, badge and line of the graph.
- **List** shows the same nodes as text.
- **Plan** appears when the repo has `docs/tasks/master-plan.md`, with each task's board
  status, or `DRIFT` when the board disagrees with itself.

Every node is a file. Click it for the real content, formatted or raw.

## What you can edit

- **Edit seat**, on an agent: the model from a searchable list, the effort as a row of choices, the
  description, and the tools as a list with a search, groups and "Selected only". **Edit models and
  tools** changes what those lists offer, for this repository, and keeps the seat's draft.
- **Edit steps**, on a command: move a step up or down, switch it off, retitle it or add one.
- **Edit file**, on an instruction file: the text, with the changes as a second view.

A save shows what it changes first. Closing an editor with something unsaved in it asks "Discard
changes?", with "Keep editing" as the default.

## The app

Pages: Harness, Assess, Plan, Maps, Activity, Operations, Skills, Settings and About, in English or
Japanese.

- **Activity** is off until you enable it for a repository. It keeps no prompt, reply or tool output.
- **Operations** runs only the scripts the app shipped with, never the repository's copy, and shows
  the plan first.
- **Skills** installs and updates both skills from the signed release. The plan is a table of every
  file, shown before anything is written: your changed files come first, the counts filter it, and
  the files are grouped by folder.

## Updating

The app checks for a new release and installs it only when you confirm. From a terminal:
`harness-view update --check`, `--apply` or `--rollback`. Only a release manifest signed with the
project's key is accepted.

## What Assess scores

Findings come from a published rubric (`tools/harness-view/RUBRIC.md`, or `harness-view rubric`).
Each names its rule id, the evidence as `file:line`, why it matters and a concrete fix.

- **Six categories:** safety, cost control, traceability, board health, docs quality, contract.
  Each starts at 100 and loses the weight of every finding, so the score can be recomputed from the
  rubric alone.
- **Purpose-aware:** a rule applies to every repo, to code repos or to non-code ones, read from the
  `purpose_*` flags the bootstrap recorded. A research repo is not told to add a code review command.
- **Worklist:** findings grouped by rule, ordered by weight times count over effort, with the
  overall score after each rule is cleared.
- **`--since prev.json`:** findings fixed, findings new and every score that moved. The app
  remembers the last check and does the same.

Typical findings:

- a rule loaded in every session that matches no file
- an agent seat with no module, or a module with no owner
- a skill installed but wired to nothing
- a hook that ships but is not registered in `settings.json`
- an agent with no explicit `model` or `effort`, which silently bills at the caller's tier
- a reviewer that holds `Edit` or `Write`
- a task whose owner does not exist
- a research or documentation repo with no read-only seat checking its deliverables

Against three real harnesses it scored the generated one 99 and two hand-maintained ones 79 and 64,
mostly for eighteen rules loading in every session and seats renamed without the board following.

## Where the data comes from

`.claude/state/harness-graph.json`, which the run writes. The schema is versioned, and Harness View
is the file's only writer: the generated harness neither writes it nor reads it.

That file is not an input to the run. It is what the run leaves behind, which is why `state` sits
at the foot of the overview figure.

## Turning things off

The app's toggle controls and `/harness-toggle` write one contract. The control moves into
`.claude/disabled/`, and the committed `.claude/disabled.json` records the change, including a
hook's `settings.json` registration verbatim, so enabling restores it byte-exactly.

Safety-critical controls need a typed confirmation phrase, not a click. Agents cannot toggle
anything.

## See also

- [[Hook Reference]] - what each hook blocks
- [[Tailored Build]] - the findings Assess reports, and why they matter
