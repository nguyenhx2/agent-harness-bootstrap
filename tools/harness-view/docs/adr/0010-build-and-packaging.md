# ADR 0010: Three systems, four targets, one portable archive each and a Windows installer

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
2. **One archive per target**, named for the system it runs on (`scripts/release_files.py`), holding `harness-view`, `harness-view-app`, `README.md`, `LICENSE` and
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
11. **A portable copy on every target** (added 2026-12-22 at the owner's request; it reverses the
    "drop portable rules" line of IMPLEMENTATION.md section 9). A copy is portable when the file
    `harness-view.portable` sits beside its executables, or beside the `.app` for a macOS bundle,
    never inside it. Its data folder is then `harness-view-data` in the same place, for everything
    `paths::data_dir()` holds. `HV_HOME` still wins. Reading `~/.claude` and the opened
    repositories is unchanged.
    - **A file, not a guess.** An archive unpacked in `~/Downloads` and one meant for a USB drive
      look the same, so the user (or the archive's name) says which it is. The name says what it
      does and sorts beside the programs.
    - **The archive is the portable copy** (changed 2026-12-22, H39; the first version of this point
      had a plain and a portable archive per target). It carries the marker and says `-portable` in its
      name. Two archives that differ by one small file made the release page a puzzle, and the plain
      one had no reader of its own: on Windows the installer gives an ordinary copy. On macOS and
      Linux, where there is no installer, deleting the marker before the first start does; the README
      says so. That is the price: there, portable is the default.
    - **An update keeps the mode it finds.** The self-update installs from the same archive (kind
      `app`) and skips the marker: it is never written and never among the files that are swapped. The
      updater touches no file outside its list, so a portable copy's own marker and
      `harness-view-data` stay. `hv-release verify` requires the marker in every app archive.
    - **The Windows installer** never lays the marker down, and refuses to install over a folder
      that has it.
    - **No fallback.** A portable folder that cannot be written is reported on every page and by
      `harness-view update`, in English and Japanese; nothing is saved, and the per-user folder is
      not touched. A marker that cannot be looked at counts as present for the same reason.

## Consequences

- The download grows from a few megabytes to a few tens of megabytes per target.
- First-run warnings remain on Windows and macOS until signing; the README shows how to check the
  minisign signature of the manifest and the digest of the archive by hand.
- Self-update is simple because there is one layout. An AppImage replaces its own file; a macOS
  bundle is replaced as a folder.
- Build time and cache size in CI rise; the path filter keeps that cost off unrelated changes.

## Note (slice F1, 2026-12-22): how it was built

- **One script packs and proves.** `scripts/package_app.py` writes the archive of a target (no
  timestamp, the executable bit set by the script) and starts what it packed: contents, versions,
  the ad-hoc signature on macOS, a scan, a window, and the data folder in the right place.
  `release.yml` runs it on every target, `eval.yml` on three systems with a debug build.
- **The installer.** `packaging/windows/harness-view.iss`, checked and run by
  `scripts/check_installer.py`. Inno Setup is not installed by a workflow: the Windows runner
  images carry it (6.7.1 on Windows Server 2022 and 2025 at the time of writing, in the images'
  own software lists), unpinned there. So the release names its image (`windows-2025`) instead of
  `windows-latest`, and the script refuses to compile under anything but Inno Setup 6.3 to 6.x.
- **Installer and self-update on one folder.** The self-update replaces the files in place and
  leaves `unins000.*` alone. The installer replaces whatever version is there, reading it from the
  `VERSION` file, which the self-update replaces too; it refuses to go back to an older one, and
  clears `.hv-previous`, so a rollback never leads to a version older than the one it replaced.
  Windows' list of installed apps shows the installer's version until the next installer runs.
- **Every download is signed for.** `hv-release manifest` lists the archive of each target, the
  installer (`installer`) and every zip (`skill`, `bundle`), and refuses a missing or an unknown
  file. `scripts/check_release_assets.py` compares the folder about to be published with the
  manifest and `SHA256SUMS`.
- **Not built (deviation from point 2): the macOS `.app` bundle and the Linux AppImage**, with
  the icon and desktop file they carry. The archives hold the two programs as plain files. The
  updater replaces files, not a bundle folder or a mounted image, so each needs a new path through
  the update's trust boundary and its review; an AppImage also needs a tool no runner image
  carries, and this repository's workflows install none. Until then a double-click on macOS opens a
  Terminal window beside the app. The marker rule above already covers a bundle.
