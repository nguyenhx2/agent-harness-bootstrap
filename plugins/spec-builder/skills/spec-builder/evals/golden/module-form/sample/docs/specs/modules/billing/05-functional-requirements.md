---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-BLG-01](#fr-blg-01) | An invoice is issued when an order ships | Must | system |
| [FR-BLG-02](#fr-blg-02) | A reminder is sent when an invoice is 7 days overdue | Should | system |

## FR-BLG-01 Issue an invoice {#fr-blg-01}

**Priority**: Must
**Status**: Draft
**Actor**: system

### Acceptance criteria

- [ ] AC-BLG-01.1 Given a shipped order, when shipping is recorded, then one invoice exists for that order.
- [ ] AC-BLG-01.2 Given an order that is not shipped, when the invoice job runs, then no invoice is issued.

## FR-BLG-02 Send a reminder {#fr-blg-02}

**Priority**: Should
**Status**: Draft
**Actor**: system

### Acceptance criteria

- [ ] AC-BLG-02.1 Given an invoice 7 days overdue, when the nightly job runs, then one reminder is sent.
- [ ] AC-BLG-02.2 Given an invoice 6 days overdue, when the nightly job runs, then no reminder is sent.
