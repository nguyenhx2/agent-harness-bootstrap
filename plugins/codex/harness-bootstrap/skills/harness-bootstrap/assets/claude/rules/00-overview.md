# Overview

Rules for {{PROJECT_NAME}}. Every agent and every change complies with this directory; the
principles are in `AGENTS.md`. A rule that needs another's content names the file; it does not
restate it.

Loaded only when a matching file is touched:
{{#IF_PURPOSE_CODE}}- code-quality.md - errors, one home per business rule, provenance.
{{/IF_PURPOSE_CODE}}- security-privacy.md - secrets, input boundaries, authorization.
- ip-compliance.md - dependency licences, provenance, attribution, ownership.
{{#IF_PURPOSE_CODE}}- performance.md - no per-item I/O, bounded lists, the evidence rule.
{{/IF_PURPOSE_CODE}}{{#IF_PURPOSE_CODE}}{{^IF_TEAM_PACK}}- ci.md - the pipeline, deploys and environment files.
{{/IF_TEAM_PACK}}{{/IF_PURPOSE_CODE}}{{#IF_TESTS}}- testing.md - what earns a test, mocking, when to run what.
{{/IF_TESTS}}{{#IF_DB}}- data-model.md - schema and migration discipline.
{{/IF_DB}}{{#IF_UI}}- frontend.md - UI conventions.
{{/IF_UI}}- docs-workflow.md - where docs live and when they change.
- model-tiers.md - seat tier to model, the swap procedure, provider residency and retention, the
  deny list as the control.
