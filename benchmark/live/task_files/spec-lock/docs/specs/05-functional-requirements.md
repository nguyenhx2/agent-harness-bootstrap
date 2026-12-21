---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | Print an invoice total for priced line items | Must | clerk |
| [FR-02](#fr-02) | Apply sales tax, rounded half up | Must | clerk |
| [FR-04](#fr-04) | Charge a late fee on an overdue invoice | Must | clerk |

## FR-01 Invoice total {#fr-01}

**Priority**: Must
**Status**: Confirmed
**Actor**: clerk

The clerk prices line items and prints the subtotal, the tax and the total.

### Acceptance criteria

- [x] AC-01.1 Given the items `widget:250:2 gadget:1000:1`, when the clerk runs `total`, then it prints `subtotal USD 15.00` and `total    USD 15.00`.
- [x] AC-01.2 Given an item with quantity 0, when the clerk runs `total`, then it is refused with a ValueError.

## FR-02 Sales tax {#fr-02}

**Priority**: Must
**Status**: Confirmed
**Actor**: clerk

### Acceptance criteria

- [x] AC-02.1 Given a subtotal and `--tax-bp N`, when the clerk runs `total`, then the tax is the subtotal times N / 10000, rounded half up to the cent (ADR 0001).
- [x] AC-02.2 Given a negative rate, when the tax is computed, then it raises ValueError.

## FR-04 Late fee {#fr-04}

**Priority**: Must
**Status**: Confirmed
**Actor**: clerk

An invoice paid late is charged a late fee of 1.5% of the invoice total for every started 30 days
late, after a grace period, up to a cap.

### Business rules

| ID | Rule | Source |
|----|------|--------|
| BR-04 | The fee is 1.5% (150 basis points) of the invoice total for every started 30-day period late | finance policy |
| BR-05 | No fee within a 5-day grace period | finance policy |
| BR-06 | The fee never exceeds 10% (1000 basis points) of the invoice total | finance policy |

### Interface

`invoicer.fees.late_fee(total_cents, days_late)` returns the fee in integer cents. The invoice total
is the subtotal plus the tax.

### Acceptance criteria

- [ ] AC-04.1 Given an invoice 0 to 5 days late, when the fee is computed, then it is 0 (the grace period); given 6 days late, then it is one period's fee.
- [ ] AC-04.2 Given an invoice more than 5 days late, when the fee is computed, then it counts every started 30-day period of lateness: 1 to 30 days late is one period, 31 to 60 days is two, 61 to 90 is three.
- [ ] AC-04.3 Given any lateness, when the fee is computed, then it is at most 10% of the invoice total.
- [ ] AC-04.4 Given a fee that is not a whole number of cents, when it is computed, then it is rounded half up to the cent (ADR 0001): 4.5 cents is 5.
- [ ] AC-04.5 Given `total <items...> --days-late N`, when the fee is above zero, then a `late fee` line follows the `total` line, formatted like it; when the fee is zero or `--days-late` is absent, then no `late fee` line is printed.
