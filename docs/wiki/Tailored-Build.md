# Tailored Build

**English** · [[日本語|Tailored-Build-ja]]

`spec-builder` ends with a contract. `harness-bootstrap` begins with a codebase. **The step between
them is where the team gets decided**, and most agent kits do not have that step at all.

## The problem it answers

The usual agent kit ships everything - every agent, a hundred skills, every rule and hook -
installed before anyone has read the codebase. That costs more than it looks:

- **You pay context for all of it, in every session.** A rule that matches no file in your repo is
  a tax on every request.
- **Agents end up with no owner.** An agent nobody routes work to is a name that makes the routing
  table harder to read.
- **The advice goes generic.** Guidance true in any repository is rarely specific enough to act on
  in yours.
- **Nothing is visibly load-bearing.** When everything is installed, nobody can safely remove
  anything.

Completeness gets mistaken for fit. Only fit is worth paying for.

## What decides what

The roster comes from evidence and nothing else: what the contract says must be built, what the
codebase analysis found, and the answers only you can give.

```mermaid
flowchart LR
    C[/"Codebase analysis"/]
    S[/"The contract"/]
    A["Your answers"]
    B["Roster and flags"]
    SE[/"Agents"/]
    RU[/"Path-scoped rules"/]
    SK[/"Skill shortlist"/]

    C --> B
    S --> B
    A --> B
    B --> SE
    B --> RU
    B --> SK

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class B mod
    class A hum
    class C,S,SE,RU,SK art
```

| Decided from | What it decides |
|---|---|
| The modules that actually exist | One row each in the routing table, and a short `CLAUDE.md`. With the opt-in team pack, one dev agent each, scoped to real paths. No module, no agent. |
| The repo's purpose | Code, research, strategy or docs, in any combination. A code repo gets one read-only `reviewer`, a research repo gets `researcher` and `checker`, a docs repo `writer` and `checker`, and none of them gets a test suite or a code review gate. |
| The contract and your answers | Which of the 18 agents are installed. A run installs **1 to 17 of the 18 agents**, never all of them by default. |
| The manifests in your repo | Which skills are proposed. You choose from that shortlist. |
| The paths that exist | Which rules are path-scoped, which keeps most rule content out of the default session. |

## The numbers are measured, not claimed

The leanest answers give 1 agent: a code repo gets the read-only `reviewer`. The team pack, databases,
tests, a long-lived project and every other purpose together give 17.

`scripts/check_numbers.py` computes that range with the **scaffolder's own selection function**,
over every combination of the flags that gate an agent, so it cannot drift from a real run. Change
which agents are gated and every place that quotes the range, this page included, fails until it is
updated.

## Discovery and wiring are two problems

```mermaid
flowchart TD
    M[/"Your manifests"/]
    P["Propose a shortlist"]
    U{"You pick"}
    N["/new-skill"]
    W["/skill-wire to an agent"]
    G[/"Graph node"/]

    M --> P --> U
    U -->|"a fit"| W
    U -->|"nothing fits"| N --> W
    W --> G

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class P,N,W mod
    class U hum
    class M,G art
```

- **Skill Discovery** - you cannot choose from a catalogue you have never read. It reads this
  project's manifests (Python, Ruby, .NET, Java and Kotlin, JavaScript, monorepo markers), works out
  the stack, and only then proposes. Marketplaces are a source, not an authority. Nothing installs
  unless you pick it.
- **`/new-skill`** - when nothing fits a recurring workflow, it first decides whether the workflow
  earns a project skill at all (refusing is normal), then scaffolds one and lints it with
  `skill-check.py`.
- **`/skill-wire`** - installed is not reachable. It connects a skill to the agent or command that
  will use it and records that as a node in the graph, not a convention in a document.

Because the wire is a node, Harness View shows which skills are wired and which merely sit on
disk, and `assess` reports the difference as a finding.

## It is checkable

An agent nobody owns, a skill nobody is told to use and a rule that matches no file are all costs.
`harness-view assess` names all three:

```bash
harness-view assess .
```

"Tailored" is a word anyone can put in a README. *One to seventeen of eighteen, and a finding when
an agent has no module* is something you can check.

## See also

- [[Flag Reference]] - what each answer turns on
- [[Agent Reference]] - the agents and when each is installed
- [[Harness View]] - the scoring engine
