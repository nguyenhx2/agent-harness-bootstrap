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
| [FR-01](05-functional-requirements.md#fr-01) | A customer places an order | Must | AC-01.1 Given a customer with items in the cart, when they place the order, then the order exists as Placed.<br>AC-01.2 Given an empty cart, when the customer places the order, then nothing is created and the customer is told. | - |  |  |

## Open questions

| ID | Question | Blocks | Owner | Needed by | Answer |
|---|---|---|---|---|---|
| OI-01 | The former PM interview was retracted; do customers need to edit an order after it ships? | - | PO | before build |  |

## Assumptions to confirm

None.

Withdrawn or superseded, not for confirmation: FR-02 (Withdrawn)
