# Overview

Rules for {{PROJECT_NAME}}. Every agent and every change complies with this directory; the
principles are in `AGENTS.md`. A rule that needs another's content names the file; it does not
restate it.

Loaded only when a matching file is touched:
{{#IF_PURPOSE_CODE}}- code-quality.md - the severity model and what counts as a finding.
{{/IF_PURPOSE_CODE}}- security-privacy.md - vulnerability classes, secrets, standards anchoring.
- ip-compliance.md - dependency licences, provenance, attribution, ownership.
{{#IF_PURPOSE_CODE}}- performance.md - performance patterns and the evidence rule.
{{/IF_PURPOSE_CODE}}{{#IF_TESTS}}- testing.md - what earns a test, mocking, when to run what.
{{/IF_TESTS}}{{#IF_DB}}- data-model.md - schema and migration discipline.
{{/IF_DB}}{{#IF_UI}}- frontend.md - UI conventions.
{{/IF_UI}}- docs-workflow.md - where docs live and when they change.
- model-tiers.md - seat tier to model, the swap procedure, provider residency and retention, the
  deny list as the control.
