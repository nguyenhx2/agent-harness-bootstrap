---
description: Check DOCS traceability - which documents define which IDs, who references them, and which IDs are orphaned. Traceability, not dependency.
allowed-tools: {{^IF_PLUGIN}}Read, Grep, Glob, Bash({{PY}}:*), Bash(git diff:*){{/IF_PLUGIN}}{{#IF_PLUGIN}}Read, Grep, Glob, Bash(python:*), Bash(python3:*), Bash(git diff:*){{/IF_PLUGIN}}
---

{{^IF_PLUGIN}}{{#IF_PURPOSE_CODE}}Maintain the documentation twin of `/code-graph`. The two graphs answer different questions and
neither substitutes for the other:
{{/IF_PLUGIN}}{{#IF_PLUGIN}}Maintain the documentation twin of `/harness-bootstrap:code-graph` in the repo you are currently
in. The two graphs answer different questions and neither substitutes for the other:
{{/IF_PLUGIN}}
{{^IF_PLUGIN}}- **Code graph** (`/code-graph`): module boundaries - which module may import which.
{{/IF_PURPOSE_CODE}}- **Docs graph** (this command): traceability - which spec section, requirement, ADR, and task
{{/IF_PLUGIN}}{{#IF_PLUGIN}}- **Code graph**: module boundaries - which module may import which.
- **Docs graph** (this command): traceability - which spec section, requirement, ADR, and task
{{/IF_PLUGIN}}  talk about the same thing, and which IDs are orphaned.
{{#IF_PLUGIN}}
**Preflight.** Needs `.claude/scripts/docs-graph.py` and a `docs/` tree. If either is missing, say
which one and stop.
{{/IF_PLUGIN}}
Built on request, for a repo that runs a spec workflow: when `docs/` holds no requirement ID there is
nothing to trace, so the script writes nothing, says why, and exits 0 (`--force` writes it anyway). An
absent `docs-graph.json` is normal; no hook, gate or agent fails because of it.

What a run produces:

- stdout - the doc/ID/edge counts and the orphan-ID list. That list is the result; nothing is drawn.
- `.claude/state/docs-graph.json` - machine-readable: every ID (FR-, NFR-, BR-, ADR-, TASK-, ...),
  the document that defines it, every document that references it. Query it for "which documents
  mention FR-12" - or grep the ID, which gives the same answer for one ID.

Procedure:

1. Run: `{{PY}} .claude/scripts/docs-graph.py --check`. It is not rebuilt automatically; run it
   after editing documents that define or cite IDs. "No spec workflow to trace here" is a
   complete answer: report it and stop.
2. Report each orphan by name and say which it is: unstarted work (a requirement no task or other
   document references yet) or a dead reference (an ID cited once, defined nowhere). An ID whose
   defining document changed usually means a requirement got rewritten in place - check the
   revision history caught it.

How agents use it:

{{^IF_PLUGIN}}{{#IF_PURPOSE_CODE}}{{#IF_TEAM_PACK}}- **spec-guardian** checks a diff's claimed requirement IDs against the graph: an implementation
{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}- **The spec check** reads a diff's claimed requirement IDs against the graph: an implementation
{{/IF_TEAM_PACK}}{{/IF_PLUGIN}}{{#IF_PLUGIN}}- **The spec check** reads a diff's claimed requirement IDs against the graph: an implementation
{{/IF_PLUGIN}}  naming an FR the graph does not know is implementing an invented requirement.
{{^IF_PLUGIN}}{{/IF_PURPOSE_CODE}}{{#IF_TEAM_PACK}}- The **orchestrator** uses orphan IDs as a backlog signal: a requirement no task ever references
{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}- **Orphan IDs** are a backlog signal: a requirement no task ever references
{{/IF_TEAM_PACK}}{{/IF_PLUGIN}}{{#IF_PLUGIN}}- **Orphan IDs** are a backlog signal: a requirement no task ever references
{{/IF_PLUGIN}}  is work nobody scheduled.
{{^IF_PLUGIN}}{{#IF_PURPOSE_CODE}}{{#IF_TEAM_PACK}}- **ba-analyst** runs `--check` after editing specs: exit 1 means the edit broke traceability.{{/IF_TEAM_PACK}}{{^IF_TEAM_PACK}}- **After editing specs**, run `--check`: exit 1 means the edit broke traceability.{{/IF_TEAM_PACK}}{{/IF_PURPOSE_CODE}}{{^IF_PURPOSE_CODE}}- Whoever edits a document that defines IDs runs `--check` after the edit: exit 1 means the edit
  broke traceability.{{/IF_PURPOSE_CODE}}
{{/IF_PLUGIN}}{{#IF_PLUGIN}}- **After editing specs**, run `--check`: exit 1 means the edit broke traceability.
{{/IF_PLUGIN}}