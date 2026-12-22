# plugins/ is generated

Nothing in this tree is written by hand. `python scripts/build_plugins.py` copies the two skills
(`harness-bootstrap/`, `spec-builder/`) here, once per client layout, and
`python scripts/build_plugins.py --check` fails CI when a file differs from what the skills imply.

Edit the skill, then rebuild. A change made here is overwritten by the next build and is reported
as drift before that.

- `harness-bootstrap/`, `spec-builder/` - Agent Plugins layout (Cursor and the other clients that
  read the root `plugin.json`).
- `codex/` - Codex layout, which cannot carry the root `plugin.json`.
