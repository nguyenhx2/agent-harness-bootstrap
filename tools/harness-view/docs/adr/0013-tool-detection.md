# ADR 0013: One table of AI tools, and what files can prove about them

- Status: accepted, for detection only
- Date: 2026-12-23
- Issue: #111

## Context

A harness is written for Claude Code. Other tools read some of its files as they are, some have
places of their own, and `port.py` writes files for two of them. The owner asked that Harness View
says which tools a harness works with. An answer that is wrong is worse than none: a reader who sees
"set up" stops checking whether a guard runs.

The vendors' pages differ in what they state. Three of the eight documentation sites had moved in
2026, and several facts of the first draft of this design were not on the pages when they were read again.

## Decision

1. **One table, `harness-bootstrap/assets/tools.json`.** Per tool and per part of a harness
   (instruction file, rules, agents, skills, commands, guards, permissions): how the tool gets it, the
   paths, what is lost, and the sentences in English and Japanese. The app compiles it in, as it does
   `operations.json` (ADR 0006). The porter can read the same file later. It is not scaffolded into a
   repository, because nothing there reads it.
2. **Every cell carries its evidence.** `source` is the vendor's page, `quote` a phrase from it, and
   `read` the day it was read. A page that does not say it gives `stated: false`, and the sentence
   shown says so. `scripts/check_tools_table.py --online` compares the quotes with the live pages. It
   is not in CI, because a vendor's edit must not turn this repository red.
3. **Five kinds.** `native`: the tool reads the harness's own file. `native_if`: it does under a
   condition outside the repository, which is named and never ticked. `generated`: `port.py` writes it
   today, and the gate runs the porter to prove that. `own`: the tool has a place of its own and
   nothing here writes it. `none`: the pages read name no place.
4. **A state never claims more than the files prove.**
   - `full` needs an instruction file that is read whole, and every part the tool has a place for
     read as it is or proved to be the porter's current output. Any warning makes it `partial`.
   - A file of the tool's own is reported as such. What it does is not judged.
   - The porter's mark in a file proves where it came from, not that it is current. A copied rule is
     compared with its source. For other files only a record of hashes in `.claude/harness.json`
     (`skills.port.files`) counts; without one the state is "not verified".
   - Limits are counted and shown for `full` too.
   - Trust, hook review and programs on PATH are listed under "on each machine", with no tick.
5. **It is a report, not a gate.** `harness-view tools` exits 0 whatever it finds. No rubric rule and
   no score depends on it.
6. **One result for every reader.** `Snapshot.tools` is the value `harness-view tools --json` prints,
   built in the same rebuild as the assessment. The files it reads are watched.

## Open, with the owner

These belong to adding a tool, and nothing in this decision settles them:

- which program generates another tool's files: the bundled `port.py`, or Rust code in the app;
- whether the vendors' logos are shown;
- whether OpenCode is offered while it has no guard. Its page documents a permission hook for
  plugins, so a guard can be written, and nobody has written it.

## Consequences

- A tool is added, or a vendor's change followed, in one file, with a page and a quote. The gate
  refuses a cell with neither.
- `can_add` counts only files the porter writes today, so the page cannot offer a file no program
  makes. When the porter learns a tool, its cell changes from `own` to `generated`, and the gate
  fails until the table and the porter agree.
- A harness ported by a version without the record shows its hook files as "not verified" until it is
  ported again by one that keeps the record.
- The table is as old as its `read` date. The report shows the date.

## Note: the Tools page (2.1)

The page shows this report and adds no judgment. It says first what the harness has, so "Set up" reads
as what it is: everything the harness has reaches the tool. A tool without a running guard is said in
its row and in its detail, also when its state is good. The window has words of its own for the reasons
and the states, by their id: it speaks of a folder, not of a repository, and "the porter can add 3
files" is "3 files it needs are not there", because the page has no button that adds them.
