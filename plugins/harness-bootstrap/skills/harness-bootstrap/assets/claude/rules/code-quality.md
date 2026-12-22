---
paths:
  - {{SOURCE_GLOBS}}
---

# Code quality, while writing

The reviewer's checklist (what a finding is, the severity model, the smells, the output contract)
is `.claude/review/code-quality-review.md`. While writing:

- Never swallow an error: no empty `catch`, `except: pass`, or log-and-return-null.
- One home per business rule: import a formula, never copy it into a second module.
- Read configuration in one module, not through the environment all over the code.
- Write code, do not recall it: a recognisable block from another project or a pasted snippet is
  named with its source in the task file. Licence headers stay (ip-compliance.md).
