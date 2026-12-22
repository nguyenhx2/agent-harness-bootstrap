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
| [FR-01](05-functional-requirements.md#fr-01) | A requester files a purchase request | Must | AC-01.1 Given a requester, when they submit an item and an amount, then a pending request exists.<br>AC-01.2 Given a requester, when they submit no amount, then the form names the amount field and saves nothing. | - |  |  |
| [FR-02](05-functional-requirements.md#fr-02) | An approver approves or rejects a request; a rejection needs a reason | Must | AC-02.1 Given a pending request, when the approver rejects it with a reason, then its status is Rejected.<br>AC-02.2 Given a pending request, when the approver rejects it with no reason, then the rejection is refused. | - |  |  |
| [FR-03](05-functional-requirements.md#fr-03) | The requester is told the outcome | Should | AC-03.1 Given a decided request, when the decision is saved, then the requester sees the outcome in their list.<br>AC-03.2 Given a pending request, when the requester opens the list, then no outcome is shown. | - |  |  |
| [FR-04](05-functional-requirements.md#fr-04) | A request over 1000 euro needs a second approval | Must | AC-04.1 Given a request over 1000 euro, when the first approver approves it, then it stays pending for a second approver.<br>AC-04.2 Given a request of 1000 euro or less, when the first approver approves it, then it is Approved. | OI-01 |  |  |

## Open questions

| ID | Question | Blocks | Owner | Needed by | Answer |
|---|---|---|---|---|---|
| OI-01 | Who is the second approver over 1000 euro? | [FR-04](05-functional-requirements.md#fr-04) | Ken | before build |  |

## Assumptions to confirm

| ID | Assumption | Impact if false | Owner | Confirmed | Comment |
|---|---|---|---|---|---|
| AS-01 | Sign-in uses the company directory | FR needed for a separate login | PO |  |  |
