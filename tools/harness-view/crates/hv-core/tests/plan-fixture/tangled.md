---
title: "Master plan - tangled"
---

# Master plan

| Phase | Goal | Status |
|-------|------|--------|
| 1 | Sign-in works end to end, behind the review gate | Active |
| 2 | Billing | Planned |
| 3 | Nothing is planned for it yet | Planned |

## Task index

| Task | Title | Owner | Deps | Priority | Phase | Status |
|------|-------|-------|------|----------|-------|--------|
| TASK-01 | Wire the login flow | app-dev | - | P0 | 1 | Active |
| TASK-02 | Session store with a 30-minute idle timeout | app-dev+code-reviewer | 01,03 | P1 | 1 | Active |
| TASK-03 | Billing provider adapter | app-dev | TASK-02 | P2 | 2 | Blocked |

<!-- Rows added later. Markdown ends the table at this comment. -->

| TASK-04 | Invoices as PDF | app-dev | TASK-01..TASK-03 | P2 | 2 | Planned |
| TASK-05 | Refunds | app-dev | TASK-99, the reviewer pass | P2 | 2 | Planned |
| TASK-06 | The old payment page | app-dev | - | P2 | 2 | Superseded |
| TASK-07 | Clean up | - | 7 | - | - | Done |

## Streams

| Stream | Task | Status |
|--------|------|--------|
| Money | TASK-03 (+04) | Done + deployed |
| Docs | TASK-08 | Active |
