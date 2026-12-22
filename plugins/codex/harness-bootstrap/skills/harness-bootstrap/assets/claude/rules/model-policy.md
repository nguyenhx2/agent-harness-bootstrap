# Model policy

Which model may see which data.

## Data classification

Every task carries the classification of the highest-classified data it touches - source, fixtures,
logs, screenshots, pasted excerpts, tool output. Classify BEFORE dispatch.

| Class | What it is | May be processed by |
|---|---|---|
| Public | Already published, or publishable today with no approval: open-source code, public docs, marketing copy | {{MODEL_PUBLIC}} |
| Internal | Not secret, but not ours to publish: private source, internal designs, ticket text, non-sensitive telemetry | {{MODEL_INTERNAL}} |
| Confidential | Damaging if disclosed: unreleased product work, contracts, pricing, security findings, customer names, anything under NDA | {{MODEL_CONFIDENTIAL}} |
| Restricted | Regulated or existential: production PII, health or payment data, credentials, key material, {{PII_OR_DATA}} | {{MODEL_RESTRICTED}} |

- **Unclassified means Confidential** until someone classifies it. Too high wastes a little
  money; too low is a disclosure.
- **Restricted data does not cross the organisation's boundary.** Not to a hosted API, not to a
  reviewer agent, not "just to summarise the schema".
- **A blank cell is a STOP, not a default.** If no approved or self-hosted model exists for a class,
  the work is not delegated to an agent; it goes to a human.
- An agent that cannot tell which class its input is in stops and asks.

**Classification beats tier.** A task whose class does not permit a seat's model is re-routed or
not delegated. Seat-to-model mapping and swaps are in `model-tiers.md`.

- A prompt, a session log or a transcript inherits the class of the highest-classified data it
  touched: reference the file rather than pasting the record. Secrets and key material go to no
  model at any tier, self-hosted included (agent-guardrails.md).

Provider residency and retention are in `model-tiers.md`.
