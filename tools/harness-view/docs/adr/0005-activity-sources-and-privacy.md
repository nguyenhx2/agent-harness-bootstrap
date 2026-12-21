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
