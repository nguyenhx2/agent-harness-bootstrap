# ADR 0012: Several folders in one window, one workspace each

- Status: accepted
- Date: 2026-12-23
- Amends: ADR 0002, points 3 and 4

## Context

The window showed one repository. Opening another replaced it: its scan, its selected node and its
page were gone, and an operation still running then reported into the new one. People work with
several folders at once (issue #108). The danger is not in showing two folders, it is in mixing
them up: text confirmed for one must never be written into another.

## Decision

1. **A tab is a workspace.** Each open folder has its own snapshot service, watcher, page states,
   current page, change mark and time of last use (`hv-app/src/workspace.rs`). The state of the
   Skills, Settings and About pages belongs to the app (`AppStates`). There is still one worker
   thread, one window and one set of page components.
2. **Everything sent to the worker says which tab it is for** (`Mail`). The sender decides that when
   it sends: the tab whose views the window shows, or the tab a job was started for. The worker
   never guesses it from what is active on arrival. A `TabId` is never used twice, so what is late
   for a closed tab finds nobody, also when its folder is open again. What is late for a tab in the
   background is kept there and not drawn.
3. **The window changes folder in one step.** `Activated` carries the views of the new tab's page
   and blank ones for its other pages; from then on callbacks speak for the new tab. Views built
   for a tab that is not on screen are dropped.
4. **A write keeps what was confirmed.** Editors and toggles hold their file, its fingerprint and
   the text in their own workspace. An operation runs the `Plan` it was confirmed with, which holds
   the root. A skill install names the skill's folder, not a row number, and is refused when it is
   not the plan on screen.
5. **When a tab may not change.** Switching is refused while an editor, a toggle or another dialog
   that belongs to a folder is open. An operation keeps running in the background, one at a time in
   a tab. Closing a tab with a running operation or an unsaved edit asks first. A skill is not
   replaced, and the app is not, while an operation runs in any folder, also in one just closed.
   The window does not close over an unsaved edit in any folder: the folder that has one comes on
   screen and its editor asks. An edit in a seat behind the editor in front counts as well.
6. **Only the folder on screen is scanned.** A change in another marks its tab. Showing it draws the
   old data at once and scans after. Scans run on threads of their own, at most two at a time and one
   per folder, so a slow folder does not hold up the worker.
7. **Memory.** The folder on screen and the two used last stay whole. Any other keeps its light state
   (page, selection, filters, view) and gives up its snapshot, caches and watcher; it is read again
   when shown. A folder with an unsaved edit, a running operation or a scan under way stays whole.
8. **How a graph looks is page state.** Zoom, pan, pane width and the open Key go to the worker when
   a folder leaves the screen and come back with it. A view the user moved is kept as long as the
   picture is the same; a changed picture is fitted.
9. **The session.** `config.json` gets `open_tabs` (root and page, in order) and `active_tab`. With no
   `open_tabs`, `last_root` and `last_page` are the one tab. They keep following the active tab, so
   an older version opens the same folder; it drops the list when it saves. A folder that is gone
   comes back as a tab that says why, with a way to try again and to close it.

10. **A comparison belongs to the app.** The Compare page reads both of its folders itself, on
    threads of their own (`jobs/compare.rs`), whether they have a tab or not: a tab in the background
    may be old, and it may be let go while the page is open. It keeps what it needs of them (a
    `HarnessDigest`), not their snapshots, and says when a folder changed or went away.

## Consequences

- A page's code does not know about tabs: `ctx.send` stamps the tab, and `build` gets its own
  workspace's state. A job thread takes `ctx.here()`, or `ctx.app()` when it belongs to no folder.
  A callback that opens a blocking dialog takes `ctx.here()` before it does.
- `worker_tabs_tests.rs` drives the worker with several folders and checks every view the window
  would take for text of another folder.
- A folder that was let go has no watcher, so its tab shows no change mark until it is read again.
- The strip in `ui/tabs.slint` and its menus are those of ADR 0014. It shows `TabsState` and decides
  nothing.
