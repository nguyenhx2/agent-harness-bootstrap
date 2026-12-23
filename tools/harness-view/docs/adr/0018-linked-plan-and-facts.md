# ADR 0018 - A plan that is a tree with links, and facts that lead somewhere

- Status: accepted
- Date: 2026-12-23
- Issue: #118
- Builds on: ADR 0002 (pages), 0012 (folder tabs), 0014 (menus)

## Context

The Plan page listed the tasks in a flat table and drew "The plan as written" as one long static table.
What a task waits for was text (`003,004`), its phase a number whose goal stood on another tab, and
nothing in the file of a task could be followed. The facts of a node were the scanner's own keys
(`maxTurns`, `disallowedTools`) with lists run together, and a skill named there could not be opened.

What 15 master plans on one computer hold, which is what the reader has to survive:

| Found | Example |
|---|---|
| Dependencies by bare number, by id, with words | `003,004` / `TASK-104, TASK-105` / `TASK-009 contract` / `reviewer pass` |
| Ids with a letter | `TASK-048b` |
| Phases that are not numbers, and none | `1A`, `next`, `-` |
| Several owners | `a+b`, `a + b`, `a, b` |
| Statuses beside the five | `Superseded`, `Done + deployed` |
| A comment in the middle of the index | Markdown ends the table there; the rows after it have no heading and are a paragraph full of bars. In the sample 9 tasks were not on the page at all |
| Another table with a Task and a Status column | `TASK-065 (+068)` in a list of streams, counted as a task of its own (5 of them in the sample) |
| No phases and no dependencies | `ID, Title, Owner, Status, Notes` |
| Phases and no index | the tasks are only files |

## Decision

### Reading the plan (`view/plan/read.rs`)

The reference for what a task is are the scripts of the harness, `task.py` and `board-check.py`: the
Tasks tab, the Board check tab and the command line have to count the same rows. A test runs all three
over the same plans and compares (`hv-core/tests/plan_rows.rs`).

1. **An index is a table with a task column and a title**, and one more column an index has (status,
   owner, dependencies, priority or phase). Column names are matched in English and Japanese from one
   list. `ID` is a task column only when the table also has a title. An index without a status takes
   the status from the task files. Only in a plan with no such table does one with a task and a status
   column count.
2. **A line that starts with a task id is a row, wherever it stands.** The scripts read lines; Markdown
   ends a table at a comment or an empty line. So before parsing, such a line outside a table, a comment
   and a code block gets the heading of the index above it. A `<placeholder>` title is the example row of
   the template and no task. A letter is of the id: `TASK-048b` is not `TASK-048`, in the names of files
   too; the scripts dropped such rows and now keep them. An id that is there twice is shown twice, marked.
   The one difference left: ids of another shape (`T-1`) are tasks here and nothing to the scripts.
3. **Phases** come from the table with a phase and a goal column, in its order, then the phases only
   tasks name, then "No phase". `Phase 1`, `1` and `phase 1` are one phase.
4. **With no index in the plan, the tasks are the task files** the scanner found, and the page says so.
5. **A dependency is one of four things**: a task of the plan, a file of a task that has no row, an id
   that is nowhere, or words. Words are kept as words. A bare number is the task whose number it is
   only in a dependency column and only among numbers: `003,004`, but not "after the Phase 4 gate",
   "3 days" or "PR #115". `011..015` is a range, at most 100 long. What the plan says and what the task file says are joined;
   one that only the file states says so.
6. **Cycles are found once** (Tarjan, with a stack of its own, no recursion) when the graph of the plan
   is made. Nothing walks the dependencies from a task on, so a cycle cannot hang anything.

### The tree (`view/plan/tree.rs`)

7. A pure function gives flat rows, as `view/tree.rs` does for files, and a `ListView` with rows of one
   height builds only those on screen. Three levels and no more: a group, its tasks, and under a task
   what it depends on and what waits for it. **The third level is references, not copies**: it does not
   open further, and choosing one selects that task where it stands. This is what makes a cycle
   harmless and keeps "expand all" linear in the number of links.
8. **Groups**: phase, status, owner, priority, none. A phase shows goal, status and "12 of 30 done".
   Canceled and superseded tasks are not in the total. A task with two owners is under both. Until the
   user chooses, a plan without phases is grouped by status.
9. **Headings above the tree sort the tasks inside every group**: task, title, status, owner, priority
   and phase. The order of the groups stays. A second click turns it around, a third returns to the
   order without one: what is worked on or stuck first, then the plan's own. With "Nothing" as the group
   this is the sorted table of before. The choice is remembered per folder (`plan_sort`).
10. **Search and filters keep the parents** of what they find and open them. Words found in a phase's
    own name or goal keep all of it. The filters are the statuses, "Differs from its file" and
    "Dependency problems" (a cycle, an id that is nowhere, an id twice). The last two are there only
    when there is something to show.
    **A link leads to a row.** Its group is opened. When the search or the filter hides the task, they are
    cleared and the page says so; when they do not, they stay. A task with two owners stands twice: the
    row in the group the user is in is taken, else the first. Back does the same.
