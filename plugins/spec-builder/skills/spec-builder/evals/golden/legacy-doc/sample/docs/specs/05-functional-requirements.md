---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | Staff open an RMA for a returned item | Must | staff |
| [FR-02](#fr-02) | A warehouse clerk marks an RMA received | Must | clerk |

## FR-01 Open an RMA {#fr-01}

**Priority**: Must
**Status**: Draft
**Actor**: staff

### Acceptance criteria

- [ ] AC-01.1 Given staff and a returned item, when they open an RMA, then it exists with the status Open.
- [ ] AC-01.2 Given staff and no item, when they open an RMA, then the form names the missing item and saves nothing.

## FR-02 Receive an RMA {#fr-02}

**Priority**: Must
**Status**: Draft
**Actor**: clerk

### Acceptance criteria

- [ ] AC-02.1 Given an Open RMA, when the clerk marks it received, then its status is Received.
- [ ] AC-02.2 Given a Received RMA, when the clerk marks it received again, then nothing changes and the clerk is told.
