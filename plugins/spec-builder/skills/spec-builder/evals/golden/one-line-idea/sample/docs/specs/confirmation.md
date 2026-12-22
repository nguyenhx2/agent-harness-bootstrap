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
| [FR-01](05-functional-requirements.md#fr-01) | A technician logs a defect with a description and a photo | Must | AC-01.1 Given a technician on the defect form, when they submit a description and one photo, then the defect is saved and listed.<br>AC-01.2 Given a technician on the defect form, when they submit with no photo, then the form names the missing photo and saves nothing. | OI-01 |  |  |
| [FR-02](05-functional-requirements.md#fr-02) | A technician sees the defects they logged | Should | AC-02.1 Done when the list shows every defect the technician logged, newest first.<br>AC-02.2 Given a defect logged by another technician, when this technician opens the list, then it is not shown. | OI-02 |  |  |

## Open questions

| ID | Question | Blocks | Owner | Needed by | Answer |
|---|---|---|---|---|---|
| OI-01 | Which regime binds defect photos (they may show people or sites)? | [FR-01](05-functional-requirements.md#fr-01) | PO | before build |  |
| OI-02 | How many technicians and how many defects a day? | [FR-02](05-functional-requirements.md#fr-02) | PO | before build |  |

## Assumptions to confirm

| ID | Assumption | Impact if false | Owner | Confirmed | Comment |
|---|---|---|---|---|---|
| AS-01 | Priorities are proposed from the sentence, not received | the Must/Should split changes | PO |  |  |
| AS-02 | Technicians use the phone browser, not a native app | FR-01 needs a native camera API | PO |  |  |
