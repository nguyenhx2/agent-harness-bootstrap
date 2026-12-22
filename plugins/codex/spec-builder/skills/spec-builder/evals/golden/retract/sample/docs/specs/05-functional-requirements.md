---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | A customer places an order | Must | customer |
| [FR-02](#fr-02) | A customer edits an order after it ships | Must | customer |

## FR-01 Place an order {#fr-01}

**Priority**: Must
**Status**: Confirmed
**Actor**: customer

### Acceptance criteria

- [ ] AC-01.1 Given a customer with items in the cart, when they place the order, then the order exists as Placed.
- [ ] AC-01.2 Given an empty cart, when the customer places the order, then nothing is created and the customer is told.

## FR-02 Edit a shipped order {#fr-02}

**Priority**: Must
**Status**: Withdrawn
**Actor**: customer

Withdrawn: the only source, the former PM interview, was retracted.

### Acceptance criteria

- [ ] AC-02.1 Given a shipped order, when the customer edits it, then the edit is accepted.
- [ ] AC-02.2 Given a placed order, when the customer edits it, then the edit is accepted.
