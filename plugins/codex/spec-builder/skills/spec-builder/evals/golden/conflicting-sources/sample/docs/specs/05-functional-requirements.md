---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | A customer returns an item inside the return window | Must | customer |

## FR-01 Return an item {#fr-01}

**Priority**: Must
**Status**: Draft
**Actor**: customer

The length of the window is open: see OI-01.

### Acceptance criteria

- [ ] AC-01.1 Given an item inside the return window, when the customer requests a return, then the return is accepted.
- [ ] AC-01.2 Given an item outside the return window, when the customer requests a return, then it is refused and the window is shown.
