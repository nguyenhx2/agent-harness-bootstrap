---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | A requester files a purchase request | Must | requester |
| [FR-02](#fr-02) | An approver approves or rejects a request; a rejection needs a reason | Must | approver |
| [FR-03](#fr-03) | The requester is told the outcome | Should | requester |
| [FR-04](#fr-04) | A request over 1000 euro needs a second approval | Must | approver |

## FR-01 File a request {#fr-01}

**Priority**: Must
**Status**: Draft
**Actor**: requester

### Acceptance criteria

- [ ] AC-01.1 Given a requester, when they submit an item and an amount, then a pending request exists.
- [ ] AC-01.2 Given a requester, when they submit no amount, then the form names the amount field and saves nothing.

## FR-02 Decide a request {#fr-02}

**Priority**: Must
**Status**: Draft
**Actor**: approver

### Acceptance criteria

- [ ] AC-02.1 Given a pending request, when the approver rejects it with a reason, then its status is Rejected.
- [ ] AC-02.2 Given a pending request, when the approver rejects it with no reason, then the rejection is refused.

## FR-03 Tell the requester {#fr-03}

**Priority**: Should
**Status**: Draft
**Actor**: requester

### Acceptance criteria

- [ ] AC-03.1 Given a decided request, when the decision is saved, then the requester sees the outcome in their list.
- [ ] AC-03.2 Given a pending request, when the requester opens the list, then no outcome is shown.

## FR-04 Second approval over 1000 euro {#fr-04}

**Priority**: Must
**Status**: Draft
**Actor**: approver

### Acceptance criteria

- [ ] AC-04.1 Given a request over 1000 euro, when the first approver approves it, then it stays pending for a second approver.
- [ ] AC-04.2 Given a request of 1000 euro or less, when the first approver approves it, then it is Approved.
