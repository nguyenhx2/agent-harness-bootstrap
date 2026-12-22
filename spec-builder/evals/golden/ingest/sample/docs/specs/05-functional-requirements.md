---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | A customer places an order | Must | customer |
| [FR-02](#fr-02) | A customer sees their orders | Should | customer |
| [FR-03](#fr-03) | A customer prints the order confirmation | Could | customer |

## FR-01 Place an order {#fr-01}

**Priority**: Must
**Status**: Confirmed
**Actor**: customer

### Acceptance criteria

- [ ] AC-01.1 Given items in the cart, when the customer places the order, then the order exists as Placed.
- [ ] AC-01.2 Given an empty cart, when the customer places the order, then nothing is created.

## FR-02 List orders {#fr-02}

**Priority**: Should
**Status**: Confirmed
**Actor**: customer

### Acceptance criteria

- [ ] AC-02.1 Done when the list shows every order the customer placed.
- [ ] AC-02.2 Given another customer's order, when this customer opens the list, then it is not shown.

## FR-03 Print the confirmation {#fr-03}

**Priority**: Could
**Status**: Draft
**Actor**: customer

### Acceptance criteria

- [ ] AC-03.1 Given a placed order, when the customer chooses print, then a printable confirmation opens.
- [ ] AC-03.2 Given an order that does not exist, when the customer opens its print URL, then access is denied.
