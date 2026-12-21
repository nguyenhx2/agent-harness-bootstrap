# ADR 0008: `serve` is removed in 2.0.0; the CLI keeps the byte-stable commands

- Status: accepted
- Date: 2026-12-22

## Context

`harness-view serve` is a local HTTP server with mutating routes and a page that renders another
repository's files. Every capability planned for 2.0 would have widened it. #54: `serve` is removed
when the app ships. CI users depend on `scan`, `assess --json` and `rubric`, and their output is
compared byte for byte (`check_graph_parity.py`, `--since` reports, the generated `RUBRIC*.md`).

## Decision

1. **Removed in 2.0.0, in one commit, after the app reaches parity:** `serve.rs`, `ui.html`,
   `ui.js`, `ui-steps.js`, `ui-agent.js`, `vendor/` (marked, DOMPurify), the `tiny_http`
   dependency, `tests/ui_test.rs`, the node-driven `tests/steps_test.rs`, the harness-view targets
   of `scripts/check_js.py` and of CodeQL's JavaScript run, and the browser screenshot script.
   Until that commit `serve` lives unchanged in the CLI crate, so every intermediate state of
   `main` is releasable.
2. **The CLI keeps:** `scan [path] [-o file]`, `watch [path]`, `assess [path] [--json] [--lang ja]
   [--since file] [--purpose ...]`, `rubric [--lang ja]`, `--version`, `--help`. It gains
   `update [--check | --apply | --rollback]` (ADR 0004). Exit codes are unchanged.
3. **Byte-stable means tested.** Before the workspace split, golden files are recorded from the
   last 1.x binary for every fixture: the graph, `assess --json`, the human `assess` text in both
   languages, and `rubric` in both languages. Every slice must leave them identical. A deliberate
   change to an output is a schema decision with its own changelog entry, not a side effect.
4. `harness-view serve` and a bare `harness-view` no longer start anything. Both print one line to
   stderr - `serve` was removed in 2.0.0, start `harness-view-app` - and exit 2. A removed command
   that fails with a generic usage text would read as a broken install.
5. Double-click now belongs to `harness-view-app`, a GUI-subsystem executable on Windows. Started
   with no repository it opens the picker; `harness-view-app <path>` opens that repository.
6. What the page did moves as follows: Flow and Graph to the Harness page, Assess and the rubric to
   Assess, the master plan to Plan, file preview, the three editors (steps, roster, reference) and
   the toggles to the Harness detail pane. Their write paths (`toggle`, `agentedit`,
   `instruction`) are already Rust and move into `hv-core` unchanged. The step parser and editor
   logic, which is JavaScript today, is ported to `hv_core::steps` against the same fixtures.
7. Invariant 5 keeps its wording. In the app its equivalent is: scanned text reaches the window
   only as a plain string or through `StyledText::from_markdown`, never as a translation format
   string and never as Slint source; a link opens only when it is `https?://` or a file inside the
   root.

## Consequences

- Remote use through a forwarded port (SSH, devcontainer, Codespaces) ends. The CLI covers the
  headless cases; the migration section of the 2.0.0 changelog says so first.
- The repository loses its last shipped JavaScript and two vendored libraries.
- Every screenshot, `CAPTURED.json`, the wiki page, the deck and the video scenes are redone
  (H33c).
- The step-editor tests stop needing node and start running everywhere.
