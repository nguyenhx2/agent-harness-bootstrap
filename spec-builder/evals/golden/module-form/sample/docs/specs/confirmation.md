---
title: "Confirmation sheet"
description: "One page to confirm the spec. Generated from it by spec-check.py."
tags: [specs, confirmation]
---

<!-- spec-check: generated, lang=en. Regenerate with `python .claude/scripts/spec-check.py --write`; never edit a spec cell here. -->

# Confirmation sheet

Read each requirement and its acceptance criteria, then write **yes**, **no** or **change** in Decision, with a comment for anything but yes. Answer the open questions and confirm the assumptions below. Only the Decision, Comment, Answer and Confirmed columns are yours: every other cell is rewritten from the spec.

## Requirements

| ID | Requirement | Priority | Acceptance criteria | Open issues | Decision | Comment |
|---|---|---|---|---|---|---|
| [FR-BLG-01](modules/billing/05-functional-requirements.md#fr-blg-01) | An invoice is issued when an order ships | Must | AC-BLG-01.1 Given a shipped order, when shipping is recorded, then one invoice exists for that order.<br>AC-BLG-01.2 Given an order that is not shipped, when the invoice job runs, then no invoice is issued. | - |  |  |
| [FR-BLG-02](modules/billing/05-functional-requirements.md#fr-blg-02) | A reminder is sent when an invoice is 7 days overdue | Should | AC-BLG-02.1 Given an invoice 7 days overdue, when the nightly job runs, then one reminder is sent.<br>AC-BLG-02.2 Given an invoice 6 days overdue, when the nightly job runs, then no reminder is sent. | OI-BLG-01 |  |  |

## Open questions

| ID | Question | Blocks | Owner | Needed by | Answer |
|---|---|---|---|---|---|
| OI-BLG-01 | Is the 7 days counted in calendar or business days? | [FR-BLG-02](05-functional-requirements.md#fr-blg-02) | PO | before build |  |

## Assumptions to confirm

None.
