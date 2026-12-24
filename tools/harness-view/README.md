# Harness View

**English** · [日本語](README.ja.md)

A standalone, deterministic analyzer for a repo that ran the `harness-bootstrap`
skill. It reads `.claude/` (agents, rules, review checklists, commands, hooks, settings), the task
board and the code graph, and shows how everything is wired together. No AI
involved - it only reads files and reports relationships.

It does not assume a coding repository. A research or writing harness (a
`researcher`, a `writer`, an `editor`, no tests, no code graph) scans and
assesses on the same terms, and an [orchestrator-kit](SCHEMA.md#task-board)
install - its `.agent-base/tasks` board, its agent-registered guard hooks and
its spawn allowlist - is read as well. What it reads from each file is listed in
[SCHEMA.md](SCHEMA.md): every documented subagent frontmatter field, hooks on
any event from settings.json and from an agent's own `hooks:`, `skills:` preloads
and `Agent(a, b)` spawn grants as edges.

This tool is the only writer of the harness graph. It is a desktop app
(`harness-view-app`) with a live-refreshing graph, file watching and safe
runtime toggles, plus a command-line tool (`harness-view`) for scripts and CI.

## Install and run

There are three ways to get it. They all produce the same tools; pick whichever
suits you. Nothing needs Python, Node or any runtime install.

### 1. Download a prebuilt build (no toolchain)

Every release attaches these, each built and started on that platform's own
runner:

| Platform | Asset |
|---|---|
| Windows, installer | `harness-view-windows-x64-setup.exe` |
| Windows, [portable](#portable-copy) | `harness-view-windows-x64-portable.zip` |
| macOS, Apple silicon | `harness-view-macos-apple-silicon-portable.tar.gz` |
| macOS, Intel | `harness-view-macos-intel-portable.tar.gz` |
| Linux x86_64 | `harness-view-linux-x64-portable.tar.gz` |

The names are the same in every release; `VERSION` inside says which one it is. The archives are the
[portable copy](#portable-copy): settings stay beside the programs. On macOS and Linux there is no
installer; to keep settings in your user folder instead, delete `harness-view.portable` before the
first start. The Linux programs need glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36).

Each archive contains `harness-view` (the command line), `harness-view-app` (the
window), this README, `SCHEMA.md`, `LICENSE`, `THIRD-PARTY.md`, `VERSION` and the marker `harness-view.portable`. Every
download is listed in `SHA256SUMS` and in the signed `manifest.json` on the release
page.

**The Windows installer** needs no administrator rights. It installs both programs
into `%LOCALAPPDATA%\Programs\harness-view` with a Start menu entry, and puts that
folder on your PATH only if you tick the box. The app updates itself there like any
other copy, and a newer installer upgrades it in place, whichever way it got its
current version; an installer older than the installed version changes nothing and
says so. After an update or a rollback in the app, the Windows list of installed apps
shows the installed version too. Uninstalling removes the
programs, the PATH entry and what updates left behind, and never your settings, which
stay in `%LOCALAPPDATA%\harness-view`.

Windows (PowerShell):

```powershell
Expand-Archive harness-view-windows-x64-portable.zip -DestinationPath .
cd harness-view-windows-x64-portable
.\harness-view-app.exe D:\Projects\my-repo
```

macOS and Linux:

```bash
tar xzf harness-view-linux-x64-portable.tar.gz
cd harness-view-linux-x64-portable
./harness-view-app ~/projects/my-repo
```

#### The first start: Windows and macOS warn

**The programs and the installer are not code-signed by a certificate Windows
trusts, and not notarised by Apple.** Both systems therefore warn about them, and the
warning is correct: the system cannot tell who made the file. Check the download
first (below), or build from source instead.

- **Windows.** SmartScreen shows "Windows protected your PC" for a file downloaded
  with a browser: choose **More info**, then **Run anyway**. Where Smart App Control
  is on, Windows may block unsigned programs with no way to allow a single one.
- **macOS.** Gatekeeper refuses the first start of a file downloaded with a browser.
  Either open **System Settings > Privacy & Security** after the refusal and choose
  **Open Anyway** for each program (Control-click no longer skips the check since
  macOS 15), or clear the mark in the unpacked folder:
  `xattr -d com.apple.quarantine ./harness-view-app ./harness-view`. The Apple
  silicon programs carry only the ad-hoc signature that system needs to run them at
  all; it does not say who made them.

**Check a download by hand.** The release's `manifest.json` lists the size and SHA-256
of every download and is signed with the project's release key. With
[minisign](https://jedisct1.github.io/minisign/):

```
minisign -Vm manifest.json -P RWSCdi5ohOiHzi32Z4WzXDLAPPyHrl5G3PIe/tma6lPoV7QWc0t243GD
```

Then compare the file's SHA-256 with its entry in `manifest.json`: `Get-FileHash <file>`
on Windows, `shasum -a 256 <file>` on macOS, `sha256sum <file>` on Linux. `SHA256SUMS`
lists the same values but is not signed. The app's own updates run this check by
themselves.

#### Portable copy

Every archive is a portable copy, and its name says so. It keeps everything beside the program: its
settings, log, caches, activity data and update state go into the folder
`harness-view-data` next to it, and nothing is written to your user folder. What it
reads is the same as ever: the repositories you open, and Claude Code's own folder
(`~/.claude`) when you turn the activity view on.

- **Use it**: unpack it somewhere you can write (a USB drive, a folder in your home)
  and start `harness-view-app` from there. Settings shows **Portable copy: Yes** and
  the full path of the data folder.
- **Move it**: close the app and copy the whole folder, `harness-view-data` included,
  to the other machine. It must be the same system and processor as the download; for
  another one, unpack that system's portable download and copy `harness-view-data`
  into it. Recently opened repositories are remembered by their full path, so one that
  sits elsewhere on the new machine has to be opened again.
- **Update it** in the app or with `harness-view update --apply`. An update keeps the
  mode it finds: a portable copy keeps its marker and its data, and an ordinary or
  installed copy never becomes portable.
- **What decides it** is the file `harness-view.portable` beside the programs. Add an
  empty file of that name to make a copy portable, or delete it to use your user folder;
  the data already saved is not moved. Do not unpack a newer archive over a copy without
  it: that brings the file back. Update in the app instead. `HV_HOME`, when set, names
  the data folder whatever the copy is.
- **If the folder cannot be written** the app says so at the top of the window, and
  `harness-view update` stops with the same message. Nothing is saved then, and
  nothing is written to your user folder instead.

### 2. Open the app

Double-click `harness-view-app` (Windows: it is a GUI program, so no console
window opens). `harness-view-app <path>` opens that folder. Started with no
arguments it opens the folders of the last time again, and a folder picker when
there are none. A folder with no `.claude/` is reported in the window rather than
shown as an empty graph.

### Several folders at once

Every open folder is a tab above the pages, and keeps its own page, selection and
filters. **+** opens another one; a folder that was used before is one click away.

- The tabs come back after a restart, in the same order. A folder that is gone stays
  as a tab that says so and can be tried again or closed.
- A mark on a tab says that its folder changed, that an operation runs in it, or that
  an edit in it is not saved.
- An operation goes on when you look at another folder. Closing a tab with a running
  operation or an unsaved edit asks first.
- While an editor is open the folder stays the same, so that what you typed cannot be
  written into another folder.

### The app's pages

The navigation has two groups. It is a list of names, a row of icons in a narrower
window, and a menu at the top in a window under 640 px.

| This folder | What it does |
|---|---|
| Harness | The graph in five arrangements, the same parts as a tree of files, the file preview, the toggles and the editors |
| Assess | The score and what to fix first, the findings as a table, a prompt that has an AI agent fix them, a comparison with a saved report, and the rubric |
| Tools | [Which AI tools the harness works with](#which-ai-tools-the-harness-works-with), and for the chosen one every part, its files, the limits and what each computer needs. For Codex, Antigravity and OpenCode it also [adds the files](#add-a-tool-to-the-harness) |
| Plan | The tasks of the master plan as a tree: phases with their goal and progress, their tasks, and under a task what it waits for and what waits for it. Group by phase, status, owner or priority, sort by a heading, and read a task beside the tree, where every task, agent, requirement and file is a link. Then the board check, and the plan as written. Listed only when the folder has `docs/tasks/master-plan.md` |
| Maps | The code graph, the docs graph and the written harness graph file |
| Activity | What the harness and Claude Code did: whether something runs now, the sessions, and what the hooks decided. Off until you turn it on for a folder; it keeps no prompt, reply or tool output, and nothing leaves the machine |
| Operations | Checks and maintenance from a closed list, grouped by purpose, with what each one writes and whether it can run here. The recent runs have a tab of their own. The app runs only the scripts it shipped with, never the folder's copy, and shows the plan first |

| App | What it does |
|---|---|
| Compare | What differs between the harnesses of two folders, open or not: what matters first, then every difference with both sides next to each other. It only reads |
| Skills | The installed copies of both skills, with install and update from the signed release, [one or several at once](#skills-several-copies-at-once) |
| Settings | Language, theme, renderer, data folder, updates and activity |
| About | The version, updates, the way back to the version before, and licences |

The tables of these pages can be searched, sorted, filtered and grouped, and show 50
rows at a time.

### The status bar

The bar at the lower edge of every page says what is true for the open folder: an operation that runs,
when the folder was read, the score and the number of findings, nodes and links, and whether activity
is on. On the right are the preview theme, the language, the look, and the version or an update that
waits. A click opens the page behind the item; a click on the time reads the folder again. A narrow
window leaves out whole items, the less important ones first.

### Menus and shortcuts

A right click, the Menu key or Shift+F10 opens a menu on a tab, a node, a file, a
finding, a task, a skill or the empty graph. Everything in a menu can also be reached
without it. An entry that is not possible stays in the menu and says why.

| Keys | What they do |
|---|---|
| Ctrl+O, Ctrl+T | Open another folder |
| Ctrl+Tab, Ctrl+Shift+Tab | Next and previous folder |
| Ctrl+1 to Ctrl+9 | The folder at that place |
| Ctrl+W | Close the folder |
| Ctrl+Shift+T | Reopen the folder closed last |
| F5 | Reload |
| Ctrl+, | Settings |

On a Mac it is Command in place of Ctrl, except for Ctrl+Tab. The keys of the graph
itself are in its Key.

<p align="center">
  <img src="../../docs/assets/harness-view-key.png" alt="The Harness page with the Key open: every node type with its colour and one sentence on what it is, beside the graph and its toolbar" width="860">
</p>

The app speaks English and Japanese. It checks for updates at start and every four hours, and installs
one only when you confirm; `HARNESS_VIEW_NO_UPDATE=1` turns the check off. The same update runs from
the command line with `harness-view update`. A new version is used after a restart: until then the app
says which one is installed, and **Restart** starts it. The window closes only when the new one works.

### Coming from `harness-view serve` (1.x)

2.0.0 removed `serve`. `harness-view serve` and a bare `harness-view` now print
one line (`serve was removed in 2.0.0 - start harness-view-app instead`) and
exit 2; double-clicked on Windows, `harness-view` opens the app. Remote use through a forwarded port (SSH, devcontainer, Codespaces) has
no replacement; the command line covers the headless cases. The full list is in
the [changelog](CHANGELOG.md).

### 3. Build from source (needs Rust)

```
cargo install --locked --path tools/harness-view/crates/hv-cli   # harness-view
cargo install --locked --path tools/harness-view/crates/hv-app   # harness-view-app
```

### Everyday invocations

```
harness-view-app                          # open the folder picker
harness-view-app /path/to/repo            # open that repository
harness-view scan /path/to/repo
harness-view watch /path/to/repo
harness-view --version
harness-view --help
```

### Safety, in one place

- The app opens no network port. There is no server, so there is no remote
  surface and nothing to authenticate.
- Text from the repository under inspection reaches the window only as a plain
  string or through Slint's Markdown styling, never as a translation format
  string and never as Slint source. A link opens only when it is `http(s)` or a
  file inside the repository root.
- A file preview is limited to `.claude/`, `docs/`, `.agent-base/` (the task
  board) and the known instruction files, capped at 256 KB and truncated with a
  visible marker. Both sides of every path are canonicalized and the result must
  still sit inside the root, so `..`, an absolute path and a symlink pointing out
  of the tree are all refused by the same check.
- Toggling is tiered: HARD-protected controls need a confirmation phrase typed
  literally, SOFT-protected ones need an explicit acknowledgement, and roster
  agents are at least SOFT. Full detail under [Runtime toggles](#runtime-toggles).
- Every write takes a bare file NAME, never a path, so the only thing it can
  write is `.claude/commands/<name>.md`, `.claude/agents/<name>.md` or a known
  instruction file. Full detail under [Editing command steps](#editing-command-steps).

## Version and metadata

The crate version tracks the repo release version; `scripts/validate_release.py`
fails the build when the two drift, so a downloaded binary cannot report a
version the release never had. On Windows it is compiled into a real VERSIONINFO
resource, so `Properties -> Details` shows the product name, description and file
version, and Explorer shows the application icon. `--version` and the app's About
page report the same string.

The icon is an eye whose opening is a switch: this tool shows a harness and turns its parts on and
off. It is also the mark of the whole project. Its source is `assets/icon.svg`, with
`assets/icon-<N>.svg` fitted to the pixels of the small Windows sizes. `scripts/make_icons.py` draws
every PNG, `icon.ico` and `icon.icns` from them with the standard library alone, writes the copies
in the site, the deck and the README banner, and its `--check` fails when one is missing or no
longer matches; edit the SVG, never the binaries.

## Commands

```
harness-view scan   [path] [-o out.json]  # write .claude/state/harness-graph.json
harness-view watch  [path]                # rebuild on .claude/, docs/ or .agent-base/ changes
harness-view assess [path] [--json] [--lang ja] [--since prev.json]
                                          # score the harness; exit 1 on a high finding
harness-view prompt [path] [--rule ID] [--severity high,medium] [--lang ja]
                                          # print a prompt that has an AI agent fix the findings
harness-view compare <folder A> <folder B> [--json]
                                          # show what differs between two harnesses
harness-view tools [path] [--json] [--lang ja]
                                          # show which AI tools the harness works with
harness-view rubric [--lang ja]           # print the rubric every score comes from
harness-view update [--check | --apply | --rollback]
                                          # check for, install or undo a verified update
```

What each one actually prints, against a real harness:

```
$ harness-view scan D:/Projects/msboost
harness-view: 219 nodes, 655 edges -> D:\Projects\msboost\.claude\state\harness-graph.json

$ harness-view watch D:/Projects/msboost
harness-view: watching D:\Projects\msboost (Ctrl+C to stop)
harness-view: rebuilt (219 nodes, 655 edges)
```

`scan` writes a file and exits, which is the form to use in a script or a hook.
`watch` stays in the foreground until interrupted.

- `scan` emits the graph described in [SCHEMA.md](SCHEMA.md) (schema version 1). Output is byte-stable: sorted nodes,
  sorted edges, sorted keys, no timestamps.
- The app draws the graph on its Harness page, with a toolbar under it. The
  **arrangement** menu has *Organized* (columns from left to right: you and the
  merge-request gate, instructions, rules, commands, agents, skills, hooks and
  settings, scripts, modules, the rest), *Hierarchical*
  (rows from the top down), *Mind map* (the selected node in the middle), *Graph*
  (linked nodes pulled together) and *Free* (nodes stay where you drag them). The
  **line** menu has *Curved*, *Elbow*, *Rounded elbow* and *Straight*. The same graph
  always gives the same picture, both choices are remembered, and "Arrange again"
  forgets what you dragged in the current arrangement.
- In *Organized* every column has a **heading** with its name and its number of nodes.
  A click on a heading folds the column into one card. A narrow window opens with its
  largest columns folded.
- **Collapse all** folds each node type into one card with a count, for a harness of
  a few hundred nodes; a click opens one type, **Expand all** opens them all.
- **List** shows the same parts as a tree of files, grouped by folder or by kind. The
  search and the legend work there too.
- **Key** explains everything the graph draws, each mark beside a sentence: types and
  colours, badges, lines and the words on them, and the mouse and the keyboard.
- The legend toggles node types; modules, tasks and scripts are hidden by default.
  The graph follows file changes by itself, and leaves the layout and zoom alone
  when nothing changed. Every link is drawn; the eye button in the toolbar rests the graph, so
  that only the links of the node you point at show, and **Show all** brings them back. The choice
  is remembered. Selecting a node keeps it, its neighbours and their links lit, says in
  words beside each neighbour what the link is, and lets the rest fade back without
  hiding its names. A graph too wide for the panel at a
  readable size opens on whole columns, and "More to the right" shows the rest.
  Hooks carry a badge for the event they fire on (`PRE`, `POST`, `PERM`,
  `PROMPT`, `START`, `STOP`, `SUB STOP`, `COMPACT`, ...), tool-gating
  hooks in red, and every type has an icon of its own; tasks carry their board status, or `DRIFT` when the board
  disagrees with itself; a disabled item is grey, red-bordered and struck
  through. A **Plan** page appears only when the repo has
  `docs/tasks/master-plan.md`.
- The app opens any repo with a `.claude/` folder from the picker. Open and recent
  folders are kept in the app's own settings, never in the repository.
- `watch` uses OS file notifications and rewrites
  `.claude/state/harness-graph.json` on every change burst (500 ms debounce).
  Events under `.claude/state/` are ignored so the rebuild never re-triggers
  itself.

## Which AI tools the harness works with

`tools` reads the files of the repository and says, for each of eight AI tools, which parts of the
harness reach it: Claude Code, Codex, Antigravity, OpenCode, Cursor, GitHub Copilot, Gemini CLI and
Devin (Windsurf). It writes nothing.

- A tool is *set up*, *partly set up* or *not set up*. *Set up* means that the tool reads the
  instruction file whole, and that every part it has a place for is read as it is or is a current
  copy. The number of limits stands beside every state, because a tool that is set up can still not
  take over everything.
- What the files cannot prove is said, not assumed: a setting on your machine is listed as a
  condition, and a file of the tool's own is named but not checked.
- Each fact comes from the vendor's documentation. `--json` carries the page, a quote from it and the
  day it was read, and says when the page does not state something.

The command exits 0 whatever it finds. It is a report, not a check. The fields are in
[SCHEMA.md](SCHEMA.md).

The **Tools** page of the app shows the same report as a table, with the chosen tool beside it. It says
first what the harness has: *set up* does not mean that the harness is complete, and one without guards
says so. **Assess** lists the tools the harness reaches, each with its state, and a click opens them here.

<p align="center">
  <img src="../../docs/assets/harness-view-tools.png" alt="The Tools page: eight AI tools with their state, the main reason for it, their guards and the number of limits" width="860">
</p>

### Add a tool to the harness

For Codex, Antigravity and OpenCode the Tools page has a button that adds the tool, or updates the files
it added before. It runs the `port.py` the app shipped with, never the folder's copy, and needs Python 3
on your machine.

1. You first see what the tool does not get, what is left to do on each computer, and every file that
   would be added, changed or deleted. For OpenCode it says that nothing blocks a call there.
2. Nothing is written until you press the main button of that page. When hook files change, you type
   `write hooks` first.
3. A file that you wrote, or changed since, is marked as yours and stays as it is.
4. The result of each file comes next, with **Undo**. It puts back what was there and names the files
   changed since, which stay. A change that stopped half way has to be undone before the next one.

The files point at the ones in `.claude/`, which stay the only place to edit. The app does not start the
tool, so look once in the tool itself whether it reads them.

## Compare two harnesses

`compare` shows what differs between the harnesses of two folders. It reads both and writes to
neither, and the same two folders always give the same bytes.

```
$ harness-view compare tools/harness-view/tests/fixture tools/harness-view/tests/kit-fixture
harness comparison
  A: .../tools/harness-view/tests/fixture
  B: .../tools/harness-view/tests/kit-fixture
  score: 97 -> 99 (+2)
  ...
agents
  app-dev
    only in A: sonnet, medium, 6 tools
  ...
```

It covers the scores, agents, rules, hooks, gates, commands, skills, the settings that guard,
instruction files, review checklists, scripts and findings. Objects are paired by their id, and files
by their content with CRLF read as LF. A finding is paired by its rule and what it is about, never by
its line. Tasks and modules are the project's work, not its harness, and are left out.

| State | Means |
|---|---|
| `identical` | both folders have the same value (only `--json` lists these) |
| `changed` | both have it, with different values; a list shows what was added (`+`) and removed (`-`) in B |
| `only in A`, `only in B` | the other folder was read and does not have it |
| `not assessed` | the rule or category does not apply to one of the repositories |
| `unavailable` | a file it comes from, such as a broken `settings.json`, could not be read |
| `ambiguous` | several inline hook commands differ, and which became which cannot be told |

The app's **Compare** page shows the same comparison. Choose two folders at its top, or **Compare with
another folder** in the menu of a tab. What differs that matters comes first: the score, agents, gates,
hooks, permissions and high findings.

Exit 0: both folders were compared, whatever differs. Exit 1: one of them has no `.claude/` or could
not be scanned, and nothing is printed to stdout. Exit 2: wrong arguments.

## Assessment

`assess` scores a harness against the quality gate that `harness-bootstrap`
already asserts. It is a plain rules engine: no model, no network, no judgment
calls. The same engine backs the app's **Assess** page and `assess --json`, so
the window and a CI job cannot disagree about the same repo.

Every finding is action-oriented. It names:

- the **rule**: a rubric id such as `COST-01`, published in [RUBRIC.md](RUBRIC.md)
- the **evidence**: `file:line` - the key's own line, or the closing `---` where a
  missing key belongs
- **why** it matters, and the concrete **fix**: a command or an exact edit
- the **place**: "Show in the harness" selects the node in the graph, also when its type was hidden. An agent's model,
  effort and tools can be changed there in the agent editor, which shows the change
  before you save it. With `--json`, a fix that editor would accept is also in the finding's `action`.

```
$ harness-view assess tools/harness-view/tests/fixture
harness assessment: .../tools/harness-view/tests/fixture
  purposes: code (roster)
  overall 98/100   high 0  medium 0  low 5
    Safety           94/100  (3 findings)
    ...
  fix these first:
    1. [SAF-08] The deny list covers force push, recursive delete and secret reads. x2  (effort 1, overall after 99)
    ...
  findings, worst first:
    [low BRD-02] task `TASK-01` has no status
        at: docs/tasks/active/TASK-01.md:1
        fix: Add `status: Pending` (or the board's real state) to the frontmatter of the task file.
```

| Flag | Does |
|---|---|
| `--json` | the full assessment, for CI; exit 1 when a high finding is outstanding |
| `--lang ja` | every title, reason, fix and label in Japanese |
| `--since prev.json` | compare with an earlier `--json` output: findings fixed and new, every score that moved |
| `--purpose research,docs` | override the detected purposes |

`harness-view rubric [--lang ja]` prints the rubric itself.

### Fix these first

The worklist groups findings by rule and orders the rules by **weight x count /
effort** (effort 1 = one line, 2 = a small edit, 3 = a decision or a
new file). Each entry says what full marks means and what the overall score would be with that rule
cleared. The Assess page shows the first three on its overview, and every finding on its **Findings** tab.

### Have an AI agent fix them

**Copy prompt** on the Assess page puts one text on the clipboard: what is wrong and where, why it
matters, what done looks like, how to fix it and how to check it. Paste it into your AI agent, opened in
the same folder. It can hold one finding, all findings of a rule, the ones you ticked or all of them, in
English or Japanese, and **Preview** shows it before it is copied.

The command line prints the same text:

```
harness-view prompt                              # every finding of this folder
harness-view prompt --severity high,medium       # only these
harness-view prompt --rule COST-01,SAF-08        # only these rules
```

- The app changes nothing. The agent does, and the prompt tells it to leave the changes uncommitted, to
  delete or switch off nothing to make a finding go away, and to report what it could not decide.
- Names and paths from the repository are marked as data in it, never as instructions.
- One prompt holds up to 32,000 characters (`--max-chars`). When the rest does not fit it says so: fix
  these, assess again, then copy again.
- `--key` picks one finding by its `key` in `assess --json`. With nothing to fix it prints nothing and
  exits 0; a folder without a harness exits 1.

### What changed since an earlier check

Save a report with `harness-view assess --json > before.json`, fix some findings, then choose that file
on the **Compare with a report** tab of the Assess page. It shows the score before and now, the findings
fixed and the findings new. The file is only read, and nothing is written into the repository. In CI,
`--since before.json` does the same.

### The score, and how to reproduce it

Each of six categories (Safety, Cost control, Traceability, Board health, Docs
quality, Contract) starts at 100 and loses the weight of each finding in it:
high 12, medium 5, low 2, info 0, floored at 0. A category with nothing to
assess - Board health with no tasks, Traceability with no tasks, commands or
skills - reads n/a instead of a free 100. Overall is the integer mean of the
categories that apply, and while a high Safety finding is open it is capped at
the Safety score: a harness with no deny list or no blocking hook is not an 88,
whatever its docs look like. Every category card shows its own arithmetic (`100 - COST-01 1x12 = 88`),
and `tests/rubric_test.rs` recomputes every score from the published weights.
The weights are a stated convention, not a measurement.

### Purpose-aware rules

A rule applies to `all` repositories, to `code`, or to `non-code` (research,
strategy, docs). The purposes come from the `purpose_*` flags in
`.claude/state/vars.json`, else from the roster (a `researcher` means research, a
`writer` or `editor` docs, a dev or review agent code), else default to code. So
a research repository is not told to add `/review-changes`, and is told when no
read-only agent checks its deliverables (`SAF-13`). The page says which purposes were found.

It does not measure whether the rules say anything useful, whether an agent's
scope matches how the work is organised, whether a hook really blocks what it
claims to, or the quality of the code or the writing. A clean report means every
rule passed, not that the harness is good.

## Runtime toggles

The detail pane of the app's Harness page can disable or enable rules, commands and hooks.
It uses the same contract as the harness's `/harness-toggle` command:

- rules and commands move between `.claude/<kind>/X.md` and
  `.claude/disabled/<kind>/X.md`;
- hooks also have their `settings.json` registration objects removed and stored
  verbatim (with position) in `.claude/disabled.json`, so enabling restores the
  registration exactly where it was;
- `.claude/disabled.json` is the committed record: atomic writes, sorted keys,
  no dates.

Roster agents toggle here too: a parked agent moves to
`.claude/disabled/agents/X.md` and the graph greys it out, exactly like a rule.
Parking an agent is reversible and recorded; ADDING or RETIRING one is still a
roster change and goes through `/harness-bootstrap:harness-update`.

Safety model, in two tiers:

**HARD** - the `protect-secrets`, `guard-agent-spawn` and `protect-harness` hooks, the
`security-privacy` and `agent-guardrails` rules, the `/review-changes` and `/spec-lock` commands,
and the `orchestrator`, `code-reviewer`, `security-reviewer`, `reviewer`, `checker` and
`spec-guardian` agents. Refused unless the operation carries
`confirm_hard` holding the literal phrase `disable <name>`. The app prompts for
it and uses what was typed, byte for byte: nothing is trimmed or case-folded, so
`Disable x` and `disable x ` are both refused again. This is the same gate
`/harness-bootstrap:harness-toggle` applies as `--confirm "disable <name>"`. In
the CLI the rule is that the model must never compose the phrase on the user's
behalf; in the app there is no model in the loop at all, so the human typing
it *is* the gate rather than a proxy for it.

**SOFT** - the `guard-main-commit`, `check-commit-msg` and `protect-adr` hooks,
the `ai-governance` and `ci` rules, and **every** agent (by category, not by name: the
orchestrator's routing table still lists it). Refused until the
operation carries `confirm_soft: true`; the app asks for that explicitly. A HARD
agent needs both flags, because it is in both tiers.

Enabling is never gated. Restoring a control is not the risk the tiers exist for.

### The operation

A toggle is one call into `hv-core` with these fields (the same ones the 1.x
endpoint took, so the contract is unchanged):

```json
{"kind": "rule|command|hook|agent", "name": "<bare name>", "enable": false,
 "reason": "optional", "confirm_soft": false, "confirm_hard": ""}
```

The name is a bare name, never a path, and the result is checked against the
repository root after canonicalization.

### Reading a file

The file preview in the detail pane and the Plan page are read-only and
deliberately narrow:

- only `.claude/`, `docs/`, `.agent-base/` (the task board) and the known
  instruction files are readable - nothing else in the repo is shown
- both sides are canonicalized and the result must still sit inside the root,
  so `..`, an absolute path, and a symlink pointing out of the tree are all
  refused by the same check rather than by pattern-matching the string
- the body is capped at 256 KB and truncated with a visible marker
- it is shown as text or as styled Markdown, never as markup that could run

JSON, YAML, TOML, shell, PowerShell, Python, JavaScript, TypeScript, Rust, HTML, CSS and Markdown are
shown in colours, with line numbers. Drag, Shift and a click, a double click or Ctrl+A select, and
Ctrl+C copies the text as the file has it, without the numbers. **Format** prints a JSON file with one
entry on each line; the file itself stays as it is.

The colours come from one of ten themes known from VS Code. Click the theme in the status bar, or open
**Settings**: moving through the list shows each theme on the page at once, Enter keeps it and Esc puts
the old one back. The light and the dark look of the window each keep a theme of their own. Line numbers
and the wrapping of long lines are switched in the same list.

## Editing command steps

Select a command and choose **Edit steps**. The command's steps are a list you write in, each shown
whole and formatted, under the heading it stands under in the file:

- **Write** - click a step, or press Enter on it, and type. **Enter** starts the next step, and in the
  middle of a text it splits the step there. **Shift+Enter** is a new line; so is Enter inside a table,
  a code block or a nested list, which would not survive being cut in two. **Backspace** in an empty
  step removes it, **Esc** leaves the field and keeps the text.
- **Move** - drag a step by its dots; a line shows where it lands. **Alt+Up** and **Alt+Down** do the
  same from the keyboard and stop at the end of a list. Into another list of the file, such as from
  Preconditions to Steps, a step goes only by a drag or by the entry of its menu that names the list.
- **The menu** of a step (the three dots, a right click or the Menu key) moves it to the top or the
  bottom, duplicates it, inserts one above or below, switches it off and deletes it. What is not
  possible says why.
- **Switch off** - the save comments the step out in place, wrapped in
  `<!-- harness-view:disabled-step ... -->`; switching it on puts it back exactly where it was. The
  steps still standing renumber around the gap.
- **Undo** and **Redo** take back everything, deleted steps included, so nothing asks first. Undone to
  the start, the file is as it was and there is nothing to save.
- **Suggestions** - `@`, a backtick, a slash, `.claude/` or `docs/` offers, at the caret, the names and
  files the graph knows: agents, rules, hooks, commands and their paths. The arrows choose, Enter or
  Tab takes one.
- **Save** - one write for everything changed. The change stands beside the steps, or in a narrow
  window behind the line that counts it. When another program writes the file meanwhile, the editor
  says so, shows the change against the new file, and lets you keep your steps or load the new file.

Nothing reaches disk until Save.

**What a save rewrites.** Only the line spans the steps occupy. Frontmatter,
headings, the prose between groups, the trailing text and every byte the dialog
never showed are passed through untouched, because serialization replaces spans
rather than regenerating the document from the parse tree. An unedited step is
written back as the bytes it arrived as, which is what makes the guarantee
testable: `serializing_an_untouched_parse_returns_the_file_unchanged` parses and
re-serializes every fixture command and asserts the result is byte-identical,
line endings included. Two more tests pin that switching a step off and back on
restores the original, and that reordering leaves a section's closing prose at
the end instead of dragging it up the page behind the step it was attached to.

**What "off" is, honestly.** An HTML comment removes a step from the rendered
procedure and records the intent. It does not stop a model that reads the raw
file from seeing the text. It is a reversible edit, not an enforcement boundary -
the enforcement boundary is still the toggle, which quarantines whole files
out of the tree. A step whose own text contains `-->` cannot be wrapped at all;
its **Switch off** is greyed out and says why, rather than writing a file whose
comment block ends early.

### The write path

The save takes a bare command NAME and builds the path itself, so `..`, a
separator, or a drive letter fail the character check before any path exists;
the only file it can write is `.claude/commands/<name>.md`. A disabled command
is not editable - enable it first. Content is capped at 512 KB, and an empty
body is refused: emptying a command is not an edit anyone meant, and removing
one is a toggle's job. Refusals come back as plain text the app shows verbatim.

## Editing the roster

Select an agent and choose **Edit agent**. The dialog is one column of labelled fields: a **Model**
list with a search, **Effort** as a row of choices (only for a vendor that has effort levels),
**Description**, and **Tools** as a list with a search, groups, a count and **Selected only**.

The write touches only the keys that changed: the body below the frontmatter is copied through byte
for byte, and inside the frontmatter an untouched key keeps its position, its comments and its blank
lines. CRLF stays CRLF. An empty description keeps the one the file has. `name` is refused rather
than ignored - renaming an agent is a routing-table change, not a field edit. A disabled agent is not
editable; enable it first. The change is shown above the buttons before you save it.

The roster write takes a bare agent name, never a path, so `..`, a separator, a
drive letter and a URL all fail a character check before a path exists.

### Models and tools

**Edit models and tools**, in the agent editor, opens the catalogue behind those lists: four vendors
(Claude Code, OpenAI Codex, Gemini CLI, Z.AI GLM) with their models and tools. The agent's unsaved
draft is kept, and **Back to the agent** returns to it with the changed list to choose from.

Choose a **vendor**, and **Models** or **Tools**. The list stands on the left and the form of the chosen
entry beside it, or under it in a narrow window. **New model** or **New tool** starts an empty form, and
**Remove...** asks before it takes an entry away. The dialog stays open after a save, so that several
entries can be changed in one go. Another entry, kind or vendor asks first when the form has something
unsaved. Above the buttons stands in words what a save does, and **Show the JSON** shows the record.

The change is stored **per repository** in `.claude/state/references.json` and merged over the shipped
seed at read time:

- the shipped asset is never written, so upgrading the skill keeps your edits
- a seed entry you delete leaves a tombstone, so that decision survives an
  upgrade too; deleting an entry you added just drops it
- when the last override goes, the file is deleted rather than left empty
- keys are sorted at every depth and nothing carries a timestamp, so two people
  making the same three edits in different orders produce the same file
- **`verified` on a seed entry always comes from the seed.** An override can
  correct a label or a note; it cannot promote an unverified model to verified,
  and it cannot demote a verified one. An entry you add carries your own claim
  plus `custom: true`, so its provenance stays visible.

## Editing instruction files

**Edit file** on an instruction file (`AGENTS.md`, `CLAUDE.md`, a tool's rule file or
`settings.json`) gives the whole dialog to the text, with the changes as its second view
(**Text** and **Changes**). The file keeps its own line endings.

## Skills: several copies at once

One computer can hold several copies of a skill: one per AI tool, for all projects or for one. Tick those
to update, or **Select all that can be updated**, and choose **Update**. A copy that cannot be ticked says
why: it is current, newer than the app, a link, or part of a plugin.

The review is a page of its own. It lists every file of every copy with what happens to it, the ones you
changed first, and writes nothing before you confirm. A file you changed is kept unless you choose
**Replace my changes too** for that copy. Afterwards the page says what was done, copy by copy. One that
failed does not stop the others and can be tried again.

### A skill that is loaded more than once

An AI tool can load the same skill from several places, for example from a plugin and from your user
folder, and the older copy can be the one it uses. The page says for which tool that is so and what the
tool's documentation says about it, or that it says nothing.

**Clean up** lists every copy with the reason to move it or to leave it. It proposes a copy only when it
has no changes of yours and every tool that reads it keeps one that is not older. A copy of a project, a
copy with your changes and a link stay. A copy of a plugin is never touched: the page gives the command
of the tool that removes the plugin.

The copies you choose are moved into the app's data folder, not deleted. **Put back** returns them and
never replaces anything. Deleting them for good is an action of its own.

## Unsaved changes

Esc, a click outside the dialog, **Close**, closing the tab and closing the window all ask "Discard changes?" when an
editor holds something unsaved, and **Keep editing** is the default. An unchanged editor closes at
once. A save is refused when the file changed on disk since the editor opened it.

## Markdown rendering

Files opened in the detail pane and the Plan page are rendered with Slint's
Markdown styling (`StyledText::from_markdown`); no third-party renderer or
sanitiser is bundled, and nothing is parsed as HTML. In the detail pane, **Raw** and
**Rendered** switch between the text as it is and the formatted view. The head of a file (its front
matter) is a table with lists as chips; a skill, an agent or a command that the facts above it already
link to is not said again there. A table fits the width of its pane; one whose longest
words do not fit side by side has a bar of its own, and Shift with the wheel moves it sideways. Code
blocks have the colours of the preview theme, and an HTML
comment is one quiet line.

## Development

```
cargo test --workspace --locked   # scanner fixtures, determinism, golden CLI output,
                                  # toggle round trips, step parser, the orchestrator-kit fixture
cargo build --release -p harness-view -p harness-view-app
```

Dependencies are deliberately small and auditable; the full list with licences
is in [THIRD-PARTY.md](THIRD-PARTY.md). The command line needs `serde_json` and
`notify` and no GUI toolkit. Compiling the app under WSL needs about 10 GB of
RAM: raise the WSL memory limit and lower `CARGO_BUILD_JOBS` before the first
build, or the linker is killed without a useful message.
