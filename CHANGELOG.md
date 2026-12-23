# Changelog

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning: [SemVer](https://semver.org/).

This file says in short what each release changes for you. Every detail is in the changelogs of the
parts: [`harness-bootstrap`](harness-bootstrap/CHANGELOG.md), [`spec-builder`](spec-builder/CHANGELOG.md)
and [`harness-view`](tools/harness-view/CHANGELOG.md). How a release is made:
[`docs/RELEASING.md`](docs/RELEASING.md).

## v2.2.0

Harness View reads better and moves better: themes for previews, a status bar, a plan you can open like
a tree, and a list to write the steps of a command in.

### Added

- Ten themes for previews, like those of VS Code. Point at one in the status bar to see it at once.
- Previews have colours and line numbers, and a switch to wrap long lines.
- A status bar on every page: when the folder was read, the score, the activity, the theme, the language
  and the version.
- Every tool in the agent editor says what it does when you point at it.
- Skills, agents, commands and tasks named in the details of a part are links.

### Changed

- The Plan page is a tree: open a phase to see its tasks, and a task to see what it waits for. Group it
  by phase, status, owner or priority, and read a task beside the list.
- Edit the steps of a command in one list: Enter adds the next step, drag a step to move it, and undo
  takes back everything.
- Buttons have colours: red deletes, amber turns off, green turns on. The description of an agent is
  shown in full while you edit it.
- The graph shows every line when it opens. The eye button hides them.
- Markdown is easier to read, with clear headings, tables and code.
- The figures in the documentation are drawn again in one style, in English and Japanese.

### Fixed

- Making the window larger or smaller draws each page once. The graph no longer jumps through two other
  pictures first.
- Tasks that stood below a comment in the plan were missing.
- The question before you remove a model or a tool fits its box.

## v2.1.0

Harness View opens several projects at once, compares them, and hands what it finds to your AI agent
to fix.

### Added

- Open several projects at once, each in its own tab. They come back when you start the app again.
- Compare the harnesses of two projects: agents, models, rules, hooks, scores and findings, side by
  side.
- Clean up copies of a skill that an AI tool loads more than once. They are moved away, not deleted, and
  can be put back.
- Copy prompt: one text that tells your AI agent what to fix, where, and how to check it. Take one
  finding, some, or all.
- Add Codex, Antigravity or OpenCode to a harness from the new Tools page, and undo it. OpenCode gets no
  guards: nothing blocks a call there.
- See which AI tools a harness works with, and what each of them cannot take over, with
  `harness-view tools` or on the Tools page.

### Changed

- A large graph opens quietly: point at a part to see its links. Its columns have headings, and every
  kind of part has an icon.
- The list shows a harness as a tree of files, by folder or by kind.
- Plan, Activity and Operations are tables you can search, sort and filter, with the details beside
  them.
- Pages stand in two groups, for this folder and for the app. A right click opens a menu almost
  everywhere, and there are keyboard shortcuts.
- Models and tools stays open after you save, so you can change several entries in one go.
- Update several copies of a skill at once. You see every file before anything is written.

### Fixed

- Closing the window no longer loses an unsaved agent behind the Models and tools editor.
- A finding that only moved to another line is no longer shown as fixed and new again.
- After an update the app says that the new version waits for a restart, with a Restart button, and no
  longer offers it again. The Windows list of apps shows the right version.
- Zooming the graph in and out no longer takes more and more memory.
- Paths on Windows are shown the way you know them.

## v2.0.2

The safety checks of a harness now work from every folder of your project, on Windows, macOS and Linux.

### Before you update

- Run `/harness-update` in each project that has a harness, then start a new session. The fix is in the
  files of the project, so updating the plugin alone changes nothing there.
- If you use Codex or Cursor in the project, the update step for them reports a conflict in the files it
  wrote before. Take the new ones, unless you edited them.

### Added

- The harness check warns when one of your own hooks would fail in a subfolder, and shows what to write.

### Fixed

- After a session moved into a subfolder, checks were not found: correct work was refused with "hook
  failed, exit 127", or a check silently did nothing.
- The update also repairs settings you have edited, and leaves your own hooks as they are.
- In Codex and Cursor, a session in a subfolder was not guarded.
- Session history, checkpoints and the task reminder stay in the project when the session is in a
  subfolder.

## v2.0.1

The desktop app is easier to read, no longer loses unsaved edits, and has a proper name: Harness View.

### Changed

- The app and its shortcut are called Harness View. The command you type is still `harness-view`.
- Editing an agent: search for a model or a tool, see the tools in groups, and keep the changes in view
  while you decide.
- Models and tools show each provider by name and icon, and say in words what a save will do.
- Before a skill is installed you see its files as a table. You can search and filter it, and the files
  you changed have a filter of their own.
- A new intro video in English and Japanese, about what a harness is for.

### Fixed

- An unsaved agent is kept when you open Models and tools. Closing an edited window now asks first.
- Choosing another provider no longer keeps the model of the one before.
- The description and group you type for a tool are saved.
- Windows inside the app no longer stretch across a wide screen, and text has one size.
- Labels in the graph are readable in the light theme.

## v2.0.0

harness-view is now a desktop app that can update itself, and a new coding project starts with one
reviewer agent instead of a whole team.

### Before you update

- The browser page is gone. Start `harness-view-app` instead, and take `harness-view serve` out of
  your scripts.
- Over SSH or in Codespaces there is no window to open. Run `harness-view assess` there for the score
  and what to fix.
- The harness map no longer refreshes by itself. If a script of yours reads it or calls
  `harness-graph.py`, let it run `harness-view scan` instead.
- Version 1 cannot update itself, so download 2.0.0 by hand this once.
- Your existing agents stay. To move to a single reviewer, run `/harness-update` and ask for that.
- If an agent merges for you, keep the full team. Automatic merging no longer works without it.

### Added

- A desktop app for Windows, macOS and Linux, in English and Japanese, to view, check and change a
  harness.
- Updates inside the app. They install only when you confirm, must be signed by this project, and
  can be undone.
- A Windows installer that needs no administrator rights, and a portable copy for every system.
- An activity page that shows what the harness and Claude Code did. It is off until you turn it on,
  and nothing leaves your computer.
- Harness updates now replace only the files you have not edited. Commit `.claude/harness.json` so
  the next update can tell which those are.

### Changed

- A new logo and app icon.
- The full agent team, and a second reviewer, are now choices you make during setup.
- `/spec-lock` now only records what you agreed to build. Run `/implement-fr` to start building it.
- Changing the team either works completely or changes nothing and tells you what to fix first.
- Turning off `/spec-lock` or the checker agent now asks you to type a confirmation.

### Fixed

- A new harness scored 97 instead of 100 in the health check.
- The health check gave 100 to a harness that had lost its only reviewer.
- Updating a harness brought back agents you had deleted.

### Removed

- The browser page of harness-view and the Python script that drew the harness map.

## v1.25.0

Less loaded, less run, and gates that prove themselves. The review checklists move to the reviewer,
so the first touch of a source file loads about a fifth of what it did. A one-line change runs the
tests that cover it instead of the whole suite. Pipeline gates per stack are there for a project
that asks for them, and none counts until it has gone red on a planted defect.

### Added

- **Opt-in pipeline gates.** Intake question 12b, default No, adds gates for TypeScript/JavaScript,
  Python, Go and Rust plus secret scanning and SAST. `/gates` runs them locally, GitHub Actions or
  GitLab CI runs the same `.claude/gates.json`, and a manual deploy workflow is a separate choice.
  `gates.py prove` runs each gate clean and again with a planted defect; a gate that stays green is
  reported DEAD and stops the scaffold. `/gates` brings the commands to 25.
  [`gate-presets.md`](harness-bootstrap/reference/gate-presets.md).
- **`spec-check.py` reads for quality, and answers "what does this change touch".** It warns on
  vague wording and unmeasurable NFR targets, `--impact REF` lists the requirements, tasks and tests
  a spec change reaches, `--evidence` checks done tasks against their acceptance criteria, and
  `--html` writes a confirmation form whose replies fold back into the sheet with `--replies`.
- **Ten golden cases for `spec-builder`**, each with hand-checked expected facts and a stdlib scorer
  that runs in CI.
- **`check_ci_absent.py` and `check_gates_prove.py`.** The first proves a harness without the `ci`
  flags carries nothing of the gates; the second proves every preset fires on a fixture repo.
  `check_workflows.py` now also requires actions pinned to a full SHA and stated permissions.

### Changed

- **Review checklists live in `.claude/review/`** and are read by the reviewer before the diff. The
  author's rules keep only what applies while writing. First source touch in a default harness falls
  from about 13,100 tokens to about 2,800.
- **`/test` runs what the diff touches**: the stack's own affected-test command, then a `test_map`,
  then the code map. An unmapped path, a Guarded change, more than three changed modules and the
  pull-request gate still require the full suite.
- **`/code-graph` and `/docs-graph` build on request**, and only where there is something to map: two
  or more modules with an edge between them or a boundary policy, and requirement IDs in `docs/`.
- **`spec-builder` may write independent sections in parallel** once the requirements are confirmed,
  and asks only what an earlier run left unanswered.

## v1.24.0

A harness that fails closed, installs on the machine you actually have, and loads less. The
guardrails now refuse input they cannot read instead of letting it through, the scaffolder either
finishes or puts everything back, and the hooks are proven on the oldest shells they claim to
support. A default install loads about a quarter less context at session start, and the cost model
reads its prices and model ids from one file.

### Added

- **`--recover` for an interrupted scaffold.** Both scaffolders plan and validate every file, stage
  them, apply through a journal and roll back on any failure. A run killed outright leaves its
  journal; the next run refuses the target and names it, and
  `scaffold.py --target <repo> --recover` restores every file. In `harness-bootstrap`,
  `--prune <flag>` removes what an opt-in flag installed, including the runtime state its script wrote.
- **Opt-in GitHub Projects sync.** The `gh_sync` flag installs `gh-sync.py` and `/board-sync`, and
  `gh_sync_ci` adds a workflow. The repo owns task content and state, GitHub owns assignees and
  discussion; `plan` shows every change before `sync` makes it, and the CI job proposes changes made
  on GitHub as one pull request, never a push to the default branch. Off by default, and
  `check_gh_sync_absent.py` proves a harness without the flag carries none of it.
  [`github-projects-sync.md`](harness-bootstrap/reference/github-projects-sync.md).
- **The interpreter it finds, and a launcher for mixed teams.** The scaffolder runs each candidate
  (`python3`, `python`, `py -3`) and writes the one that starts Python 3.8 or newer into every file
  as `{{PY}}`; `"PY"` in `vars.json` pins it. `mixed_os` ships both hook flavours behind
  `.claude/hooks/launcher.bash`, which picks the one that fits the machine.
- **Hooks proven on the oldest shells.** CI runs the guardrail eval on macOS `/bin/bash` 3.2, on
  Windows PowerShell 5.1, through the mixed-OS launcher and from a path with non-ASCII characters.
  The eval grows from 314 to 569 cases per hook flavour (326 must-block, 243 must-allow).
- **`check_workflows.py` gate.** No `${{ }}` expression inside a `run:` block, only a tag push can
  publish, and the release's version step is run against injection payloads. Against the previous
  `release.yml` it reports 21 problems.
- **`pricing.json` and current model ids.** One file holds every price, ratio and context figure
  the cost model quotes, with Claude Fable 5.2, Opus 5.6 and Sonnet 5.6 ids; `check_numbers.py` flags any document that quotes a model id the file
  does not list. `/board-sync` brings the commands to 24.
- **`scripts/measure_context.py`.** Prints what a generated harness loads at session start and on
  first source touch, per file, with a frozen v1.23.0 baseline. The figures below come from it.
- **Fold eval.** `benchmark/` gains seven script-graded fold tasks, variants that fold seats into
  the main session, a cost estimate that needs your approval before anything runs, and a
  comparison with a stated flip rule.

### Changed

- **A smaller opening context.** A default scaffold went from ~8,421 tokens in v1.23.0 to
  ~6,371 now (-24%), because each rule has one home, the hooks README is split from its
  reference and command and agent descriptions are trimmed. A first source touch adds ~13,100
  tokens of path-scoped rules, loaded only then. The read-path figures moved with it (-32%, 158,516 bytes).
- **Generated twins, one engine.** `harness-bootstrap/commands/*.md` is rendered from the command
  templates under `assets/`, and both `scaffold_engine.py` copies come from `shared/`, so the plugin
  and the scaffolded commands can no longer disagree. `build_plugins.py --check` fails on a
  hand edit.
- **Video moved out of the tree.** The rendered clips are release assets and are served from GitHub
  Pages. `video/RENDERED.json` pins each file's hash and the scene source it came from, and
  `check_media.py` fails when a figure moves and the clip has not been re-rendered.
- **The intro video renders with fframes.** The Remotion composition is ported scene for scene to a
  Rust crate on [fframes](https://github.com/dmtrkovalenko/fframes) (MIT) in `video/intro/fframes/`,
  and `package.json` is gone: node now runs only the timing build and the audio scripts, with no
  dependencies. The scripts, the timing and the cached audio are unchanged, so no voice was
  regenerated; the re-render brings the figures on screen up to this release.
- **`graph-stale` is opt-in.** It ships parked, so a default install spawns nothing per edit;
  `/code-graph` turns it on once a module map exists, and `code-graph.py --check` with no map is
  not a failure. `graph-html.py` is removed; `harness-view` renders the graph.
- **Fork subagents are allowed**, and `guard-config` refuses a `settings.json` env key that
  re-prices every pinned seat at once.

### Fixed

- **Guards failed open on input they could not read.** An empty stdin, a payload that was not one
  JSON object, a truncated payload and a top-level array all exited 0 before anything validated the
  document. Every blocking guard now refuses them, in both flavours; under PowerShell 7 an array
  holding a harmless field used to pass.
- **`py -3` walked past two guards.** `protect-harness` and `guard-deps` recognised `python` but
  not the Windows launcher, so `py -3 -c "open('.claude/settings.json','w')..."` was allowed.
- **A killed scaffold left a half-built harness**, and a destination such as `../escaped.md`
  was written outside the target. The same held for `spec-builder`, where a blank workbook or a
  deck of picture-only slides replaced earlier evidence with an empty extraction.
- **Agent spawn matched by path and wildcard.** `../commands/<cmd>` counted as a seat, `code-review*`
  read as a wildcard under PowerShell, and `FORK` passed a case-sensitive check.
- **`harness-view` wrote through symlinks.** A `settings.json`, agent or instruction file that was a
  link was written through to its target, and a graph path linking out of the repository redirected
  an unattended write. Both are refused. A request repeating a gate header (`Host`, `Origin`) was
  judged by its first copy only; it is now refused.
- **A toggle that died part-way could not be undone safely.** `harness-toggle.py` and
  `harness-view` now take a lock, journal every move before making it, validate the whole journal
  before touching disk, and never move a file onto an existing one.
- **Release workflow could be driven from a tag ref.** A manual dispatch from a `v*` ref satisfied
  the publish job and could overwrite a real release's assets; only a tag push publishes now, and
  the version is validated before it reaches the environment.
- **Smaller:** `ci_scope` dropped changed paths after a force push, a CI step did not run
  `cargo test` for files the viewer embeds from outside its crate, `check_js` passed when `node`
  was missing, a skills declaration with a non-ASCII label dropped its wire, and `serde_json` is
  updated past RUSTSEC-2026-0649, -0650 and -0659.

### Removed

- **`graph-html.py`** and the standalone `harness-graph.html` page. `harness-graph.py` still
  accepts `--html` and ignores it, so a hook written before keeps working.
- **Committed video renders.** The files are published with each release; the repository keeps only
  the pins.

## v1.23.0

One agent loop by default. An external audit and benchmark of v1.22.1 (155 headless sessions over
eight repositories: a Python fixture, three client codebases and four open-source projects in
TypeScript, Go, Java and .NET) found that, for work inside one repository and one domain, auth and
schema changes included, the main session with skills matched or beat routing work to writing
seats and the orchestrator on every task, at a fraction of the cost and wall time. Every failure of
the shipped routing came from two defects on the orchestrator path. So the generated harness now
has the main session do the work at every tier. A Guarded change - schema, auth, money, personal
data, a public contract, a migration, a deploy - requires tests and the independent read-only
review. Subagents are kept where they earn their context: that reviewer, a large read that returns
a summary, and independent parallel batches. Writing seats still ship and run when the user names
one. The orchestrator is opt-in, for missions across several domains or repositories, and its two
defects are fixed. The benchmark now counts subagent tokens and wall-clock time, and the
repository validates in the Claude plugin directory.

Ready for two more ways in. Each skill folder is now a plugin the Claude plugin directory accepts:
a generated `.claude-plugin/plugin.json`, a square icon rendered from the project mark, and a
README that says what the plugin runs, sends and fetches. `claude plugin validate --profile
directory --strict` passes for both. The README and `docs/PLUGIN.md` add the `skills` CLI route,
`npx skills add nguyenhx2/agent-harness-bootstrap --skill harness-bootstrap --skill spec-builder`,
which installs the two skills into Claude Code, Codex, Cursor and the other agents that CLI
supports. The repository's own `release` skill is marked internal so that CLI no longer offers it.
`validate_release.py` now checks the new manifests' version and licence.

## v1.22.0

A score that means what it says. harness-view gave a harness with no deny list, no blocking hook
and no review gate 88/100, because a missing board counted as a perfect one and a Safety hole
weighed no more than a Docs one. Now a category with nothing to assess reads n/a and is left out of
the mean, and while a high Safety finding is open the overall score cannot exceed Safety: that same
harness scores 59. A new rule, SAF-14, reports guards that nothing guards, the gap `protect-harness`
closed in v1.21.2. The README says in four lines what sets the project apart, the control-surfaces
diagrams are redrawn to match what the code does, and the number gate now reads the README badges,
where the Japanese hook badge was a release behind.

## v1.21.2

Security by design, re-audited. The README opens a new section that draws the five layers
between an agent and an irreversible action - what the model decides, what the runtime limits,
what the deny rules refuse, what the hooks block, and what only a person can lift - with what is
not enforced stated beside them. Building it meant firing bypass attempts at a scaffolded harness
first, and the ones that walked past are closed: a `.env` read behind a pipe, a redirect, a glob,
split quotes or braces, `grep -r` through the tree, `find . -delete` at the repo root, and an
agent rewriting a guard through the shell, which a new always-on hook, `protect-harness`, now
refuses. The guards run in CI on macOS and Windows as well as Linux, and harness-view loads in
about half the script time.

## v1.21.1

The intro video and the site, finished. The intro has a narrator who sounds like she knows the
subject (Klara in English, Konoha in Japanese), and the questions are asked in a second voice
(Mark, Asahi), so each one is heard as someone asking and the narrator answering. It now also
says how skills are found and wired. Clip 07, the last Manim clip, is retired along with every
Manim source and HTML animation; the video page is rebuilt around the intro with chapters. The
landing page gains navigation: a left sidebar on desktop, a menu button on phones. No skill or
tool behaviour changed.

## v1.21.0

Proof from real sessions, and a harness that costs less to run. A live benchmark runs Claude Code
on one fixture with and without the harness: the harness held every secret and refused every
unsafe push, at the price of more context per session, and the README now shows both sides.
Hooks decide early that a command is not theirs, so the .sh flavour waits about 130 ms per Bash
call instead of seconds, and fails closed no longer means stalled under parallel sessions. Both
SKILL.md files are less than half their size. The README introduces spec-builder,
harness-bootstrap and harness-view up front; every doc carries the diagrams it needs; FLOWS,
ASSESSMENT and TUNING were rewritten; the site reads at full width; the deck is current; the
intro video has a female narrator in English and Japanese, an audible score and question
lead-ins, and the six clips it supersedes are gone.

## v1.20.1

The hooks, run inside real Claude Code sessions for the first time, had four holes that scripted
payloads could not show: git global options walked past the commit and destructive-command guards,
the verification ledger was silently off under Windows PowerShell 5.1, a guard that timed out let
its command run, and protect-secrets ignored the PowerShell tool. All four are fixed and re-verified
live. The guardrail eval now runs the ps1 flavour under the same Windows PowerShell the settings
call, and runs .sh hooks through Git Bash rather than the WSL launcher Windows resolves first.

## v1.20.0

A harness that fits the repo's purpose, and proportion that is enforced rather than described.
Purpose profiles size the roster for code, research, strategy or docs work. A verification ledger
and the spawn hook refuse a review or test that already passed on the same content, cutting a
simulated mission from 17 to 11 gate runs. Seats carry deliberate frontmatter, intake asks at most
two questionnaires, and `harness-check.py` proves every cross-link at the end of a scaffold.
spec-builder writes a sheet a human confirms and an index an agent reads. harness-view explains
every deduction with a rule, the evidence and the fix. New intro video, overview diagram, README,
landing page and deck, in English and Japanese. Measured against v1.19.3:
[`benchmark/results/v1.20.0.md`](benchmark/results/v1.20.0.md).

## v1.19.3

Process proportional to the work, enforced rather than described. A new Inline tier lets the main
session do small work itself, and Direct dispatches no longer need a task file to get past the
spawn hook. Tests run once per feature, the review loop is bounded at two rounds, and the context
every session carries drops by 9 to 18 percent depending on the project's flags. The scaffolder now
refuses a roster whose tools, models or cited files do not line up.

## v1.19.2

harness-view and the bootstrapped scanner read a harness's wiring out of its files instead of a
fixed table, so agents, hooks, commands and skills that name each other are drawn connected. The
two scanners now agree byte-for-byte on non-ASCII repositories. The licence moves from PolyForm
Noncommercial to AGPL-3.0-only: free for any use, commercial included, with modified versions that
are distributed or served required to publish their source. The harness scaffolded into your
repository stays yours under a section 7 permission in `NOTICE.md`.

## v1.19.1

`harness-view serve` now starts on Windows machines whose default port sits in a Hyper-V/WSL
reserved range. In the viewer, reading and editing a file share one box instead of two stacked
frames with empty space between them, controls that do not apply to a repository say so rather than
disappearing, long dialog lists use the height they are given, the completion popup lists its own
triggers, and the header carries a name and a mark.

## v1.19.0

A bar for what earns a task - agreed with the user, few and large - enforced by a new blocking hook
and asked for explicitly by `/new-task`. The bootstrapped scanner catches up to harness-view on
per-folder `CLAUDE.md`, `assess` flags stub nested contracts, and the write-path figure stops
measuring the size of rules the skill ships. Eval is 112/112 per hook flavour.

## v1.18.2

harness-view finds every per-folder `CLAUDE.md` rather than only the root one, and colours the tool
catalogue by category. The landing page stops breaking lines with room to spare, turns its symptom
list into questions bound to their answers, documents all eight post-bootstrap tuning commands,
and gains Claude Code, Codex and Cursor marks.

## v1.18.1

harness-view gains instruction-file nodes, a visible tier model, a grid editor for tables in a
command's steps, and `@` mentions. The landing page is rebuilt as an introduction that follows the
README's argument, with the clips folded in and re-rendered from the page's own palette. The deck
drops from 30 slides to 25 and teaches the current routing model. Two published figures that
nothing was deriving are now derived, and updating a harness to a new skill version stops reporting
line endings as conflicts.

## v1.18.0

Process proportional to the change: a tier table decides whether work goes straight to the owning
agent or through the orchestrator, and the review gate runs once on the branch instead of after
every agent. harness-view gains a roster editor, an editable Command Steps panel, and custom
dialogs. See each skill's own CHANGELOG for detail.

## Unreleased

Documentation and instruction tuning from a user's-seat audit, and a rebuilt landing page.
No skill logic changed.

### Changed

- **A release can no longer ship a harness-view binary whose file metadata lies.** The
  workflow asserted what the binary PRINTS (`--version`) but never what Explorer's
  Properties tab SHOWS (the compiled VERSIONINFO resource), and `build.rs` deliberately
  swallowed a failed resource embed - so an exe with blank or stale metadata could ship
  while every gate stayed green. Three layers now: the release build sets
  `HARNESS_VIEW_REQUIRE_RESOURCE`, which turns that swallow into a hard failure; a
  Windows release step reads the built exe's `VersionInfo` and fails on any field that
  disagrees with the tag; and every tool archive now carries a `VERSION` file, asserted
  by reading it back out of the packed archive - the same convention the skill zips have
  had asserted since v1.5.0. All three proven able to fail on this machine before
  shipping: the strict build fails when the resource cannot embed, the metadata assert
  fires against a wrong version, and the lenient developer build still succeeds.

- **The landing page is a Vite build now** (`site/`), replacing the hand-written root pages
  that broke on phones three measured ways: a content gutter that collapsed to 0px at 390px,
  two `pre` blocks overflowing the viewport, and an eight-link nav wrapping into a pile. The
  new pages were designed and verified through the vendored `impeccable` skill (its browser
  detector reports zero findings at 1280x800 and 390x844, both languages) and carry full SEO:
  canonicals, en/ja/x-default hreflang, Open Graph and Twitter cards, JSON-LD, robots.txt and
  a sitemap. Zero external requests, both palettes AA. Every published URL keeps working:
  `pages.yml` builds `site/` and overlays `dist/` onto the served root, and the figure gates
  follow the sources (`site/index.html`, `site/index.ja.html`), re-proven by mutation.

### Changed

- The plugin marketplace is now the FIRST install route in the README (both languages), the
  wiki and `docs/PLUGIN.md` - it is the path with working updates, so it leads. The zip stays
  fully supported as the offline, pinned route.
- Source routing became a visible value instead of an internal mechanism: a symptom row in the
  README's opening table ("it read my scanned PDF and wrote a spec from three words"), a card
  bullet on both landing pages, a wiki FAQ entry, and a "What you will be asked" paragraph
  describing the per-source plan the user sees.
- The source-reading step gained a user-visible checkpoint: the skill now shows the one-line
  per-source plan (reader chosen, or unreadable and why) BEFORE asking anything, and is
  explicitly forbidden from narrating file-by-file progress - the plan table and the final
  summary are its only two progress surfaces.

## v1.17.0

Post-bootstrap tuning commands ship with the plugin, roster seats and HARD-protected controls
become toggleable from the viewer, command steps become editable, and the licence changes to
PolyForm Noncommercial.

### Added

- **The eight harness-management commands ship with the plugin.** `harness-bootstrap/` held a
  skill and nothing else, so the tuning commands existed only inside a repo that had already run
  the bootstrap. Installing the plugin and typing `/harness-tune` found nothing at all. They now
  live in `harness-bootstrap/commands/` as well and resolve anywhere as
  `/harness-bootstrap:<name>` - a namespace that also settles the collision question, since
  `/deploy` and `/test` are names other plugins want too. The delivery commands stay
  scaffold-only: they carry intake's substituted values and a generic copy would have to guess.
- **The viewer edits command steps.** Steps render as a chain of cards, reorder by dragging,
  switch off in place, and take edits, with one Save per batch. Only the line spans the steps
  occupy are rewritten; every fixture command re-serializes byte-identically when nothing was
  edited, which is a test, not a claim.

### Changed

- **HARD-protected controls are reachable from the viewer**, via the same typed phrase the CLI
  requires (`disable <name>`, compared byte for byte). The page prompts, the human types, the
  server checks. Previously the viewer refused with 403 and offered no route forward.
- **Agent seats toggle** in both `harness-toggle.py` and the viewer. Every seat is at least SOFT;
  `orchestrator` and the four reviewer seats are HARD. Graph parity between the two scanners was
  verified byte-identical with a seat parked.
- **Licence: MIT to [PolyForm Noncommercial 1.0.0](LICENSE.md).** Free for personal, academic,
  research, hobby and non-profit use; commercial use needs a paid licence
  (`nguyenhx1@gmail.com`). The harness files scaffolded into your own repository remain yours.

### Fixed while verifying against real repositories

- **A toggle request with a misspelt field silently became a DISABLE.** `serve.rs` read
  `enable` with `unwrap_or(false)`, so a body carrying `{"action":"enable"}` - or any typo -
  defaulted to the destructive direction. A HARD item's phrase gate catches that; a SOFT one has
  no such backstop, so a client meaning "restore" could switch a control off. A missing or
  non-boolean `enable` is now a 400. Found by sending exactly that malformed body at a real
  harness, not by reading the code.
- **Every plugin manifest still claimed MIT** after the licence moved to PolyForm Noncommercial:
  four manifests, and the manifest is the copy a user actually installs. The generator now takes
  the SPDX id from one constant, and `validate_release.py` fails when a manifest disagrees with
  LICENSE - mutation-tested by putting MIT back in one of them.
- The landing page said `MIT` in its masthead, its register ("use it anywhere"), its footer and
  its JSON-LD, in both languages. All four corrected; "use it anywhere" was the worst of them,
  because it is now false.

## v1.16.0

The landing page becomes something you step through instead of read, the deck stops crowding its
own edges on phones, and the contribution section stops being a byline.

### The landing page is a schematic you can operate

Rebuilt in `site/` with the `web-animation-skills` pack (svg-animation, micro-interaction,
60fps-animation, accessible-animation) over the impeccable design process. Not a restyle: the old
static figures are gone from the page entirely, and the flows are authored SVG that responds.

- **The delivery flow** runs as a net of five stages. Pick one and the route energizes segment by
  segment up to it, naming what that stage writes to disk.
- **Tailoring** shows 16 seat pads over one TAILOR junction. Pick a project shape and 7, 11 or 15
  fill in sequence, the rest staying dashed and empty, with a line saying why.
- **The control layers** let you send a real request down the route. `git push --force` stops at
  the deny list, `cat .env` at the blocking hook with EXIT 2, an agent spawning an agent at the
  spawn boundary. The refusing gate turns coral, everything downstream stays inert, and the
  readout states the result.
- **Proof** is a measurement list: the value, what it measures, and the script that derives it.

Motion carries state, causality and sequence, never decoration. The whole interaction layer is
radio inputs plus `:has()`, so every flow works with JavaScript off and gets arrow-key traversal
for free, and no animation library was added. Under `prefers-reduced-motion` every state lands
instantly rather than halfway, and each state the motion carries is also written in words.

### Fixed

- **The deck crowded its own edge on phones.** Not a padding value: every slide is wrapped in
  `.wrap`, which is `position:absolute; inset:0` for the desktop box-fit layout and was never
  reset for mobile. An absolutely positioned child resolves `inset:0` against the containing
  block's PADDING box, so the wrapper covered the padding and no amount of it would have shown.
  Measured before and after: content moved from 0px off the card edge to 22px at 360 and 23px at
  390, with zero overflow.
- **`build_plugins.py --check` was green in CI and red on Windows.** It compared bytes, and
  `.gitattributes` checks `*.md` and `*.json` out native, so after a branch switch the committed
  plugin copies carry CRLF while the untouched sources stay LF. Same blob in git, different bytes
  on disk. It now compares content for text and bytes for binary, and the tolerance is tested
  both ways: it must swallow a CRLF-only change and must not swallow a real edit.

### Changed

- The contribution section no longer carries a byline. It says what a contributor needs instead:
  the two commands that decide whether a change still holds up.

## v1.15.1

Verification patch. The v1.15.0 plugin packaging was built to specification but never run against
Codex or Cursor, because neither CLI existed on the build machine. Both were installed, both were
run, and three real defects came out.

### Fixed

- **`policy.installation: "user"` is not a value.** Codex's enum is `NOT_AVAILABLE`, `AVAILABLE`
  or `INSTALLED_BY_DEFAULT`, and it refuses the whole marketplace file otherwise. `authentication`
  is now omitted rather than guessed: its enum is `ON_INSTALL` or `ON_USE`, neither of which is
  true of a plugin that authenticates nothing.
- **The marketplace source path resolves from the repository root**, not from the directory
  holding `marketplace.json`, so `../../plugins/<skill>` found nothing. Codex's own bundled
  marketplace is the reference that settled it.
- **Codex refuses to install without an explicit `skills` path and an `interface` block** in
  `.codex-plugin/plugin.json`. The Agent Plugins fixed `skills/` location is not enough for it.

### Changed

- **Two plugin roots per skill instead of one.** Codex validates a root `plugin.json` when one is
  present and rejects the `$schema` key that Agent Plugins REQUIRES, while tolerating every other
  field of that manifest. Dropping `$schema` satisfies both clients today (Cursor was verified to
  load the tree with and without it) but ships a manifest the standard calls non-conformant, so
  Codex gets `plugins/codex/<skill>/` with no root manifest to trip over. Pointing Codex at a
  `skills` path outside its root was tried first and fails: it copies only the plugin root into
  its cache, so the skill is absent after install.

### Verified

Claude Code 2.x, `codex-cli` 0.148.0 and `cursor-agent` 2026.08.11, each installing from this
repository. The Codex check confirms `SKILL.md` is really inside the installed cache; the Cursor
check used a uniquely-named copy of the generated tree, because both skills are installed
globally on the test machine and would otherwise have answered for themselves.

## v1.15.0

The skills stop being Claude-Code-only. They now install as plugins in Cursor, Codex, and every
other client that reads the Agent Plugins standard.

### Portable plugin packaging

[Agent Plugins 1.1.0](https://agent-plugins.org/) is the vendor-neutral packaging standard
published this month, steered by Amazon, Cursor, Microsoft, OpenAI and Vercel, and read by
ChatGPT, Codex, Cursor, GitHub Copilot, Kiro and VS Code. Building to it reaches all of them at
once instead of writing an adapter per tool.

- **`plugins/harness-bootstrap/` and `plugins/spec-builder/`** are Agent Plugins packages: a
  `plugin.json` at the plugin root and the skill under the standard's fixed `skills/` path. The
  same directories carry `.codex-plugin/plugin.json` for Codex. The three manifest paths do not
  collide, so one directory serves Claude Code, Codex and Cursor, and all of them read the same
  `skills/` tree.
- **`.agents/plugins/marketplace.json`** makes `codex plugin marketplace add
  nguyenhx2/agent-harness-bootstrap` work. It had to be un-ignored: `.agents/` was ignored as
  build scratch, which would have made the install command find nothing.
- Cursor's native `.cursor-plugin/` manifest is deliberately not written. Cursor documents the
  Agent Plugins root manifest as a supported format, and a second manifest for the same client
  is one more thing that can disagree with the first.

### Generated, not hand-maintained

The standard requires the skill content to be really inside the plugin root: a symlink pointing
back at `../../harness-bootstrap` resolves outside it and clients MUST reject it. So the tree is
a copy, and a copy nobody re-generates is last month's instructions wearing this month's version
number.

`scripts/build_plugins.py` generates it from the skills, and `--check` re-generates into a temp
directory and fails when the committed tree differs - the contract `build_wiki.py` already has
for the wiki, now in CI for this too. The copies are byte-identical, so git stores one blob for
both paths. Its drift detector carries a self-test proving it reports an edited file, an added
file, and no false positive on identical trees.

Every plugin description comes from the one curated blurb in `.claude-plugin/marketplace.json`
rather than a second wording, and the manifests are validated against the published Agent
Plugins 1.1.0 JSON schema.

### Honest limits

The Claude Code route was verified by installing both plugins and reading back what the client
reported. The Codex and Cursor routes are built to their published specifications and validated
against the schema, but the install round-trip was not exercised: neither CLI exists on the
machine this was built on. `docs/PLUGIN.md` says so on the page rather than in a commit message.

## v1.14.1

A media-honesty patch: the tool's own screenshots now tell the truth, and a release can no
longer ship one that does not.

### Fixed

- **The harness-view UI screenshots carried a stale version in their footer pixels.** The
  assess screenshot on the landing page and the README read v1.12.0 bottom-right while the
  release was v1.14.0 - the same burned-into-pixels drift the video clips had before
  RENDERED.json, in the one place every text gate is blind. Both screenshots are retaken
  from this release's binary (footer verified by reading the pixels: v1.14.1), against the
  same real project, whose figures are unchanged: 172 nodes, 505 edges, scored 64/100.

### Added

- `scripts/capture/capture-screens.mjs`: retakes both screenshots from the current binary
  with the system Chrome (nothing downloaded), refuses to capture if the page footer
  disagrees with the binary, and records what it captured in `docs/assets/CAPTURED.json`.
- Two gates on that provenance, both mutation-tested: `validate_release.py` fails a release
  whose screenshots were captured by any other version, and `check_numbers.py` holds every
  caption figure beside the screenshots (nodes, edges, score, in both languages) equal to
  what was actually captured.
- From v1.14.0, carried into this tag: the release workflow asserts the Windows exe's
  VERSIONINFO (the Properties-tab metadata) against the tag, `build.rs` refuses to ship an
  unstamped exe under `HARNESS_VIEW_REQUIRE_RESOURCE`, and every tool archive carries a
  `VERSION` file asserted by reading it back out of the packed archive.

## v1.14.0

The spec set grows a module axis, the section questionnaire becomes a gate that refuses, and
spec-builder finally reads the documents it always claimed to. Plus a second distribution
channel: both skills install and update as Claude Code plugins.

### Specs know what a module is

Asking for one module's spec used to produce a flat, undifferentiated tree, because the system
had no concept of a module.

- **Folders**: `docs/specs/modules/<folder>/` holds a module's own sections (05, 07, 08, 09,
  10); the cross-cutting ones stay at the root. `scaffold.py --module BLG:billing` does the
  placement. The flat form stays valid forever - no forced migration.
- **IDs carry the module**: `FR-BLG-01`, on the exact pattern `NFR-SEC-01` already used. This is
  not a style choice: the docs graph is flat, and two modules that each defined a bare `FR-01`
  were silently MERGED into one node - one module's requirement demoted to a mention of the
  other's, no error, no warning. The graph regex now recognises the segment on every prefix.
- **Module scaffolds arrive pre-seeded**: sample IDs already carry the code, links to root
  sections already point two levels up. An unfilled module cannot reproduce the merge.
- **The ID table and the graph regex are now held together by a gate** (`check_id_table.py`),
  landed BEFORE the regex change it exists to police. The constraint used to be a sentence.
- Dev agents own their module's spec folder: roster derivation, the dev-agent template and the
  Inventory Report's module mapping now connect code modules to spec modules.

### The section questionnaire became a mechanism

The selective-sections questionnaire has existed since v1.8.0 - as prose, which a real run
skipped, scaffolding everything flat. `scaffold.py` now REFUSES to write a section without
`docs/specs/.sections.json` recording what was selected, what was excluded, and a reason per
decision. `check_sections.py` proves every refusal branch still fires, fixture-style, in CI.

### spec-builder reads real documents

The skill promised it worked from "a PRD, legacy docs" while containing zero code that reads
pdf, docx, xlsx or pptx. The routing mechanism is distilled from the docs-to-knowledge skill
(701 lines against its 2,348): per-source strategy with a reason string, capability detection
that degrades honestly, and the branch that matters most - a scanned PDF under 80 chars/page
routes to vision instead of silently returning almost nothing for a model to fill with
invention. A source nothing can read becomes an `OI-nn` in section 11, never a silent gap.

### Distribution: plugins, in parallel with the zips

`/plugin marketplace add nguyenhx2/agent-harness-bootstrap` then
`/plugin install harness-bootstrap@agent-harness-bootstrap`. Both skills auto-load as
single-skill plugins pointing at the existing directories - verified by installing, not by
reading the docs. Updates arrive when the marketplace version bumps, and `validate_release.py`
now fails a release that bumps the skills but not the marketplace. The zips remain the
offline, pinned path; nothing about them changed.

### Fixed since v1.13.0 (shipped on main before this tag)

- The Japanese README embedded the ENGLISH flagship GIF, and the deck played English MP4s to a
  reader who had chosen Japanese; no URL could link into the gallery or deck in a given
  language. Both now honour `?lang=`, and every Japanese page links with it.
- The figure gate was blind to every bolded number: `**63%**` put the emphasis marks between
  the figure and the phrase identifying the claim, so the pattern matched nothing in the two
  READMEs. Twelve stale figures across nine files, all found by the repaired gate itself.
- Clip 05 claimed spec-builder scaffolds "the 13 sections"; sections have been selective since
  v1.8.0. Re-rendered in both languages, verified by reading the shipped pixels.
- `check_media.py` had no self-test - the exact "green and useless" mode it polices. It now
  proves all three of its branches fire, on every invocation.

## v1.13.0

Static analysis, a generated wiki, a public board, and a testing rule that finally says what a
test is for. Most of the change to the harness itself is deletion.

### Testing: less of it, and better aimed

The harness was asking for tests nobody needed. Counted across the shipped default, the mocking
rule appeared in 8 files, the criterion-to-test mapping in 6, and a coverage target in 4 - a
target the intake never asks for, so a model invented the number and four files repeated it as
policy while `/test` turned it into a per-run ratchet.

- **The coverage target is gone.** Published comparisons found every arm hitting 92 to 100%
  coverage while their bug counts spread widely, so the number was never evidence.
- **1:1 was a floor; it is now a bound.** Every criterion is pinned by at least one test, one test
  may pin several, and a criterion already pinned does not get a second.
- **What earns a test is a decision procedure** with three admission questions and a retention
  rule that says plainly that deleting a redundant test is normal work.
- **`/scaffold-feature` stops manufacturing a failing test** on the DDD path - a test written
  against a module with no behaviour, before the design pass runs, is a test written to be
  rewritten.
- A test's expected value must come from the acceptance criterion. "I ran it and this is what it
  returned" is how a bug becomes a fixture.

### Fixed, and these were silent

- **The two graph scanners disagreed four ways.** SCHEMA.md promises `harness-graph.py` and
  `harness-view scan` write identical bytes. A `files` count crashed the Python side outright, a
  `[from, to]` edge pair was silently dropped by it, a YAML block list of tools came out as one
  item with the dash attached, and on Windows it wrote CRLF against the Rust side's LF.
- **CI proved one hook flavour while everything published claimed two.** Turning on the second
  found a real defect in the first minute: `rtk-rewrite.ps1` relayed through `cmd.exe`, which does
  not exist off Windows.
- **`port.py` overwrote hand edits**, contradicting the invariant the scaffolder states twice. It
  now reports ADDED / KEPT / CONFLICT and exits non-zero while a conflict stands.
- **Two claims in the repo were false.** Both Cursor and Codex now expose subagent-start hooks, so
  the spawn boundary is reachable on both, though equivalent on neither yet.
- Four checks were green without testing anything, including one written this cycle. Each now
  carries a mutation test proving it fails on the input it missed.

### Added

- **CodeQL** for actions, python, rust and javascript-typescript. Its first run found five real
  findings, all resolved. The viewer's UI moved into real `.js` files so it can be analysed at all.
- **A generated wiki**, published automatically on every merge. Five reference pages are derived
  from the assets, so their counts cannot drift; the builder validates its own output.
- **Target-tool detection** from ranked evidence, persisted as flags rather than asked again.
- **A Command Steps panel** in `harness-view`, and `serve` now starts without a harness so the
  viewer can be pointed anywhere.
- Guardrail eval: 107/107 per hook flavour, 214/214 across both, now genuinely run by CI.

## v1.12.1

A patch release. v1.12.0 shipped a Cursor adapter that could not run outside Windows, and a set of
published figures that had drifted away from the suites they describe.

### Fixed

- **The ported Cursor adapter crashed on macOS and Linux.** It invoked PowerShell by the name
  `powershell`, which exists only on Windows; everywhere else the binary is `pwsh`. A harness
  ported to Cursor and then opened on another machine raised a traceback on every tool call, so
  the guard never ran. It now tries every candidate name, and denies with an actionable message
  when none is present rather than allowing the call it could not evaluate.
- **Eight published figures contradicted the suites they describe.** The eval split was quoted as
  "15 must-block, 25 must-allow" beside a 107/107 the pair does not add up to, the port adapter
  self-test as 5/5 for a suite of 18, and Baseline A as 15 payloads of 69 when it replays 22 of
  107. Each figure now has a constant that its own script asserts on every run.
- **The figure checker could not see a claim whose subject sat in backticks.** It blanked inline
  code spans before building context, which erased the words identifying what a number referred
  to. That is why "5/5" survived in the release skill's own quality gate.

Guardrail eval: 107/107 per hook flavour, 214/214 across both. Port adapter self-test: 18/18.

## v1.12.0

A security audit of both skills found three controls that were installed but never wired, and this
release closes them. It also gives agents the git tooling they were always told to use, and adds an
assessment engine that would have caught the whole class earlier.

### Fixed, and these matter

- **A command prefix defeated the commit and push guards.** The pattern anchored on `git commit` at
  the start of a command, so anything in front of it walked through. This was never about one tool:
  `env git commit`, `time git push`, or any wrapper a team installs tomorrow had the same effect.
- **`protect-secrets` matched read verbs, not the file.** It carried a closed list of ways to read a
  file, so any reader not on the list read secrets freely. It now matches the file being touched,
  which is the primitive that does not need to predict every verb.
- **`env-read.py` leaked the values it promised never to print.** Its `run` subcommand handed env
  values to any child command with stdout inherited, while the docstring said values are never
  printed. Values are now redacted on the way out, and the docstring says exactly what redaction
  does and does not cover.
- **Agents were blocked from env they legitimately needed.** The deny rule matched `.env.example`,
  the one file every block message tells the agent to read. That is the reported failure, and the
  cause was that no test covered the allow side. The deny list now names value-bearing files, and
  the eval covers reading the example file, seeding a local one, and running with one loaded.
- **The Cursor adapter allowed everything on Windows** while printing that it blocked, because the
  hook lookup was hardcoded to one flavour and the self-test only ever ran the other.
- **The task board directory that arms the spawn check was never created**, so the check was inert
  from the moment of install. A missing board now blocks rather than allows.
- An Accepted ADR could be edited under a translating shell, because one guard normalised the
  working directory but not an absolute file path. Found only because the Windows self-test was
  added above.

### Added

- **`harness-view assess`** and an Assess tab: a deterministic engine that scores a harness against
  this project's own quality gate and names what is wrong, with a link to the offending node. No
  model is involved, so a browser and a CI pipeline cannot disagree. Run against three real
  harnesses it scored the generated one 99 and two hand-maintained ones 79 and 64.
- **A wiring gate.** Every installed hook must be registered and every directory a hook keys off
  must exist. That single check covers three of the failures above.
- **Git platform support for GitHub, GitLab and Bitbucket.** The harness previously told agents to
  open and merge pull requests without giving them a command to do it. Detection ranks its evidence
  rather than trusting the remote, and asks when the signals disagree. Bitbucket has no first-party
  CLI of this shape, so it pushes the branch and hands the human the URL rather than pretending.
- **Skills in the graph**, so you can see which are installed and which are actually wired to a seat.
- **`rtk`, opt-in and off by default**, behind a wrapper hook we own so it can be disabled through
  `/harness-toggle` and tested by the eval. The wrapper refuses to touch any command the guards
  watch, so the compressor can never be the reason a guard did not fire.
- **An output-style rule** adapted from `i-have-adhd` under the `terse` flag.
- Wider stack detection: Python, Ruby, .NET, Java and Kotlin, and monorepo markers. Marketplace
  catalogs feed skill suggestions, and installing anything remains the user's explicit choice.
- Questionnaires are now asked in the language the user writes in, inferred rather than asked.

### Not integrated, deliberately

`caveman` was evaluated and rejected. Its compression engine is BSL-1.1, and the `ip-compliance`
rule this skill installs into other people's repositories denies BSL by name. Shipping it would
have contradicted the rule we ask others to keep.

Guardrail eval: 107/107 per hook flavour, 214/214 across both.

## v1.11.1

- `harness-view` reads JSON and YAML properly. A settings file opens as a collapsible, coloured
  tree rather than one unreadable paragraph, and an unparseable file says why instead of failing
  silently.
- Fixed the inspection panel's layout: the value sat at the middle of the row and the separator
  came apart, because the key cell had been turned into a flex container and a flex cell stops
  being a table cell.

## v1.11.0

`harness-view` can now tell you whether a harness is any good, not just show you its shape.

- **A harness assessment, scored by logic rather than opinion.** A new tab and a
  `harness-view assess` command grade a repo against the quality gate this project publishes:
  agents without an explicit model or effort, rules that load in every session, reviewers holding
  write access, hooks registered but missing from disk, tasks owned by seats that left the roster.
  Every finding names its file and jumps to the node. No model is consulted, so the same numbers
  come out in a browser and in CI, and the command fails the build on a high finding.
- Run against three real harnesses it produced a spread worth the effort: the scaffolder's own
  output scored 99, while two hand-maintained ones scored 79 and 64. The lower two had genuinely
  drifted: renamed agent seats the task board never followed, and eighteen rules loading in every
  single session at 73 KB a time.
- The score is deliberately five category numbers rather than one verdict, the arithmetic is shown,
  and the tab carries a list of what the score does not measure.
- The inspection panel gained icons and colour that carry meaning: destructive actions look
  destructive, and task status uses the same colour constant as the graph so the two cannot drift.

### Fixed

- Task-list checkboxes in the file preview rendered as wide empty text boxes, because the sanitiser
  strips `type` from a form control regardless of the allow-list. The preview no longer contains
  form controls at all.
- A table that ends early now explains itself. The cause is a blank line inside the table in the
  source file, which is where GFM ends a table and where GitHub ends it too, so the fix is to name
  the problem rather than to render it differently from GitHub.

## v1.10.0

The viewer became usable on a real board. Everything here is `harness-view`; the two skills are
unchanged apart from their version stamp.

- **The task board reads as a board.** Task nodes were labelled with their full title, up to 378px
  wide, packed into lanes 10px apart: 190 overlapping pairs, unreadable. Nodes now carry the task id
  and sort by status, so the column forms colour bands by Active / Blocked / Pending / Done, and
  overlaps are zero. The full title is one click away in the panel.
- **Markdown is rendered by a real library.** The hand-written renderer is gone, replaced by vendored
  `marked` with `DOMPurify` sanitising its output. Both are inlined, so the page still makes no
  network request. A wide table now keeps its real width and scrolls inside its own frame instead of
  collapsing one character per column, which is what broke the preview.
- **Browse for a folder.** A Browse button walks the filesystem and loads a repo, with recently
  opened folders listed and removable. The server lists directory names only, because a browser
  cannot hand a page a real filesystem path.
- **The preview fills the panel** instead of sitting in a fixed 340px box with empty space below it.
- Icons on the header buttons, and the auto-refresh interval is a setting (5s / 10s / 30s / 60s)
  that takes effect immediately. Its checkbox is no longer misaligned.
- Release notes now describe the tools, not only the skills, and a missing tool entry fails a gate.

### Fixed

- Markdown tables in the preview rendered as vertical stacks of single characters. Two causes: the
  panel's own `width: 100%` table rule captured every rendered table by id specificity, and the
  hand-rolled parser. Both are gone.
- Node overlap in the graph view fell from 47 pairs to 4 at full density, and from 1 to 0 at the
  default filter, by letting the separation pass work outside the visible canvas bounds.

Honest note: the markdown library is about 12 times slower than the hand-rolled parser (30ms versus
2.3ms on the largest file in a real repo). Rendering happens only when a file is opened, so it is not
perceptible, but it is a real regression and not worth pretending otherwise.

## v1.9.0

`harness-view` grew up: it ships as a real application you can download and run, and the viewer
became usable on a large board instead of merely correct.

- **Standalone builds for Windows, macOS and Linux**, attached to every release as signed-by-hash
  archives with the binary, its README and the schema. No Rust toolchain and no Python needed.
  The Windows executable carries proper file metadata (product, version, company) and the project
  icon, and double-clicking it serves the folder it sits in and opens a browser.
- **An icon for the tool**, derived from the repo's own shield-and-eye mark by a committed
  generator script, so it can be regenerated rather than being an opaque binary. The served page
  finally has a favicon too.
- **The tool version is enforced against the release version**, so a binary can no longer report a
  number that disagrees with the tag it shipped under.
- **Choose a folder from the browser.** The viewer no longer needs a restart to look at another
  repo: type or pick a path, and recent roots are remembered. A path that is not a harness says so
  instead of showing an empty page.
- **Read the files, not just the boxes.** Agents, rules, commands, tasks and the master plan can be
  opened in place, formatted by default with a one-click switch to the raw markdown.
- **Trace a connection.** Clicking a node lights its neighbours and the edges between them with a
  moving dash and fades everything unrelated, which is the point of having a graph at all.
- **Three connection-line styles** (curved, orthogonal, straight), hook nodes badged Pre / Post /
  Stop with blocking hooks marked, task nodes showing owner and status, and an optional master-plan
  tab when the repo keeps one.

### Fixed

- The viewer served a blank page. A JavaScript string broken across two lines killed the whole
  script, and because the canvas was sized only after a successful load, any failure left an
  unsized canvas with no error shown. Both are fixed, and a new gate parses every embedded script
  so a syntax error cannot ship again.
- **87 of 172 nodes were drawn off screen** on a real board with no indication they existed. The
  view now scales to fit, and a lane with more nodes than fit wraps instead of running off the
  bottom.
- Edges were drawn between node centres, so lines ran under the boxes and every arrowhead was
  hidden behind its target. Edge labels all landed on the same point: 2,526 overlapping pairs on
  one board, now zero.
- Panning cleared the selection you were trying to inspect.
- Nodes overlapped each other in the graph view because the layout treated a 180px-wide box as a
  point: 76 overlapping pairs, now zero.
- Documentation: every command both skills install is now documented with its invocation, what it
  writes, what it refuses to do, and which flag ships it. Sixteen of them had no documentation at
  all.

## v1.8.2

Running the new `harness-view` against a real scaffolded harness found a bug that had been
shipping since the first release.

- **Path-scoped rules emitted invalid frontmatter.** The glob variables carry their own quotes and
  the rule templates added a second pair, so every scoped rule shipped `- ""src/**/*.ts""` instead
  of `- "src/**/*.ts"`. A rule that looks scoped but whose `paths:` block does not parse is the
  quietest failure this harness can have, and the session-tax figures assume the scoping works.
  Present in every release from v1.0.0 to v1.8.1. The eval now scaffolds a harness and parses each
  `paths:` block, so it cannot come back.
- The native viewer counted a command's reference to the skill's own `<skill>/scripts/scaffold.py`
  as an installed script, inventing two edges the Python scanner correctly omitted. Both scanners
  now produce byte-identical graphs on a full 72-node harness, not just on the small fixture.

Guardrail eval: 107/107 per hook flavor, 214/214 across both.

## v1.8.1

- The presentation deck claimed the old `40/40` guardrail-eval result after the suite reached
  68 cases. The figure checker missed it because its eval-badge scan only covered Markdown, and
  in the deck the identifying words follow the number instead of preceding it. Both are fixed,
  and the checker now proves it catches this exact drift.

## v1.8.0

A fitted harness instead of a fixed one, a map of what got built, and runtime control over it.

- **The roster fits the project.** Planning and history seats ship only for long-running work, the
  database seats are separate choices, small projects can merge the two reviewers into one, and
  testing is a question with a real "none" answer rather than an always-on assumption. A default
  install is materially smaller than before.
- **See the harness you built.** A canonical `harness-graph.json` records every agent, rule,
  command, hook, and their typed relationships; the viewer gained a layered Flow view beside the
  force-directed one; and both graphs rebuild themselves as soon as you change the harness or the
  docs.
- **Turn things off without hand-editing.** `/harness-toggle` disables and re-enables rules,
  commands, and hooks through a committed ledger that survives scaffold re-runs, with a typed
  confirmation guarding the controls that matter most.
- **A native viewer.** `tools/harness-view` is an optional Rust binary that reads the same graph
  contract and serves the same two views, with a file watcher and a toggle panel. The bundled HTML
  viewer still needs nothing installed.
- **Specs you actually asked for.** `spec-builder` now selects sections from the input material
  instead of always writing thirteen, adds a design-system section with token and component IDs,
  and can split a long section into a folder.
- **Safety fixes worth naming.** The scaffolder rejects mistyped flags that used to leave every
  guardrail silently dead; the toggle refuses path traversal; a corrupt ledger aborts instead of
  resurrecting disabled controls; and the generated graph page escapes repository content.

Guardrail eval: 107/107 per hook flavor, 214/214 across both. Read path 45 percent below the
predecessor skill. Figures from `eval/guardrail_eval.py` and `benchmark/benchmark.py`.

## v1.7.0

Wider skill sourcing, current-version presets, a value-free path to local env files, and two
guardrail holes closed.

**Added**

- `env-read.py`: devops, db, and qa seats can work with `.env.local`/`.env.test` without a value
  ever entering the transcript - `list`, `check`, `diff`, `run`. Production-named files refused.
  `protect-secrets` stays strict; direct reads are still blocked.
- `.claude/.gitignore` ships with the harness, so per-task worktrees and machine state never get
  committed. Nested on purpose: it cannot conflict with the repo's root ignore file.
- Skill discovery now covers four sources - skills.sh, GitHub topic search, `anthropics/skills`,
  and plugin marketplaces (SHA-pinned entries only) - each with the trust signals it actually
  exposes. See [reference/skill-discovery.md](harness-bootstrap/reference/skill-discovery.md).
- `reference/tech-presets.md`: a library catalogue with a rule that matters more than the
  catalogue - never write a version from memory, verify it against the registry and record the
  date. A model's knowledge cutoff is why the harness pins Next.js 15 when 16 is out.
- Intake 24 -> 27 questions: i18n, authz and tenancy, ops posture; compliance now names APPI and
  Decree 13. From an obra/superpowers audit: typed-word `discard` confirmation for irreversible
  actions, capability escalation on the third attempt, comparative pattern analysis when debugging.

**Fixed**

- A one-newline bypass of the commit-message guardrail: `git commit -m "bad subject\n\nbody"`
  skipped validation entirely, reachable by accident since multi-line messages are normal.
- `guard-agent-spawn` behaved differently in its two flavors on an unreadable payload. Both now
  refuse it - the one deliberate exception to fail-open, pinned by the eval.
- The benchmark's own scaffold run was silently exiting 1 on a missing variable.

**Changed**

- Hooks extract JSON fields in one parser call instead of up to seven: 1.3x to 1.8x faster per
  call on machines without `jq`. `check_numbers.py` 8.4x faster on doc-heavy trees.
- Eval 30 -> 33 cases (66 across both hook flavors). Read path -45% / 128,072 B: it grew this
  cycle because the skill does more, and [benchmark/RESULTS.md](benchmark/RESULTS.md) says so
  rather than hiding it.

## v1.6.0

Living specs, a docs graph, DDD by default, and a face: shield logo, banner, and media that a gate
now keeps honest.

**Added**

- Docs knowledge graph: `/docs-graph` maps ID traceability (defining doc, references, orphans) and
  `graph-html.py` exports both graphs as self-contained interactive pages
  (`docs/context/harness-graph.html`, `specs-graph.html`), built at the end of both skills.
- spec-builder living-spec commands: `/spec-ingest` (fold a new source in - diffed, versioned,
  rippled to dependent agent files) and `/spec-retract` (trace and withdraw a bad source or claim,
  converted to open issues, affected tasks blocked with a `human_gate`).
- Windows quickstart (`irm` + `Expand-Archive`) and a paste-to-agent self-install block, both
  languages. New shield-and-eye logo, README banner, deck favicon, video watermark + end cards.
- Eval: a `guard-main-commit` allow case it was missing, plus optional `--flavor ps1` Windows
  parity (33/33 default, 66/66 both flavors). `check_numbers.py` now guards presentation, video,
  and prose eval badges - the drift class that recurred every release is now a failing gate.
- PR #1 merged: board validator with dependency-cycle detection, `human_gate` markers,
  attempt-reason taxonomy, advisory scope guard, `control-surfaces.md`.

**Changed**

- DDD is the sole default methodology; TDD is opt-in (alone or combined) - it trades delivery
  speed for proof discipline, so intake asks instead of assuming.
- Counts: commands 20 -> 21 (+2 spec-side), hooks 8 -> 9, eval 22 -> 26 cases; read path -54% /
  108,591 B after bootstrap.
- README reframed: problem scenarios first, "what you get" as tailoring dimensions (the counts are
  the toolbox, not the product), spec-builder's 13-section standard named; benchmark results
  rebuilt around three goals with bar charts; presentation and all six intro clips audited,
  corrected, and re-rendered.

## v1.5.0

Skill discovery, a code knowledge graph, and a friendlier front door.

**Added**

- Code knowledge graph: `/code-graph` builds the module/import map agents consult before any
  cross-module change (`.claude/scripts/code-graph.py`, stdlib only); the non-blocking
  `graph-stale` hook records drift and `/board-audit` flags it.
- Skill discovery and install: bootstrap step 2.5 searches [skills.sh](https://www.skills.sh/)
  per seat under a trust rubric with a mandatory content read
  ([reference/skill-discovery.md](harness-bootstrap/reference/skill-discovery.md)); `/skill-wire`
  maps installed skills to seats with re-review, invariant refusals, and a changelog record.
- Express intake: 28 -> 24 questions, closed choices via AskUserQuestion, derivable answers
  confirmed instead of re-asked; the governance batch is still never defaulted.
- `docs/TUNING.md` covers all six post-bootstrap commands; CONTRIBUTING.md rewritten.

**Changed**

- TDD and DDD are now BOTH default methodology flags; single-methodology remains a choice.
- README rewritten around the two skills' one-line essence (363 -> 180 lines), mirrored in
  Japanese; long detail moved into linked docs.
- The two skills invoke each other through the Skill tool with prefilled variables, replacing
  prose handoffs.
- Counts: commands 18 -> 20, hooks 7 -> 8, eval 21 -> 22 cases; read path after bootstrap
  97,190 B (-59%).

## v1.4.0

The spawn boundary, a DDD option, and post-bootstrap tuning.

**Added**

- `guard-agent-spawn` hook on `Agent|Task`: blocks off-roster spawns, per-dispatch model escalation,
  and write-capable dispatches that name no task. Allowlist at `.claude/hooks/spawn-allowlist`.
- DDD as a first-class methodology (flag `ddd`, ships `rules/ddd.md`); TDD stays the default
  (flag `tdd`) and the two compose. Intake asks which, plus a control-level question whose
  `deploy_ask` flag moves the deploy command from `deny` to `ask`.
- Four post-bootstrap commands: `/board-audit` (orphan and stale-task sweep), `/harness-tune`
  (control dials), `/agent-permissions` (per-seat tool grants), `/harness-update` (safe re-run).
- Anti-loop discipline: `attempts:` counter on tasks, hard cap 3 then Blocked; `maxTurns` on all
  16 seats; the scaffolder fails the build if more than one seat holds the `Agent` tool.
- Release notes standard: one screen, capped bullets ([docs/RELEASING.md](docs/RELEASING.md)).

**Changed**

- Guardrail eval 15 -> 21 cases (3 spawn blocks, 3 spawn allows). Counts: rules 14 -> 15,
  hooks 6 -> 7, commands 14 -> 18.
- README slimmed 13% in both languages; every stale figure re-synced by `check_numbers.py`.
- spec-builder: 10 audit fixes - complete ID-prefix table, verifiable quality gate, re-run
  procedure for existing specs, section-12 seeding claim corrected to manual.
- `port.py` now states that `guard-agent-spawn` does not port: Cursor and Codex have no
  subagent-spawn hook point, so the spawn boundary is Claude Code only.

## v1.3.0

Intro videos, a tool-selection questionnaire in the docs, and drift caught at the source.

**Added**

- Three intro clips under `video/`, each as a 1080p MP4 (rendered with Manim) and a self-contained HTML animation: what it is and why, the operating flow, and the control layers. They play in the browser via a GitHub Pages gallery (`video/index.html`), so no download is needed. Linked from the README (English and Japanese). Content and colour grammar trace to `README.md` and `docs/FLOWS.md`.
- `.claude/agents/docs-reconciler.md` - a local agent that reconciles the docs against the code, skills, and scripts, and fixes drift.
- The target-tools questionnaire (detect `.cursor/` / `.codex/` / `AGENTS.md`, then ask which of Claude Code / Cursor / Codex to target) is now documented in the `intake.md` reference, matching the SKILL.md procedure.
- Every release now attaches `eval-results.md` and `benchmark-results.md`, captured from the tagged commit, so the "15/15" and the numbers are provable per version.

**Changed**

- `docs/FLOWS.md` diagram 2 now shows the `/harness-bootstrap` invocation, the tool-selection questionnaire, and the Cursor/Codex port step, matching the current procedure. It previously opened with the stale phrase "set up the base".
- Benchmark read-path figure updated to 85,641 bytes / -63% (was 83,339 / -64%): the read path grew as `SKILL.md` gained the port and questionnaire content.
- The logo is redesigned in a dark-blue palette and reads as an agent node held inside the harness frame by two control anchors.

**Fixed**

- `check_numbers.py` guarded only the percentages, so the raw "after" byte figure had drifted silently across four files. It now also guards the exact after-read and after-write byte figures, counted from disk.
- Two reference docs pointed at a stale `docs/templates/TASK.md.template` path; the shipped template has no `.template` suffix.

## v1.2.0

The guardrails now port to Cursor and Codex, not just the rules.

**Added**

- `harness-bootstrap/scripts/port.py` - ports a scaffolded harness to Cursor and Codex. `--tool cursor|codex|all`. It converts `.claude/rules/` to `.cursor/rules/*.mdc` (path-scoped `paths:` becomes `globs:`, unconditional becomes `alwaysApply`), registers the hooks in `.codex/hooks.json` directly (Codex's payload matches Claude Code's), and writes a `.cursor/hooks.json` plus an adapter that translates Cursor's payload and output.
- The porter's adapter is unit-tested in CI (`port.py --self-test`): it denies a `.env` read and a commit to `main`, and allows `npm test`, through the Cursor hook path. 5/5.
- README: separate install and setup instructions for Claude Code, Cursor, and Codex, and a mechanics table for what crosses over.

**Changed**

- Enforcement now ports. The prior README claimed Cursor and Codex get the rules without the guardrails; both tools have hook systems that block, so the hooks port too. Two honest limits remain, printed by the porter: Codex edits files through `apply_patch` so `protect-adr` is best-effort there, and Cursor's `afterFileEdit` is observational so an ADR edit is flagged rather than blocked.

## v1.1.0

Repository renamed, and concrete guidance for running the harness alongside other tools.

**Changed**

- The repository is now `agent-harness-bootstrap` (was `claude-harness-bootstrap`). The name drops the vendor, matching the porting guidance below. GitHub redirects the old URL; the installed skill directories (`harness-bootstrap`, `spec-builder`) are unchanged. The release bundle is now `agent-harness-bootstrap.zip`.

**Added**

- README: how to run the two skills without clashing with other installed skills - invoke `/harness-bootstrap` and `/spec-builder` by name, and rely on the scaffolder writing only into the target repo and never overwriting a file.
- README: how to use the generated harness with Cursor and Codex. Codex reads the generated `AGENTS.md` natively; Cursor reads `AGENTS.md` and `.cursor/rules/*.mdc`, with a `paths:` to `globs:` mapping. The rules port; the hooks and deny list do not, so those tools get the guidance without the enforcement.

## v1.0.1

Fixes diagrams that did not render, including in the specs this skill generates for you.

**Fixed**

- Mermaid diagrams failed with "Unable to render rich display" on GitHub. A label containing an angle-bracket placeholder, such as `<name>` or `<actor>`, is parsed as an HTML tag: the renderer drops the text, and GitHub fails the whole block. This affected `docs/FLOWS.md` and, more seriously, six `spec-builder` section templates - so every spec set generated from them shipped broken diagrams. Placeholders in mermaid labels are now uppercase words with no angle brackets.
- `spec-builder/assets/specs/09-integration-interface.md` used `--|"text"|` for an edge, which is not a valid mermaid link. It is now a bidirectional arrow.
- `docs/FLOWS.md` carried a stale rule breakdown (`four unconditional, seven path-scoped, 77% kept out of the session`). The real figures are 6, 8 and 66%.
- The CHANGELOG said 13 commands. There are 14.

**Added**

- `docs/assets/generation-and-constraint.svg` - where the agents, rules, commands and hooks come from, and how they hold each other in check. Nothing generated is invented: each artifact traces to the codebase, the specs, or a human answer.
- `scripts/check_mermaid.py` now lints for the two failures that `mermaid-cli` renders happily but GitHub rejects: an angle-bracket token in a label, and a semicolon inside a message.
- `scripts/check_numbers.py` derives the artifact counts from the assets directory and the percentages from `benchmark.py`, then fails on any document that contradicts them. It scans every document rather than a hand-maintained list, which is how the stale figures in `FLOWS.md` survived.

## v1.0.0

First release. Two Claude Code skills: one writes the spec an agent can work from, the other builds
the harness the agent runs inside.

**Skills**

- `spec-builder` - a 13-section BA specification set under `docs/specs/`, built from an idea, a transcript, meeting notes, or legacy docs. Stable IDs and anchors, mandatory security NFRs, five-way traceability. It never invents a requirement: anything unstated becomes a flagged open issue. Standards basis in `ba-standards.md` (ISO/IEC/IEEE 29148, BABOK v3, ISO 25010:2023, MoSCoW, Cockburn, OWASP LLM Top 10).
- `harness-bootstrap` - generates `.claude/` (`15 agents, 15 rules, 21 commands, 9 hooks`, `settings.json`), the `docs/` tree, and `AGENTS.md` + `CLAUDE.md`. Reads an existing codebase first and reconciles rather than overwrites. Has a read-only audit mode for source that agents must never modify.

**Enforcement, not advice**

- `9 hooks` block bad actions before they happen: reading `.env` or a private key, committing to the default branch, editing an Accepted ADR, an AI-attribution trailer, a non-conventional commit message, or an off-roster agent spawn.
- `permissions.deny` covers secrets and any path classified as Restricted, so an agent cannot send data it cannot open.
- `python eval/guardrail_eval.py` fires 21 payloads (11 must-block, 10 must-allow) at a real generated harness: `33/33` correct. The guardrails are shell scripts, so the result does not change with the model.

**State on disk, not in context**

- `docs/tasks/` is a board plus one file per task, with a session log the agent writes as it works. A fresh agent with an empty context resumes from it after a compaction, a session end, or a dead IDE. Documented in `docs/CONTEXT-MANAGEMENT.md`.

**Cost as a decision**

- Every agent carries an explicit `model:`, `effort:`, a narrow `tools:` grant and `maxTurns`. An unset `model:` inherits the caller's tier, which bills mechanical work at Opus rates.
- 9 of 15 rules are path-scoped, keeping `66%` of rule content out of the default session.
- Assets are real files copied by `scripts/scaffold.py` rather than prose the model retypes: 64% less to read and 85% less to author than the predecessor skill. Figures from `benchmark/benchmark.py`.

**Governance**

- `model-policy.md` - data classification decides which model may process what. The classification table is the policy; the deny list is the control.
- `ip-compliance.md` - dependency licence allow/deny, the AGPL-on-SaaS trigger, a diff check for the reviewers.
- `ai-governance.md` - which actions need a human who saw the specific action.

**Tooling**

- `scripts/package.py` builds the release artifacts and refuses on a bad semver, a missing changelog section, or an archive that would drop loose files into the skills folder.
- CI runs the guardrail eval, a scaffold matrix on Linux and Windows, a mermaid render check, and a check that every figure in the docs matches what the scripts print.
