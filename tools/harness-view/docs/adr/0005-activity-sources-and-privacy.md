# ADR 0005: Activity is opt-in per repository and reads three local sources

- Status: accepted
- Date: 2026-12-22
- Plan item: H24

## Context

The harness writes state while it works, and Claude Code writes a transcript per session and per
subagent. The viewer shows none of it live. Transcripts hold prompts, replies, tool input and tool
output, so reading them is a privacy decision, and their format is undocumented and changes between
Claude Code versions. #54: monitoring is off until enabled per repository.

## Decision

1. **Off by default, enabled per repository.** The Activity page of a repository that was not
   enabled shows what would be read (the three sources below, with their real paths) and one Enable
   button. The choice is stored in the app's own config, keyed by the canonical root, never in the
   repository: one person's choice must not travel through git to a colleague. Disabling deletes
   that repository's activity cache.
2. **Sources, in order of trust:**
   1. The hook verdict log `.claude/state/hook-log.jsonl`, written by the harness itself (one line
      per hook decision; H24 adds it to the hook prelude).
   2. Harness state under `.claude/state/`: the run archive, `verify-ledger.jsonl`, the trace file
      when `agent-trace` is on, `disabled.json`.
   3. Claude Code transcripts under `$CLAUDE_CONFIG_DIR` (default `~/.claude`) in `projects/` and
      each session's `subagents/` folder, plus the live registry `sessions/<pid>.json`. A
      transcript belongs to the repository only when the `cwd` recorded inside it is the root or
      below it; the folder's slug alone proves nothing.
3. **What is kept:** ids, agent type, model, effort, tool names and counts, token counts, cost,
   status, times and file cursors. **What is never kept:** prompts, replies, tool input or output,
   environment values. The cache holds only where a text sits (file, offset, length).
4. **Text on request only.** A second switch per repository, off by default, allows showing a
   prompt or task description when the user clicks a row. The text is read from the transcript at
   that moment, shown, and not cached or logged.
5. Nothing learned from any source leaves the machine. The update client is the app's only network
   code and carries none of it.
6. **Reading** is ccsk's incremental tailing: a cursor per file (offset, file identity, a hash of
   the head), complete lines only, a reset on truncation, size and time taken from the folder
   listing so an unchanged file is not opened. Every reader skips what it does not recognise, and
   the page states that the transcript format is undocumented.
7. **When.** The tracker runs only while the window is on screen and either the Activity page or
   the live overlay of the Harness page is showing. It stops otherwise. The cache is written with
   `write_cache` (no fsync) at most every three minutes and when the tracker stops.
8. An unknown value is shown as unknown, never as zero. Cost is an estimate at list prices from
   the repository's one pricing data file (H9), and is labelled as an estimate.
9. No process scan. A session counts as live while its registry file exists and its transcript
   changed in the last ten minutes; after that its state is "unknown".

## Consequences

- A user who never enables it has no transcript read, ever, and the app can say so truthfully.
- The first enable on a large history takes time; the backfill is lazy and budgeted, newest first.
- A Claude Code release can break the transcript reader. Sources 1 and 2 keep working, and the
  page degrades to them with a notice instead of showing wrong data.
- Inter-session messages and published artifacts, which ccsk shows, are out of scope.

## Note (slice C3, 2026-12-22): how it was built

- **Modules.** `hv-core/src/activity/`: `cursor` (point 6), `transcript` (main and subagent
  transcripts), `registry` (point 9), `hooklog` and `state` (sources 1 and 2), `lines` (point 4,
  the only reader of text), `store` (the per-root cache) and `tracker`. `usage`, `costs` and
  `timeline` sit beside it. ccsk's `agent_tools`, `scan` and `prompts` were not split into files
  of their own: what this app needs of them is a few lines in `transcript`, `registry` and `lines`.
- **The opt-in is checked on every tick.** `Tracker::start` returns `None` when the repository is
  off, and `tracker::tick` reads the config before it touches anything. Every file access goes
  through `activity::fs`, which a test build records; the acceptance test asserts that nothing
  under `$CLAUDE_CONFIG_DIR` is opened while activity is off, and that the transcript is opened
  once it is on (so the recording itself is seen to work).
- **When it runs (point 7).** The app runs the tracker only while the Activity page is on screen
  and the window is shown; leaving the page stops the thread, which writes the cache as it stops.
  The live overlay of the Harness page (A1) can start it the same way through `jobs::activity`.
- **Text (point 4).** An agent's task is kept as a `TextRef` to the line of the call that
  started it; `lines::read_text` reads that line only with the text switch on. The text lives in
  the page's state while shown and is dropped on hide, on another session, or when the switch is
  turned off.
- **Cost (point 8).** `pricing.json` has no cache-write price, so cache writes are counted but not
  priced, and such a cost is shown with a trailing `+`. A `cache_write` field in the pricing file
  is read when it appears. A model the file does not name makes the cost unknown.
- **The hooks' side (H24, #90).** Every shipped hook, both flavors, calls one shared prelude
  (`.claude/hooks/lib/hook-log.sh` / `.ps1`), which appends one line per decision while
  `.claude/state/hook-log.on` exists. That switch is the only file Activity writes into a
  repository: `set_enabled` creates it (only where `.claude/hooks/` exists) and deletes it with the
  setting. It sits in `.claude/state/`, which the harness keeps out of git, so point 1 holds: the
  choice does not travel. A record holds hook, event, decision, a reason code and times, never
  command text; the reader also accepts the prelude's `warn` and `error`. The guardrail eval proves
  off-writes-nothing, one-line-per-decision and logging-never-changes-a-decision for both flavors,
  and writes `tests/hook-log/hook-log.jsonl`, the lines `hooklog`'s test parses.
