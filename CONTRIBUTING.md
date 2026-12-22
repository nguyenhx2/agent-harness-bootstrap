# Contributing

Thanks for looking at this repo. It generates a harness other people's AI agents run inside, so the
bar is "does this still hold up" rather than "does it compile" - the checks below exist to answer
that automatically, so you do not have to remember it by hand.

## Dev setup

Everything here runs on stdlib **Python 3.13** (`py -3.13` on Windows, `python3` elsewhere) - no
`pip install` needed to run a gate. Some gates also run an external tool as a subprocess:
`check_mermaid.py` (npx, so it needs Node on PATH), `check_js.py` (node), `check_shell.py`
(shellcheck) and `check_ps.py` (PSScriptAnalyzer). Without the tool
the gate prints a SKIP on your machine and fails in CI. Clone the repo and you can run every other
gate immediately:

```bash
git clone https://github.com/nguyenhx2/agent-harness-bootstrap.git
cd agent-harness-bootstrap
py -3.13 eval/guardrail_eval.py
```

## The four gates before any PR

All four must exit 0. Run them from the repo root, in this order:

```bash
py -3.13 scripts/check_numbers.py                    # figures in the docs match reality
py -3.13 scripts/check_mermaid.py                    # every mermaid block actually renders
py -3.13 eval/guardrail_eval.py                       # the guardrails still block what they must
py -3.13 harness-bootstrap/scripts/port.py --self-test  # the Cursor/Codex adapter still enforces
```

- **`check_numbers.py`** scans every `.md` file in the repo for figures (agent/rule/hook/command
  counts, byte reductions, the guardrail score) and compares them against numbers it derives fresh
  from `benchmark/benchmark.py` and the assets directory. A number nobody checks drifts silently -
  this is how the repo's own "no invented numbers" rule gets enforced instead of just stated.
