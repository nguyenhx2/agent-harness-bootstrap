# Changelog

All notable changes to the `harness-view` tool are documented here.

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning: [SemVer](https://semver.org/).
This tool is versioned and released together with the two skills under one repo version - see
[`docs/RELEASING.md`](../../docs/RELEASING.md). Its `Cargo.toml` version is gate-enforced against
that number, so the binary can never report a version the release does not carry.

## [2.2.0] - 2026-12-24

Preview themes and a status bar, the plan as a linked tree, a step editor to write in, and one drawing
for a change of the window's size.

### Added

- **Ten preview themes** (#117, ADR 0017): Light+, Dark+, GitHub Light and Dark, Solarized Light and Dark,
  Monokai, Dracula, Nord and One Dark, one kept for the light look and one for the dark. The picker, in the
  status bar and in Settings, shows a theme while you point at it; Esc puts the old one back. They colour
  file previews, Markdown code, the plan and every diff.
- **Code previews** with line numbers, a switch for long lines, selection beyond the screen, and "Format"
  for JSON (#117).
- **A status bar** (#117): time of the scan, score and findings, nodes and links, a running operation,
  activity; theme, language, look and version on the right. It drops whole items when it is narrow.
- **A sentence for each of Claude Code's 44 shipped tools** (#119), on hover and with the keyboard, in
  English and Japanese, and clearer groups of tools. An MCP tool names its server.
- **Links in the facts of a node** (#118): skills, agents, commands, tasks and files that the graph knows,
  with the menu of the node. A skill that is not found says so.

### Changed

- **Plan is a tree** (#118, ADR 0018) of phases, tasks, what a task waits for and what needs it. Group by
  phase, status, owner, priority or not at all; the headings sort inside a group. The preview has the
  task's facts and file with links and a way back. What is open is kept per folder.
- **Edit steps is a list you write in** (#120, ADR 0019). Enter starts or splits a step, Shift+Enter adds a
  line, Backspace joins. Drag by the dots or press Alt+Up and Alt+Down, also into another list by drag or
  menu. Undo covers everything. A save writes only the lines you changed, and prose between steps stays.
  When the file changed on disk you keep your steps or load the new file.
- **Every line of the graph is drawn** when a folder opens (#116). A choice you saved is kept. With the
  software renderer a graph of more than 150 links still opens without them.
- **Colours for buttons and menus** (#119, ADR 0014): red deletes, amber turns off or stops, green turns on.
- **The description of an agent** is shown whole and grows with its text (#119).
- **"Agent" instead of "seat"** in the window, in `assess`, `rubric` and the copied prompt (#119).
- **Markdown previews** have a clear rhythm of headings, tables that share the width of their pane, and the
  front matter as a table (#117, #118). The Slint badge on About is small (#119).

### Fixed

- **A change of the window's size draws a page once** (#116, ADR 0016). The graph went through two or three
  different pictures, and a page with a scroll bar was drawn for a quarter of a second.
- **Tasks below an HTML comment in the plan's index were lost** (#118), and rows of other tables were taken
  for tasks. Cycles and missing dependencies are marked. An id such as `TASK-048b` is a task of its own.
- **Inline code with a hyphen** stood in two boxes (#117).
- **The question before a model or tool is removed** ran out of its box (#119).
- **Tab stays inside an open dialog** (#120). From its last button it went on to the navigation behind it.
- **A Markdown table was cut off at the edge of its pane** (#118). Its columns share the width, and one that
  still does not fit moves by its own bar or by Shift and the wheel.

## [2.1.0] - 2026-12-23

Several folders in one window, a comparison of two of them, a prompt that has an AI agent fix the
findings, and one design for every page.

### Added

- **Folders as tabs** (#108, ADR 0012). Each keeps its own page, selection and filters, and all of them
  come back after a restart. An operation goes on in the background. Closing a tab with an unsaved edit
  or a running operation asks first.
- **Compare,** a page and `harness-view compare <folder A> <folder B> [--json]` (#108): scores, seats,
  rules, hooks, gates, permissions and findings of two harnesses. It only reads.
- **Copy prompt** on Assess and Plan, and `harness-view prompt` (#111): one text with what is wrong,
  where, why, when it is done and how to check it, for one finding, a rule, the ticked ones or all. Text
  of the repository stands in it as data only. At most 32,000 characters (`--max-chars`).
- **`harness-view tools [--json]`** (#111, ADR 0013): which parts of the harness reach each of eight AI
  tools, and what is lost, with the vendor's page behind every fact. It exits 0 whatever it finds.
- **A Tools page** with the same report (#111): a table of the tools with their logos, and beside it the
  parts, files, limits and conditions of the chosen one. Assess lists those the harness
  reaches.
- **Add Codex, Antigravity or OpenCode from the Tools page,** or update their files (#111). Every file and
  what the tool does not get come first, and nothing is written until you confirm; a change of hook files
  needs typed words. Files you wrote or changed stay. **Undo** puts the last change back and names the
  files changed since, which stay. It needs Python 3.
- **Menus and shortcuts** (#107, ADR 0014) on tabs, nodes, files, findings, tasks and skills: right
  click, the Menu key or Shift+F10. An entry that is not possible says why.
- **Copies of a skill that compete** (#114, ADR 0015): Skills says which AI tool loads a skill more than
  once, and what its documentation says about that. **Clean up** moves the copies you choose into the
  app's data folder, and **Put back** returns them. One with your own changes, of a project, of a plugin
  or behind a link stays.
- **Several skill copies updated in one go** (#107), reviewed on a page of its own: every file first,
  then the result copy by copy, with a second try for those that failed.
- **`name` and `extra` in every finding of `assess --json`:** what it is about, and its second value.

### Changed

- **The graph rests without its lines** above 150 links and shows those of the node you point at; "Show
  all" brings them all. Columns have headings that fold them, every type has its icon, two nodes have one
  line between them, and its words stand beside the neighbour.
- **The columns of Organized have a new order,** from you and the gate to hooks, scripts and modules.
- **The List is a tree of files,** by folder or by kind.
- **Navigation in two groups,** "This folder" and "App". The title row and the status bar are gone:
  Reload is in the page header, the version on About.
- **Assess** has four tabs: overview, findings, compare with a report, how it is scored.
- **Plan, Activity and Operations** are tables with the details beside them. Plan marks a task whose own
  file has another status, and Activity says whether it is off, empty, idle or running.
- **Models and tools** has its list beside the form, stays open after a save, and asks before another
  entry takes the place of an unsaved one.

### Fixed

- **A clean "Models and tools" editor over a changed seat let the window close,** and the edit was lost.
- **A finding whose line moved** counted as fixed plus new against a saved report, in the app and with
  `--since`.
- **The installed version was offered again** after an update (#113). The app and
  `harness-view update --check` know what is installed, also when another window or the command line put
  it there. **Restart** starts the new version and closes the window only when that one works.
- **The Windows list of installed apps kept the old version** after an update or a rollback (#113).
- **Zooming filled the memory:** the graph got a new layer texture at every zoom step.
- **Long descriptions, prompts, commands and paths were cut** in the graph and the detail pane (#107).
- **Messages showed Windows paths with the `\\?\` prefix.**
- **A link said "invokes" or "delegates"** where a file only names a command, an agent or a hook. It says
  "names" now.

## [2.0.2] - 2026-12-23

### Fixed

- **The fix for an unregistered hook works from a subfolder.** The command it suggests starts from
  `${CLAUDE_PROJECT_DIR}` instead of a relative path (#110). No score or rule changes. The scanner reads
  the new registration forms, PowerShell's included, and still reads the old ones.

## [2.0.1] - 2026-12-23

The reported screens are rebuilt on one set of controls, and the app has a proper name.

### Fixed

- **An unsaved seat no longer disappears.** "Edit models and tools" keeps the seat's draft and comes back
  to it, with the changed list to choose from.
- **Closing a changed editor asks first.** Esc, a click outside, Close and closing the window ask "Discard changes?", with
  "Keep editing" as the default. An unchanged editor closes at once.
- **Models and tools:** another vendor or kind starts an empty entry, so an id never moves to a vendor it
  was not typed for. Choosing an entry fills in all of its fields. A tool's description and group are
  saved; before, what was typed for a tool was dropped.
- **A dialog is never wider than it needs.** It was as wide as its longest line; it now has one of three
  widths, and its buttons stay in sight while the content scrolls.
- **Text is 14 px throughout.** Text without a size of its own was drawn at 12 px beside 14 px controls.
- **Contrast in the light theme:** the colours of hooks, commands, rules, modules, documents and disabled
  items in the graph are darker, so their white labels can be read.

### Changed

- **The app is called Harness View** in its window, menus, installer, shortcut and file properties, and the
  skills Harness Bootstrap and Spec Builder. The command, the file names and the folders stay
  `harness-view`. The installer replaces the shortcut and the list entry of 2.0.0.
- **The seat editor** has one column of labelled fields: a searchable model list, the effort as a row of
  choices, and the tools as a list with a search, groups and "Selected only". What a save changes stays in
  sight above its buttons, here and in the steps editor.
- **Models and tools** shows the vendors by name with their icons, a searchable list of entries, and what
  a save does in words. The JSON is one click away.
- **The plan of a skill install is a table.** Your changed files come first, the counts filter it, the
  files are grouped by folder, and the status stands next to the name.
- **The instruction editor** gives the whole dialog to the text; the changes are its second view.

## [2.0.0] - 2026-12-22

The browser viewer becomes a desktop app, and this tool becomes the only scanner of the harness
graph. Read "Upgrading from 1.x" first.

### Upgrading from 1.x

- **`serve` is removed,** and a bare `harness-view` starts nothing: in a terminal both print one line and
  exit 2. Start `harness-view-app <path>`, and take `serve` out of scripts. On Windows a double-click
  on `harness-view` opens the app.
- **No remote use through a forwarded port** (SSH, devcontainer, Codespaces). `scan`, `watch`,
  `assess [--json]` and `rubric` cover a headless machine.
- **Nothing else refreshes the graph.** The harness no longer ships `harness-graph.py`, so run
  `harness-view scan` where something reads `harness-graph.json`.
- **`/spec-lock` and the `checker` seat joined the HARD tier:** switching one off takes the typed
  phrase.
- **1.x has no updater.** Download 2.0.0 by hand once; later versions update themselves.

### Added: the desktop app

- **`harness-view-app`** (Rust and Slint), shipped beside `harness-view`. Pages: Harness (graph
  and list, file preview, toggles, the steps, roster, reference and instruction editors), Assess,
  Plan, Maps (code, docs and harness graph files), Activity, Operations, Skills, Settings and About.
  English and Japanese, light and dark.
- **Operations** come from a closed list compiled into the app. It runs only the scripts it shipped
  with, never a repository's copy, and shows the plan before anything is written.
- **Activity** is off until you enable it for a repository. It keeps no prompt, reply or tool output,
  and nothing leaves the machine.
- **Skills** lists the copies of both skills per tool and scope, and installs or updates them from
  the signed release, showing every file first.
- **Signed self-update.** `harness-view update [--check | --apply | --rollback]` and the app accept
  only a minisign-signed `manifest.json`, check size and SHA-256, and keep the previous version.
  `HARNESS_VIEW_NO_UPDATE=1` turns it off. An update that was cut short is undone at the next start,
  and a later release may add files or artifact kinds without stranding a 2.0 copy.

### Added: an icon of its own

- **The app icon is an eye whose opening is a switch** (#104), in place of the project's shield. It
  is drawn for each size Windows asks for, so the title bar and the taskbar at 100, 125, 150 and
  200 percent show whole pixels instead of a shrunk picture. It is now the mark of the
  whole project too.

### Added: arrangements, line styles and a Key for the graph

- **A toolbar under the graph** (#96) replaces "+", "-", "Fit" and "Reset positions": Key, zoom out,
  the zoom (a click sets 100%), zoom in, fit, arrangement, line style, arrange again, expand all and
  collapse all. Each is an icon with a tooltip and an accessible name, and no node is drawn under it.
- **Five arrangements** in place of Flow and Force: Organized (the columns of Flow), Hierarchical,
  Mind map around the selected node, Graph (the springs of Force) and Free, where nodes stay where
  you drag them. Each arrangement keeps its own dragged positions.
- **Four line styles:** Curved, Elbow, Rounded elbow and Straight, for the Harness and Maps pages.
- **Collapse all** folds each node type into one card with a count; a click opens one type.
- **A Key** that explains every type, badge, line and control that the graph uses. It is built from
  the tables that draw the graph, and a test fails when a mark has no sentence.

### Added: installer and portable copy

- **A Windows installer** (`harness-view-windows-x64-setup.exe`), per user, with no administrator rights: a Start menu
  entry, PATH only when ticked, and an uninstall that keeps your settings. The self-update and a
  newer installer both upgrade the same folder; an older installer changes nothing.
- **The archive of every platform is a portable copy** and says so in its name: settings, log, caches
  and update state stay in `harness-view-data` beside the program and nothing goes to the user folder.
  Delete `harness-view.portable` to use the user folder. An update keeps the mode of the copy it updates. Settings shows the mode and the full data path, and
  a folder that cannot be written is reported on every page instead of falling back.
- **Every download is in the signed `manifest.json` and in `SHA256SUMS`.**

### Changed: names of the downloads

- **One file per system, named for it** (`harness-view-macos-apple-silicon-portable.tar.gz`), the same in
  every release, so `releases/latest/download/<name>` works. 1.x names held the version and a target
  triple; a script that builds such a name has to change. `VERSION` inside says which version it is.
- **No `.sha256` file beside each download;** `SHA256SUMS` lists them all.

### Added: review checklists in the graph

- **`.claude/review/*.md` are nodes** of their own type, `review`, on the map, in the legend
  ("checklist") and in `scan`, with a `cites` edge from every seat that reads them (#96). They are
  not rules: nothing loads them into a session, so rule counts, `gates` edges and the assessment
  are what they were. The graph `version` stays 1; a consumer that switches on `type` sees one new
  value. The edge-case golden graph was re-recorded with `HV_GOLDEN_BLESS=1` for the two checklists
  added to its tree; the other golden files did not change.

### Fixed

- **The archives of 1.x carried no `LICENSE` and no `THIRD-PARTY.md`.**
- **A fresh harness scored 97** because `assess` counted `spec-check.py`, named conditionally by
  three commands, as a missing script (also in 1.25.0).
- **`assess` gave 100 to a harness that had lost its only reviewer.** A review command whose seats
  are all missing or switched off is now `no-review-gate`. A researcher beside a code seat no longer
  changes the detected purpose, and SAF-13 no longer repeats SAF-01.

### Removed: `harness-view serve` (migration)

`serve`, the local web page and everything behind it are gone (ADR 0008). Read this first if you
used the browser UI.

- **What replaced it.** `harness-view-app`, a native desktop window shipped next to `harness-view`
  in every release archive. The Harness page has the graph and a list, with the file preview, the toggles
  and the steps, roster and reference editors in its detail pane; Assess has the score, the
  worklist, what changed since the last check and the rubric; Plan shows the master plan.
- **How to open it.** Double-click `harness-view-app`: with no arguments it opens a folder picker.
  `harness-view-app <path>` opens that repository directly. On Windows it is a GUI program, so no
  console window opens.
- **What the old commands do now.** `harness-view serve [path] [--port N]` and a bare
  `harness-view` (what a double-click on 1.x's executable ran) start nothing. Each prints one line
  to stderr - `harness-view: `serve` was removed in 2.0.0 - start harness-view-app instead` - and
  exits 2, so a script that still calls `serve` fails loudly instead of hanging.
- **What does not come back.** Using the viewer through a forwarded port (SSH, a devcontainer,
  Codespaces) ends with the server. The command line covers the headless cases: `scan`, `watch`,
  `assess [--json] [--since]` and `rubric`.
- **Unchanged.** `scan`, `watch`, `assess` and `rubric` keep their arguments, exit codes and output
  byte for byte (golden files in `crates/hv-cli/tests/golden/`). The assessment
  schema is unchanged, including the `action` field of a finding; the graph schema gains the
  `review` type (above) and nothing else.
- **Dependencies and files.** The `tiny_http` dependency, `ui.html`, the four `ui*.js` files and
  the vendored `marked` and DOMPurify are deleted; the repository no longer ships JavaScript for
  this tool, so `scripts/check_js.py` no longer has a viewer target and the CodeQL JavaScript
  run covers only the landing page and the standalone pages.
- **Docs.** The README, SCHEMA and the Harness View wiki page describe the app; the endpoint
  sections (`/toggle`, `/command`, `/agent`, `/file`, `/paths`, `/browse`) became descriptions of
  the same checks as the app applies them.

## [1.25.0] - 2026-12-22

No functional change. The version moves with the repo release, which moves the review checklists out
of the rules and adds opt-in pipeline gates; the UI screenshots are retaken from this build.

## [1.24.0] - 2026-12-22

### Added

- **The agent editor offers the `fable` model and effort `max`**, from the updated reference list in
  `models-and-tools.json`.

### Changed

- **`scan` reads a per-folder `AGENTS.md` or `CLAUDE.md`** created in a folder that had none, in watch
  mode too, instead of waiting for another change.

### Fixed

- **A harness file that was a symlink was written through to its target.** Writers now refuse a link and
  name the file it points to; the graph output is replaced by a rename and cannot be redirected.
- **A request repeating `Host`, `Origin` or the token header** was judged by the first copy only; it is
  refused with 403.
- **A toggle journal was trusted too far.** It is validated in full, kept inside `.claude`, and a move
  never replaces an existing file, so recovery cannot rewrite or delete files elsewhere.
- **Enabling a hook panicked when `settings.json` was not an object.** It is refused with 400.
- **`serde_json` 1.0.151** carried RUSTSEC-2026-0649, -0650 and -0659; updated to 1.0.157.

## [1.23.0] - 2026-10-29

### Changed

- CON-02 (no routing tiers) explains the tier table by what it now decides - how much checking a
  change gets - instead of "which changes earn the orchestrator". Scoring is unchanged.

## [1.22.1] - 2026-10-23

No functional change. The version moves with the repo release, which packages the two skills for
the Claude plugin directory and the `skills` CLI; the UI screenshots are retaken from this build.

## [1.22.0] - 2026-10-16

### Added

- **SAF-14, harness-unprotected (Safety, medium).** A harness whose blocking hooks are active but
  whose `.claude/hooks/` and `.claude/settings*.json` nothing guards is reported: a guard an agent
  can rewrite is one `echo >> .claude/hooks/...` away from `exit 0`. An active `protect-harness`
  hook, or a deny or ask entry naming `.claude/hooks`, satisfies it. The rubric has 31 rules.

### Changed

- **A category with nothing to assess is n/a, not 100.** Board health with no tasks, and
  Traceability with no tasks, commands or skills, are shown as n/a on the page and in the CLI and
  are left out of the overall mean. Before, an absent board scored as a perfect one.
- **An open high Safety finding caps the overall score at Safety.** The mean of the categories that
  apply still stands otherwise. A harness with no deny list, no blocking hook and no review gate
  went from 88 to 59. The JSON carries `applies` per category and `capped_by_safety`; the worklist's
  "overall after fixing" uses the same method, so fixing the capping finding shows its real worth.
  `RUBRIC.md` and `RUBRIC.ja.md` state the method; `tests/rubric_test.rs` recomputes it.

## [1.21.2] - 2026-10-14

### Changed

- **Faster to load and to lay out.** The page asks for the first graph before it compiles its
  scripts, so the server scans while the browser parses; the Graph layout reads positions from
  typed arrays instead of looking them up by id inside its O(n^2) loops (the same layout to the
  last bit, about 3x cheaper); and the content-reference extractor no longer copies every word it
  reads. On a 219-node harness: script time per load 195 -> 97 ms, Graph tab 195 -> 113 ms,
  `/graph.json` about 20% faster. Output is byte-identical; a test holds the new extractor to the
  old one over 1,000+ real files.
- `protect-harness` is in the HARD tier of the toggle: switching it off takes the typed phrase
  `disable protect-harness`.

## [1.21.1] - 2026-10-14

No functional change. The version moves with the repo release, which changes only the intro
video, the video page and the landing page.

## [1.21.0] - 2026-10-14

No functional change. The version moves with the skills; the instruction-length budget it scores (COST-06) is now also enforced by the skill's `harness-check`.

## [1.20.1] - 2026-10-14

No functional change. The version moves with the skills.

## [1.20.0] - 2026-10-14

### Added

- **Every deduction explains itself:** a rule ID, `file:line` evidence, why it matters and the fix,
  with five one-click fixes. `RUBRIC.md` and `RUBRIC.ja.md` are generated from the rules and each category shows its arithmetic.
- **A "fix these first" worklist and a since-last-check diff,** so a re-check after a fix is fast.
- **orchestrator-kit installs and non-code repos:** the `.agent-base/tasks` board with drift
  detection, every subagent frontmatter field, hooks on every event, purpose-aware scoring. A Japanese UI and docs.

### Fixed

- Hooks declared in agent frontmatter were reported as unregistered; `tools: Agent(a, b)` was split
  at the comma; a BOM hid a file's frontmatter; a docs repo got a false "no review gate".
- Auto-refresh re-laid out the page every tick; DOMPurify 3.1.6 -> 3.4.16 for its published XSS advisories.

## [1.19.3] - 2026-10-13

No functional change. The version moves with the skills.

## [1.19.2] - 2026-10-13

### Fixed

- **A harness whose files plainly name each other rendered as unconnected boxes.** References are
  now read from the files: a `.claude/` path, a bare file name, a `/command`, an exact code or bold
  span, a hyphenated slug, or frontmatter `skills:`. A single word in prose still never counts.
- **A sourced helper script showed as an unregistered hook.** A `.sh`/`.ps1` that another hook
  sources is now a `library` (badge LIB), not OFF, and no longer raises a `hook-unregistered` finding.

### Changed

- **Licence: PolyForm Noncommercial 1.0.0 to [AGPL-3.0-only](../../LICENSE.md).** Free for any use;
  a modified build that is distributed or served over a network must publish its source.
- Edges are typed by their two ends: `enforces`, `sources`, `runs`, `cites`, `uses`, `delegates`,
  `invokes`, `refers`. See `docs/HARNESS-GRAPH-SCHEMA.md`.

## [1.19.1] - 2026-08-24

### Fixed

- **`serve` starts on Windows.** It bound one hardcoded port and gave up. Windows reserves bands of
  the ephemeral range for Hyper-V and WSL, and a bind inside one fails with `os error 10013` - an
  ACCESS error, not an in-use error - so the default 7420 failed out of the box on a normal Windows
  11 machine, with a message that read like a permissions problem, and left nothing listening. It
  now falls back through a candidate list and prints the port it took. The browser is opened AFTER
  the bind, since the port asked for is not always the port bound.
- **Reading and editing a file are one box.** They were two, each claiming `flex: 1 1 auto` with its
  own minimum height, so an editor nobody had opened still reserved 140px and pushed the file's own
  content below a band of empty space - and Edit then opened a second framed box under the first,
  showing the same file twice. Now one box: the file's name, a Preview/Code switch and Edit floating
  at its top right, and Edit swaps the body in place. The file loads on open.
- **A control that does not apply says so.** A repository with no board simply had no `task` filter,
  and the Master plan button removed itself, so one repo showed a control and another showed a gap.
  Both now appear disabled, with "not available for this project" on hover.
- **A long list uses the dialog it is in.** `tools (44)` scrolled inside a hardcoded 210px with
  roughly 200px of dialog empty beneath it.
- **The completion popup lists its own triggers** - `@` anything, `` ` `` a rule or agent, `/` a
  command, `docs/` a file path - pinned, so the row explaining how to open the list is not itself
  below the list it explains.

### Changed

- The header carries a mark, the name **Harness View**, and one line saying what the tool is for.
  `harness-view` in bold monospace read as a command someone had pasted into the toolbar.

## [1.19.0] - 2026-08-24

### Added

- **`assess` reports a per-folder contract that governs a subtree and says almost nothing.** A
  nested `CLAUDE.md` applies to every change under its directory, so an empty one is worse than
  none: the folder reads as governed and whoever opens the file to learn how stops looking. Whether
  the rules inside are right is not something a scanner can know, and it does not pretend to.

## [1.18.2] - 2026-08-21

### Added

- **Every `CLAUDE.md`, not just the one at the root.** A project can carry one per folder - Claude
  Code reads the copy governing the directory being worked in - and this viewer treated it as a
  single file at the top. A repo with `src/CLAUDE.md`, `src/api/CLAUDE.md` and `docs/CLAUDE.md`
  showed **one** contract in the graph and obeyed four, which is worse than showing none: a viewer
  whose whole job is "here is what governs this repository" is believed. Every copy is now its own
  node, and every copy is editable. `AGENTS.md` is treated the same way.

  The walk is capped at 8 levels and 200 files, skips dot-directories and vendored or build trees -
  a `CLAUDE.md` under `node_modules` belongs to someone else's project - and does not follow
  directory symlinks. The nested path is validated component by component before any path is built,
  and the last component must be the file itself.
- Tool categories in the roster editor carry colour. The catalogue is 44 rows and every chip on it
  was the same grey, which leaves the category unable to answer the question it exists for.
  `execute` and `agent` - the two worth hesitating over while ticking boxes - now stand off the page.

### Fixed

- A button's kind is set where the button is made. `ui-steps.js` had been inferring colour from the
  sprite each button carried, so renaming an icon in `ui.js` would silently drain the colour out of
  a panel in another file with nothing failing.

## [1.18.1] - 2026-08-21

### Added

- **Instruction files are nodes.** `AGENTS.md`, `CLAUDE.md` and the per-tool equivalents appear in
  the leftmost column - they are the contract every seat reads, so they sit before the rules - and
  they are editable in place. New edges show which seats a contract briefs, which rules it cites,
  and that `CLAUDE.md` imports `AGENTS.md`. Paths were researched rather than assumed, and the one
  that could not be confirmed against a first-party source is **marked unverified** instead of
  being claimed.
- **The routing tiers are visible.** The Direct / Standard / Guarded table is parsed out of
  whichever file states it and rendered as its own panel, and any seat the table names carries a
  tier badge. Direct and Standard name nobody, so nobody is badged for them.
- **A step's table is edited in a grid**, not by hand-aligning pipes. A real routing table is 17
  rows; it used to arrive as a wall of `|` in a box four lines tall. Rows and columns can be added
  and removed, and a one-cell edit produces a one-line diff, because each row is written back from
  its original bytes unless its cells actually changed.
- **`@` opens a picker over everything taggable** - seats, rules, skills, commands and repository
  paths - with no word typed, and inserts the citation this repo actually uses for whatever is
  chosen. The three older triggers each required knowing which *kind* of thing you were citing,
  which is fine once you know the harness and useless before you do.

### Changed

- Skills have their own Flow column. Sharing the hooks column reads fine with two skills and falls
  apart with twenty: a column of purple ran through the middle of six yellow hooks and the
  enforcement layer - the part of the picture that says what can say no - could not be picked out.
- Dialogs are 760px, 1040px for the roster editor, and **resizable**. Footer buttons carry one of
  six colours so a destructive action is never one careless click from a confirm.
- The edge animation runs at 0.22 px per frame instead of 0.7. At the old speed the eye tracked the
  motion instead of the direction it was pointing.

### Fixed

- A CRLF file made the instruction editor report itself unsaved forever: a textarea normalises to
  LF, so the buffer never equalled the stored original.
- Two tests passed only on an older checkout. `.gitattributes` marks `*.md` as text, so a **fresh
  Windows clone gets CRLF fixtures** and both compared them against LF literals.

## [1.18.0] - 2026-08-21

### Added

- **A roster editor.** A seat's `model`, `effort`, `tools` and `description` can be edited from the
  graph, with pickers backed by a reference of four vendors (Claude Code, OpenAI Codex, Gemini CLI,
  Z.AI GLM). Every model and tool carries a `verified` flag, and unverified entries are marked
  wherever they appear. The reference is yours to change: additions, edits and deletions are stored
  per repository in `.claude/state/references.json` and merged over the shipped seed, so an upgrade
  never loses them and the shipped file is never written. A seed entry's `verified` always comes
  from the seed - an override can correct a label, not promote or demote a claim.
- **The Command Steps panel became an editor.** Autocomplete for agent names, rule files, hook names
  and relative paths; steps can be inserted at any position; markdown inside a step renders, tables
  included, and shows its source again when you edit it.
- Frontmatter writes touch only the keys that changed. The body below the frontmatter is copied
  through byte for byte; unknown keys, comments, blank lines and key order all survive, and CRLF
  stays CRLF.

### Changed

- **Custom dialogs and toasts replace the browser's `alert` and `confirm`,** with focus trapping,
  focus restored on close, and an accessible name on every icon-only button. Every button carries an
  icon.
- Disabling a rule, hook or command no longer collapses the detail panel: the selection survives the
  reload.

## [1.17.0] - 2026-08-20

### Added

- **Command steps are editable.** Selecting a command renders its numbered steps as a chain of
  cards that can be reordered by dragging a step's number, switched off, and retitled, with one
  Save writing everything at once and Revert discarding it. Nothing reaches disk until Save, so a
  mis-drop costs a Revert rather than a file.
- `POST /command`, the write path behind it. It takes a bare command NAME and builds the path
  itself, so the only file it can write is `.claude/commands/<name>.md`: `..`, a separator or a
  drive letter fail the character check before a path exists. Same-origin gate as `POST /toggle`,
  512 KB cap, empty bodies refused.
- Serialization is surgical: only the line spans the steps occupy are rewritten, and an unedited
  step is written back as the bytes it arrived as. Three tests pin the consequences - every fixture
  command re-serializes byte-identically when nothing was edited (line endings included),
  switching a step off and back on restores the original, and reordering leaves a section's closing
  prose at the end instead of dragging it up the page behind the step it was attached to.

### Changed

- **HARD-protected controls can be disabled from the page.** They used to refuse with 403 and
  offer no way forward, which meant the viewer could show a control it could never act on. The
  request now takes `confirm_hard`, and the page prompts for the phrase `disable <name>` and sends
  what was typed, byte for byte - nothing trimmed, nothing case-folded, so a near miss is refused
  again. This is the same gate `/harness-toggle` applies as `--confirm`; in the CLI the rule is
  that the model must never compose the phrase, and in the browser there is no model in the loop
  at all, so the human typing it *is* the gate.
- **Agent seats toggle.** `kind: "agent"` is accepted, the detail panel offers the control, and a
  parked seat greys out in the graph. Every seat is at least SOFT and the sole spawner plus the
  review seats are HARD - matching `harness-toggle.py`, which gained the same tiers in this
  release.

## [1.16.0] - 2026-08-20

### Fixed

- No functional change in this tool. Released with the skills' 1.16.0 to keep the versions in step.

## [1.15.1] - 2026-08-20

### Fixed

- No functional change in this tool. Released with the skills' 1.15.1 to keep the versions in step.

## [1.15.0] - 2026-08-20

### Fixed

- No functional change in this tool. Released with the skills' 1.15.0 to keep the versions in
  step.

## [1.14.1] - 2026-08-20

### Fixed

- No change to the binary's behaviour. The published SCREENSHOTS of its web UI carried a
  stale version in the footer (v1.12.0 on the landing page and README while the release
  was v1.14.0) - the same burned-into-pixels drift the clips had. Retaken from this
  release's binary, with a provenance gate so a release can no longer ship them stale.

## [1.14.0] - 2026-08-20

### Fixed

- No functional change in this tool. Released with `harness-bootstrap` 1.14.0 to keep the
  versions in step.

## [1.13.0] - 2026-08-19

### Added

- A Command Steps panel: selecting a command renders its steps and the agents, commands, scripts
  and rules each one touches, every annotation clickable through to that node. Read-only, with no
  schema change and no new endpoint.
- `serve` starts without a harness and offers a folder picker, so the viewer can be pointed at any
  repository regardless of where the binary sits. `scan`, `assess` and `watch` still require one.

### Changed

- The UI moved from an inline `<script>` block into `src/ui.js` and `src/ui-steps.js`, spliced in
  at startup, so CodeQL can analyse the one page that renders repository text into a DOM.

## [1.12.1] - 2026-08-16

### Fixed

- No functional change in this tool. Released with the repo version 1.12.1.

## [1.12.0] - 2026-08-16

### Added

- `assess`, as a tab and a command: a deterministic score of a harness against the project's own
  quality gate, with every finding naming its file and linking to the node.
- Skill nodes, so you can see which installed skills are wired to a seat and which are not.

## [1.11.1] - 2026-08-16

### Added

- JSON and YAML are rendered properly instead of being dumped as one wrapped run of text. JSON
  gets a collapsible tree with coloured keys and values, collapsed where a node has many children
  so a large settings file opens as something you can scan. YAML gets syntax colouring. A file that
  does not parse falls back to its raw text with a notice carrying the parser's own message.

### Fixed

- The inspection panel put the value halfway across the row and broke the row separator into two
  pieces. The key cell had been made a flex container to lay out its icon, which takes a table cell
  out of the table's formatting context, so the declared column width was computed and then ignored.
  The value now starts right after the key and the separator spans the row.

## [1.11.0] - 2026-08-16

### Added

- An **Assess** tab and a matching `harness-view assess` command that score a harness on its own
  published quality gate: safety, cost control, traceability, board health and docs quality, each
  with the findings that produced it. Every finding names the file it came from and links to the
  offending node in the graph. The engine is plain logic with no model involved, so the browser and
  a CI pipeline cannot disagree, and `assess` exits non-zero on a high finding.
- Statistics beside the score: nodes and edges by type, agents by model tier, tasks by status,
  hooks blocking versus advisory, and the session tax in bytes that unscoped rules cost every agent
  in every session.
- Icons and meaningful colour in the inspection panel. Disable reads as destructive and Enable as a
  restore; task status reuses the exact colour constant the graph badges use, so the panel and the
  nodes can never drift apart; model and effort are coloured on a cost scale.

### Fixed

- Task-list checkboxes rendered as wide empty text boxes. DOMPurify strips `type` from an `input`
  as clobbering protection whatever the allow-list says, so every checkbox became a text field.
  Task items are now inert glyphs and form controls cannot reach the preview at all.
- A markdown table that ends early because the source file has a blank line inside it now says so
  in place, naming the file, instead of leaving the reader with a wall of raw pipes. The rendering
  itself stays faithful to the spec, because GitHub renders that file the same way.

## [1.10.0] - 2026-08-16

### Added

- A folder browser. The Browse button walks the filesystem and loads a folder, with recently opened
  folders listed and removable. A browser cannot hand a page a real filesystem path, so the server
  lists directory names for navigation; it returns names only, never file names or contents.
- Icons on the header buttons, beside the labels rather than replacing them.
- The auto-refresh interval is a setting (5s / 10s / 30s / 60s) instead of a fixed ten seconds, and
  a change takes effect immediately rather than on the next reload.

### Changed

- Markdown rendering now uses [marked](https://github.com/markedjs/marked) with output sanitised by
  [DOMPurify](https://github.com/cure53/DOMPurify), both vendored under `vendor/` and inlined into
  the page. The hand-rolled parser it replaces is deleted. Rendering a large document costs more
  than it did (the 81 KB master plan went from about 2 ms to about 30 ms), which is invisible for
  an on-demand render and buys correct GFM tables, nested lists, inline formatting and links.
  Raw mode never goes near either library and stays byte-exact.

### Fixed

- Tables in the file preview were unreadable: `#detail table` forced `width: 100%` with
  `table-layout: fixed` onto every table in the panel, including rendered markdown, so a
  many-column table collapsed into one-character columns. The metadata-table rules are now scoped
  to the metadata table, and a wide table keeps its natural width and scrolls in its own container.
- The preview was a fixed 340px box that left the rest of a tall sidebar empty. It now fills the
  space below the metadata and scrolls internally.
- Tasks overlapped each other in the Flow view. Lane width was computed from the column width with
  no reference to how wide the boxes actually were, so 378px task boxes were placed in lanes 16px
  apart: 190 overlapping pairs on one board, now zero. Lanes are sized from the real widths, task
  nodes show their id with the full title in the sidebar, and tasks are grouped by status so the
  column reads as a board.
- The graph view's node separation could not converge on a dense graph because it clamped nodes to
  the visible canvas, leaving them nowhere to move apart into.
- The auto-refresh checkbox sat above the baseline of the controls beside it.

## [1.9.0] - 2026-08-15

### Added

- Standalone builds for Windows, macOS (Intel and Apple silicon) and Linux, attached to the release
  as archives carrying the binary, its README and the schema, each with a SHA-256 file. No Rust
  toolchain and no Python needed to run one.
- The Windows executable carries real file metadata (product, file version, company, description)
  and the project icon, so Explorer and the taskbar show it properly.
- Launching the executable with no arguments serves the folder it sits in and opens a browser,
  which is what a double-click should do. Every explicit invocation is unchanged.
- An icon for the tool, derived from the repo's shield-and-eye mark by `scripts/make_icons.py`, plus
  a favicon for the served page.
- Choose a folder from the browser: type or pick a path and the viewer re-scans without a restart.
  Recent roots are remembered. A path that is not a harness reports why instead of showing nothing.
- Read the files, not just the boxes: agents, rules, commands, tasks and the master plan open in
  place, formatted by default with a one-click switch to raw markdown.
- Clicking a node lights its neighbours and the edges between them with a moving dash and fades
  everything unrelated.
- Three connection-line styles (curved, orthogonal, straight), hook nodes badged Pre / Post / Stop
  with blocking hooks marked, task nodes showing owner and status, and an optional master-plan tab.

### Fixed

- The viewer served a blank page: a JavaScript string broken across two lines killed the whole
  script, and the canvas was sized only after a successful load, so any failure left an unsized
  canvas with no error shown.
- 87 of 172 nodes were drawn off screen on a real board with no indication they existed. The view
  now scales to fit, and an over-full lane wraps instead of running off the bottom.
- Edges were drawn between node centres, so lines ran under the boxes and every arrowhead was
  hidden behind its target. Edge labels all landed on the same point.
- Panning cleared the selection being inspected.
- Nodes overlapped in the graph view because the layout treated a wide box as a point.

## [1.8.2] - 2026-08-14

### Fixed

- A command citing the skill's own `<skill>/scripts/*.py` no longer becomes a `runs` edge to a
  script that was never installed. The scanner requires the `.claude/scripts/` prefix, matching the
  Python implementation exactly on a full harness.

## [1.8.0] - 2026-08-14

### Added

- First release: a deterministic, non-AI analyzer of a repo that ran `harness-bootstrap`. `scan`
  emits the canonical `harness-graph.json`, `serve` renders it as a Flow and a Graph view with a
  toggle panel, and `watch` re-scans on change. Reads the same schema the Python twin writes.
