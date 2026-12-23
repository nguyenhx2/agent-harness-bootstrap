# ADR 0014: The shell, and one registry of actions

- Status: accepted
- Date: 2026-12-23
- Amends: ADR 0002, point 1 (navigation, title row)
- Amended by: ADR 0017 (a status bar is back, for the state of the folder and the preview theme)

## Context

With folder tabs (ADR 0012) the window said some things twice and left others out. The title row
named the folder that its tab already named. A status bar repeated the version of the About page.
In a window under 640 px the About page was reachable only through that status bar. What can be done
to a node, a file or a folder was spread over buttons with their own words, there were no menus, and
the only keyboard shortcuts were those of the graph.

## Decision

1. **Folders above, pages beside.** The strip of open folders is the first row over the whole width.
   The navigation has two groups, "This folder" and "App", from one list (`ui/nav.slint`). It is a
   pane with names from 1008 px, icons from 640 px, and below that a menu that opens from the bar at
   the top. Every page is in that list, so none can be missing at some width.
2. **Nothing is said twice.** The title row and the status bar are gone (ADR 0017 brings a
   bar back that says what no page header says). Reload is in the page
   header, where the facts it renews stand. A newer version is a mark on About, and on the menu
   button of a narrow window.
3. **One header for every page** (`ui/common/page.slint`): the title at 20 px, one line of facts, the
   page's buttons on the right. Room around a page and the two-column width come from `WindowSize`.
4. **One registry of actions** (`hv_core::view::actions`). An `Act` has one name, icon and shortcut.
   `menu(target, facts)` lists what a thing offers. An action that is not possible stays in the list
   and says why. Menus, `ActionBtn` and the shortcuts all go through it, and `hv-app/src/actions.rs`
   has the one arm that does it. A missing arm does not compile.
5. **A menu is asked for by what the thing is called.** The window sends a kind and a key (`node`,
   `agent:reviewer`), the worker answers from the folder as it is at that moment, and an answer for a
   folder that left the screen is dropped. So a menu cannot act on another row or another folder than
   the one it was opened on.
6. **The menu is drawn by the window**, not by the system. Slint's `ContextMenuArea` opens a native
   menu on Windows and macOS. That menu cannot show why an entry is not possible, does not follow the
   app's theme, takes no shortcuts outside a menu bar and cannot be seen by the headless tests.
   `MenuLayer` is a `PopupWindow`: right click, the Menu key and Shift+F10 open it, arrows, Home,
   End, Enter and Esc work, and it stays inside the window and scrolls.
7. **Shortcuts are the shell's.** One `FocusScope` around everything but the dialogs takes the keys
   nothing else took. Under a dialog it gets none, which is the rule of ADR 0012 point 5.
8. **What leaves the app stays harmless.** "Show in the file manager" names a path that was checked to
   be inside the folder and never opens the file itself. Copying gives plain text to the system's
   clipboard tool. Neither goes through a shell.
9. **A skill install or update is reviewed on its own page**, not in a dialog. A plan is some hundred
   files over several copies, which a dialog can only scroll. The page has the copies, the plan as the
   shared table (added, changed, kept), one action that says how many files it writes, and the way
   back, which keeps what was ticked. The same page shows the writing, and what was done and what was
   not, copy by copy, with a second try for those that failed.
10. **Models and tools stay a dialog**, because the seat editor opens it over itself and gets its
    unsaved seat back. It has the list on the left and the form on the right, and it stays open after a
    save. Another entry, kind or vendor asks before it takes the place of an unsaved one, by the same
    question as closing.
11. **The shared controls have a gallery** (`ui/gallery.slint`, `HV_DEV_PRESET=gallery`), in debug
    builds only: `ui/dev.slint` is compiled there in place of `ui/app.slint`. Layout tests run over it,
    so a control that gets another height, or is squeezed in a narrow window, fails before a page
    shows it.

## Consequences

- A page adds a menu to its rows with one line for the pointer and one for the keys (the comment at
  the top of `ui/common/menu.slint`), and a new action with a line in `spec`, one in `menu` and one
  arm in `run`.
- A menu takes one trip to the worker. The worker never does long work (ADR 0012 point 6), so that
  is not seen.
- A later page about the tools a folder is set up for is one more line in `folder-pages`
  (`ui/nav.slint`).
- Dragging tabs, several windows and a command palette are not part of this. The registry is what a
  palette would list.
