# Workflow changes for slices S0 and S1

Slices S0 and S1 did not edit `.github/`; another stream owns the workflows. This file lists what
those workflows need now that `tools/harness-view` is a workspace with a desktop app. Apply it, then
delete this file.

Checked against the workflows on `dev/v2.0.0` after the v1.24.0 review fixes landed (the `scope`
job, the `rust` job, `cargo audit`). Item 2 is the urgent one: as they stand, the workflows run
only the CLI crate's tests and none of `hv-core`'s.

## 1. Paths that moved (S0)

| File | Today | Change to |
|---|---|---|
| `.github/codeql/javascript.yml` `paths-ignore` | `tools/harness-view/vendor` | `tools/harness-view/crates/hv-cli/vendor` (and fix the comment's `vendor/README.md` path) |
| `.github/workflows/codeql.yml` line 63, comment | `tools/harness-view/src/ui.js` | `tools/harness-view/crates/hv-cli/src/ui.js` |
| `.github/codeql/javascript.yml` line 5, comment | `tools/harness-view/src/ui.js` | the same |

`scripts/check_js.py` already reads the new paths (commit 170610c).

These still work unchanged, and were checked:

- `release.yml` (about line 237), `grep -m1 '^version = ' tools/harness-view/Cargo.toml`: the root
  manifest's `[workspace.package]` has `version = "1.23.0"` as its first `version = ` line.
- `release.yml` (about line 249), `cargo build --release --locked --target ...` in `tools/harness-view`:
  `default-members = ["crates/hv-cli"]`, so it builds the CLI only, as before. The binary path
  `tools/harness-view/target/<target>/release/harness-view[.exe]` is unchanged (a workspace keeps
  one `target/` at its root). Slice F1 adds `-p harness-view-app`.
- `release.yml` (about line 285) reads `^license = "..."` from the same root manifest:
  `[workspace.package]` has `license = "AGPL-3.0-only"`, and `hv-cli/build.rs` still gets it
  as `CARGO_PKG_LICENSE` through `license.workspace = true`.
- `release.yml` (about line 307) copies `README.md` and `SCHEMA.md` from `tools/harness-view/`; both are
  still there. F1 should add `THIRD-PARTY.md` to every archive.
- `release.yml`'s native smoke step copies `tools/harness-view/tests/fixture`, which did not move.
- `scripts/ci_scope.py` now globs `crates/*/src`, `crates/*/tests` and `crates/*/build.rs`, and
  resolves a `../` literal against the crate that holds it (fixed in the merge commit; its
  self-test went red on the moved tree first, and goes red again if the crate-root resolution is
  removed).
- `scripts/check_graph_parity.py` runs `cargo run -- scan` in `tools/harness-view`: `cargo run`
  picks the default member, the CLI.

## 2. The `rust` job in `eval.yml`, and `release.yml`'s test gate (S0 and S1)

Both run `cargo test --locked` in `tools/harness-view`. In a workspace with
`default-members = ["crates/hv-cli"]` that tests the CLI crate only: `hv-core`'s unit and
integration tests (scan, toggle, journal, watch, agentedit, snapshot) and the app are skipped.
Change both to name the packages, and run the `rust` job on all three systems:

```yaml
  rust:
    name: harness-view (${{ matrix.os }})
    needs: scope
    if: needs.scope.outputs.rust == 'true' || needs.scope.outputs.parity == 'true'
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, windows-latest, macos-latest]
    steps:
      # ...checkout, setup-python, rust-toolchain as today...
      - name: Libraries the window needs (Linux)
        if: runner.os == 'Linux' && needs.scope.outputs.rust == 'true'
        run: |
          sudo apt-get update
          sudo apt-get install -y --no-install-recommends \
            libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
            libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev xvfb
      - uses: actions/cache@<pinned sha>
        with:
          path: |
            ~/.cargo/registry
            ~/.cargo/git
            tools/harness-view/target
          key: hv-${{ runner.os }}-${{ hashFiles('tools/harness-view/Cargo.lock') }}
      - name: Core and CLI tests (golden files included)
        if: needs.scope.outputs.rust == 'true'
        working-directory: tools/harness-view
        run: cargo test -p hv-core -p harness-view --locked
      - name: App tests and smoke test
        if: needs.scope.outputs.rust == 'true' && runner.os != 'Linux'
        working-directory: tools/harness-view
        run: cargo test -p harness-view-app --locked
      - name: App tests and smoke test (virtual display)
        if: needs.scope.outputs.rust == 'true' && runner.os == 'Linux'
        working-directory: tools/harness-view
        run: xvfb-run -a cargo test -p harness-view-app --locked
      - name: Lints
        if: needs.scope.outputs.rust == 'true'
        working-directory: tools/harness-view
        run: cargo clippy --workspace --all-targets --locked
      # cargo audit and the parity gate: keep them on ubuntu-latest only
      # (`if: runner.os == 'Linux' && ...`); both read files, not the platform.
```

`release.yml`'s gate (about line 113) becomes `cargo test -p hv-core -p harness-view --locked`
until F1 adds the app to the release build; F1 then adds the apt line and `-p harness-view-app`.

Notes:

- No GTK: `rfd` is built with `default-features = false, features = ["xdg-portal"]`, so the
  folder picker talks to the desktop portal over D-Bus and links no GTK.
- The smoke test runs only in debug builds (the dev variables are compiled out of release), which
  is what `cargo test` builds.
- Every test runs in a sandbox (`HV_HOME`, `CLAUDE_CONFIG_DIR`, `HARNESS_VIEW_NO_UPDATE` set by
  `hv_core::testkit::Sandbox`); no extra environment is needed in CI.
- `cargo audit` on the workspace lock (606 crates) exits 0 with 7 "unmaintained" warnings, no
  vulnerability: bincode, chrono, pin-utils, ttf-parser, zbus_names, zvariant, zvariant_derive.
  All but chrono come in through Slint and rfd. chrono is declared for the activity slices and
  not yet used; C3 should prefer `std::time` or `time` and drop it.
- Clippy: `hv-core` has 18 warnings carried over from 1.23 (doc-list indentation in `refs.rs` and
  `toggle.rs`, one `contains()` in `scan.rs`). Add `-- -D warnings` once those are fixed.

## 3. Gates in `eval.yml`'s existing Python job (S0 and #87)

```yaml
      - name: Release validator self-test
        run: python scripts/validate_release.py --self-test
      - name: Translation catalogues match the source
        run: |
          python scripts/check_i18n.py --self-test
          python scripts/check_i18n.py --allow-untranslated
```

`python scripts/validate_release.py` (no version, about line 86) stays as it is: without a version it
does not run the translation gate.

## 4. `release.yml` (#87)

`validate_release.py <version>` (about line 100) now also runs `check_i18n` strict: a tag fails while any
Japanese entry is untranslated or fuzzy. Today that is 99 untranslated entries, so
`validate_release.py 1.23.0` is red on this branch until slice F2 translates the catalogue. That is
intended (ADR 0003): a 2.0 binary must not show English in the Japanese UI.

## 5. Scope

`ci_scope.py` already sends every `tools/harness-view/*` change (except its top-level `*.md`) to
the `rust` job, and reads the crate's `../` literals to add the files it includes from outside.
`scripts/check_i18n.py` falls under `scripts/*` (gates job only); if the i18n step goes into the
gates job as in item 3, nothing more is needed.
