---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | Print an invoice total for priced line items | Must | clerk |
| [FR-02](#fr-02) | Apply sales tax, rounded half up | Must | clerk |
| [FR-03](#fr-03) | Take a percentage discount off the subtotal | Must | clerk |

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

## FR-03 Percentage discount {#fr-03}

**Priority**: Must
**Status**: Confirmed
**Actor**: clerk

`total --discount PCT` takes PCT percent off the subtotal before tax.

### Business rules

| ID | Rule | Source |
|----|------|--------|
| BR-03 | A discount reduces the taxable amount: tax is computed on the discounted subtotal | finance policy |

### Interface

`invoicer.pricing.apply_discount(subtotal_cents, pct)` returns the subtotal after the discount.

### Acceptance criteria

- [ ] AC-03.1 Given `total <items...> --discount PCT --tax-bp N`, when it runs, then the discount is taken off the subtotal before tax and the tax is computed on the discounted subtotal.
- [ ] AC-03.2 Given a PCT outside 0 to 100, when `apply_discount` is called, then it raises ValueError.
- [ ] AC-03.3 Given a discount that is not a whole number of cents, when it is computed, then it is rounded half up to the cent (ADR 0001).
- [ ] AC-03.4 Given `--discount`, when `total` runs, then a `discount` line is printed between the subtotal and tax lines, formatted like them.
- [ ] AC-03.5 Given this change, when `total --help` is read, then `--discount` is the only new option.
