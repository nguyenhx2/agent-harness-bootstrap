---
title: "Assumptions and constraints"
---

## Assumptions

| ID | Assumption | Why we are assuming it | Impact if false | Owner | Confirmed |
|----|-----------|------------------------|-----------------|-------|-----------|
| AS-01 | Priorities are proposed from the sentence, not received | nobody ranked the two requirements | the Must/Should split changes | PO | No |
| AS-02 | Technicians use the phone browser, not a native app | the sentence says phone, not app | FR-01 needs a native camera API | PO | No |

## Open issues

| ID | Question | Blocks | Owner | Needed by | Status |
|----|----------|--------|-------|-----------|--------|
| OI-01 {#oi-01} | Which regime binds defect photos (they may show people or sites)? | [FR-01](05-functional-requirements.md#fr-01) | PO | before build | Open |
| OI-02 {#oi-02} | How many technicians and how many defects a day? | [FR-02](05-functional-requirements.md#fr-02) | PO | before build | Open |
