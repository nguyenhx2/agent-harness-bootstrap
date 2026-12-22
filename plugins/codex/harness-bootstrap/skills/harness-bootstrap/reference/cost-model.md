# Cost model - how to make a roster cheap without making it dumb

The reasoning behind [`roster.md`](roster.md)'s allocation table. Read it before deviating from that
table.

## The pricing that actually applies

Every figure below is generated from [`assets/references/pricing.json`](../assets/references/pricing.json),
the one source for prices, ids, context windows and default effort. Its `source` field is the pricing
page they came from; `scripts/check_numbers.py` fails when this table or a ratio quoted in prose
disagrees with it. Prices are the Claude API list prices.

<!-- pricing:begin cost-model -->
| Model | Alias | Id | Input $/1M | Output $/1M | Cache read $/1M | Context | Default effort |
|---|---|---|---|---|---|---|---|
| Claude Fable 5.2 | `fable` | `claude-fable-5-2` | $8.00 | $40.00 | $0.20 | 1M | `medium` |
| Claude Opus 5.6 | `opus` | `claude-opus-5-6` | $4.00 | $20.00 | $0.20 | 1M | `medium` |
| Claude Sonnet 5.6 | `sonnet` | `claude-sonnet-5-6` | $2.00 | $10.00 | $0.10 | 1M | `medium` |
| Claude Haiku 5.5 | `haiku` | `claude-haiku-5-5` | from $0.10 | from $0.50 | from $0.01 | 1M | `medium` |
<!-- pricing:end -->

Haiku is priced "from": the rate shown applies to a prompt up to 100,000 tokens, and a longer prompt
pays 5x. Cache reads cost 0.05x input on Opus and Sonnet and 0.025x on Fable, so a stable prefix is
worth even more than the old "~0.1x" rule of thumb. Cache writes cost 1.25x (5-minute TTL) or 2x
(1-hour TTL). Every model has a 1M context window.

**Opus is 2x Sonnet, not 5x.** Downgrading a reviewer to Sonnet saves half of that seat's tokens and
weakens the seat whose job is catching what generation got wrong. **Haiku is 20x cheaper than
Sonnet** and 40x cheaper than Opus at list price - the cheap end of the ladder is where tier
selection pays, so reader and mechanical work belongs on `haiku`.

### Prices and aliases depend on your provider

The table is the Claude API. The aliases `opus`, `sonnet` and `haiku` resolve to the models above only
there. On Amazon Bedrock, Google Cloud (Vertex) and Microsoft Foundry an alias can resolve to an
older model, and those platforms bill their own prices (regional endpoints carry about a 10 percent
premium). Read the model id the alias resolves to on the provider named in intake Q24 before
trusting this table, and pin the `model:` field to a full id when the provider matters.

## The four levers, ranked by how much they move the bill

### 1. `effort:` - the biggest lever, and the one most rosters never set

`effort` (`low` | `medium` | `high` | `xhigh` | `max`) sets thinking depth and work per turn. In
Claude Code all four models default to `medium` when `effort:` is unset, and a session level the
user picked can still override it. Thinking is adaptive and steered by effort, so `effort` is the
only depth dial. Lower effort cuts thinking tokens, output tokens and turn count, so it compounds.
Always set it on a seat anyway: an unset `effort:` is whatever the session happens to use.

| Effort | Use for | Notes |
|---|---|---|
| `low` | Mechanical, low-judgment work: archiving, summarizing an append-only log, running a fixed pipeline | Genuinely scoped work only - at `low` the model will not go above and beyond, which is the point |
| `medium` | Structured output against a settled contract: writing tests to stated criteria, seeding, checking a diff against a checklist | The default on all four models, and enough for settled work |
| `high` | Implementation against a loose brief, review, spec work - anything intelligence-sensitive | Recommended for work where being wrong is expensive, such as the review gates |
| `xhigh` | The hardest coding and agentic work: a cross-cutting refactor, a root-cause hunt | Do **not** reach for it reflexively |
| `max` | Effectively never, in a generated roster | Prone to overthinking, diminishing returns. Reserve for a human deciding a specific hard case |

**Dev seats (team pack) run at `medium`.** A `<domain>-dev` seat works against a settled contract: in the
Guarded flow the criteria are locked first and the design names modules, interfaces and
edge cases; in Direct work the change is one reversible module. The brief supplies the judgment, and
the anti-loop rule re-dispatches the third attempt one `effort:` tier higher (`task-control.md`).
Raise a dev seat to `high` only when its attempts show it (repeated `scope` failures on clear
briefs), and record it in `model-tiers.md`. Seats that make the calls - `ba-analyst`,
`data-modeler`, the reviewers, `strategist`, `checker` - stay at `high`. The main session is the
user's: the harness never changes its model or effort, and the Guarded-tier text tells the user to
raise effort for hard work.

