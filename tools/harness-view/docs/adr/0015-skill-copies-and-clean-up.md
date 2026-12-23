# ADR 0015 - Copies of a skill that compete, and cleaning them up

- Status: accepted
- Date: 2026-12-23
- Issue: #114

## Context

One computer can hold several copies of the same skill: in a plugin, in the user's folder, in a
project, each at its own version. A tool can load more than one of them, and an old one can be the
one that is used. The Skills page listed the copies and did not say that they compete. Cleaning up
means taking folders of the user away, which is the most the app does outside a repository.

## Decision

1. **What competes is what one tool loads**, not what looks alike. `skills::copies` knows which
   folders each tool reads. A copy for Codex beside one for Claude Code is not a duplicate; for
   Cursor, which reads both folders, it is. Only a tool that is on the computer counts.
2. **What happens to two copies comes from the tool's documentation**, with the page and the words
   beside the rule (`RULES`), and is not guessed:

   | Tool | Two folders | A plugin beside a folder |
   |---|---|---|
   | Claude Code | the copy for all folders is used, not the project's | the skill loads from both, the plugin's under its name; the extra commands only from the plugin |
   | Codex | both are kept and can be offered | not stated |
   | Cursor | not stated | - |

   Where it is not stated, the page says so.
   Our skill folders since 1.22.1 are also plugins (`.claude-plugin/plugin.json`), which carries their
   commands. An installed plugin of the same name keeps that part from loading and not the skill
   itself, also when the plugin is turned off. The second half is not in the documentation, which
   speaks of enabled plugins; it was seen with Claude Code 2.1.356 in an empty home (`claude plugin
   list`, and the skills and commands a session reports). The page says it in words, with the command
   that uninstalls the plugin.
3. **A plugin copy counts when its records say it is on.** Claude Code's `installed_plugins.json` and
   `enabledPlugins` decide. Old versions in its cache and the checkout of a marketplace are not
   loaded. A plugin that is off replaces nothing, so the folder beside it is never proposed. When the
   records cannot be read, or no settings file names the plugin, the page says that it cannot tell
   (the documentation has such a plugin on, 2.1.356 had it off). Codex documents no such record.
4. **A removal is proposed only when nothing is lost by it**: the copy is for all folders, no file in
   it was changed, no other copy is a link to it, and every tool that reads it still reads one that
   stays and is not older. A project's copy is explained and never proposed.
5. **A change by the user is a file that no release had at that path**, and that the app did not write
   either. An older install can hold files of several releases, so the hashes of all of them are built
   into the app (`skills/released.txt`, written and checked by `scripts/skill_hashes.py`). For a
   release that is not in the table yet, the files of the copy's own version are fetched from its
   signed release. `LICENSE.md`, `NOTICE.md` and `VERSION`, which packaging adds, are never the user's.
   A copy with changes is shown with those files and cannot be chosen. When there is nothing to
   compare with, that is said, nothing is proposed, and the user may still choose.
6. **The review page of ADR 0014 point 9 is the confirmation.** It lists each exact folder, the
   reason and the choice. The job moves only folders of that review.
7. **Moved, not deleted** (`skills::removed`). A copy goes to `<data>/skills/removed/<id>/copy` with a
   record of where it was. Right before the move the folder is checked again: a known skill folder,
   no link in its path or in it, and exactly the files that were shown. It is compared again after
   the move and goes back if it changed in between.
8. **One place is whole at any moment.** On one drive the move is one rename. Across drives it is
   copied, compared and named before the old folder is renamed and then deleted by the list. The
   record says how far it is, and the next start finishes or undoes what was interrupted.
9. **Putting back never replaces anything**, and goes only to a known skill folder, whatever the record
   says. Deleting the kept copies for good is an action of its own with its own question.
10. **Plugin files are never touched.** The page gives the tool's own command to copy, made only of
    plain names from the record.

## Consequences

- The table is written again after a release. Until then a copy of that release needs one download.
- A skill folder that was edited has to be cleaned up by hand.
- Folders the app does not know are not looked at: nested skill folders inside a project, Claude Code's
  added directories, the administrators' folders of Codex.
- When a tool changes what it reads, `RULES` and `readers_of` change together.
