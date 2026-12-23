# harness-view 2.0 - implementation plan

The build plan for issue #86 (decision record #54). The decisions are in `docs/adr`;
this file is what an implementer follows. Where this file and an ADR disagree, the ADR wins and
this file gets fixed.

Paths are relative to `tools/harness-view/` unless they start with a repository folder. "ccsk"
means the read-only checkout the coordinator points at; nothing is ever written there.

Contents: [1 Rules](#1-rules-for-every-slice) -
[2 Workspace](#2-workspace-layout) - [3 hv-core](#3-hv-core) - [4 CLI](#4-harness-view-the-cli) -
[5 App](#5-harness-view-app) - [6 Pages](#6-pages) - [7 Update model](#7-the-update-model) -
[8 Cache layer](#8-cache-layer) - [9 From ccsk](#9-files-taken-from-ccsk) -
[10 Slices](#10-slices-and-file-ownership) - [11 CI and release](#11-ci-and-release)

## 1. Rules for every slice

1. Start from `main` after v1.25.0. Do not start the split while another branch edits `src/`.
2. A slice edits only the files its row in section 10 owns. Shared files are written once, by
   slice S1, with a stub for every later slice. If a slice needs a shared file changed, it asks the
   coordinator; it does not edit it.
3. Logic goes in `hv-core` and is tested there. `hv-app` maps a view model to Slint and nothing
   else. A function in `hv-app` that has an `if` about data is in the wrong crate.
4. The golden files of `scan`, `assess` and `rubric` stay byte-identical in every commit.
5. User-visible text is English in the source, wrapped in `@tr()` or `tr()`/`trf()`/`n_()`. A page
   slice never edits `i18n/**`.
6. No `unwrap`, `expect`, slice index or `panic!` on a path that repository text, a transcript, a
   download or a script's output can reach.
7. Scanned text reaches Slint only as a plain `string` property or through
   `StyledText::from_markdown` (plain text on a parse error). It is never a format string.
8. Every page ships presets for its loading, empty, normal and error states (ADR 0009).
9. Every new gate ships a self-test or mutation case that fails when the detector is disabled.
10. English, a hyphen and never an em dash, no emoji, no AI attribution in commits or PR text.

## 2. Workspace layout

```text
tools/harness-view/
  Cargo.toml                [workspace], [workspace.package] version, [workspace.dependencies], [profile.release]
  Cargo.lock
  README.md  README.ja.md  SCHEMA*.md  RUBRIC*.md  CHANGELOG.md
  THIRD-PARTY.md            ccsk MIT notice, Slint, Heroicons, crate licences
  WITHDRAWN                 one withdrawn version per line; read by hv-release
  assets/                   icons (unchanged)
  i18n/
    extract.py              build tool
    harness-view-app.pot
    ja/LC_MESSAGES/harness-view-app.po
  tests/fixture/  tests/kit-fixture/     shared fixtures (unchanged location)
  tests/golden/             byte-stable outputs of 1.x
  packaging/                harness-view.portable (the marker), windows/harness-view.iss
  docs/adr/  docs/IMPLEMENTATION.md
  crates/
    hv-core/      package hv-core,           lib hv_core
    hv-cli/       package harness-view,      bin harness-view
    hv-app/       package harness-view-app,  bin harness-view-app
    hv-ui/        package hv-ui,             lib hv_ui (the compiled window, publish = false)
    hv-release/   package hv-release,        bin hv-release (publish = false, never shipped)
```

Every crate takes `version.workspace = true`, `edition = "2024"`, `license = "AGPL-3.0-only"`.
The CLI package keeps the name `harness-view`, so the binary name and the existing `Cargo.lock`
check keep working.

## 3. hv-core

Dependencies: `serde`, `serde_json` (`preserve_order`), `notify`, `sha2`, `ureq` (rustls, no
default features), `minisign-verify`, `zip` (deflate only), `flate2` (rust backend), `tar`,
`pulldown-cmark` (no default features), `chrono` (no default features, `clock`), `anyhow`,
`unicode-width`; `windows-sys` on Windows for the system locale and file identity.

### 3.1 Moved from 1.x without a code change

`src/scan.rs`, `assess.rs`, `rubric.rs`, `toggle.rs`, `agentedit.rs`, `instruction.rs`, `refs.rs`
move to `crates/hv-core/src/` as they are, together with every module v1.24.0 and v1.25.0 add
beside them (the journal, the access boundary). Their tests (`agentedit_test.rs`, `assess_test.rs`,
`instruction_test.rs`, `kit_test.rs`, `rubric_test.rs`, `scan_test.rs`, `toggle_test.rs`) move to
`crates/hv-core/tests/`; the only edit is the fixture path. `watch.rs` moves and is then rewritten
in S1 as a library watcher (below); the CLI's `watch` command becomes a thin loop over it.

Not moved: `serve.rs`, `ui.html`, `ui*.js`, `vendor/`, `ui_test.rs`, `steps_test.rs`. They go to
`crates/hv-cli/` and are deleted in slice F3.

The edition change is its own commit after the move (`cargo fix --edition`, then review).

### 3.2 Modules and public types

| Module | Public surface | Slice |
|---|---|---|
| `paths` | `data_dir()`, `claude_dir()`, `claude_projects_dir()`, `claude_sessions_dir()`, `encode_project_dir(&str)`, `root_id(&Path) -> String` (hex of SHA-256 of the canonical root, first 16 chars), `exe_dir()` | S1 |
| `store` | `write_atomic(path, bytes)`, `write_cache(path, bytes)`, `read_json<T>(path) -> Option<T>` | S1 |
| `log` | `log`, `warn`, `error`, `read_tail(max)`; a size-capped file in the data folder, English only | S1 |
| `config` | `Config` (all fields below), `Config::load()`, `Config::update(f)`; `RepoPrefs` | S1 |
| `i18n` | `LANGUAGES`, `tr`, `trf`, `n_`, `current`, `set_language`, `system_language`, `ui_font` | S1 |
| `model` | typed, read-only view of the graph `Value`: `Graph`, `Node`, `Edge`, `NodeKind`, `EdgeType`, `Graph::from_value(&Value)`; unknown kinds map to `NodeKind::Other(String)` | S1 |
| `snapshot` | `Snapshot { generation, root, graph: Arc<Value>, graph_json: Arc<str>, model: Arc<Graph>, assessment: Arc<Value>, diagnostics }`, `SnapshotService::open(root)`, `.current()`, `.rebuild(changed: &[PathBuf])`, `CoreError` | S1; internals A3 |
| `watch` | `Watcher::start(root, on_change: impl Fn(Vec<PathBuf>))`, debounced 300 ms, covers `.claude/`, `docs/`, `.agent-base/`, the instruction files and module `CLAUDE.md` files, ignores `.claude/state/`, reports watcher errors as a change of everything | S1 |
| `view` | `trait PageView`, `Env`, one submodule per page (section 6), `presets()` per page | S1 stubs |
| `code`, `themes` | the text of a file as lines with classed spans, broken into rows; the ten preview themes (ADR 0017) | 2.2 (#117) |
| `frontmatter` | `fields(&str) -> Vec<Field>`: the head of a file as values, for showing | 2.2 (#117) |
| `view::status` | what the status bar says (ADR 0017) | 2.2 (#117) |
| `view::plan::{read, tree}`, `view::links`, `view::facts` | the tasks, phases and dependencies of a plan, its tree, the app's own links, and the facts of a node (ADR 0018) | 2.2 (#118) |
| `layout` | `GraphInput`, `Metrics`, `Arrangement { Organized, Hierarchical, MindMap, Graph, Free }`, `LineStyle { Curved, Elbow, Rounded, Straight }`, `How`, `layout()`, `drawn()`, `fit()`, `Layout`, `NodeBox`, `EdgePath`, `visible(&Layout, viewport) -> Vec<usize>`, `trace(&Graph, id)`, `cluster()` | A1 |
| `graphs` | readers for `code-graph.json` and `docs-graph.json` into `GraphInput` | A2 |
| `markdown` | `parse(&str) -> Vec<Block>`; `Block { Heading, Paragraph, ListItem, Code, Table, Quote, Rule, TaskItem }`, inline text kept as Markdown source for `StyledText` | B1 |
| `preview` | `read(root, rel) -> Preview` with the access boundary and a size cap; `Preview { Markdown, Json, Text, Binary, TooLarge, Refused, Missing }`; the text as `Arc<Code>`, for JSON also in its tidy form | B1 |
| `steps` | port of `ui-steps.js` layers 1 and 2: `parse`, `serialize`, `reorder`, `set_enabled`, `retitle`, `insert`, completion contexts and suggestion ranking | B2 |
| `ops` | `Catalog::embedded()`, `Operation`, `Kind { Native, Script, Handoff }`, `Arg`, `Confirm { None, Soft, Hard }`, `plan()`, `Plan`, `apply(plan, on_event)`, `Event`, `Cancel`, `python()`, `bundle::ensure()`, `log::append()` | B3 |
| `update` | `check(&dyn Fetch) -> Status`, `Status`, `Manifest`, `Artifact`, `verify(manifest, sig, keys)`, `download`, `apply`, `rollback`, `can_self_update()`, `is_newer`, `trait Fetch`, `HttpFetch`, `PUBLIC_KEYS` | C1 |
| `skills` | `detect() -> Vec<Install>`, `Install { tool, scope, path, version }`, `plan_install`, `apply_install` (through `update::verify` and `ops`) | C2 |
| `activity` | `Tracker`, `TrackerOptions { root, show_text }`, `Snapshot`, `SessionActivity`, `AgentRun`, `BgTask`, `RunStatus`, `hooklog::Verdict`, `state::Ledger`, `seat_of(&AgentRun, &Graph) -> Option<NodeId>` | C3 |
| `usage`, `costs`, `timeline` | as in ccsk (section 9) | C3 |
| `testkit` | `Sandbox`, `fixture(name)`, `golden(name, bytes)`; behind `cfg(any(test, feature = "testkit"))` | S1 |

`Config` (JSON, `config.json`, written with `write_atomic`), complete from S1 so no slice edits it:

```text
language: "system" | "en" | "ja"        theme: "system" | "light" | "dark"
renderer: "default" | "software"        recent_roots: [path]   last_root: path
window: {x, y, w, h, maximized}         last_page: string
open_tabs: [{root: path, page: string}]  active_tab: index
update:  {enabled: bool, skipped: version, remind_after: unix seconds}
skills:  {auto_update: bool}
preview_light, preview_dark: theme id   preview_numbers, preview_wrap: bool   (ADR 0017)
repos:   { <root id>: {path, activity: bool, activity_text: bool, hidden_kinds: [string],
                       folded_kinds: [string], folds_chosen: bool,
                       collapsed_folders, expanded_folders: [string],
                       plan_group, plan_sort: string, plan_open, plan_closed: [string],
                       plan_pane: number,                                      (ADR 0018)
                       arrangement: "organized" | "hierarchical" | "mind-map" | "graph" | "free"} }
```

`PageView`, the contract every page implements in `hv_core::view::<page>`:

```rust
pub trait PageView {
    type State: Default + Send;      // filters, selection, sort; lives on the worker
    type Msg: Send;                  // what the page's callbacks send
    type View: Send;                 // plain data: String, numbers, enums, Vec of rows
    fn update(state: &mut Self::State, msg: Self::Msg, snap: &Snapshot, env: &Env);
    fn build(snap: &Snapshot, state: &Self::State, env: &Env) -> Self::View;
    fn presets() -> &'static [(&'static str, fn() -> Self::View)];
}
```

`Env` carries what is not in the snapshot: `Arc<Config>`, the latest `activity::Snapshot`, the
running operation, the update status, and the viewport of the graph canvas.

## 4. harness-view (the CLI)

`crates/hv-cli/src/main.rs` is today's `main.rs` with `harness_view::` replaced by `hv_core::`.
Commands after F3: `scan`, `watch`, `assess`, `rubric`, `update`, `--version`, `--help`. `serve`
and a bare launch print the one-line removal notice and exit 2 (ADR 0008). `update_cmd.rs` (C1)
is the only new file. `build.rs` keeps the Windows resource.

## 5. harness-view-app

Dependencies: `hv-core`, `hv-ui`, `slint` 1.19, `rfd` (xdg-portal, no GTK), `png`; build:
`winresource`. `hv-ui` holds only the code Slint generates from `crates/hv-app/ui`: its `build.rs`
runs slint_build with style fluent, the translations of `../../i18n` bundled under the app's
package name, and the default translation context None.

```text
crates/hv-app/
  build.rs                     Windows resource
  src/
    main.rs                    args, sandbox and dev variables, renderer choice, run()
                               (`--version` attaches to the parent console on Windows and prints)
    app.rs                     build the window, wire every page, start worker and timers
    worker.rs                  the worker thread, Cmd, Feed (section 7)
    state.rs                   UiState: the VecModels each page keeps, applied generations
    on_screen.rs               shown and not minimized, read once a second on the UI thread
    dev.rs                     HV_DEV_* handling, snapshot to PNG (debug builds only)
    gallery.rs                 the gallery of the shared controls and its layout tests (debug builds only)
    convert.rs                 view-model values to Slint values (colours by kind, icons, StyledText)
    viewport.rs                what the canvas asks the worker for; a new size waits for the answer (ADR 0016)
    code.rs, statusbar.rs      previewed text in the colours of a theme; the status bar (ADR 0017)
    actions.rs                 what each action of `view::actions` does, once (ADR 0014)
    pages/{mod,harness,detail,editors,assess,tools,plan,maps,activity,operations,compare,skills,about}.rs
    pages/settings/{mod,general,updates,activity,skills}.rs
    jobs/{mod,activity,clipboard,compare,ops,skills,tools,update}.rs   background threads that post a Feed
  ui/
    app.slint                  AppWindow: folders, navigation, `if Nav.page == N` per page, dialogs, menus, tips
    dev.slint, gallery.slint   what a debug build compiles instead: the window and the gallery
    tabs.slint                 the strip of open folders, and the bar that replaces it under 640 px
    nav.slint                  every page once, as a pane and as a menu (ADR 0014)
    statusbar.slint            the bar at the lower edge of every page (ADR 0017)
    common/theme.slint         Theme, Motion, InputMode
    common/{icon,button,chip,nav,infobar,toast,combo,table,tablepane,field,form,card,checklist,dialog,tip,
            splitter,scroll,page,picker,menu,provider,toollogo}.slint
    globals.slint              Nav, Repo, Selection, Dialogs, Toasts, UpdateNews
    graph/{canvas,node,heading,legend,key,toolbar}.slint
    parts/{detail,editors,facts,filebody,filetree,markdown,code,plantree,themepicker}.slint
    pages/{harness,assess,tools,tooladd,plan,maps,activity,operations,compare,skills,about,settings}.slint
    settings/{general,updates,activity,skills}.slint
    activity/{timeline,badges}.slint
    dialogs/{repo,confirm,steps,roster,reference,instruction,prompt,update,op-plan,op-run}.slint
    icons/*.svg                Heroicons outline, only the ones used
```

Each `pages/<page>.rs` has exactly two public functions:

```rust
pub fn wire(ui: &AppWindow, ctx: &Ctx);                       // callbacks send view::Msg
pub fn apply(ui: &AppWindow, st: &mut UiState, v: <Page as PageView>::View);  // UI thread
```

`apply` sets scalar properties on the page's global and updates rows in place: same length sets
changed rows with `set_row_data`, a different length pushes or removes at the end. It never builds
a new `VecModel` on a refresh.

## 6. Pages

| Page | Shows | Data source | Parity with 1.x | Slice |
|---|---|---|---|---|
| Harness | the harness graph in five arrangements and four line styles (ADR 0011), its toolbar and its Key (`view::key`), types folded into one card each, legend with type filters, search, trace of the selected node, event and status badges, disabled and drift marks, the live overlay when activity is on | `Snapshot.model`, `layout`, `RepoPrefs`, `activity::Snapshot` | Flow, Graph | A1 |
| Detail pane (in Harness) | the selected node: its facts, whose names are links (`view::facts`, ADR 0018), its file (rendered Markdown with a raw toggle, or text in colour, ADR 0017), links to neighbours, Disable or Enable, Edit steps, Edit roster, Reference | `preview`, `markdown`, `Snapshot` | file preview, toggles | B1 |
| Editors (dialogs) | command steps (reorder inside a group, off and on, retitle, insert with completion), roster (model, effort, tools, description), reference overrides, instruction files; each shows the diff and saves through an operation | `steps`, `agentedit`, `instruction`, `toggle` | step, roster, reference, instruction editing | B2 |
| Assess | score and category bars, which AI tools the harness works with (each opens on the Tools page), "fix these first", findings with severity and a jump to the node, what changed since a saved report, the rubric | `Snapshot.assessment`, `assess::diff`, `rubric` | Assess, rubric | S1 |
| Tools | what the harness has, and per AI tool its state in words, the main reason, its guards and its limits; the open one with every part: files, limits, conditions, what each computer needs, the vendor's page and the day it was read (ADR 0013); a page over it for adding a tool, updating its files and undoing that, with every file before and after (`view::tools::add`, `jobs::tools`) | `Snapshot.tools`, `tools::port` | new | 2.1 (#111) |
| Plan | the tasks of `docs/tasks/master-plan.md` as a tree of phases, tasks and dependencies, a preview with links and a way back (`view::plan`, ADR 0018); the board check; the plan as written | `preview`, `markdown`, graph task nodes | Master plan | B1, 2.2 (#118) |
| Maps | code-graph and docs-graph on the shared canvas, clustered when large, stale notice with the command that rebuilds it | `graphs`, `layout` | replaces `graph-html.py` | A2 |
| Activity | the opt-in screen; then live sessions, agents by name, model and effort, tools, tokens and estimated cost, context fill, gate and hook verdicts, a timeline with lanes | `activity`, `usage`, `costs`, `timeline` | new | C3 |
| Operations | the catalogue grouped by purpose, each with what it writes; the plan before a run; live output, exit code, stop; the recent runs | `ops` | new | B3 |
| Skills | per tool and scope: installed version of each skill against the app's version, install or update of several copies at once, reviewed on its own page: the plan as a table, the writing, what was done and what was not | `skills`, `update` | new | C2 |
| Compare | two folders chosen from the open tabs, the recent ones or a dialog; what differs that matters, every difference by kind and state in the shared table, both sides of the open one with the lines that differ; read-only | `compare`, a scan of each folder on a thread of `jobs/compare.rs` | new | 2.1 (#108) |
| Settings | General (language, theme, renderer, data folder), Updates, Activity (enabled repositories, revoke, text switch), Skills (auto-update) | `Config` | new | S1 + C1, C3, C2 sections |
| About | version, update status and notes, withdrawn notice, rollback, licences and credits (ccsk, Slint, Heroicons) | `update` | version footer | C1 |

Each open folder is a tab (ADR 0012). Dialog `repo` (S1) replaces the path box and the folder browser: recent roots, a native folder
picker, and a clear message for a folder with no `.claude/`.

## 7. The update model

One rule: **the UI thread never does I/O, and nothing but the UI thread touches Slint.** With
several folders open there is a second one: **everything sent to the worker says which tab it is for,
and the sender decides that** (ADR 0012).

```text
UI thread                         worker thread                        scan and job threads
---------                         -------------                        --------------------
callback -> ctx.send(Cmd) ----->  recv Mail { tab, cmd }
                                  update that tab's page State
fs events (notify, debounced) ->  Cmd::FsChanged(paths)
                                  mark the tab; if it is on screen --> service.rebuild(paths)
                                  Cmd::Scanned: keep it in its tab <-  service, snapshot
                                  view = Page::build(&snap, &state, &env)   <- only the current page
invoke_from_event_loop(apply) <-  (tab, generation, view)                      of the active tab
apply: drop if another tab is on                                       tracker / op / update check
screen or generation is old;      recv Cmd::Feed(feed)  <------------  post Feed for its tab
update rows in place              env.<x> = feed; rebuild if active
```

```rust
pub struct Mail { tab: Option<TabId>, cmd: Cmd }   // None: the app itself, or no folder open
pub enum Cmd {
    Restore { open }, Open(PathBuf), Activate(TabId), Close { tab, sure }, Move { tab, to }, Reopen,
    Reload, FsChanged(Vec<PathBuf>), Scanned(..), Look { harness, maps },
    SetPage(PageId), SetOnScreen(bool), SetLanguage(String), Viewport(Rect, f32),
    Page(view::Msg),          // view::Msg { Harness(harness::Msg), Assess(assess::Msg), ... }
    Operation(bool),
    Feed(Feed),               // Feed { Activity(..), Op(ops::Event), Update(update::Status), Skills(..) }
    Shutdown,
}
```

- `worker.rs` is generic over `PageView`; a page slice adds variants to its own `Msg` and never
  edits the worker. S1 writes `view::Msg`, `Feed` and `PageId` with a variant for every page.
- Generations: the worker increments a counter per build; `apply` ignores a view older than the
  one it last applied for that page.
- `SetPage` builds the new page at once from the current snapshot. Hidden pages cost nothing:
  they are not built, and in Slint they sit under `if Nav.page == N`.
- On screen means shown and not minimized (`on_screen.rs`, a wrapped `Timer`, once a second). Off
  screen: file events mark the tab, the activity tracker stops, no update check starts. Back on
  screen: one rebuild if the folder on screen is marked.
- A job thread never calls Slint. It posts a `Feed`; the worker folds it into `Env` and rebuilds.
  Operation output is coalesced to at most ten posts a second.
- Language change: `slint::select_bundled_translation`, `i18n::set_language`, then a rebuild of
  the current page so Rust-built text follows.
- Graph pan and zoom: the canvas sends `Viewport`, throttled to one per frame; the worker answers
  with the visible node set only, no new layout. A new size asks at once and waits up to 50 ms, so the
  first frame has the picture of that size (ADR 0016).

## 8. Cache layer

Two write functions and one rule: `write_atomic` (temp file, fsync, rename) for what cannot be
rebuilt; `write_cache` (temp file, rename, no fsync) for what can. Everything lives under
`paths::data_dir()`: `HV_HOME`, else `harness-view-data/` beside a portable copy (the marker
`harness-view.portable` beside the executables, ADR 0010 point 11), else the per-user application
data folder of the system.

| File | Writer | Holds | Rebuilt from |
|---|---|---|---|
| `config.json` | `write_atomic` | settings, per-repository preferences, opt-ins | not rebuildable |
| `update/state.json` | `write_atomic` | last answered check, ETag and its release, newest verified version, withdrawn versions; merged with the file at every save, under `update/state.lock` | not rebuildable |
| `<install>/.hv-update.lock` | system file lock | held while an update or a rollback runs | - |
| `<install>/.hv-previous/kept.json` | `write_atomic` | the version a rollback puts back and the SHA-256 of its files | not rebuildable |
| `<install>/.hv-swap` | plain, synced | there only while files are being swapped; names the added ones | - |
| `scan-cache/<root id>.json` | `write_cache` | per input file: size, time, parsed facts | the repository |
| `layout/<root id>.json` | `write_cache` | dragged node positions | defaults |
| `activity/<root id>.json` | `write_cache` | cursors and per-session summaries, no text | transcripts and state |
| `costs/<root id>.json` | `write_cache` | per transcript: size, time, cost by hour and model | transcripts |
| `scripts/<version>/` | plain files, hash-checked before each run | bundled skill scripts | the binary |
| `ops-log/<root id>.jsonl` | append | one line per operation run | not rebuildable, not critical |
| `harness-view.log` | append, size-capped | the log | - |

Two folders of the updater live beside the executables instead, so an elevated update never
installs a file a less privileged process could have written (ADR 0004, review note):
`.hv-stage-<random>/` (the download and the unpacked files, removed afterwards) and
`.hv-previous/<version>/` (the rollback copy).

In the repository the app writes only what an operation the user confirmed writes. It does not
write `.claude/state/harness-graph.json` on its own; that stays the job of `scan`, `watch` and the
"write graph file" operation.

In memory: `SnapshotService` keeps the current `Arc<Snapshot>`; a failed rebuild keeps the previous
one and adds a diagnostic. Until A3, `rebuild` calls `scan::scan` and `assess::assess` whole. A3
replaces the inside with per-kind collectors over a file cache keyed by path, size and time, where a
file named by a watcher event is always re-read and Reload ignores the cache. The interface does
not change, and a test proves that an incremental snapshot and a clean scan give the same bytes.

## 9. Files taken from ccsk

Each copied file starts with `// Adapted from ccsk (MIT), <original path>.` The MIT notice goes in
`THIRD-PARTY.md` and the README credits ccsk. ccsk is not rustfmt-formatted; format the copies
with this workspace's settings in the copying commit and change nothing else in that commit.

| ccsk file | Goes to | Changes | Slice |
|---|---|---|---|
| `i18n/extract.py` | `i18n/extract.py` | `LANGS = ["ja"]`; catalogue name; scan `crates/hv-app/ui/**/*.slint` and `crates/*/src/**/*.rs`; accept `{0}` placeholders; write no date headers; keep entries sorted by msgid | S1 |
| `i18n/check.py` | `scripts/check_i18n.py` | stdlib only; add stale-template, fuzzy, obsolete, placeholder-multiset and date-header checks; `--allow-untranslated`; `self_test()` | S1 |
| `src/i18n.rs` | `crates/hv-core/src/i18n.rs` | `LANGUAGES` and `CATALOGS` to English and Japanese; numbered placeholders in `trf`; `ui_font` keeps only the Japanese branch; drop `name_font` | S1 |
| `src/store.rs` (`write_atomic`, `write_cache`, `replace` only) | `store.rs` | nothing else from the file | S1 |
| `src/paths.rs` (`data_dir`, `claude_dir`, `claude_projects_dir`, `claude_sessions_dir`, `encode_project_dir`) | `paths.rs` | `CCSK_HOME` to `HV_HOME`; folder name; a portable copy keeps its data beside it (ADR 0010 point 11; first dropped, then required again); drop the AppImage data rule | S1 |
| `src/logging.rs` (`log`, `warn`, `error`, `one_line`, `read_tail`) | `log.rs` | file name; drop the panic hook listener | S1 |
| `ui/app.slint`: `Theme`, `Motion`, `InputMode`, `Icon`, `TipHost`, `TipTrigger`, `Btn`, `ActBtn`, `PaneSplitter`, `NavItem`, `FilterChip`, `InfoBar`, `Toast`, `FitComboBox`, `Tables`, `ColumnHeader`, `HeaderText`, `CellText`, `StatusPill`, `Field`, `SettingsCard`, `PageHeader`, `MetaDialog`, `LangPicker`, `UpdateNotesView`, `AboutCard`, `StatusItem`, `StatusBar` | `crates/hv-app/ui/common/*.slint`, one family per file | split; add `Theme.kind-*` colours for node kinds (light and dark) from the 1.x legend; remove ccsk-specific properties; keep roles, focus rings and the 640 and 1008 breakpoints | S1 |
| `ui/icons/*.svg` (Heroicons) | `crates/hv-app/ui/icons/` | only the icons used | S1 |
| `src/update.rs` | `crates/hv-core/src/update/{mod,release,download,apply}.rs` | repository constant; keep `is_newer`, `is_skipped`, notes handling, streamed download to a `.part` file with a size cap, the rename-aside swap, `apply_appimage`, `remove_old_copies`, `CheckProblem`; **remove** digest-from-GitHub, `.sha256` files, the release-notes withdrawn marker, the Inno Setup path and `installs`; **add** `manifest.rs`, `verify.rs`, the host allow-list, `Fetch`, the staged version check, rollback | C1 |
| `src/activity.rs` | `crates/hv-core/src/activity/{model,cursor,transcript,store,tracker}.rs` | split by concern; keep `AgentRun`, `BgTask`, `ContextState`, `Counts`, `SessionActivity`, `Cursor`, `poll_file`, `process_lines`, `ActivityStore`, `Tracker`; **remove** artifacts, inter-session messages and peers; **add** the repository filter by recorded `cwd`, effort, `seat_of`, the per-root cache path, the opt-in check in `Tracker::start`, text reads gated by `show_text` | C3 |
| `src/agent_tools.rs` (`count_call`, `ids_of_call`, `summary`, `label`) | `activity/tools.rs` | drop badges and CLI detection | C3 |
| `src/scan.rs` (`SessionFile`, `read_session_files_in`) | `activity/registry.rs` | drop the process scanner and `sysinfo` | C3 |
| `src/prompts.rs` (`read_lines`, `bytes_before`, `mtime_of`) | `activity/lines.rs` | nothing else from the file | C3 |
| `src/usage.rs` | `usage.rs` | the price table is read from the repository's pricing data file (H9) with `include_str!`, not typed; unknown model gives `None` | C3 |
| `src/costs.rs` | `costs.rs` | index per root id; drop budgets and notifications | C3 |
| `src/timeline.rs` | `timeline.rs` | drop message marks; add a lane kind for gate and hook verdicts | C3 |
| `ui/activity_parts.slint` (`ActLook`, `ActStatusBadge`, `ActToolBadge`, `ActTip`) and the timeline components of `ui/app.slint` | `crates/hv-app/ui/activity/*.slint` | split; drop session-graph parts | C3 |

Read for the pattern, not copied: `src/bin/ccsk-app.rs` (worker, `invoke_from_event_loop`,
`on_screen`, dev snapshot), `src/bin/ccsk-app/*.rs` (`wire` and `render` per page), `src/graph.rs`
(rectangles and SVG path strings out of a pure layout), `installer/` (bundle and AppImage layout),
`docs/adr/0007, 0014, 0052-0062, 0079, 0084, 0087`, `docs/reviews/2026-12-21-performance-review.md`.

## 10. Slices and file ownership

S0 and S1 are serial and done by one implementer. After S1, lanes A, B and C run in parallel, one
implementer each; inside a lane the slices are serial. F slices close the release.

| Slice | Plan item | Owns (creates or edits) | Depends on |
|---|---|---|---|
| **S0** Golden net and workspace split | H20 | `tests/golden/**`, the move into `crates/`, root `Cargo.toml`, `Cargo.lock`, `crates/*/Cargo.toml`, `crates/hv-cli/**`; repository: `scripts/validate_release.py`, the paths in `.github/workflows/*.yml`, `scripts/check_js.py` and `scripts/capture/` | v1.25.0 |
| **S1** Core foundations, app skeleton, Assess | H20, H21 pipeline | `crates/hv-core/src/{lib,paths,store,log,config,i18n,model,snapshot,watch,testkit}.rs`, `view/{mod,assess}.rs` and a stub for every other module in 3.2; all of `crates/hv-app/` as stubs plus `main, app, worker, state, on_screen, dev, convert`, `pages/{mod,assess}.rs`, `pages/settings/{mod,general}.rs`, `ui/app.slint`, `ui/globals.slint`, `ui/common/**`, `ui/pages/{assess,settings}.slint`, `ui/settings/general.slint`, `ui/dialogs/{repo,confirm}.slint`, `ui/icons/**`; `i18n/**`; `scripts/check_i18n.py`; `THIRD-PARTY.md`; the app jobs in `eval.yml` | S0 |
| **A1** Harness graph | H20 | `hv-core/src/layout/**`, `view/harness.rs`; `hv-app/src/pages/harness.rs`, `ui/pages/harness.slint`, `ui/graph/**` | S1 |
| **A2** Maps | H20 | `hv-core/src/graphs.rs`, `view/maps.rs`; `pages/maps.rs`, `ui/pages/maps.slint` | A1 |
| **A3** Cached, event-driven scan | H26b | `hv-core/src/snapshot.rs` (internals), `hv-core/src/scan/**` (split of `scan.rs`), `hv-core/tests/perf.rs`, `hv-core/tests/incremental.rs` | A2 |
| **B1** Detail pane, preview, Plan | H20 | `hv-core/src/{markdown,preview}.rs`, `view/{detail,plan}.rs`; `pages/{detail,plan}.rs`, `ui/parts/**`, `ui/pages/plan.slint` | S1 |
| **B2** Editors and toggles | H20 | `hv-core/src/steps.rs`, `hv-core/tests/steps.rs`, `view/editors.rs`; `pages/editors.rs`, `ui/dialogs/{steps,roster,reference,instruction}.slint` | B1 |
| **B3** Operations | H25 | `hv-core/src/ops/**`, `view/operations.rs`; `pages/operations.rs`, `jobs/ops.rs`, `ui/pages/operations.slint`, `ui/dialogs/{op-plan,op-run}.slint`; repository: `harness-bootstrap/assets/operations.json`, `assets/manifest.json`, the regenerated `plugins/` tree | B2 |
| **C1** Verified update | H22 | `hv-core/src/update/**`, `view/about.rs`; `pages/about.rs`, `pages/settings/updates.rs`, `jobs/update.rs`, `ui/pages/about.slint`, `ui/settings/updates.slint`, `ui/dialogs/update.slint`; `crates/hv-cli/src/update_cmd.rs`; `crates/hv-release/**`; `WITHDRAWN`; the sign and manifest steps of `release.yml`; `docs/RELEASING*.md` | S1 |
| **C2** Skills | H23 | `hv-core/src/skills.rs`, `view/skills.rs`; `pages/skills.rs`, `pages/settings/skills.rs`, `ui/pages/skills.slint`, `ui/settings/skills.slint` | C1 |
| **C3** Activity | H24 | `hv-core/src/activity/**`, `usage.rs`, `costs.rs`, `timeline.rs`, `view/activity.rs`; `pages/activity.rs`, `pages/settings/activity.rs`, `jobs/activity.rs`, `ui/pages/activity.slint`, `ui/settings/activity.slint`, `ui/activity/**`; repository: the hook prelude and `hooks/README.md` for `hook-log.jsonl` | C2 |
| **F1** Packaging | H27b | `packaging/**`, the package steps of `release.yml`, README "Install" | A3, B3, C3 |
| **F2** Japanese catalogue | H21 | `i18n/**` only; runs after every merged slice and once more before the tag | continuous |
| **F3** Remove `serve`, migrate docs | H20, H33c | deletes listed in ADR 0008; `crates/hv-cli/src/main.rs`; README, SCHEMA, CHANGELOG migration section; `.claude/rules/repo-invariants.md` (invariant 1 wording) | all |

Two cross-lane contacts, both through `hv-core` types that S1 declares:

- The Harness page (A1) hosts the detail pane (B1) as the component `DetailPane` from
  `ui/parts/detail.slint`; they share only the `Selection` global from `ui/globals.slint`.
- The live overlay on the Harness page (A1) reads `Env.activity` (C3). A1 builds it against the
  type and a preset; it lights up when C3 lands.

A3 is last in lane A on purpose: it rewrites `scan.rs`, which every other slice reads but none
edits, and it is protected by the golden files.

### Acceptance tests per slice

| Slice | Done when |
|---|---|
| S0 | golden files for every fixture (graph, `assess --json`, `assess` text in both languages, `rubric` in both languages) are committed from the unsplit crate and pass unchanged after the move and after the edition change; `cargo test --workspace --locked` is green on three systems; `serve` still works from the CLI crate; `validate_release.py` is green and goes red when one crate's version is edited |
| S1 | the app opens a fixture, shows Assess with the same score and findings as `assess --json`, follows a file change within a second, switches language live, and stops rebuilding while minimized (a counter in a test build proves it); `Sandbox` panics without its variables; the smoke test passes on three systems; `check_i18n.py --self-test` fails on an injected untranslated id, a placeholder mismatch and a date header; presets exist for the four Assess states |
| A1 | golden coordinates for both arrangements on both fixtures; the same input gives the same layout twice; every 1.x legend type, badge and disabled mark has a preset; trace of a fixture node equals the neighbour set computed from the graph; the visible set for a viewport is tested; screenshots at 1440, 1024 and 375 show no clipped or wrapped token |
| A2 | both graph files of a fixture render; a missing or stale file gives the notice, not an empty canvas; a generated large graph opens clustered and expands |
| A3 | an incremental snapshot equals a clean scan byte for byte across a scripted sequence of edits, renames and deletes; a watcher error triggers a full rescan; the performance budget test passes and fails when the cache is bypassed |
| B1 | Markdown fixtures (headings, nested lists, tables, code, task items, a link to `javascript:`, raw HTML) render as text with only `https?://` and in-root links active; a path outside the root, a symlink out and an oversized file are refused; JSON and YAML render; the Plan page shows the fixture plan |
| B2 | every case of the old `steps_test.rs` passes against `hv_core::steps` with the expected values taken from that file; a round trip of each fixture command is byte-identical; a roster edit changes only the edited keys and keeps CRLF; a hard toggle needs the typed phrase; an interrupted write is recovered by the journal |
| B3 | the allow-list self-test refuses an unknown id, a root escape, a leading `-` in a typed slot and a tampered bundled script; a script operation runs against a sandbox repository with a rebuilt environment (a test script prints its environment); cancel ends a child that spawned a child; `build_plugins.py --check` is green with `operations.json` in the tree |
| C1 | against a folder `Fetch`: a good release installs and rolls back; a flipped manifest byte, a signature by another key, a version that differs from the tag, a downgrade, a withdrawn version, a wrong size, a wrong digest, an archive with an extra or a path-carrying entry, and a failed swap each leave the installed copy untouched and working; disabling the signature check makes the suite fail; `hv-release verify` accepts what `hv-release manifest` and `sign` wrote |
| C2 | detection against sandbox layouts of each tool and scope; an install writes only the listed files and shows them first; a locally modified skill file is not overwritten without the plan saying so |
| C3 | with activity off, a test proves no file under `CLAUDE_CONFIG_DIR` is opened; fixture transcripts (append, truncate, replace, partial last line, unknown record types, a transcript whose `cwd` is another repository) give the expected sessions; the cache file contains no prompt text (a grep test over a fixture with a marker string); disabling deletes the cache; cost for an unknown model is unknown, not zero |
| F1 | every archive holds exactly the listed files; both executables print the expected version on every target that runs on its runner; the window opens from the archive, which keeps its data beside it until the marker is deleted; the installer installs, upgrades and uninstalls on the Windows runner |
| F2 | `check_i18n.py` strict is green; every preset is captured in Japanese at the three widths and reviewed for clipping |
| F3 | no `.js`, no `tiny_http`, no `vendor/` under `tools/harness-view`; `harness-view serve` exits 2 with the notice; golden files unchanged; `check_numbers.py`, `validate_release.py` and `build_plugins.py --check` green |

## 11. CI and release

`eval.yml` (pull requests and `main`, path filter `tools/harness-view/**` plus the scripts it uses):

1. `hv-core` job on `ubuntu-latest`, `macos-latest`, `windows-latest`:
   `cargo test -p hv-core -p harness-view --locked`. No system packages. This is the fast answer.
2. `hv-app` job on the same three: on Linux first `sudo apt-get install` the packages of ADR 0010;
   then `cargo build -p harness-view-app --locked` (debug) and the smoke test (`xvfb-run` on
   Linux). Cargo's registry and `target/` are cached by lock-file hash.
3. `python scripts/check_i18n.py --allow-untranslated` and `--self-test`.
4. H19b removed the Python scanner and the parity job; the golden files hold the expected graph.

`release.yml` (on the tag):

1. `validate_release.py <version>` (one workspace version, every workspace package in
   `Cargo.lock`, the changelog entry) and `check_i18n.py` strict, before any build.
2. Build matrix, the four targets of ADR 0010: `cargo build --release --locked --target <t>
   -p harness-view -p harness-view-app`, with `HARNESS_VIEW_REQUIRE_RESOURCE` set on Windows.
3. Native smoke on every target the runner can execute: `harness-view --version` and
   `harness-view-app --version` print the tag's version; the app's snapshot smoke test.
4. `scripts/package_app.py` packs the archive and starts both programs from the
   unpacked copy; on Windows `scripts/check_installer.py` compiles the installer and runs it from
   install to uninstall. The macOS bundle and the AppImage are not built (ADR 0010, note).
5. A final job downloads every archive, runs `hv-release manifest` (fails if a download is missing),
   `hv-release sign` with `MINISIGN_SECRET_KEY` and `MINISIGN_PASSWORD`, then `hv-release verify`
   with the public key compiled into `hv-core`, and uploads `manifest.json` and its signature.
6. Withdrawing a release: mark it pre-release, add its version to `WITHDRAWN`, publish the fix.

Local builds: Windows and macOS need only the Rust toolchain. Linux needs the apt packages above.
Under WSL the Slint compile needs about 10 GB of RAM: raise the WSL memory limit and lower
`CARGO_BUILD_JOBS` before the first build, or the linker is killed without a useful message.

Other repository files that change with 2.0 and their slice: `scripts/validate_release.py` (S0),
`scripts/check_js.py` and `codeql.yml` (S0 paths, F3 removal), `scripts/capture/` (F3: replaced by
preset snapshots), `docs/assets/CAPTURED.json` (F3), `.claude/rules/repo-invariants.md` (F3),
`docs/RELEASING*.md` (C1), `harness-bootstrap/assets/manifest.json` and `plugins/` (B3).
