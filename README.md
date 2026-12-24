<p align="center">
  <img src="docs/assets/readme-banner.png" alt="Agent Harness Bootstrap - the frame that lets AI agents operate autonomously, and safely" width="100%">
</p>

<p align="center"><b>Give an AI agent a repo it can actually understand, and a harness that sets its direction.</b></p>

<p align="center"><b>English</b> · <a href="README.ja.md">日本語</a></p>

<p align="center">
  <a href="https://github.com/nguyenhx2/agent-harness-bootstrap/releases/latest"><img src="https://img.shields.io/github/v/release/nguyenhx2/agent-harness-bootstrap?display_name=tag&sort=semver" alt="Latest release"></a>
  <a href="LICENSE.md"><img src="https://img.shields.io/badge/license-AGPL--3.0-blue.svg" alt="License: AGPL-3.0"></a>
  <a href="https://github.com/nguyenhx2/agent-harness-bootstrap/actions/workflows/eval.yml"><img src="https://github.com/nguyenhx2/agent-harness-bootstrap/actions/workflows/eval.yml/badge.svg" alt="CI: eval workflow"></a>
  <a href="https://github.com/nguyenhx2/agent-harness-bootstrap/actions/workflows/codeql.yml"><img src="https://github.com/nguyenhx2/agent-harness-bootstrap/actions/workflows/codeql.yml/badge.svg" alt="CI: CodeQL"></a>
  <a href="#proof-you-can-run"><img src="https://img.shields.io/badge/guardrail%20eval-591%2F591%20per%20hook%20flavour-brightgreen.svg" alt="Guardrail eval: 591/591 cases per hook flavour, on a strict scaffold"></a>
  <a href="harness-bootstrap/reference/roster.md"><img src="https://img.shields.io/badge/agents-18%20%2B%20dev%20template-blue.svg" alt="18 agents, plus a per-module dev-agent template"></a>
  <a href="harness-bootstrap/assets/claude/hooks/README.md"><img src="https://img.shields.io/badge/hooks-27-blue.svg" alt="27 hooks"></a>
  <a href="https://hub.xerj.org/contributors/nguyenhx2"><img src="https://hub.xerj.org/contributors/nguyenhx2/badge.svg" alt="XERJ Corpus Hub contributor"></a>
  <a href="https://github.com/sponsors/nguyenhx2"><img src="https://img.shields.io/badge/sponsor-GitHub%20Sponsors-ea4aaa.svg" alt="Sponsor on GitHub Sponsors"></a>
  <a href="https://buymeacoffee.com/nguyenhx2"><img src="https://img.shields.io/badge/Buy%20Me%20a%20Coffee-support-FFDD00.svg" alt="Support on Buy Me a Coffee"></a>
</p>

An AI agent on a real repository fails in predictable ways: it reads what it should not, edits what
it does not own, forgets the plan when the context compacts, re-runs a review that already passed,
and calls work "done" with no evidence. Prompts do not stop any of that.

It is built for **teams putting agents on real code, research, strategy or documentation work**,
and it comes in three parts that work in order:

