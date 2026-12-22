---
description: Run the pipeline gates locally, or prove that each one can still fail.
argument-hint: [run | prove | changed <ref>]
allowed-tools: Bash({{PY}} .claude/scripts/gates.py:*), Read
---

The gates CI runs are written once, in `.claude/gates.json`, and run through
`.claude/scripts/gates.py` - here exactly as in CI.

1. With no argument, or `run`: `{{PY}} .claude/scripts/gates.py run`. With `changed <ref>`:
   `{{PY}} .claude/scripts/gates.py run --changed <ref>`, which runs only the gates whose paths
   cover a file changed since that ref. Report each `FAIL` with the tail of its output, and each
   `SKIP` with its reason (a tool not installed here is not a pass).
2. With `prove`: `{{PY}} .claude/scripts/gates.py prove --verbose`. Each gate runs on the tree, then
   with its known-bad fixture planted. Explain every verdict that is not `PROVEN`:
   - `DEAD` - it passed with the defect planted, so it passes whatever the code does. The fix is
     in `.claude/gates.json`: the command, its `cwd`, or a plant path outside the gate's scope.
   - `RED` - it already fails on the clean tree; fix the tree (or the gate) first.
   - `SKIP` - its tool or project file is missing here; CI installs it and proves it weekly.
3. After editing `.claude/gates.json`, run `{{PY}} .claude/scripts/gates.py check` (every stack
   still has a CI job) and `prove` again. A gate is not installed until prove has seen it fail.

Never weaken a gate to make it pass - drop a rule, widen an exclude, or delete its plant - without
the user's say-so and a line in `docs/context/tool-changelog.md`.
