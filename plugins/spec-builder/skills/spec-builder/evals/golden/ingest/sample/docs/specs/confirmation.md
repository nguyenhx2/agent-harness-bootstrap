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
| [FR-01](05-functional-requirements.md#fr-01) | A customer places an order | Must | AC-01.1 Given items in the cart, when the customer places the order, then the order exists as Placed.<br>AC-01.2 Given an empty cart, when the customer places the order, then nothing is created. | - |  |  |
| [FR-02](05-functional-requirements.md#fr-02) | A customer sees their orders | Should | AC-02.1 Done when the list shows every order the customer placed.<br>AC-02.2 Given another customer's order, when this customer opens the list, then it is not shown. | - |  |  |
| [FR-03](05-functional-requirements.md#fr-03) | A customer prints the order confirmation | Could | AC-03.1 Given a placed order, when the customer chooses print, then a printable confirmation opens.<br>AC-03.2 Given an order that does not exist, when the customer opens its print URL, then access is denied. | - |  |  |

## Open questions

None.

## Assumptions to confirm

| ID | Assumption | Impact if false | Owner | Confirmed | Comment |
|---|---|---|---|---|---|
| AS-01 | Printing means the browser print dialog | a PDF export is needed | PO |  |  |
