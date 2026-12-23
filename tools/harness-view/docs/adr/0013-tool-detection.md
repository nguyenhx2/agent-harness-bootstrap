# ADR 0013: One table of AI tools, and what files can prove about them

- Status: accepted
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
   today, and the gate runs the porter to prove that. A cell may name the guards (`needs`) of which the
   harness must have one. `own`: the tool has a place of its own and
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

## Adding a tool

The owner decided three points on 2026-12-23: the app adds a tool by running its bundled `port.py`, so
Python is needed for "Add" and for nothing else; the vendors' logos stand beside their names; OpenCode
is offered in 2.1 as partly supported, with "nothing blocks a call" said plainly and no guard plugin.

7. **One generator.** `port.py` writes the files for Cursor, Codex, Antigravity and OpenCode, in a
   terminal and from the app. The app embeds it with the scaffolder's engine, compares both with the
   embedded bytes before each run, and starts it with fixed arguments. It is not in `operations.json`:
   that catalogue is what the Operations page offers, and this run has a plan of its own.
8. **Added, never replaced.** A file that still has the hash in `.claude/harness.json`
   (`skills.port`) is the porter's to update or, when its source is gone, to remove. Everything else
   that differs is a conflict, and the app has no way to overwrite it. The untouched hook files of
   2.0.1 and 2.0.2, which kept no record, are recognised by their exact content.
9. **Agents, skills and commands are pointers.** Their text has one home. A pointer copies only the
   name and the description, so it goes stale only when those change, and the record keeps the hash of
   the source's frontmatter for it. Rules are copied, because the tools attach a rule's text by path.
10. **The app does not take the script's word.** The script plans into a folder of the app's data and
    names every path with its hash before and after. The app accepts a path only when it is plain, is one
    the table says the porter writes for the tools asked for, and the staged bytes have the named hash.
11. **The app writes.** Under the lock of the other editors, after every listed file and every source
    is seen unchanged since the plan. Originals are kept in `<data>/tools/<root id>/` first. A run that
    stops half way says where, keeps what happened, and blocks the next run until it is undone. Undo
    puts back every file that is still as the run left it, and names the others.
12. **Guards refuse when they cannot run.** Antigravity goes on when a hook fails, so its adapter
    answers "deny" on every failure, and the registered command does when there is no Python. Codex and
    Cursor block on their own terms; what still gets through is in the table's limits.

13. **The ported guard files are guarded.** `protect-harness` covers `hooks.json` and `hooks/` under
    `.codex/`, `.cursor/` and `.agents/`. For Codex, `protect-harness` and `protect-adr` read every
    file header of a patch. The format comes from Codex's published parser, not from its hooks page.

Not done, and named in the table or in `docs/tools/`: Cursor may run the guards of
`.claude/settings.json` beside the ported ones, so a call is checked twice (any `deny` wins, says its
page).

## Consequences

- A tool is added, or a vendor's change followed, in one file, with a page and a quote. The gate
  refuses a cell with neither.
- `can_add` counts only files the porter writes today, so the page cannot offer a file no program
  makes. A source the porter left out is recorded with the reason and is not offered again. When the porter learns a tool, its cell changes from `own` to `generated`, and the gate
  fails until the table and the porter agree.
- A harness ported by a version without the record shows its hook files as "not verified" until it is
  ported again by one that keeps the record.
- The table is as old as its `read` date. The report shows the date.

## Note: the Tools page (2.1)

The page shows this report and adds no judgment. It says first what the harness has, so "Set up" reads
as what it is: everything the harness has reaches the tool. A tool without a running guard is said in
its row and in its detail, also when its state is good. The window has words of its own for the reasons
and the states, by their id: it speaks of a folder, not of a repository, and "the porter can add 3
files" is "3 files it needs are not there".

Add, Update and Undo open a page over the table, like the review of the Skills page. What the tool does
not get, and that nothing blocks a call where that is so, stands above the files. Files of the user are
named and stay. Nothing is written before the button of that page, and hooks only after the typed words;
`tools::port` checks both again. The run takes the folder's one place for an operation, so nothing else
writes there meanwhile. A run that stopped half way is offered for undo before anything else.
