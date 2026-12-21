# ADR 0006: Operations come from a closed list, and the app runs only bytes it shipped

- Status: accepted
- Date: 2026-12-22
- Plan item: H25

## Context

Operating the harness from the app means the app starts processes and writes files in a repository
it is inspecting. That repository is untrusted input: it may be a fresh clone of someone else's
work. Review item C10 states the rule this ADR is built on: never execute a script found in an
inspected repository merely because it has an expected name.

## Decision

1. **An operation is an entry in a closed list**, `harness-bootstrap/assets/operations.json`,
   shipped with the skill and compiled into the app. The app runs an id only if it is in its
   compiled-in copy. Nothing in a repository can add, change or re-point an operation.
2. **Three kinds:**

   | Kind | Runs | Examples |
   |---|---|---|
   | `native` | a function in `hv-core`, in process | toggle, roster edit, step edit, instruction edit, write the graph file |
   | `script` | a Python script **bundled in the app binary** | `harness-check`, `board-check`, `task`, `verify-plan`, `code-graph`, `docs-graph`, `spec-check`, `scaffold` |
   | `handoff` | nothing | work that needs judgment: analysis, `/harness-update` conflicts, spec elicitation |

3. **Bundled, not found.** The skill's scripts are embedded at build time from this repository's
   skill trees and written to `<data dir>/scripts/<version>/`. Before every run each file's
   SHA-256 is compared with the embedded bytes and the file is rewritten on a mismatch. The script
   is given the repository as `--target`. The copy inside the repository is never executed by the
   app.
4. Each entry names the harness versions it works with. When the repository's harness is outside
   that range the operation is disabled, with the reason and a pointer to `/harness-update`.
5. **No shell, ever.** `Command::new(<python>).args(argv)`, with `argv` built from a fixed template
   and typed arguments: an enum value, an id that matches a strict pattern, or a relative path that
   canonicalises inside the root. Free text is passed only where the template marks a free-text
   slot, and a value that starts with `-` is refused in every other slot. Python is found as
   `python3`, `python`, then `py -3`; without it script operations are disabled and the rest of the
   app works.
6. **The child's environment is rebuilt**, not inherited: `PATH`, the home and temp variables, the
   system root on Windows, `PYTHONUTF8=1`, `PYTHONIOENCODING=utf-8`. No token or key reaches it.
   Standard input is closed, output is streamed with a size cap, there is a timeout, and Cancel
   ends the whole process tree.
7. **Plan, show, apply.** `plan()` returns the exact argv, the files that will be written and the
   hashes of the files read. The app shows it. `apply()` checks the hashes again and refuses when
   the repository changed in between. Confirmation tiers: `none` for read-only checks, `soft` for
   writes inside the repository (the file list is shown), `hard` for anything touching
   `.claude/hooks`, `settings.json` or a guard (a typed phrase, as `/harness-toggle` requires).
8. One operation at a time per repository. Every run is appended to
   `<data dir>/ops-log/<root id>.jsonl` with its id, arguments, exit code and duration. The log is
   outside the repository, so running an operation never dirties the working tree by itself.
9. **Handoff** shows the exact command, copies it on request and opens a terminal in the repository
   root. The app does not type into the terminal and does not run `claude -p`.
10. The gate has a self-test: an unknown id, an argument that escapes the root, an argument that
    starts with `-` in a typed slot and a tampered bundled script must each be refused.

## Consequences

- The code the app executes is the code that was reviewed, released and covered by the signature
  of ADR 0004. Opening a hostile repository cannot make the app run that repository's code.
- A repository on an older harness gets fewer operations until it is updated. That is the price of
  not running its scripts, and it is shown, not hidden.
- `operations.json` is a new file in the skill, so it enters `manifest.json`, the plugin tree and
  `build_plugins.py --check`.
- The Assess page's one-click fixes become operations, so there is one execution path and one log.
- Headless `claude -p` runs are deliberately absent; they would add a spend surface to the app.

## Note (slice B3, 2026-12-22): how the decision was built, and where it bends

- **Harness versions (point 4)** are expressed as `requires`: the paths an operation needs in the
  repository (`docs/tasks/master-plan.md`, `docs/specs`, ...). A bootstrapped repository records
  no harness version, so the paths are the only honest test; a missing one disables the
  operation with the path and a pointer to `/harness-update`.
- **`harness-check.py` is not bundled.** Its spec check loads the repository's own
  `.claude/scripts/spec-check.py` before the copy beside it, which is the execution this ADR rules
  out. The Assess page is the native port of the checker, so nothing is lost; the script needs to
  prefer its sibling before it can be bundled.
- **Cancel (point 6)** ends the tree with `%SystemRoot%\System32\taskkill.exe /T /F` on Windows
  and SIGKILL to the child's own process group elsewhere. A job object would also catch a
  grandchild that broke away from the tree, but needs `windows-sys` features the workspace does
  not enable; adding them is S0's call.
- **The rebuilt environment** also sets `PYTHONDONTWRITEBYTECODE`, `PYTHONNOUSERSITE` and
  `GIT_CONFIG_*` overrides (no fsmonitor, no pager, no external diff, no hooks path), because
  `verify-plan.py` and `task.py` run git in the repository, and a repository's own git config can
  name a command.
- **The editors** (steps, roster, reference, instruction) and the toggle are native operations in
  the sense of point 2 but keep their own plan, diff and confirmation in the detail pane (slice
  B2) rather than entries in `operations.json`; the catalogue's one native entry is
  `graph-write`.
