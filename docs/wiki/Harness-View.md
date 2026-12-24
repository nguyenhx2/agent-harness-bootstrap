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
    R --> V
    R --> A
    V --> T --> L["Lock and recover"] --> J["toggle-journal.json"] --> D

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class S,V,A,L det
    class T hum
    class R,G,J,D art
```

```bash
harness-view scan   .    # write .claude/state/harness-graph.json and exit
harness-view watch  .    # rebuild the graph as files change
harness-view assess .    # score it; exit 1 when a high finding is outstanding
harness-view prompt .    # print a prompt that has an AI agent fix the findings
harness-view compare A B # show what differs between the harnesses of two folders
harness-view tools  .    # show which AI tools the harness works with
harness-view rubric      # print the rubric every score comes from
```

`assess` exiting non-zero is what makes it usable in a pipeline: the check a reviewer runs in the
app is the one that can fail a build.

## What the views show

- **Graph** draws every part of the harness and how it is wired. Five arrangements: Organized
  (columns by type, each with a heading that folds it), Hierarchical, Mind map, Graph and Free, where
  you drag the nodes yourself. Four line styles, zoom, and folding by type sit in the toolbar below it.
  Every link is drawn. The eye button rests the graph, which then shows the links of the node you point
  at; **Show all** brings them all back.
- **Key** explains every node colour, badge and line of the graph.
- **List** shows the same nodes as a tree of files, by folder or by kind.
- **Plan** appears when the folder has `docs/tasks/master-plan.md`: its tasks as a tree by
  phase, status, owner or priority, with the progress of each group and what a task waits for under it. The
  chosen task stands beside it, and every task, agent, requirement and file it names is a link; **Back**
  returns. A task whose own file has another status, tasks that wait for each other, and a dependency that
  is not there are marked. The board check has a tab of its own.

Almost every node is a file. Click it for the real content, formatted or raw.

## What you can edit

- **Edit agent**, on an agent: the model from a searchable list, the effort as a row of choices, the
  description, and the tools as a list with a search, groups and "Selected only". **Edit models and
  tools** changes what those lists offer, for this repository, and keeps the agent's draft.
- **Edit steps**, on a command: write its steps as a list, drag them, switch one off, undo any of it.
- **Edit file**, on an instruction file: the text, with the changes as a second view.

A save shows what it changes first. Closing an editor with something unsaved in it asks "Discard
changes?", with "Keep editing" as the default. Models and tools stays open after a save, so several
entries can be changed in one go.

## The app

Several folders can be open at once, each in a tab of its own, and they come back after a restart. The
pages stand in two groups, in English or Japanese:

- **This folder:** Harness, Assess, Tools, Plan, Maps, Activity and Operations.
- **App:** Compare, Skills, Settings and About.

A right click, the Menu key or Shift+F10 opens a menu on a tab, a node, a file, a finding, a task or a
skill. The shortcuts are in the
[README](https://github.com/nguyenhx2/agent-harness-bootstrap/blob/main/tools/harness-view/README.md#menus-and-shortcuts).

- **The status bar** on every page says when the folder was read, its score, and whether activity is on.
  A click opens the page behind the item.
- **Previews** of code and data have colours and line numbers. Choose one of ten themes in the status bar
  or in Settings; the page shows each theme while you point at it.
- **Activity** is off until you turn it on for a folder. It says whether something runs now, and lists
  the sessions and what the hooks decided. It keeps no prompt, reply or tool output.
- **Operations** runs only the scripts the app shipped with, never the folder's copy, and shows the plan
  first. The list says what each one writes and whether it can run in this folder.
- **Compare** shows what differs between the harnesses of two folders: what matters first, then every
  difference with both sides. It only reads.
- **Skills** installs and updates both skills from the signed release, one copy or several at once. A
  review page shows every file before anything is written, your changed files first, and then what was
  done, copy by copy. It also says when an AI tool loads a skill more than once. **Clean up** moves the
  copies you choose away, and they can be put back.

## Updating

The app checks for a new release and installs it only when you confirm. From a terminal:
`harness-view update --check`, `--apply` or `--rollback`. The new version is used after a restart; the app
says so and has a **Restart** button. Only a release manifest signed with the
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
- **`--since prev.json`:** findings fixed, findings new and every score that moved. The app does the
  same with a saved report.
- **Copy prompt:** one text for your AI agent with what is wrong, where, why it matters, what done looks
  like and how to check it. For one finding, a rule, the ones you ticked or all of them. The app itself
  changes nothing, and `harness-view prompt` prints the same text.

Typical findings:

- a rule loaded in every session that matches no file
- an agent with no module, or a module with no owner
- a skill installed but wired to nothing
- a hook that ships but is not registered in `settings.json`
- an agent with no explicit `model` or `effort`, which silently bills at the caller's tier
- a reviewer that holds `Edit` or `Write`
- a task whose owner does not exist
- a research or documentation repo with no read-only agent checking its deliverables

Against three real harnesses it scored the generated one 99 and two hand-maintained ones 79 and 64,
mostly for eighteen rules loading in every session and agents renamed without the board following.

## Which AI tools it works with

`harness-view tools` says which parts of the harness reach Claude Code, Codex, Antigravity, OpenCode,
Cursor, GitHub Copilot, Gemini CLI and Devin (Windsurf), and what each of them cannot take over. Every
fact names the vendor's page it comes from. It is a report from files: it does not start any tool, and a
setting on your machine is listed as a condition, not as a fact.

The **Tools** page shows the same report as a table, with the parts, files and limits of the chosen tool
beside it. Assess lists the tools the harness reaches, each with its state.

For Codex, Antigravity and OpenCode the page also adds the tool's files, or updates them. You see every
file and what the tool does not get before anything is written, your own files stay as they are, and
**Undo** takes the last change back. It needs Python 3.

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
