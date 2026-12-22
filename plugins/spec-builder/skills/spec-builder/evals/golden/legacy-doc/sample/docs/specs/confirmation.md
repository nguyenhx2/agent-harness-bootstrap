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
| [FR-01](05-functional-requirements.md#fr-01) | Staff open an RMA for a returned item | Must | AC-01.1 Given staff and a returned item, when they open an RMA, then it exists with the status Open.<br>AC-01.2 Given staff and no item, when they open an RMA, then the form names the missing item and saves nothing. | - |  |  |
| [FR-02](05-functional-requirements.md#fr-02) | A warehouse clerk marks an RMA received | Must | AC-02.1 Given an Open RMA, when the clerk marks it received, then its status is Received.<br>AC-02.2 Given a Received RMA, when the clerk marks it received again, then nothing changes and the clerk is told. | - |  |  |

## Open questions

| ID | Question | Blocks | Owner | Needed by | Answer |
|---|---|---|---|---|---|
| OI-01 | The legacy document lists fax confirmation as REMOVED in 2019; what replaced it? | - | PO | before build |  |

## Assumptions to confirm

| ID | Assumption | Impact if false | Owner | Confirmed | Comment |
|---|---|---|---|---|---|
| AS-01 | RMA stands for return merchandise authorisation | the glossary term is wrong | PO |  |  |
