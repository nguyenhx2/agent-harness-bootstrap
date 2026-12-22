---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | A technician logs a defect with a description and a photo | Must | technician |
| [FR-02](#fr-02) | A technician sees the defects they logged | Should | technician |

## FR-01 Log a defect {#fr-01}

**Priority**: Must
**Status**: Draft
**Actor**: technician

### Acceptance criteria

- [ ] AC-01.1 Given a technician on the defect form, when they submit a description and one photo, then the defect is saved and listed.
- [ ] AC-01.2 Given a technician on the defect form, when they submit with no photo, then the form names the missing photo and saves nothing.

## FR-02 List my defects {#fr-02}

**Priority**: Should
**Status**: Draft
**Actor**: technician

### Acceptance criteria

- [ ] AC-02.1 Done when the list shows every defect the technician logged, newest first.
- [ ] AC-02.2 Given a defect logged by another technician, when this technician opens the list, then it is not shown.
