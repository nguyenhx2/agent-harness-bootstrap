# Questionnaires

**English** · [日本語](QUESTIONNAIRES.ja.md)

What each skill asks you, and why, so you know the questions before they arrive. Full source:
[`intake.md`](../harness-bootstrap/reference/intake.md) for `harness-bootstrap`;
[`elicitation.md`](../spec-builder/reference/elicitation.md) and
[`SKILL.md`](../spec-builder/SKILL.md) for `spec-builder`.

One rule governs both: **what can be inferred is inferred; a decision, a priority or a policy is
always asked.** If nobody knows the answer, the gap is recorded as an open issue with an owner,
never filled with a plausible guess.

## `harness-bootstrap` intake

Codebase analysis runs first. Each question is then answered one of three ways:

```mermaid
flowchart LR
    Q(["A question"]) --> A{"Analysis<br/>answered it?"}
    A -->|"yes"| CF["Confirm in<br/>the plan echo"]
    A -->|"no"| K{"Closed<br/>choice?"}
    K -->|"yes"| AQ["AskUserQuestion"]
    K -->|"no"| CH["Free-text chat"]

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    class Q,A,K mod
    class CF,AQ,CH hum
```

- **Confirm**: the analysis found the answer with strong evidence. It is not asked; it appears as a
  row in the plan echo, where one word corrects it.
- **AskUserQuestion**: a closed choice. At most 4 options, the evidence-backed one first and labelled
  "(Recommended)", its description quoting the evidence.
- **Chat**: a name, a number or a policy position with no safe default.

Every question is asked in the language you wrote in. Flag names and agent-facing files stay
English.

### The order of the interview

```mermaid
%%{init: {"flowchart": {"rankSpacing": 30, "nodeSpacing": 20}}}%%
flowchart LR
    AN["Analysis"] --> C1["Call 1"]
    C1 --> C2["Call 2"]
    C2 -.-> C3["Call 3"]
    C3 -.-> CH["Chat"]
    C2 -.->|"GitHub + pr_cli"| SY["12a · GitHub Projects"] --> CH
    C2 -.->|"code repo"| GT["12b · Pipeline and gates"] -.-> CH
    C2 --> CH
    CH --> PL{"Plan OK?"}
    PL -->|"no"| C1
    PL -->|"yes"| SC["Scaffold"]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    class AN mod
    class C1,C2,C3,SY,GT,CH,PL hum
    class SC det
```

The closed choices are one questionnaire of **at most two `AskUserQuestion` calls**, plus a third
only for gaps. Free text (identity, commit identity, governance) stays in chat.

| Call | Questions |
|---|---|
| 1 - the shape | Purpose, team shape (Lean / Split review / Long-running / Team pack), hook strictness, verification appetite |
| 2 - policy | Deployment rights, methodology (DDD / TDD / both / Lightweight), skills to wire, effort profile |
| 3 - only if needed | What detection could not settle: DB seats, data sensitivity, optional add-ons |

**Purpose (Q0) opens Call 1 because it gates the rest.** Pick one or more of Code, Research,
Strategy and Documentation. Without Code, the stack, testing, methodology and database questions
are skipped and no code-only flag is set; the scaffolder refuses one that slips through. A non-code
repo's whole questionnaire is six questions.

#### Pipeline and gates (12b)

Asked in code repositories only, with "No" first and recommended: *"Generate this repo's pipeline
gates? Lint, format, typecheck, tests, a secret scan and SAST, each proven to fail on a planted
defect before it counts as installed."*

| Answer | What is installed |
|---|---|
| No (default) | Nothing: no gate file, no script, no workflow |
| Gates in CI (offered with GitHub or GitLab) | `.claude/gates.json`, its runner, `/gates`, and `.github/workflows/gates.yml` or `.gitlab-ci.yml` with a weekly run that re-proves every gate (on GitLab, you add the pipeline schedule) |
| Gates as local commands only | The gate file, the runner and `/gates`, with no workflow |

Unless the answer is No, two follow-ups come next. **Stacks** (the detected ones are ticked):
TypeScript or JavaScript, Python, Go, Rust; you confirm each stack's folder and, for TypeScript and
Python, the install command. Any other stack gets the secret scan and SAST only. **Manual deploy
workflow** (GitHub with a deploy command, default No): a job that only a person can start, behind the
`production` environment.

An existing pipeline file is reported `CONFLICT` and never overwritten. The scaffold ends by proving
the gates: one that cannot be made to fail stops the run, and one whose tool is not installed on
this machine is reported as skipped. Presets and limits:
[`gate-presets.md`](../harness-bootstrap/reference/gate-presets.md).

### Express intake

"Use defaults" takes the confirmed finding or the recommended option for everything that has one,
and prints the assumed values as one table to confirm. Four things are never defaulted:

