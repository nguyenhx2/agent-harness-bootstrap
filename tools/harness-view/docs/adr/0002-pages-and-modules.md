# ADR 0002: One page, one `.slint` file, one global, one Rust module

- Status: accepted; the navigation and the title row are now those of ADR 0013
- Date: 2026-12-22

## Context

ccsk grew into a single `ui/app.slint` and a single app source file. Both are now its largest debt.
harness-view 2 is built by up to three implementers at once, so two people must never need the same
file.

## Decision

1. **Navigation.** A left pane, as in ccsk (full at 1008 px and wider, icons only from 640 px, a
   single column below). Pages, top to bottom: Harness, Assess, Plan, Maps, Activity, Operations,
   Skills; at the bottom Settings and About. Plan is listed only when the repository has
   `docs/tasks/master-plan.md`. The repository picker sits in the title row of every page.
2. **Per page, exactly these files**, all created as stubs by the skeleton slice:

   | File | Content |
   |---|---|
   | `crates/hv-app/ui/pages/<page>.slint` | the page component and `export global <Page>State` |
   | `crates/hv-app/src/pages/<page>.rs` | `wire(ui, ctx)` and `apply(ui, state, view)` |
   | `crates/hv-core/src/view/<page>.rs` | `build(snapshot, view_state) -> <Page>View`, pure |

   A page reads and writes only its own global. Shared controls live in `ui/common/`, one component
   family per file. `ui/app.slint` only imports pages and places them under `if Nav.page == N`.
3. **Threads.** The UI thread never reads a file. One worker thread owns the repository snapshot
   and builds view models; it hands each one to the UI with `slint::invoke_from_event_loop`. Long
   jobs (the activity tracker, a running operation, an update download) get their own thread and
   report the same way. `apply` updates the rows of a `VecModel` in place and never replaces a
   model per tick.
4. **Only the page on screen is built.** The worker knows the current page and whether the window
   is on screen (shown and not minimized). Off screen, file events only set a dirty flag.
5. **Lists** that can grow use `ListView`. Text that may be cut carries the full value in the
   window-drawn tooltip (`TipHost`), because Slint's own tooltip is not kept inside the window.
6. **Dialogs** are components in `ui/dialogs/`, one file each, opened through a `Dialogs` global.
7. Layout is checked at 1440, 1024 and 375 px in English and Japanese: no fixed label widths, no
   `ch` caps, a token never breaks, a line never wraps beside free space.

## Consequences

- A page slice touches three files plus its dialogs and nothing else; merges do not collide.
- A new page costs three stub files and one line each in `app.slint`, `pages/mod.rs` and
  `view/mod.rs`. The skeleton slice writes those lines for every planned page.
- View models are plain data and are unit-tested in `hv-core` without compiling Slint.
- Cross-page features (the live overlay on the Harness graph) go through `hv-core` data, never
  through one page reading another page's global.

## Note (slice S1, 2026-12-22): two additions to the `PageView` contract

The skeleton found two states the trait in IMPLEMENTATION.md section 3.2 cannot express, and
added the smallest thing for each:

- `fn placeholder(Placeholder) -> View`, for a page with no snapshot to build from (a repository
  is opening, none is open, or opening it failed). The worker calls it; the page decides what its
  loading, empty and error states say. The presets of those states use it too.
- `const NEEDS_REPOSITORY: bool = true`, false for a page that works with no repository open
  (Settings; About when C1 fills it). Such a page is built from `Snapshot::empty()`.
- `const STUB: bool = false`, true in every stub of the skeleton, so the preset test (ADR 0009)
  skips a page until its slice fills it and sets it to false.

A slice sets these in its own `view/<page>.rs`; none of them touches a shared file.

## Note (slice A3, 2026-12-22): the scan cache lives in memory only

IMPLEMENTATION.md section 8 lists `scan-cache/<root id>.json` for the scan. Slice A3 keeps the
cache in the `SnapshotService` instead (`scan::Files`: texts with their size and time, directory
listings, the instruction file list, the references per file) and writes nothing to disk. A cold
scan of a 2,000-node harness already reads in parallel within its 500 ms budget, so a file on
disk would save little at start-up, and it would be a copy of the repository's text, or a second
serialised form of every collector's facts to keep in step, in the data folder. If start-up on a
much larger repository needs it, the in-memory cache is the shape to persist.

`rebuild(&[])` serves a watcher error, a Reload and a rebuild after the page was off screen:
all three start from nothing. A path the watcher names is always read again; below a named
folder, size and time decide; a path that cannot be placed under the root empties the cache.

## Note (lane C, 2026-12-22): the Settings page builds lane C's views too

The Updates, Activity and Skills sections of Settings show data from `view::about`,
`view::activity` and `view::skills`, applied by those pages' `apply`. The worker builds only the
page on screen, so `States::build(PageId::Settings)` also returns `Built::About`,
`Built::Skills` and `Built::Activity`. All three are pure mappings of `Env` and the config, so the
cost is small. The mark of a newer version in the navigation is set by the About page's `apply` and, between
builds, by the update job through a closure that `pages::about::wire` hands it (it schedules the
change on the UI thread with `invoke_from_event_loop`; the job itself never touches Slint).
