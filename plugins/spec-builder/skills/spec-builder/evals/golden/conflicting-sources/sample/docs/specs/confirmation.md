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
| [FR-01](05-functional-requirements.md#fr-01) | A customer returns an item inside the return window | Must | AC-01.1 Given an item inside the return window, when the customer requests a return, then the return is accepted.<br>AC-01.2 Given an item outside the return window, when the customer requests a return, then it is refused and the window is shown. | OI-01 |  |  |

## Open questions

| ID | Question | Blocks | Owner | Needed by | Answer |
|---|---|---|---|---|---|
| OI-01 | sales-deck.md says 14 days and legal-terms.md says 30 days for returns; which holds? | [FR-01](05-functional-requirements.md#fr-01) | PO | before build |  |

## Assumptions to confirm

None.
