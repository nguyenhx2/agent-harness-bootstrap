---
paths:
  - {{SOURCE_GLOBS}}
---

# Performance, while writing

The reviewer's patterns and evidence rule are `.claude/review/performance-review.md`. While
writing:

- No query or remote call per item inside a loop: batch it, or load the relation with the list.
- Every list query and list endpoint has a limit, and concurrency over a list is bounded.
- Optimise only with a measurement or a structural argument (work that grows with the data).
