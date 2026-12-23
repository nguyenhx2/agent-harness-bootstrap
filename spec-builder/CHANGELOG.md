# Changelog

All notable changes to the `spec-builder` skill are documented here.

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning: [SemVer](https://semver.org/).
This skill is released together with `harness-bootstrap` under one repo version - see
[`docs/RELEASING.md`](../docs/RELEASING.md).

## [2.2.0] - 2026-12-24

### Fixed

- **`spec-check.py` reads a task id with a letter, such as `TASK-048b`** (#118). It took it for `TASK-048`.

### Changed

- The diagrams of `reference/ba-standards.md` have the colours of the other documents (#121).

## [2.1.0] - 2026-12-23

No change to the skill. The version moves with the Harness View release.

## [2.0.2] - 2026-12-23

No change to the skill: it registers no hook. The version moves with the `harness-bootstrap` release.

## [2.0.1] - 2026-12-23

No change to the skill. The version moves with the Harness View release.

## [2.0.0] - 2026-12-22

The version moves with the repo release. The skill follows the leaner `harness-bootstrap` roster.

### Added

- **`.claude/harness.json`,** shared with `harness-bootstrap`: an unedited file is updated on a re-run,
  and only an edited one can be a `CONFLICT`. Commit it. A skill older than the one that wrote it
  refuses to run.

### Changed

- **`--recover` keeps what you changed after the crash,** with the earlier version beside it as
  `<name>.orig`. It refuses a journal that names a path outside the repository or in `.git`.
- **The handoff and the BA standards describe a module map and a spec check,** not dev agents and
  `spec-guardian`. Dev agents apply only where the harness opted into `team_pack`.
- **`/spec-ingest` updates the `AGENTS.md` routing row** of a changed requirement, and the dev
  agent's list only where there is one.

### Upgrading from 1.x

- Nothing to do for existing specs. There is no breaking change in this skill; see the
  `harness-bootstrap` changelog for the roster.

## [1.25.0] - 2026-12-22

### Added

- **`spec-check.py --impact REF`** lists the requirements, criteria, tasks and tests a spec change
  reaches; `/spec-ingest` and `/spec-retract` use it.
- **`spec-check.py --evidence`** checks each done task of a confirmed requirement against its
  acceptance criteria. Opt-in.
- **`spec-check.py --write --html`** writes a standalone confirmation form, in Japanese with
  `--lang ja`; `--replies FILE` folds the answers back into `confirmation.md`.
- **Warnings for vague wording and for an NFR target nobody can measure.** They never fail a run.
- **Ten golden eval cases** with expected facts and a stdlib scorer, `evals/golden_eval.py`.

### Changed

- **Answers are recorded in `docs/specs/.elicitation.json`** and read first on a re-run, so a question
  already settled is not asked again.
- **Independent sections may be written in parallel** after the requirements are confirmed; 05, 07 and
  12 stay in the main session.
- **`index.json` carries a content hash per requirement.**
- **An unreadable source comes with the install command** for the reader it needs.

## [1.24.0] - 2026-12-22

### Added

- **`scaffold.py --recover`** restores every file from the journal after a run that was killed
  part-way.

### Changed

- **The scaffold engine is shared with `harness-bootstrap`**, generated from one source so the two
  scaffolders cannot drift.

### Fixed

- **A failed or interrupted scaffold left a partly written spec set.** Every move is journaled and
  rolled back on any error, Ctrl-C included; an original that cannot be restored is kept and named.
- **A blank workbook, an empty table or a deck of picture-only slides counted as extracted text**
  because the reader's own `=== sheet ===` headings passed the emptiness check, and replaced earlier
  evidence. Such a source is refused now.

## [1.23.0] - 2026-10-29

No functional change. The version moves with the repo release, which changes the default routing
of the harness `harness-bootstrap` generates.

## [1.22.1] - 2026-10-23

### Added

- `.claude-plugin/plugin.json` and `.claude-plugin/icon.png`, so the skill folder is a complete
  plugin for the Claude plugin directory. Both are generated (`build_plugins.py`, `make_icons.py`).
- `README.md` / `README.ja.md`: what the plugin does, how to install it as a plugin or through
  `npx skills add`, and what it runs, sends and fetches.

## [1.22.0] - 2026-10-16

No functional change. The version moves with the repo release, which changes how harness-view
scores a harness; see the harness-view changelog.

## [1.21.2] - 2026-10-14

No functional change. The version moves with the repo release, a re-audit of the harness's
guards; see the harness-bootstrap changelog.

## [1.21.1] - 2026-10-14

No functional change. The version moves with the repo release, which changes only the intro
video, the video page and the landing page.

## [1.21.0] - 2026-10-14

### Changed

- **`SKILL.md` 18,993 -> 10,350 bytes**, with detail moved to the references loaded at the step
  that needs them; a typical read path is 54,001 -> 37,280 bytes.

## [1.20.1] - 2026-10-14

No functional change. The version moves with `harness-bootstrap`.

## [1.20.0] - 2026-10-14

### Added

- **A confirmation sheet and a machine index.** `spec-check.py --write` regenerates
  `docs/specs/confirmation.md` (yes / no / change per requirement) and `docs/specs/index.json`, which agents read instead of whole documents.
- **`spec-check.py` validates the contract:** unique IDs, criteria in Given/When/Then or
  "Done when" form, owned open issues, and a sheet and index that match the spec.
- **A light contract for research, strategy and docs repos** (README, 05, 11, 13), and
  `reference/agentic-loop.md`, which maps each harness tier to the spec ceremony it needs.

### Changed

- The description is 1,009 -> 792 characters, says when to use it first, and names what it is not
  for. `evals/trigger-cases.md` covers six trigger-case types.

### Fixed

- Template 12 cited an FR-03 that did not exist, and module copies left business-rule IDs bare, so
  they collided across modules.

## [1.19.3] - 2026-10-13

No functional change. The version moves with `harness-bootstrap`.

## [1.19.2] - 2026-10-13

### Changed

- **Licence: PolyForm Noncommercial 1.0.0 to [AGPL-3.0-only](../LICENSE.md).** Any use is now
  free, commercial included; distributing or serving a modified version means publishing the source
  of the changes. A section 7 permission in [NOTICE](../NOTICE.md) keeps the harness scaffolded into
  your repository yours, outside the AGPL.

## [1.19.1] - 2026-08-24

No functional change. The version moves with `harness-bootstrap`.

## [1.19.0] - 2026-08-24

No functional change. The version moves with `harness-bootstrap`.

## [1.18.2] - 2026-08-21

No functional change. The version moves with `harness-bootstrap`.

## [1.18.1] - 2026-08-21

### Fixed

- The published count of optional spec sections is **8**, not 9, and it is now derived from
  `assets/manifest.json` rather than remembered. A section is optional exactly when its entry
  carries a `when` flag; the core six plus the folder README are unconditional.

## [1.18.0] - 2026-08-21

No functional change in this release. The version moves with `harness-bootstrap`: the two skills
always share one number.

## [1.17.0] - 2026-08-20

### Fixed

- No change in this skill. Released with the repo 1.17.0 plugin-commands and viewer-editing work.

## [1.16.0] - 2026-08-20

### Fixed

- No change in this skill. Released with the repo 1.16.0 landing-page rebuild.

## [1.15.1] - 2026-08-20

### Fixed

- The Codex packaging of this skill is now verified against the real client: `codex plugin add spec-builder@agent-harness-bootstrap` installs it and the skill lands in the plugin cache. Three manifest defects found and fixed; see the root CHANGELOG.

## [1.15.0] - 2026-08-20

### Added

- Ships as an Agent Plugins 1.1.0 package under `plugins/spec-builder/`, so it installs in
  Cursor, Codex, VS Code, Copilot and Kiro as well as Claude Code. The package is generated
  from this skill by `scripts/build_plugins.py` and CI fails when the two drift apart.

## [1.14.1] - 2026-08-20

### Fixed

- No functional change in this skill. Released with the repo 1.14.1 to keep the versions in
  step.

## [1.14.0] - 2026-08-20

### Added

- **Section selection is a recorded decision.** `scaffold.py` refuses to write any section
  without `docs/specs/.sections.json` naming what was selected, what was excluded, and a
  reason per decision. The questionnaire existed since v1.8.0 as prose; a real run skipped it.
- **Source routing, distilled from the docs-to-knowledge skill.** `route_sources.py` decides
  per source how it is read (native / anydoc / markitdown / vision / read / unreadable), with
  a reason per decision; `ingest.py` executes the plan for pdf, docx, xlsx, pptx, text and
  images. A scanned PDF (under 80 chars/page) routes to vision instead of silently reading as
  almost nothing. A source nothing installed can read becomes an `OI-nn` in section 11 - the
  never-invent rule extended down to the file-reading layer.
- **The module axis.** `--module CODE:folder` (repeatable) places module-owned sections (05,
  07, 08, 09, 10) under `docs/specs/modules/<folder>/`, cross-cutting ones at the root.
  Module copies arrive pre-seeded: sample IDs carry the module code, links to root sections
  point two levels up. `/spec-ingest` and `/spec-retract` handle both shapes and refuse a new
  requirement that names no module in a module-form repo. The flat form stays valid forever.

### Changed

- `writing-rules.md` documents the module segment (2-4 uppercase, first a letter) and forbids
  bare IDs inside a module folder, because the flat traceability graph silently merges bare
  collisions across modules.

## [1.13.0] - 2026-08-19

### Fixed

- No functional change in this skill. Released with `harness-bootstrap` 1.13.0 to keep the versions
  in step.

## [1.12.1] - 2026-08-16

### Fixed

- No functional change in this skill. Released with `harness-bootstrap` 1.12.1 to keep the versions
  in step.

## [1.12.0] - 2026-08-16

### Fixed

- The scaffolder validates flags and honours the disabled ledger, so a typo no longer drops a
  section silently and a command the user disabled is no longer resurrected.

## [1.11.1] - 2026-08-16

### Changed

- Released alongside the `harness-view` tool. No changes to this skill.

## [1.11.0] - 2026-08-16

### Changed

- Released alongside the `harness-view` tool, which gained the harness assessment described in the
  repo changelog. No changes to this skill.

## [1.10.0] - 2026-08-16

### Changed

- Released alongside the `harness-view` tool, which received the viewer overhaul described in the
  repo changelog. No changes to this skill.

## [1.9.0] - 2026-08-15

### Changed

- Documentation only for this skill: `/spec-ingest` and `/spec-retract` gained full reference
  sections with worked examples, what they write, and what they refuse to do.

## [1.8.2] - 2026-08-15

### Fixed

- Released alongside `harness-bootstrap`. No changes to this skill.

## [1.8.1] - 2026-08-14

### Fixed

- Published figure correction: the presentation deck still showed the previous guardrail-eval
  result. No change to the skill itself.

## [1.8.0] - 2026-08-14

### Added

- A design-system section (`14-design-system.md`) with stable IDs for design tokens (`DT-nn`) and
  components (`DS-nn`), a source-of-truth link for the design file, and a mapping to the usability
  requirements. It cross-references the wireframe section in both directions when both are selected.
- A folder form for any section that outgrows one file: `05-functional-requirements/` with an index
  plus one file per requirement, anchors preserved. The threshold and the migration rule are written
  down rather than left to taste.
- A routing table for input material: an idea, a transcript, a pile of legacy documents, or an
  existing partial spec each get a named handling path with the reason it was chosen.

### Changed

- Sections are selected, not always generated. A core set (index, overview, glossary, functional
  requirements, non-functional requirements, assumptions and open issues, revision history) is
  always written; the other sections are chosen from what the input material actually contains. A
  project with no user interface no longer receives a wireframe section to repurpose.
- The questionnaire asks for the output language, which sections to build, and whether you want the
  full standards synthesis or a lighter profile, in batched questions that skip anything you already
  answered.
- Cross-section links are conditional, so a smaller selection produces no dead links and no table
  columns that cannot be filled.
- The quality gate checks the sections you selected rather than asserting a fixed file count.
- The reference documentation states each rule once. The identifier scheme, the never-invent
  rationale, and the standards table each have a single home now, with pointers from everywhere else.

### Fixed

- `/spec-ingest` described unknowns as blank cells, which the writing rules and the quality gate both
  reject; it now names the required unknown-with-open-issue form. Its section mapping for business
  rules pointed at the wrong section.
- The identifier scanner missed sub-categorized non-functional requirements (`NFR-SEC-01`) and
  assumptions (`AS-01`), so those never appeared in the traceability graph.
- The scaffolder's help text described the sibling skill rather than this one.

## [1.7.0] - 2026-08-06

No functional changes to this skill. Version bumped to stay in step with `harness-bootstrap`, which
this skill is always released alongside.

## [1.6.0] - 2026-08-04

### Added

- Living-spec commands: `/spec-ingest` folds a new source into an existing spec set (diffed,
  versioned, rippled to dependent agent files), and `/spec-retract` traces and withdraws a bad
  source or claim, converting affected sections into open issues and blocking affected tasks with a
  `human_gate`.
- Specs now feed the docs knowledge graph: `/docs-graph` (in `harness-bootstrap`) maps ID
  traceability across the 13 sections and exports it as an interactive `specs-graph.html`.

## [1.5.0] - 2026-08-04

### Changed

- Now invokes `harness-bootstrap` through the Skill tool with prefilled variables, replacing a
  prose handoff between the two skills.

## [1.4.0] - 2026-08-04

### Fixed

- Ten audit fixes: a complete ID-prefix table, a verifiable quality gate, a re-run procedure for
  existing specs, and the section-12 seeding claim corrected to manual (it was not automatic).