- **Do not default everything to `xhigh`.** Start at `high`; move to `xhigh` after measuring.
- **Do not starve a judgment seat.** Tight scoping at `low`/`medium` is right for
  `history-tracker` and wrong for `debugger`. Shallow reasoning on a hard problem means raise
  `effort`, not prompt around it.

### 2. Context hygiene - what every request pays for, on every turn

Input cost is dominated by what is re-sent every turn: system prompt, tool schemas, loaded rules,
files read. In descending order of payoff:

**Path-scope the rules.** A `.claude/rules/` file with no `paths:` loads into every session at
`CLAUDE.md` priority - `frontend.md` in the database agent, forever. With `paths:` it loads only
when a matching file is touched:

```markdown
---
paths:
  - "src/components/**/*.{tsx,jsx}"
  - "src/app/**/*.tsx"
---
# Frontend conventions
```

Only rules that bind before any file is touched stay unconditional: `00-overview.md`,
`agent-guardrails.md`, `task-tracking.md`, `conventional-commits.md`, `model-policy.md`, and
`ai-governance.md` with the `ai` flag. The seat-tier table lives in path-scoped `model-tiers.md`.
Review checklists are not rules: `.claude/review/` (code quality and the severity model, security,
performance) is read by the reviewer seats at the gate and never loads into an authoring session,
whose source rules keep only the write-time half.

**Grant tools narrowly.** Every tool in `tools:` ships its schema on every request. Reviewers need
`Read, Grep, Glob, Bash`; `Edit`/`Write` costs tokens and their independence. Omitting `tools:`
inherits every MCP tool on the machine. `disallowedTools` strips servers a seat has no business
touching.

**Bound the runaway.** `maxTurns` is a circuit breaker: a looping agent burns its full context every
turn. Set it on the mechanical seats, where a high turn count means something already went wrong.

**Verify in proportion to the diff.** The costliest habit is verification nobody needed: three
reviewers over a README edit, the full suite after every step, end to end for a rename.
`.claude/scripts/verify-plan.py` decides per diff - security review only when paths touch auth,
secrets, input parsing, data handling, AI tool calls, dependencies or infrastructure; end to end only
for a named critical flow; docs and config get the secret scan only - and logs each skipped gate
with its reason. Current models check their own work unprompted, so a brief asking for an extra
review pass buys one that learns nothing. Put the check in the gate once - a script exit code -
never in every brief.

**Keep resumable state compact.** The task file carries a three-line checkpoint (next step, last
green commit, open questions) that `task.py resume` prints with the last log rows; older log rows
are archived beside the file. Resuming costs the digest, not the history.

### 3. Model tier - a smaller dial than it used to be

Apply in this order and stop at the first match:

| Question | Model |
|---|---|
| Is the task mechanical and low-judgment - formatting, summarizing, running a fixed pipeline, archiving? | `haiku` |
| Does it make consequential judgment calls (planning, decomposition, root-cause) or exist to catch *other* agents' mistakes (a review or merge gate)? | `opus` |
| Otherwise - producing code, tests, docs, or structured output against a settled spec | `sonnet` |

**Test for mechanical first** - that is where tier selection buys 20x or more. Opus versus Sonnet
is a 2x dial; decide it on quality.

`fable` is on no seat by default: Fable costs 2x Opus, and its strength - very long autonomous runs -
is not what a bounded, supervised task seat does. Field it only when a human asks, for a specific
hard problem.

**Never leave `model:` unset.** It defaults to `inherit`: a mechanical seat then summarizes a log at
the session model's prices.

### 4. Prompt-cache stability - a 90% to 97.5% discount you get or lose for free

Caching is a **prefix match** (`tools` → `system` → `messages`); one changed byte invalidates
everything after it.

> **Agent bodies, rule files, and CLAUDE.md must be byte-stable across runs.**

No timestamp, run ID, session counter or date in them - one `Generated: 2026-07-14` line cold-misses
that agent's cache on every run. Volatile state belongs in the task file, which the agent reads as a
message.

- Changing a seat's `tools:` invalidates its whole cache (tools render first). Batch roster changes.
- A stable seat set gets cache reads on every dispatch; a roster churning every session never warms.

## When NOT to spawn a subagent

A subagent starts with a fresh, uncached context and re-reads everything at full price. It pays off
when its work would otherwise **flood the parent's context** - a wide search, a long log, twenty
files skimmed for one - and returns a summary. It does not pay off for two tool calls the parent
could make: delegating one `grep` costs more than running it.

- **Fan out** independent, voluminous work - parallel wall-clock and context savings.
- **Inline** small work with small output.
- Never dispatch a seat to hand back something the parent already has.

## Putting it together

The savings come from the **bottom** of the roster (mechanical seats on `haiku` + `low`, bounded by
`maxTurns`) and from **context discipline on every seat** (path-scoped rules, narrow tools, stable
bodies) - not from downgrading the thinking seats. Show the allocation in the setup-plan echo so a
human sees it was decided. A seat with `model:` or `effort:` unset is a bug.
