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
| [FR-01](05-functional-requirements.md#fr-01) | A customer downloads their invoice as a PDF | Must | AC-01.1 Given a customer with an issued invoice, when they choose download, then they receive a PDF of that invoice.<br>AC-01.2 Given a customer, when they request another customer's invoice, then access is denied. | - |  |  |

## Open questions

| ID | Question | Blocks | Owner | Needed by | Answer |
|---|---|---|---|---|---|
| OI-01 | scan-contract.pdf has no text layer and was not read; send a text export or run a vision read of its pages | - | PO | before build |  |

## Assumptions to confirm

None.