11. **What is open is remembered per folder** (`RepoPrefs.plan_open`, `plan_closed`, `plan_group`,
    `plan_sort`). A
    group with nothing left to do starts closed, any other open, a task closed. "Expand all" and
    "Collapse all" are stored as one mark, `*`, with the exceptions after it, not as a list of ids.

### The preview

12. Beside the tree in a window of 1008 px and more, with a splitter whose width is remembered per
    folder (`RepoPrefs.plan_pane`). Narrower, it stands in place of the tree with a way back.
13. **It shows a place, and places have a history.** A place is a task, or a file with an optional
    section. Every link pushes, Back pops, 50 at most; closing the preview clears it. Choosing in the
    tree pushes too, so Back always means "what I looked at before".
14. **Where a link goes**: a dependency selects the task; an owner opens the file of the agent; an FR
    opens the section of the requirement, found by the first heading that holds the whole id (`FR-1`
    is not in `FR-10`), in `docs/specs` by path and then in the rest of `docs` by path, with a button for the whole file; a path that can be read opens. All reading goes
    through `preview::read` and its boundary. What does not exist is text with a quiet mark and the
    reason in its tooltip.
15. The facts of a task are the plan's and its file's in one list. Where the two differ, the file's
    value has a line of its own.

### Links in text

16. `markdown` keeps its rule: a link of a repository goes to the web or to a file inside the root, and
    every other scheme loses its target. The app's own links (`hv:task/...`, `hv:phase/...`, `hv:id/...`)
    are added *after* parsing, by `view/links.rs`, to the Markdown source `markdown` wrote. So a file
    can never write one of them itself: `[x](hv:task/1)` has lost its target by then. Ids inside code
    and inside a link are left alone.
17. In "The plan as written" task ids, and the numbers of a dependency column, are links to the task in
    the tree; the phases of the phase table lead to the phase there. The text itself is not changed.

### Facts (`view/facts.rs`, `ui/parts/facts.slint`)

18. One model for the detail pane of a node and for the preview: a label in words with the file's own
    key in its tooltip, and a value that is text, Markdown (the description) or a list of chips. A key
    without words of its own is split at its capitals and underscores, never hidden.
19. **A chip is a link when a node or a task has that name**: skills, agents (owner, spawns, and the
    names in `Agent(a)`), hooks, commands, files. A right click, and the Menu key, open the ordinary
    menu of ADR 0014 for it.
20. **A skill that is named and not found is marked, not accused**: it can be installed for the user or
    come from a plugin, so the tooltip says that it is not in *this harness*. Tools are never marked:
    they are not nodes.
21. Chips wrap between entries, never inside one. One longer than the pane is cut there, and its tooltip has
    all of it.

### The text of a file

22. `ui/parts/filebody.slint` (`FileBody`) is the only place of the Plan page that draws the body of a
    file: `MarkdownBlocks` for Markdown, `CodeView` for any other text. Both follow the preview theme
    (ADR 0017), and the links of point 16 are put into the blocks before they get there.

### The head of a file

23. **Facts and front matter are one component.** `facts::of_field` turns a field of the head into a
    fact, so a skill or an agent named there is a chip with the same link and menu. `FrontMatter` is
    `FactList` in a frame. A nested block is YAML in colour, a comment is muted, and an empty value says
    that it is empty.
24. **The detail pane says each value once** (`facts::apart`). The facts keep the kind, the id, the
    file, what only the scanner knows, and every value that leads somewhere; the front matter has the
    rest. A nested block stays there even when the facts have a line for it, because it says more. When
    a link led to another file, whose head says nothing of the node, the facts have all of them.

## Consequences

- A long title, and the goal of a phase, take more lines and are never cut, so rows differ in height. The
  list still builds only those in view. A column is as wide as its longest entry, and two owners may
  stand on two lines. With little room the phase, the priority and the owner go, in this order, never the id or the status; in a
  narrow list a row has two lines.
- The count on the Tasks tab can differ from 2.1.0: rows that were lost are there, rows that were no
  tasks are not. The sample has 127 tasks, where 2.1.0 said 123: 118 rows, the 9 after the comment, and
  not the 5 of the list of streams.
- `task.py` and `board-check.py` keep rows like `TASK-048b`; a repository gets that with its next harness
  update.
- An FR is looked up in the headings of the documents once per scan and kept until the next.
- The first change in the tree writes `config.json`. An older version drops the new fields when it saves.

## Not chosen

- **Dependencies nested without end.** It shows a chain in one look, but repeats tasks, needs a guard
  against cycles on every path, and grows with the number of paths.
- **A picture of the dependencies.** The Harness page draws graphs; the question here is "what stops
  this task", and a list answers it.
- **Letting the parser keep `hv:` links.** Then any file could point into the app.
