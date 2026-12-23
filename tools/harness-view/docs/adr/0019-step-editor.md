# ADR 0019: The step editor is a list editor

- Status: proposed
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
4. **A keystroke is never lost.** The worker answers a moment later. The window splits the text at
   once, counts what it sends, and takes the worker's text only when the answer is for the last
   thing sent.
5. **Keys.** While editing: Enter splits at the caret, or on an empty new step leaves the field;
   Shift+Enter is a new line; Backspace in an empty step removes it and goes to the end of the one
   above; Esc leaves and keeps the text. In the list: arrows, Home and End choose, Enter or F2 edits,
   Delete deletes, the Menu key opens the menu, Esc closes the dialog. Alt+Up and Alt+Down move, Undo
   and Redo work in both. These four are actions of the registry, which writes them as macOS does;
   they are looked up only while the editor is open.
6. **Undo covers everything**, typing included, a word at a time. The history is the editor's own and
   replaces the field's, so there is one order. It holds the lists, not the file, 200 changes deep.
   At its start the draft is the file, byte for byte, and Save is off.
7. **A step may go to another list of the file.** Until now it could not, so that a precondition
   never became an action by a slip. The format allows it, the line shows where it lands, the target
   list renumbers in sight and undo takes it back. For it, a list keeps the span of lines it was read
   from and its closing prose; before, both were worked out from the steps that were left. This also
   makes deleting the last step, or all of them, safe.
8. **Only the lines that were changed are written.** An edited step was rendered again as a whole.
   Now each line of it that still reads as before is written with its own bytes, its indent
   included; only new lines get the list's indent.
9. **Suggestions stand at the caret.** After `@` or in backticks the first one is taken with Enter or
   Tab. For a path or a `/command`, Enter is a new step unless an arrow chose one.
10. **Dragging** is by the handle. Each row knows whether the pointer is over its upper or lower half;
    the list draws the line there and scrolls within 48 px of an edge. Esc drops it where it was.
    Touch and keyboard have the same moves in the menu.

## What cannot be done says why

The first step cannot go up. A step whose text has `-->` cannot be switched off, because it would end
the comment that hides it. `-->` typed into a step that is off stops the save, with that reason. A
file without a numbered list cannot get its first step here, because there is no place for it.

## Consequences

- `Dialogs.open` stays "steps". A dialog can keep Esc for itself, and a menu may open over the steps
  dialog for a step only.
- The Markdown of a step is drawn by the shared `MarkdownBlocks`, used in one component, so the
  preview themes replace it in one place. A link in a step is not followed here: a click edits.
- The rows are not virtual. The longest shipped command has well under a hundred steps.
- A click puts the caret at the end of the step, not under the pointer: the formatted text and its
  source differ.
- The screen reader hears the list as one control that names the chosen step, as in the file list.
