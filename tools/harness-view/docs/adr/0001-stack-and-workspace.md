# ADR 0001: Rust 2024 + Slint on a Cargo workspace with a shared core crate

- Status: accepted
- Date: 2026-12-22
- Issue: #86. Decision record: #54.

## Context

harness-view 1.x is one crate: a scanner, an assessor and a local web server whose page is several
thousand lines of HTML and JavaScript. Installing, updating, running scripts and watching live
activity are things a page served on localhost does badly: each needs a new mutating HTTP route.
The maintainer decided (#54) to rewrite the viewer as a native desktop app on the stack of ccsk
(Rust 2024, Slint 1.19), with no prototype step, and to keep a headless CLI for CI.

ccsk's own advice, after growing one very large `app.slint` and one very large app source file, is
to split from day one.

## Decision

1. `tools/harness-view/` becomes a Cargo workspace with one version (`[workspace.package] version`)
   and three shipped crates:

   | Crate (package) | Kind | Depends on | Holds |
   |---|---|---|---|
   | `hv-core` | lib | serde_json, notify, sha2, ureq, minisign-verify, zip, flate2, tar, pulldown-cmark, chrono | everything that can be tested without a window |
   | `harness-view` (dir `crates/hv-cli`) | bin `harness-view` | hv-core | the headless CLI |
   | `harness-view-app` (dir `crates/hv-app`) | bin `harness-view-app` | hv-core, slint, rfd, png | the window: `.slint` files and wiring, nothing else |

   A fourth crate, `hv-release` (dir `crates/hv-release`, `publish = false`, never packaged), is
   the release tool: it writes, signs and verifies the update manifest with the same verifier the
   client uses, so no workflow has to install a signing program (invariant 1).

   A fifth crate, `hv-ui` (dir `crates/hv-ui`, `publish = false`, since 2.1), holds only the code
   Slint generates from `crates/hv-app/ui`. That is by far the longest compile here, and it does
   not depend on the app's Rust code: a change to the logic, and the app's test build, no longer
   compile the window again. The icon and version resource stay with the executable.

2. Rust edition 2024 for every crate. Slint 1.19 with the `fluent` style, pinned by `Cargo.lock`.
3. **All logic lives in `hv-core`**, including graph layout, Markdown block parsing, step editing,
   timeline geometry and the per-page view models (`hv_core::view`). `hv-app` only maps view models
   to Slint models. Reason: compiling the Slint crate is slow and memory hungry, so a test that
   needs it is a test that does not get run.
4. `hv-core` opens no listening socket and links no GUI code. Its only network use is the update
   client (ADR 0004).
5. No async runtime. Standard threads, `mpsc` channels and `Arc`, as in ccsk.
6. Licences: harness-view stays AGPL-3.0-only. Slint is used under GPL-3.0 (section 13 of both
   licences allows the combination); the About page shows Slint's attribution. Code adapted from
   ccsk (MIT, same owner) keeps a one-line origin header in each file, the MIT notice is carried in
   `tools/harness-view/THIRD-PARTY.md`, and the README credits ccsk.
7. No tray icon, no autostart and no background daemon in 2.0. One window, one repository at a
   time.

## Consequences

- The CLI stays small and builds without the Slint toolchain: `cargo build -p harness-view`.
- `scripts/validate_release.py` checks one workspace version and every workspace package in
  `Cargo.lock`.
- Every new capability is a module in `hv-core` first, so the CLI can expose it later for free.
- Edition 2024 needs a current stable toolchain on every runner; the workflow pins it.
- The workspace split lands before any page is written and changes no behaviour (golden files,
  ADR 0009), so it is useful even if a later slice slips.