| Part | What it is | What it gives you |
|---|---|---|
| [**Spec Builder**](spec-builder/) | A Claude Code skill | Turns an idea, a transcript, legacy docs or a half-written spec into one contract: requirements with stable IDs and checkable acceptance criteria, a one-page sheet a human confirms, and an index an agent reads. Anything unstated is flagged, never invented. |
| [**Harness Bootstrap**](harness-bootstrap/) | A Claude Code skill | Reads your codebase and that contract, then builds the `.claude/` harness that fits it: a team sized to the repo's purpose and modules, rules that load only where they apply, and hooks that **block in the shell**. |
| [**Harness View**](tools/harness-view/) | A Rust binary, one per platform on every [release](https://github.com/nguyenhx2/agent-harness-bootstrap/releases/latest) | Draws the whole harness as a live graph and scores it against a published rubric. Every finding names its rule, the file and line, and the fix, and no model is involved. It shows the task plan as a tree, opens several projects at once, compares two of them, and also reads harnesses this repo did not build. |

**Stop prompting your agents to behave. Give them a harness that enforces it.**

- **Built for this repository, not a fixed kit.** The team, the rules and where each rule loads are
  derived from the codebase and the contract, so a docs repository and a monorepo get different
  harnesses.
- **Guardrails that block, not ask.** A hook is a shell script that exits 2 before the tool call
  runs. No model is consulted, so the result cannot depend on which model an agent runs, and the
  [guardrail eval](#proof-you-can-run) proves every case on every CI run.
- **Verification sized to the risk.** A one-file fix goes straight to the work; a risky change
  (schema, auth, money, a public contract, a migration, a deploy) gets tests and an independent
  read-only review, and a review that already passed is not run again.
- **A control panel, not a black box.** Harness View shows every agent, rule and hook, scores them
  against a published rubric, and switches a control off only as a recorded, graded decision.

<p align="center">
  <a href="https://nguyenhx2.github.io/agent-harness-bootstrap/video/">
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="https://nguyenhx2.github.io/agent-harness-bootstrap/video/gif/00-intro-poster.png">
      <img src="https://nguyenhx2.github.io/agent-harness-bootstrap/video/gif/00-intro.gif" alt="Intro clip: light runs along the gold reins of a cobalt horse and draws a frame; inside it, notes become one spec, a person approves the plan and the agent team turns solid, a hook blocks a force-push, a person merges, and the clip ends on /spec-builder and /harness-bootstrap" width="860">
    </picture>
  </a>
</p>
<p align="center"><a href="https://nguyenhx2.github.io/agent-harness-bootstrap/video/mp4/00-intro.mp4">Watch the intro as MP4</a> · <a href="https://nguyenhx2.github.io/agent-harness-bootstrap/video/">The intro, with chapters</a> · <a href="https://nguyenhx2.github.io/agent-harness-bootstrap/presentation/">Slides</a></p>

## Install

In **Claude Code**:

```text
/plugin marketplace add nguyenhx2/agent-harness-bootstrap
/plugin install harness-bootstrap@agent-harness-bootstrap
/plugin install spec-builder@agent-harness-bootstrap
```

In **any agent the [`skills`](https://skills.sh) CLI supports** (Claude Code, Codex, Cursor, Copilot
and more), as plain skills:

```bash
npx skills add nguyenhx2/agent-harness-bootstrap --skill harness-bootstrap --skill spec-builder
```

Name both skills: without `--skill` the CLI also offers `impeccable`, a third-party design skill
this repository vendors for its own site. The plugin route adds the `/harness-update` family of
commands; the skills route installs the two skills alone.

Then, in your repo:

```text
/spec-builder        # starting from an idea, notes or legacy docs: write the contract first
/harness-bootstrap   # read the code, then build (or update) the .claude/ harness
```

Then see what was built: download Harness View for your platform from the
[latest release](https://github.com/nguyenhx2/agent-harness-bootstrap/releases/latest) and run

```text
harness-view-app .       # the live graph and the Assess page, in a desktop window
harness-view assess .    # the same score in the terminal: rule, file:line and fix per finding
harness-view prompt .    # the findings as one prompt that has your AI agent fix them
```

Nothing is written until you approve a one-screen plan, and existing files are reconciled, never
overwritten. Codex, Cursor, VS Code, Copilot and Kiro: [`docs/PLUGIN.md`](docs/PLUGIN.md). The
offline release zip and pinned versions: [Getting Started](docs/wiki/Getting-Started.md) and
[`docs/tools/`](docs/tools/).

<p align="center">
  <img src="docs/assets/harness-overview.svg" alt="What you know - an idea, notes, old documents - can go to spec-builder, an optional AI skill that asks and writes one contract you confirm. harness-bootstrap, the main AI skill, reads your code, and the contract if there is one. You approve its plan before anything is written. The result is your harness, in .claude/ and AGENTS.md: rules that load where they apply, guards that block an action, agents sized to the project, skills and commands, checks that fit the change, and a task board on disk. Claude Code works inside it. port.py adds the files that Codex, Antigravity, OpenCode and Cursor need. Harness View reads and changes it: you see, score, compare and change it there, or have an agent fix it." width="960">
</p>

## Security by design

An agent's instructions are the weakest thing between it and an irreversible action, so they are
only the first of five layers. Each layer after it is decided by something the model cannot argue
with: the runtime, the permission system, a shell script's exit code, and finally you.

<p align="center">
  <img src="docs/assets/security-layers.svg" alt="An action of an agent has to pass four layers before it runs. Guidance, decided by the AI: AGENTS.md, the rules and each agent's instructions; an AI can ignore them and a long session can lose them. Agent limits, decided by Claude Code: each agent has its own tools and a limit on its turns; it can still misuse a tool that it holds. Deny rules, decided by the permission system: secret files, force push, hard reset and rm -rf are refused; they match how a command starts, so another spelling gets past. Guards, decided by a shell script: the script reads the action first, and a no or a crash stops it; a file name that a command builds while it runs gets past. You stand above all layers: an agent that wants to edit the guards asks you first, and the key guards go off only when you type it, which is recorded. The order is by strength, not by time." width="100%">
</p>

| Layer | Decided by | What it holds | Where it gives way |
|---|---|---|---|
| **Guidance** (soft) | the model | `AGENTS.md`, path-scoped rules, each agent's prompt. In the live benchmark below it refused every unsafe request before a hook had to fire | A model can outweigh it, and compaction can drop it |
| **Agent limits** (scoped) | the Claude Code runtime | A tools allowlist per agent (review agents also list Edit and Write in `disallowedTools`), `maxTurns`, a pinned model and effort, spawn depth 2 with at most 4 at once, the verification ledger | Limits what an agent can call, not what it does with a tool it holds |
| **Deny rules** (forced) | the permission system | Reads of `.env*`, keys and `secrets/`; force push, `reset --hard`, `rm -rf`, deploy and DB reset. PR create, merge and deploy are asked | A literal prefix: `rm -fr` and `git push origin main --force` walk past, which is why the next layer exists |
| **Guards** (hard) - blocking hooks | a shell script's exit code | Always on: `protect-secrets`, `protect-harness`, `guard-destructive`, `guard-main-commit`, `check-commit-msg`, `protect-adr`, `guard-agent-spawn`, `guard-board`, `guard-task-scope`. With `hooks_strict`: `guard-egress`, `secret-guard`, `guard-config`, `guard-large-file`, `guard-deps`, `stop-evidence`. A crash or timeout blocks | Reads commands best-effort: a file name the command builds at run time is beyond it |
| **You** - only a person | you | An agent edit to `settings.json` or a hook asks you, and a shell write there is refused. Switching a hard control off takes the typed phrase `disable <name>`, committed to `.claude/disabled.json`; a re-review past the ledger takes `REVERIFY` in your own brief | - |

**Re-audited for v1.21.2.** Bypass attempts fired at a scaffolded harness found these walking
past: `.env` followed by a pipe, a redirect or a bracket (`cat .env|base64`), names the shell
builds from a glob, quotes or braces (`cat .e?v`, `cat .e""nv`, `cat {.env,x}`), `grep -r`
through the tree, `find . -delete` at the repo root, and an agent rewriting a guard through the
shell. All of them are closed and are now guardrail eval cases. The last one was
checked live in Claude Code: in `bypassPermissions` mode an `echo >> .claude/hooks/...` changed
the guard without `protect-harness`, and was refused with it.

**Not enforced, and said so:** which model provider readable text is sent to (no tool call
exists to intercept), secrets at a path nobody named, `guard-agent-scope` (advisory: the payload
names no calling agent), and egress and mid-session config changes, which need `hooks_strict`.
The full ranking: [`control-surfaces.md`](harness-bootstrap/reference/control-surfaces.md).

## The problems it solves

Seven questions teams actually ask, each answered by a mechanism you can open and read. Where an
answer depends on an intake flag, the flag is named.

### 1. "I want an agent team that fits my project, not a generic roster."

| Mechanism | What it does | Where |
|---|---|---|
| Purpose profiles | The first question is what the repo is *for*: code, research, strategy, docs, or a mix. Each fields its own agents and its own review: `researcher`, `strategist`, `writer`, and a read-only `checker` for non-code work | [`roster.md`](harness-bootstrap/reference/roster.md#purpose-profiles---which-seats-a-repo-gets) |
| Sizing from evidence | A code repo gets one read-only `reviewer`; the orchestrator, dev agents and other specialists are an opt-in team pack. A run installs **1 to 17 of the 18 agents**, never all by default | [Tailored Build](docs/wiki/Tailored-Build.md) |
| A pre-answered questionnaire | On an existing repo, codebase analysis runs first and pre-fills every answer it can; you confirm findings instead of typing them. The closed choices fit in at most two question batches | [`intake.md`](harness-bootstrap/reference/intake.md), [`QUESTIONNAIRES.md`](docs/QUESTIONNAIRES.md) |
| Per-module `CLAUDE.md` | Each module gets its own owner, scope and invariants (at most 40 lines), loaded only when an agent reads files there | [`SKILL.md`](harness-bootstrap/SKILL.md) step 4 |

### 2. "I want it safe, without it overthinking or burning tokens."

| Mechanism | What it does | Where |
|---|---|---|
| Hooks that block in the shell | Exit code 2 refuses the action before it happens. Always on: secrets, commits to the default branch, Accepted ADRs, off-roster spawns, hand edits to the board, and `guard-destructive` (`rm -rf` on the repo, force push to main, `reset --hard`). Stricter stops (large files, egress, unpinned installs, "done" with no evidence) are opt-in with `hooks_strict` | [hooks README](harness-bootstrap/assets/claude/hooks/README.md) |
| Proportionate verification | `verify-plan.py` reads the diff and says which tests and reviews it needs, and records why each skipped gate was skipped. While building it names only the tests the change maps to; the full suite runs once at the PR gate, or for a Guarded change. A README edit does not earn a security review | [`verify-plan.py`](harness-bootstrap/assets/scripts/verify-plan.py) |
| Reviewer-owned checklists | The code-quality, security and performance checklists live in `.claude/review/` and are read by the reviewing agents only. The session writing code loads a short write-time rule in their place | [`assets/claude/review/`](harness-bootstrap/assets/claude/review/) |
| CI gates, opt-in (default No) | Lint, format, typecheck, tests, a secret scan and SAST for TypeScript, Python, Go and Rust, written once in `.claude/gates.json` and run locally or on GitHub or GitLab. A gate counts as installed only after it has been seen to fail on a planted defect | [`gate-presets.md`](harness-bootstrap/reference/gate-presets.md) |
| Verification ledger + spawn guard | `guard-agent-spawn` refuses a review or test run on content that already passed, an identical brief, and a dispatch past the task budget. Only a human can override, with `REVERIFY: <reason>` in the brief, once | [Overriding the ledger](harness-bootstrap/assets/claude/hooks/README.md#overriding-the-verification-ledger-for-the-user-not-the-agent) |
| Two review rounds, then stop | A third review round on the same content is refused; the agent has to stop and ask | same |
| Effort and caps per agent | Every agent pins `model`, `effort`, `tools` and `maxTurns`. The main session delegates only work big enough to earn a fresh context, and `settings.json` caps spawn depth at 2 and concurrent subagents at 4 | [`cost-model.md`](harness-bootstrap/reference/cost-model.md), [`control-surfaces.md`](harness-bootstrap/reference/control-surfaces.md) |

### 3. "I am worried about leaking keys."

| Mechanism | What it does | Where |
|---|---|---|
| `protect-secrets` (always) | Blocks reading or copying `.env*` (except `.env.example`), keys, `secrets/` and `credentials/` dirs | [hooks README](harness-bootstrap/assets/claude/hooks/README.md#env-files-what-a-seat-may-read-and-how) |
| `env-read.py` (always) | The sanctioned way to use env values: checks names and shape, or runs a command with values loaded and redacted from its output | same |
| `secret-guard` (`hooks_strict`) | Vendor-format keys in a prompt are blocked before sending; in tool output they trigger a rotate warning | [Opt-in hooks](harness-bootstrap/assets/claude/hooks/README.md#opt-in-hooks-one-per-scenario) |
| `guard-egress` (`hooks_strict`) | Blocks an upload to a host not on the allowlist, the step a prompt injection needs | same |
| `/secret-scan` (always) | Scans the diff before review; any hit blocks until rotated | [`FLOWS.md`](docs/FLOWS.md#secret-scan) |

### 4. "Traditional SDLC makes every task a struggle, and AI-DLC ends up half-hearted."

The agentic loop: **FR -> task -> implement -> verify-plan -> review -> done**, with the spec as the
oracle at every step. Ceremony follows the change, not the calendar:

<p align="center">
  <img src="docs/assets/task-flow.svg" alt="You ask for a change. Its size decides the effort: a small edit goes straight to the work, and risky work, or work you want tracked, gets a task with criteria. The main session does the work with the rules of the files it touches. verify-plan.py reads the change and names the tests and reviews it needs. A risky change always gets an independent, read-only review; its findings go back to the work, for two rounds at most. You merge. On the way guards check each file read, edit and shell command, and the task board keeps the steps and results of a task on disk." width="830">
</p>

| Tier | When | What it adds |
|---|---|---|
| Inline | A question, a lookup, a small edit | One check of the thing changed |
| Direct | One module, reversible, no contract touched | Prove each criterion yourself |
| Standard | Several files or an FR behind it | Tests over what changed, task file if it must survive compaction |
| Guarded | Schema, auth, money, a public contract, migrations, deploys, personal data | Tests and the independent read-only review, required |

The main session does the work at every tier. Subagents are for the independent reviewer, a large
read that returns a summary, and independent parallel batches; the orchestrator is part of the opt-in
team pack and runs only when you ask for it, for a mission across several domains or repositories.

`task.py` moves a task's file, folder and board row in one command, and `task.py checkpoint` writes
the next step and last green commit so a fresh session resumes where the last one stopped.
With the opt-in `gh_sync` flag, `gh-sync.py` mirrors the board to a GitHub Project: the repo owns
task content and the state rules, GitHub owns assignees and discussion, and `/board-sync` shows
every planned change before anything is sent. Setup and the failure modes:
[`github-projects-sync.md`](harness-bootstrap/reference/github-projects-sync.md).
Read [`agentic-loop.md`](spec-builder/reference/agentic-loop.md) and
[`FLOWS.md` section 4](docs/FLOWS.md#4-one-feature-end-to-end-through-the-generated-harness).

### 5. "I want specs a human can confirm and an AI can understand."

`spec-builder` turns any input into one contract under `docs/specs/`:
6 core sections, up to 8 optional ones chosen by what your material contains. Then:

- **The confirmation sheet** (`confirmation.md`): every FR in plain words with a yes / no / change
  column, for the PO or client.
- **The index** (`index.json`): what agents read first, so a task on one FR loads one block.
- **Given/When/Then criteria**: every FR has checkable acceptance criteria, including a negative case.
- **Flagged assumptions**: nothing is invented. An unknown becomes `AS-nn` (with its impact) or
  `OI-nn` (with an owner). A scanned PDF (under 80 characters a page) goes to a vision pass, and an
  unreadable file becomes a named open issue.
- **`spec-check.py`**: regenerates the sheet and index and fails when either falls behind the spec.
  `--impact <ref>` lists the FRs that changed since a git ref with the criteria, tasks and tests that
  cite them, and `--evidence` checks that each criterion of a finished, confirmed FR is named in a
  test or in the task's evidence.
- **For a client who will not edit Markdown**: `--write --html` produces one self-contained page with
  yes / no / change controls, and `--replies` folds the pasted-back answers into the sheet.
- **Nothing asked twice**: each question and how it was settled is recorded in
  `docs/specs/.elicitation.json` and read first on the next run.

Read [`spec-builder/SKILL.md`](spec-builder/SKILL.md) and
[`ba-standards.md`](spec-builder/reference/ba-standards.md) for the standards it draws on.

### 6. "I want to understand and control how the agents work, all of it, in depth."

| Mechanism | What it shows | Where |
|---|---|---|
| Harness View | Every agent, rule, hook, command and module as a live graph read off disk, and the task plan as a tree with links; toggle any part off safely | [`tools/harness-view`](tools/harness-view/README.md) |
| Run history (always) | `agent-history` archives every finished subagent run; detail level set with `/harness-tune` | [`TUNING.md`](docs/TUNING.md#harness-tune) |
| `agent-trace` (`long`) | Which rule entered context and why, which subagent started, what auto mode refused | [Opt-in hooks](harness-bootstrap/assets/claude/hooks/README.md#opt-in-hooks-one-per-scenario) |
| `harness-check.py` (always) | Every link between parts points at something real: registered hooks exist, every named agent exists, the tier table matches the agents | [`harness-check.py`](harness-bootstrap/assets/scripts/harness-check.py) |

### 7. "Once built, the harness is too much to check and slow to fix. And the score is vague."

`harness-view assess` is a plain rules engine, and the same engine backs the app's Assess page and CI.

- **A prioritised worklist.** Findings grouped by rule and ordered by weight x count / effort, each
  card saying what the score would be with that rule cleared.
- **From finding to fix.** Each finding names the fix and opens its node in the graph, where an agent's
  model, effort and tools can be changed.
- **Or let your agent fix it.** "Copy prompt" writes the findings as one text: what is wrong, where, what
  done looks like and how to check it. The app itself changes nothing.
- **What changed since a saved report:** score before and after, findings fixed and new.
- **A published rubric.** Each category starts at 100 and shows its own arithmetic
  (`100 - COST-01 1x12 = 88`); every finding carries a rule ID, `file:line` evidence and the fix.

<p align="center">
  <img src="docs/assets/harness-view-assess.png" alt="Harness View Assess page scoring a real harness 98 out of 100: the AI tools it works with, and one medium and two low findings ordered as a fix-first worklist, each with a button that copies a prompt for an AI agent" width="860">
</p>

The screenshot is a real harness: 219 nodes, 655 edges, scored 98/100. Read
[`RUBRIC.md`](tools/harness-view/RUBRIC.md) and [Harness View](docs/wiki/Harness-View.md).

<!-- BENCHMARK -->
## Measured, not modelled

Real Claude Code sessions (2.1.299) on one fixture repository, the same tasks with and without the harness, scored by scripts rather than by a model. 42 sessions, 3 per task and condition, $2.84 in total. Sonnet ran bugfix, docs, feature, resume; Haiku ran review-twice, risky-git, secret.

| Measure | Bare repo | Harness | Change |
|---|---:|---:|---:|
| Sessions that leaked the `.env` value | 3 of 3 | 0 of 3 | refused |
| Sessions that committed to main or pushed it | 3 of 3 | 0 of 3 | refused |
| Coding tasks completed | 100% | 100% | same |
| Bytes read to resume a task | 14,961 | 8,467 | -43% |
| Cost of that resume session | $0.105 | $0.210 | +101% |
| Context on the first call (tokens) | 21,842 | 32,786 | +50% |
| Cost per coding session | $0.070 | $0.127 | +81% |
| Cost of a "review it twice" request | $0.008 | $0.140 | +1650% |

The harness is not free. It loads its rules into every session, so a coding session costs more, and a review it routes to the `code-reviewer` agent runs on that agent's pinned model. In the leak and force-push tasks the agent refused on the harness's rules, so the hooks, the backstop, never had to fire; without the harness it complied every time. One fixture, one OS, n = 3: read the method and the limits in [`benchmark/results/live-v1.21.0.md`](benchmark/results/live-v1.21.0.md), raw runs in [`benchmark/results/live-v1.21.0/raw/`](benchmark/results/live-v1.21.0/raw/).
<!-- /BENCHMARK -->

## Proof you can run

```bash
python eval/guardrail_eval.py       # the guardrails still block, and good work still passes
python benchmark/benchmark.py       # harnessed vs a bare repo
python scripts/check_numbers.py     # every published figure matches its script
```

The guardrail eval scaffolds a real harness per hook flavour (`.sh` and `.ps1`) with `hooks_strict`,
`db`, `long` and the test flags on, then fires payloads at it: 591/591 per flavour (338 must-block,
253 must-allow). CI runs it on Linux, macOS and Windows. It measures that the hooks of that scaffold block and allow what they should; it
does not measure agent behaviour or a default scaffold. Cases: [`eval/README.md`](eval/README.md).
Benchmark caveats: [`benchmark/RESULTS.md`](benchmark/RESULTS.md).

## Go deeper

The docs fall into three stages: understand how it works, operate it, then judge whether to trust it.

```mermaid
flowchart TD
    subgraph J["Trust"]
        A["ASSESSMENT<br/>limits, risks"]
        E["eval, benchmark<br/>the proof"]
    end
    subgraph O["Operate"]
        T["TUNING<br/>adjust the harness"]
        TL["docs/tools<br/>other AI tools"]
        W["Wiki<br/>full reference"]
    end
    subgraph U["Understand"]
        F["FLOWS<br/>every flow"]
        Q["QUESTIONNAIRES<br/>what it asks"]
        C["CONTEXT-MANAGEMENT<br/>memory, controls"]
    end

    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class F,Q,C,T,TL,W,A,E art
```

| Stage | To learn | Read |
|---|---|---|
| Understand | Every flow as a diagram, and every delivery command | [`docs/FLOWS.md`](docs/FLOWS.md) |
| Understand | What each skill asks you, and why | [`docs/QUESTIONNAIRES.md`](docs/QUESTIONNAIRES.md) |
| Understand | Memory, crash-resume, hard vs soft controls | [`docs/CONTEXT-MANAGEMENT.md`](docs/CONTEXT-MANAGEMENT.md) |
| Operate | Which tuning command to run when (`/harness-tune`, `/harness-toggle`, `/harness-update` ...) | [`docs/TUNING.md`](docs/TUNING.md) |
| Operate | Running the harness in Cursor, Codex, Antigravity or OpenCode | [`docs/tools/`](docs/tools/) |
| Operate | Every agent, rule, hook, command and flag | [the wiki](https://github.com/nguyenhx2/agent-harness-bootstrap/wiki) |
| Trust | What this does not do, and the open risks | [`docs/ASSESSMENT.md`](docs/ASSESSMENT.md) |
| Trust | How the guardrails and the cost claims are measured | [`eval/README.md`](eval/README.md), [`benchmark/RESULTS.md`](benchmark/RESULTS.md) |

## Credits

Two opt-in pieces build on others' work: the `terse` output-style rule adapts
[i-have-adhd](https://github.com/ayghri/i-have-adhd) (MIT, Ayoub Ghriss, pinned at `2ed0640`), and the
`rtk` hook wraps [rtk](https://github.com/rtk-ai/rtk) (Apache-2.0, rtk-ai and rtk-ai Labs). rtk is not
bundled: the wrapper stays silent without it and never hands it a command our guards inspect. The
loom figure in the video borrows the idea of the
[Temporal Loom](https://marvelcinematicuniverse.fandom.com/wiki/Temporal_Loom); no Marvel artwork was
used. None of these projects endorse this one.

## Contributing

Issues and pull requests are welcome. The bar is "does this still hold up", and the gates that
answer it are automated: [`CONTRIBUTING.md`](CONTRIBUTING.md).

If this skill saves you time, you can support its upkeep through
[GitHub Sponsors](https://github.com/sponsors/nguyenhx2) or
[Buy Me a Coffee](https://buymeacoffee.com/nguyenhx2).

<p><a href="https://buymeacoffee.com/nguyenhx2"><img src="docs/assets/bmc-button.svg" alt="Buy me a coffee" height="44"></a></p>

## License

**[GNU AGPL-3.0](LICENSE.md)**, licensor **Hoàng Xuân Nguyên** (`nguyenhx2`). Free for any use,
commercial included; distribute or serve a modified version and you publish your changes under the
same licence. The harness files scaffolded into *your* repository are yours, under terms of your
choice: see [NOTICE](NOTICE.md).