- project identity (Q1);
- deployment rights (half of Q18);
- Batch G, audit scope;
- Batch H, governance.

Q12a (GitHub Projects sync) and Q12b (pipeline and gates) default to No: express intake never turns
either on.

### The batches

The questions are numbered Q1-Q27 in `intake.md`, grouped into batches:

| Batch | Asks | Why it matters |
|---|---|---|
| A - identity | Name, domain, docs language, whether specs exist, target AI tools | Sets the vocabulary of every file. No specs means a handoff to `spec-builder`, carrying the purpose flags. The target-tools answer is recorded (a `target_*` flag for each of Cursor, Codex, Antigravity and OpenCode; in OpenCode nothing blocks a call), so `/harness-update` re-ports without asking again |
| B - stack | Language and framework, DB and ORM, integrations and their fallback, product locales, authorization and tenancy, environments, dev OS | Decides which rules load, the `db` flag, and whether the Windows or POSIX hooks fire |
| C - git and CI | Platform and CLI, commit identity, bots with merge rights, default branch, commit scopes | Feeds `guard-main-commit` and the PR/MR wording. An unflagged auto-merge bot bypasses the review gate |
| D - quality and safety | Team shape, testing, methodology, data sensitivity and compliance regime, effort profile, history detail, operations posture, deploy rights | Sets roster size, whether `/test` ships (and `qa-test`, with the team pack), guardrail strictness, and whether deploy sits in `deny` or `ask` |
| E - DB operations | DB seats, seed policy, the real destructive DB command | Turns the reset command into a `permissions.deny` entry instead of a guess |
| F - branding | Brand assets, icon policy, accessibility target | Feeds `rules/frontend.md` |
| G - audit mode | Repos in scope, standards, scanner strategy | Bounds a read-only control plane. Never express |
| H - governance | Model per data class, residency, dependency licences, gated actions and the incident path | Positions only the organisation can hold. Always asked in chat, never defaulted |

## `spec-builder` elicitation

These are business-analyst questions. The model infers the *structure* from what you brought (an
idea, a transcript, a PRD, a codebase) and asks only for *decisions*.

```mermaid
%%{init: {"flowchart": {"rankSpacing": 30, "nodeSpacing": 20}}}%%
flowchart TD
    subgraph ASK["1 - Elicit"]
        direction LR
        S["Read sources"] --> E["Ask batches"]
        E --> SU["Pick sections"]
        SU --> G{"FR list OK?"}
        G -->|"no"| E
    end
    subgraph WRITE["2 - Write"]
        direction LR
        SC["Scaffold"] --> F["Fill in order"]
        F --> CK["spec-check.py"]
        CK --> CS(["Confirm sheet"])
    end
    ASK -->|"yes"| WRITE
    style ASK fill:transparent,stroke:#888
    style WRITE fill:transparent,stroke:#888

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class S,E,F mod
    class SU,G hum
    class SC,CK det
    class CS art
```

- **An unreadable source becomes an open issue** (`OI-nn`) naming the file and the fix.
- **Questions come in batches** of at most 4 per `AskUserQuestion` call, grouped so one person can
  answer a batch in one sitting.
- **Nothing is asked twice.** Each question and how it was settled (answered, assumed or open) is
  recorded in `docs/specs/.elicitation.json`, read before the first question of any later run;
  `spec-check.py --elicitation` prints answers against assumptions. A later source that contradicts
  an answer is raised as a conflict.
- **The setup batch** picks the output language, the optional sections the material justifies, and
  the standards profile. The choice is written to `docs/specs/.sections.json`, and the scaffolder
  refuses to run without it.
- **One gate before writing**: the FR list with proposed MoSCoW priorities, the roles and the open
  issues so far.
- **The confirmation sheet** lists every open issue, assumption, Partial/No feasibility verdict and
  proposed NFR target, so a product owner can correct what was assumed.

| Batch | Asks | Why it matters |
|---|---|---|
| Scope | Purpose, must-have features, non-goals, output language | Becomes the draft FR list. A wrong list costs every later section |
| People | User groups, roles, authorization model and tenancy, who decides and signs off | Role names can be inferred; permission scope (Own/Team/All) and any break-glass path cannot |
| Data and systems | Entities, retention and deletion, volumes, integrations and their fallback, identity provider, locales, legacy cutover | Feeds the data dictionary (08) and integration NFRs (09). A guessed volume is a hidden design decision |
| Constraints | Named security and compliance regime, deadlines, budget, stack limits | Section 07's security NFRs are never "TBD"; an unknown one becomes an owned open issue |

**Express elicitation compresses the pacing, never the content.** Draft 01-05 before opening the
next batch, merge batches the source already answers, or take a labelled shallow first pass.
Priorities, NFR targets, security posture and volumes are asked at every pace.
