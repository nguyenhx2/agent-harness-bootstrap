# ADR 0019: The step editor is a list editor

- Status: accepted, after a review by a second model
- Date: 2026-12-23
- Issue: #120
- Amends: IMPLEMENTATION.md, the Editors row; ADR 0014 points 4, 6 and 7 (a menu and shortcuts over a dialog)

## Context

A command's steps are edited one box at a time: a pencil opens a field with Apply and Cancel, two
buttons move a step by one place, and a new step is typed in a field at the bottom. A step is shown
as one run of plain text. Writing five steps takes some twenty clicks, and nothing can be undone.

## Decision

1. **A dialog of the full height, not a page.** The editor holds a draft of one file. The dialog
   already keeps the folder, the page and the shortcuts of the app still while a draft is open, asks
   "Discard changes?", and covers the whole window below 640 px. A page would need all of that again,
   and a rule for what the other pages show meanwhile. From 1008 px the card has two columns: the
   steps, and what the save changes in the file, each scrolling by itself. Below that the change is
   one line above the buttons ("+3 -1") that opens the diff.
2. **One place decides.** `hv_core::stepedit::Editor` holds the parsed file, the step being typed,
   the chosen step and the history. It is plain data without a window or a disk. The window sends
   what was done (`Enter at 14`, `drop 5 before 2`) and draws the answer. Steps are named by an id
   given when the file is read, never by their place, so a late message cannot hit another step.
3. **The step being typed is not in the list yet.** It is laid over it for the numbers, the diff and
   the save. A step without text is therefore never written: Enter at the end changes nothing in the
   file until a letter is typed.
4. **What is typed after Enter is not lost.** The worker answers a moment later. The window splits
   the text at once, counts what it sends, and takes the worker's text only when the answer is for
   the last thing sent. The field's text is one property of the window, not of a row: a row is a
   place in the list and not a step. Slint counts carets in bytes and hv-core in characters; they
   meet in one pair of functions in `pages/editors.rs`.
5. **Keys.** While editing: Enter splits at the caret, or on an empty new step leaves the field;
   Shift+Enter is a new line; Backspace in an empty step removes it and goes to the end of the one
   above; Esc leaves and keeps the text. **Enter is a line break inside a table, a fence or a nested
   list**, and where the second half would start with one: cut in two, neither half would read as it
   did. The first half loses the spaces and line breaks at its end, the second those at its start.
   While characters are being composed (Japanese), the keys belong to the input method. In the list:
   arrows, Home and End choose, Enter or F2 edits, Delete deletes, the Menu key opens the menu.
   Alt+Up, Alt+Down, Undo, Redo and Delete are actions of the registry, which writes them as macOS
   does; they are looked up only while the editor is open.
   Esc does the first of these that applies: end a drag, close the suggestions, leave the field,
   close the dialog.
6. **Undo covers everything**, typing included. A run of typing in one step is one entry, until a
   second without a letter, a caret somewhere else, or another action. The history is the editor's
   own and replaces the field's (a bare `TextInput`, without the menu of the standard one), so there
   is one order. An entry has the lists, the step in the field and its caret. It holds 64 MB of the
   file it is about and never fewer than 200 changes; when it is full, runs of typing go first, so a
   deleted step is never typed out of reach. Whether Save is on comes from comparing the text with
   the file, not from the place in the history.
7. **A step may go to another list of the file**, by a drag or by a menu entry that names the list.
   Alt+Up and Alt+Down stop at the end of a list and say so: held down, they would walk a
   precondition into the procedure, which is why the old editor refused it at all. For it, a list
   keeps the span of lines it was read from and its closing prose; before, both were worked out from
   the steps that were left. This also makes deleting the last step, or all of them, safe. Of the two
   separators around a step that goes, one goes with it. One with prose in it (what follows a step
   that is off) is never dropped; two are joined.
8. **Only the lines that were changed are written.** An edited step was rendered again as a whole.
   Now each line of it that still reads as before is written with its own bytes, its indent
   included; only new lines get the list's indent.
9. **Suggestions stand at the caret**, drawn by the dialog over the list. A popup would take the keys
   from the field, and in the row they would be clipped. After `@` or in backticks the first one is
   taken with Enter or Tab. For a path or a `/command`, Enter is a new step unless an arrow chose one.
10. **Dragging** is by the handle, which keeps the pointer. It reports the pointer's height; each row
    compares that with its own place, so rows of any height work and a scroll under a resting
    pointer counts. The list draws the line and scrolls within 48 px of an edge.
11. **A file that changes on disk under a draft** is said when it happens, not at the save. The diff
    is against the new file from then on. Either the steps are kept, with their history, and a save
    writes what the diff shows; or the new file is loaded. Until one is chosen nothing can be saved.

## What cannot be done says why

The first step of a list cannot go up. A step whose text has `-->` cannot be switched off, because it
would end the comment that hides it. `-->` typed into a step that is off stops the save, with that reason. A
file without a numbered list cannot get its first step here, because there is no place for it; a
list whose steps were all deleted stays in the dialog and can.

## Consequences

- `Dialogs.open` stays "steps". A dialog can keep Esc for itself, and a menu may open over the steps
  dialog for a step only.
- The Markdown of a step is drawn by the shared `MarkdownBlocks`, and the change by the
  shared `CodeView`, so both follow the preview theme. In a step they are `still`: every line wraps,
  no text can be selected and Tab passes them by, because a click edits. For the same reason a link
  in a step is not followed.
- The rows are not virtual. The longest shipped command has well under a hundred steps.
- Typing with a Japanese input method was not tried: the headless tests have none. By the sources of
  winit 0.30.13 and Slint 1.19.1 the Enter that ends a composition arrives as a commit and not as a
  key: Windows sends the key as "Process", which has no text and is dropped; macOS and X11 hold it
  back while they compose. Somebody has to try it once on each.
- A click puts the caret at the end of the step, not under the pointer: the formatted text and its
  source differ.
- The screen reader hears the list as one control that names the chosen step, as in the file list.
