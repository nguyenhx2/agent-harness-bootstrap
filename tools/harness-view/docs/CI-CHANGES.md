# Workflow changes for slices S0 and S1

Slices S0 and S1 did not edit `.github/`; another stream owns the workflows. This file lists what
those workflows need now that `tools/harness-view` is a workspace with a desktop app. Apply it, then
delete this file.

Nothing in the workflows runs `cargo test` today. The changes below add that, and all of them are
needed before the app merges to `main`.

## 1. Paths that moved (S0)

| File | Today | Change to |
|---|---|---|
| `.github/codeql/javascript.yml` `paths-ignore` | `tools/harness-view/vendor` | `tools/harness-view/crates/hv-cli/vendor` (and fix the comment's `vendor/README.md` path) |
| `.github/workflows/codeql.yml` line 63, comment | `tools/harness-view/src/ui.js` | `tools/harness-view/crates/hv-cli/src/ui.js` |
| `.github/codeql/javascript.yml` line 5, comment | `tools/harness-view/src/ui.js` | the same |

`scripts/check_js.py` already reads the new paths (commit 170610c).

These still work unchanged, and were checked:

- `release.yml` line 197, `grep -m1 '^version = ' tools/harness-view/Cargo.toml`: the root
  manifest's `[workspace.package]` has `version = "1.23.0"` as its first `version = ` line.
- `release.yml` line 209, `cargo build --release --locked --target ...` in `tools/harness-view`:
  `default-members = ["crates/hv-cli"]`, so it builds the CLI only, as before. The binary path
  `tools/harness-view/target/<target>/release/harness-view[.exe]` is unchanged (a workspace keeps
  one `target/` at its root). Slice F1 adds `-p harness-view-app`.
- `release.yml` line 257 copies `README.md` and `SCHEMA.md` from `tools/harness-view/`; both are
  still there. F1 should add `THIRD-PARTY.md` to every archive.
- `scripts/check_graph_parity.py` runs `cargo run -- scan` in `tools/harness-view`: `cargo run`
  picks the default member, the CLI.

## 2. A Rust job in `eval.yml` (S0 acceptance: tests green on three systems)

```yaml
  harness-view:
    name: harness-view (${{ matrix.os }})
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, windows-latest, macos-latest]
    defaults:
      run:
        working-directory: tools/harness-view
    steps:
      - uses: actions/checkout@<pinned sha> # v5.1.0
      - name: Libraries the window needs (Linux)
        if: runner.os == 'Linux'
        run: |
          sudo apt-get update
          sudo apt-get install -y --no-install-recommends \
            libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
            libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
            xvfb
      - uses: actions/cache@<pinned sha>
        with:
          path: |
            ~/.cargo/registry
            ~/.cargo/git
            tools/harness-view/target
          key: hv-${{ runner.os }}-${{ hashFiles('tools/harness-view/Cargo.lock') }}
      - name: Core and CLI tests (golden files included)
        run: cargo test -p hv-core -p harness-view --locked
      - name: Lints
        run: cargo clippy --workspace --all-targets --locked
      - name: App tests and smoke test (Windows, macOS)
        if: runner.os != 'Linux'
        run: cargo test -p harness-view-app --locked
      - name: App tests and smoke test (Linux, virtual display)
        if: runner.os == 'Linux'
        run: xvfb-run -a cargo test -p harness-view-app --locked
```

Notes:

- No GTK: `rfd` is built with `default-features = false, features = ["xdg-portal"]`, so the
  folder picker talks to the desktop portal over D-Bus and links no GTK.
- The smoke test runs only in debug builds (the dev variables are compiled out of release), which
  is what `cargo test` builds.
- Every test runs in a sandbox (`HV_HOME`, `CLAUDE_CONFIG_DIR`, `HARNESS_VIEW_NO_UPDATE` set by
  `hv_core::testkit::Sandbox`); no extra environment is needed in CI.
- Clippy: `hv-core` has 18 warnings carried over from 1.23 (doc-list indentation in `refs.rs` and
  `toggle.rs`, one `contains()` in `scan.rs`). Add `-- -D warnings` only once the security-fix
  stream has landed and those are fixed.

## 3. Gates in `eval.yml`'s existing Python job (S0 and #87)

```yaml
      - name: Release validator self-test
        run: python scripts/validate_release.py --self-test
      - name: Translation catalogues match the source
        run: |
          python scripts/check_i18n.py --self-test
          python scripts/check_i18n.py --allow-untranslated
```

`python scripts/validate_release.py` (no version, line 79) stays as it is: without a version it
does not run the translation gate.

## 4. `release.yml` (#87)

`validate_release.py <version>` (line 65) now also runs `check_i18n` strict: a tag fails while any
Japanese entry is untranslated or fuzzy. Today that is 99 untranslated entries, so
`validate_release.py 1.23.0` is red on this branch until slice F2 translates the catalogue. That is
intended (ADR 0003): a 2.0 binary must not show English in the Japanese UI.

## 5. Path filters

If `eval.yml` gains `paths:` filters, the Rust job needs `tools/harness-view/**`,
`harness-bootstrap/assets/**` (included by `hv-core` with `include_str!`), and
`scripts/check_i18n.py`.