- **`check_mermaid.py`** renders every ` ```mermaid ` block with the same engine GitHub uses. GitHub's
  "Unable to render rich display" names neither the file nor the line, so this is the only way to
  find a broken diagram before a reader does.
- **`eval/guardrail_eval.py`** scaffolds a real harness and fires known-bad payloads at it - reading
  `.env`, committing to `main`, editing an Accepted ADR, spawning an off-roster agent - and checks
  every one is blocked. It is the proof, not a claim, that the safety floor does not depend on the
  model.
- **`port.py --self-test`** proves the Cursor/Codex hook adapter blocks the same payloads the native
  Claude Code hooks do, not just that it renders the files.

CI runs more than these four, and each is stdlib Python you can run locally: `check_workflows.py
--require` (no `${{ }}` expression inside a `run:` block, only a tag push may publish),
`release_notes.py --check` (the notes stay short and plain), `check_release_assets.py --self-test` (a
release holds the files of `release_files.py` and no other), `check_tools_table.py` (the table of what each AI tool
reads agrees with the porter and `docs/tools/`), `check_sections.py`, `check_media.py` (renders pinned in `video/RENDERED.json`),
`check_gh_sync_absent.py` and `check_ci_absent.py` (a harness scaffolded without `gh_sync` or `ci`
carries none of it), `check_gates_prove.py` (every generated CI gate goes red on its planted defect;
a stack whose tools you do not have is a named SKIP), `check_integration.py` (every scaffold
combination hangs together), `check_roster.py` (a lean roster keeps every folded seat's duties, and an
upgrade of a harness built by the real 1.25.0, frozen by `freeze_baseline.py`, keeps its seats and edits), `check_js.py`, `check_svg.py`, `check_id_table.py`, `check_spec_cli.py`,
`build_wiki.py`, `make_icons.py --check`, `build_plugins.py --check` (the generated `plugins/` tree
and the shared scaffold engine copies match their sources) and `validate_release.py`. It also runs
spec-builder's checks (`spec-builder/evals/golden_eval.py`, `spec-builder/evals/test_spec_check.py`)
and the `--self-test` of `ci_scope.py`, `spec-check.py`, `route_sources.py`, `docs-graph.py`,
`gates.py` and `gh-sync.py`. `scripts/measure_context.py` prints what a generated
harness loads at session start; its figures are gated by `check_numbers.py`.

The hooks also run on the oldest shells they claim: CI proves them on bash 3.2, on Windows
PowerShell 5.1, through the mixed-OS launcher and from a path with non-ASCII characters. A change
to a `.sh` hook must not use bash 4 features, and a `.ps1` hook must not use PowerShell 7 syntax.

## No em-dashes

Plain hyphens (`-`) only, everywhere in this repo - docs, commit messages, generated assets, release
notes. It is a small thing that is trivial to get consistently right, so it is checked by convention
rather than tooling: if you see one, fix it.

## `README.ja.md` mirrors `README.md`

Same headings, same section order, same tables, same links - Japanese prose. If you change one, change
the other in the same PR. A README that only exists in one language is a broken promise to half the
badge row.

## Editing assets

Everything under `harness-bootstrap/assets/` and `spec-builder/assets/` is a template the scaffolder
renders into a target repo, so it follows stricter conventions than ordinary prose:

- **Conditional markers are UPPERCASE**, wrapping the block they gate:
  `{{#IF_TDD}} ... {{/IF_TDD}}` for "include when the flag is on", `{{^IF_TDD}} ... {{/IF_TDD}}` for
  "include when it is off". The flag name after `IF_` matches a flag in `manifest.json`.
- **Flags themselves are lowercase** in `vars.json` and `manifest.json` - `tdd`, `ddd`, `ui`, `db`,
  `ai`, `audit`, `deploy_ask`, and exactly one of `windows` / `posix`. The marker is
  `{{#IF_TDD}}`, the flag that satisfies it is `"tdd"`.
- **Assets stay byte-stable.** No timestamps, run IDs, or anything else that changes between two
  otherwise-identical scaffolds - these land in a system prompt and a run ID there cold-misses the
  prompt cache forever.
- **Some files are generated, and a hand edit is drift.** `harness-bootstrap/commands/*.md` (the plugin
  flavour of each slash command) is rendered from `harness-bootstrap/assets/claude/commands/*.md`, and
  `harness-bootstrap/scripts/scaffold_engine.py` and `spec-builder/scripts/scaffold_engine.py` are
  copies of `shared/scaffold_engine.py`. Edit the source, run `py -3.13 scripts/build_plugins.py`,
  and commit the result; `build_plugins.py --check` fails on any difference.
- Use `{{PY}}` for the Python command in a command or rule template, never a bare `python`: the
  scaffolder fills it with the interpreter it found running.
- The scaffolder never overwrites a file that differs from what it would generate; it reports
  `CONFLICT` instead. Do not add logic to your asset that depends on this behavior changing.

## How counts cascade

Change an asset that adds or removes an agent, rule, hook, or command, and the numbers quoted in
`README.md`, `README.ja.md`, and `CHANGELOG.md` are now wrong until someone updates them. You do not
have to hunt for every mention by hand: run `py -3.13 scripts/check_numbers.py` and it lists every
file and line whose figure disagrees with the assets directory, with the value it expects. Fix the
doc (or the code, if the doc turns out to be right) until the script is clean.

The same script also guards the MEDIA: `presentation/index.html`, the landing pages and the intro
video's scripts bake the counts and the eval badge, and they drifted on every release until they entered the scan. Two rules
follow. **One**: when skill content changes, the presentation and intro videos are part of the
change - a repo hook (`.claude/hooks/media-sync-reminder.sh`) reminds the session, and
`check_numbers.py` fails the build on baked-count drift, but wording, diagrams, and slide claims
only a read can verify. **Two**: a re-render of the clips (`bash video/intro/render.sh`; commit the files with `video/RENDERED.json`)
follows any change to `video/intro/SCRIPT.md` or `SCRIPT.ja.md` - the rendered artifact carries the
numbers a viewer actually sees, and `scripts/check_media.py` fails until it is re-rendered.

## Releasing

Concise standard, one page: [`docs/RELEASING.md`](docs/RELEASING.md). Semver, the artifact build, the
note format, and the checklist before a tag goes out.
