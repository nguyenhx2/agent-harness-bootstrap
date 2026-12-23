# ADR 0009: Tests run in a sandbox, and every screen state has a preset

- Status: accepted
- Date: 2026-12-22

## Context

The app reads `~/.claude`, writes a data folder, replaces its own executable and runs scripts. A
test that touches the real ones is a test that damages the developer's machine. ccsk's lessons:
sandbox through environment variables, and give every page and dialog a dev preset from the start,
because a state that cannot be reached on demand cannot be screenshotted or reviewed. This
repository's own rule: a gate is not trusted until it has been seen to fail.

## Decision

1. **Sandbox variables, read in one place (`hv_core::paths`):**

   | Variable | Replaces |
   |---|---|
   | `HV_HOME` | the app's data folder (config, caches, update staging, bundled scripts, logs) |
   | `CLAUDE_CONFIG_DIR` | Claude Code's folder (`~/.claude`) |
   | `HARNESS_VIEW_NO_UPDATE` | nothing; it turns the update check off |

   Under `cfg(test)`, `paths::data_dir()` and `paths::claude_dir()` panic when the matching
   variable is unset. `hv_core::testkit::Sandbox` creates both in a temp folder and is the only way
   a test gets them.
2. **Dev variables, debug builds only (`cfg!(debug_assertions)`):**

   | Variable | Effect |
   |---|---|
   | `HV_DEV_PRESET=<page>[:<state>]` | open on that page in that state, for example `assess:empty`, `harness:trace`, `dialog:update-withdrawn` |
   | `HV_DEV_LANG`, `HV_DEV_THEME`, `HV_DEV_SIZE=<w>x<h>` | language, light or dark, window size |
   | `HV_DEV_BACKGROUND=1` | draw without showing a window |
   | `HV_DEV_SNAPSHOT=<file.png>` | write the window to that file, then exit |
   | `HV_DEV_RESIZE=<idle ms>,<w>x<h>,...` | give the window each size in turn and print what every change cost (ADR 0016) |

   A release build made with `--features dev` reads them too. It exists to measure with the
   optimisation a user gets, and is never shipped: the release workflow builds without the feature.

   Each page module registers its presets in one table, and a test fails when a page has none for
   its loading, empty, normal and error states. A preset fills the page's view model from fixture
   data; it never reads the real machine.
3. **Layers:**
   - `hv-core` unit and fixture tests: everything, without a window. The existing 1.x tests move
     here unchanged.
   - Golden files (ADR 0008) for the byte-stable outputs, and golden coordinates for layout.
   - `hv-app` has no logic to unit-test. It gets one smoke test per system in CI: start with
     `HV_DEV_BACKGROUND`, a preset and `HV_DEV_SNAPSHOT`, and require an image of the asked size
     that is not one flat colour.
   - Screenshots for the docs are taken through the same presets, in English and Japanese at 1440,
     1024 and 375 px, and recorded in `docs/assets/CAPTURED.json`.
4. **Gates prove they fire.** The i18n gate, the update verifier, the operation allow-list and the
   scan performance budget each ship a self-test or a mutation case that fails when the detector
   is disabled: an injected untranslated id; a manifest with a flipped byte, a wrong key, a
   downgrade, a withdrawn version, a wrong digest, an archive with an extra entry; an unknown
   operation id; a scan forced through the slow path.
5. **Network.** No test opens a socket. The update client takes a `Fetch` trait; tests give it a
   folder.
6. **Self-update tests** run against a copy of the binaries in the sandbox, never the build output.
7. **Performance budget (H26b).** On a generated harness of a fixed large size, in a release build,
   a cold scan and a warm rescan after one changed file each have a time budget that CI enforces.
   The numbers live in one place, the test file, and are set from a measured baseline.

## Consequences

- `cargo test -p hv-core` is the everyday loop and needs neither Slint nor a display.
- A page cannot be merged without presets, so it can always be reviewed from a picture.
- Linux CI needs a virtual display for the smoke test; that is the only display-bound test.
- The dev variables do nothing in a release build, so they are not an attack surface.

## Note (slice S1, 2026-12-22): how the sandbox is enforced

The panic rule covers `cfg(test)` and the `testkit` feature of `hv-core`. Integration tests of
`hv-core` and every test of `hv-app` enable that feature through a dev-dependency, so a test in any
crate that reaches `paths::data_dir()` or `paths::claude_dir()` outside a `Sandbox` stops. Because
the environment is process-wide, sandboxes are serialised by a lock; a test holds one for its
whole run. The golden files are compared on a copy of each fixture as its committed LF bytes: the
graph records file sizes, and a Windows `core.autocrlf` checkout would otherwise give different
bytes on different systems.
