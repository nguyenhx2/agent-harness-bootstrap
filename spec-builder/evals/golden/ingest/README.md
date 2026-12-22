# ingest

A new source folded into an existing spec: IDs appended never renumbered, one revision row per ingest.

The skill is run on `input/` and its `docs/specs/` is scored against `expect.json`.
`sample/` is a hand-checked output that already passes; CI scores it, a paid run scores a real one.
