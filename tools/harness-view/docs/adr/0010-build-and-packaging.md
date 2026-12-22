# ADR 0010: Three systems, four targets, portable archives and a Windows installer

- Status: accepted
- Date: 2026-12-22
- Plan item: H27b

## Context

1.x releases one small executable for four targets from `release.yml`. The app adds a GUI toolkit
with system dependencies on Linux, a heavy compile, and executables that the two desktop systems
treat with suspicion when unsigned. #54: minisign now, Windows code signing and Apple notarisation
later. Invariant 1 says no workflow installs anything for a gate.

## Decision

1. **Targets stay the four of 1.x:** `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`,
   `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, each built on its own system's runner.
2. **One archive per target**, named as today (`harness-view-<version>-<target>.zip` or
   `.tar.gz`), holding `harness-view`, `harness-view-app`, `README.md`, `LICENSE` and
   `THIRD-PARTY.md`. On macOS the app is an `.app` bundle, ad-hoc signed so it starts on Apple
   silicon. Linux also gets an AppImage. This archive is what self-update downloads (ADR 0004).
3. **One installer in 2.0.0: Windows, per-user Inno Setup** (as in ccsk's `installer/`), installing
   into `%LOCALAPPDATA%\Programs\harness-view` without administrator rights. It lays down exactly the
   portable folder, so the updater still understands one layout: it replaces files in place whether
   the folder came from the archive or the installer. No MSI, `.pkg` or `.deb`; winget and a
   Homebrew tap come later, with signing.
4. **Windows:** `harness-view-app.exe` is built for the GUI subsystem; both executables carry the
   icon and version resource from `build.rs`, and the release still fails when the resource is
   missing.
5. **Linux build dependencies** are installed by apt in the workflow: `libfontconfig1-dev`,
   `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libwayland-dev`, `libxcb1-dev`,
   `libxcb-render0-dev`, `libxcb-shape0-dev`, `libxcb-xfixes0-dev`, and `xvfb` for the smoke test.
   These are link-time needs of a compiled program, not imports of a gate script. Invariant 1 is
   reworded to say exactly that: every Python gate still runs from a bare clone.
6. **Renderer:** Slint's default, with the software renderer compiled in and selectable in Settings
   and with `HV_RENDERER=software`, for machines and virtual displays without working GPU drivers.
7. **Release profile:** `opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `strip = true`.
8. **Memory.** Compiling the Slint crate needs about 10 GB of RAM under WSL, by ccsk's experience.
   Hosted runners have it. A local Linux build under WSL needs the WSL memory limit raised above
   that and a low `CARGO_BUILD_JOBS`; this is written in the tool's README under Development.
9. **CI on every pull request that touches `tools/harness-view/**`:** on Linux, macOS and Windows,
   `cargo test --workspace --locked` and a debug build of the app with its smoke test. The core
   job (`-p hv-core -p harness-view`) is separate and fast, so a core change gets its answer first.
10. **Release:** build, native smoke test of both executables on every target its runner can run,
    package, write `manifest.json` from the real files, sign it with minisign, upload. The manifest
    step refuses to run when any target's archive is missing.

## Consequences

- The download grows from a few megabytes to a few tens of megabytes per target.
- First-run warnings remain on Windows and macOS until signing; the README shows how to check the
  minisign signature of the manifest and the digest of the archive by hand.
- Self-update is simple because there is one layout. An AppImage replaces its own file; a macOS
  bundle is replaced as a folder.
- Build time and cache size in CI rise; the path filter keeps that cost off unrelated changes.
