---
id: TASK-01
title: "Wire the login flow"
status: Active
owner: app-dev
priority: P0
phase: 1
depends_on: []
---

# TASK-01 Wire the login flow

A visitor signs in with an e-mail address and a password and lands on the page they came from.

## Scope

- the sign-in form and its error messages
- the redirect back to the page asked for
- nothing in `src/billing`

## Acceptance

- [x] a wrong password says so without naming which field was wrong
- [ ] `npm test -- login` is green
- [ ] the review gate signed off
