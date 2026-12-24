# Third-party notices

Harness View is licensed under AGPL-3.0-only (see `LICENSE.md` at the repository root). It
contains or links the following work by others. Each archive of a release carries this file.

## ccsk (Claude Session Keeper) - MIT

Parts of Harness View 2.0 are adapted from ccsk, a desktop app by the same owner. Every adapted
file starts with a line `// Adapted from ccsk (MIT), <original path>.` (or `#` in Python): the
paths, store, log and i18n modules of `hv-core`, parts of its update module (`hv-core/src/update/`), the line styles and the toolbar of its graph (`hv-core/src/layout/line.rs`, `hv-app/ui/graph/toolbar.slint`, `key.slint`), its activity reader and estimates (`hv-core/src/activity/`, `usage.rs`, `costs.rs`, `timeline.rs`, `hv-app/ui/activity/`), the shared Slint components in
`crates/hv-app/ui/common/`, the renderer choice in `crates/hv-app/src/app.rs`, the catalogue extractor `i18n/extract.py` and the gate
`scripts/check_i18n.py`.

```text
MIT License

Copyright (c) 2026 Claude Session Keeper contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Slint - GPL-3.0-only

The window of `harness-view-app` is drawn with [Slint](https://slint.dev) 1.19, used under the
GNU General Public License version 3 (section 13 of the GPL and of the AGPL allows the
combination, ADR 0001). The About page names Slint and its
licence and shows its badge, an unchanged copy (Copyright © SixtyFPS GmbH, CC-BY-ND-4.0; the GPL
asks for no badge). The Slint source is at
https://github.com/slint-ui/slint.

## Heroicons - MIT

The interface icons in `crates/hv-app/ui/icons/` are [Heroicons](https://heroicons.com) v2.2.0,
Copyright (c) Tailwind Labs, Inc., MIT licence. `crates/hv-app/ui/icons/SOURCES.md` lists each
file and where it came from. The figures in `docs/assets/` of the source tree draw the same icons.

## lobe-icons - MIT

The four provider icons (`crates/hv-app/ui/icons/provider-*.svg`) are from
[lobe-icons](https://github.com/lobehub/lobe-icons), `@lobehub/icons-static-svg` 1.107.0. Claude,
OpenAI, Gemini and Z.AI are trademarks of their owners. The app shows the marks only to name the
provider of a model; no owner endorses or sponsors it.

```text
MIT License

Copyright (c) 2023 LobeHub

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Preview themes - MIT

The colours of previewed files (`crates/hv-core/src/themes.rs`) are taken from these published
themes. Only colour values and type styles were taken, no code.

| Theme | From | Commit |
|---|---|---|
| Light+, Dark+, Monokai, Solarized Light, Solarized Dark | [microsoft/vscode](https://github.com/microsoft/vscode) | f93fdeb454a0f0fafe5f310408cec48dd3b6f58a |
| Monokai and Solarized, where VS Code has them from | [Colorsublime-Themes](https://github.com/Colorsublime/Colorsublime-Themes) | c10fdd8b144486b7a4f3cb4e2251c66df222a825 |
| Solarized, the palette | [altercation/solarized](https://github.com/altercation/solarized) | 62f656a02f93c5190a8753159e34b385588d5ff3 |
| GitHub Light, GitHub Dark | [primer/github-vscode-theme](https://github.com/primer/github-vscode-theme) | 1e960fb071d57598692ffa72dad62edceb18b229 |
| Dracula | [dracula/visual-studio-code](https://github.com/dracula/visual-studio-code) | b50e62e320906d5f57a8bf05fd6ddf23b890d6dd |
| Nord | [nordtheme/visual-studio-code](https://github.com/nordtheme/visual-studio-code) | 8ead09822c02d0d49d0f764104505e5a34d3689f |
| One Dark | [Binaryify/OneDark-Pro](https://github.com/Binaryify/OneDark-Pro) | c2f18e25bd971c25dbbdb15df153d5fefd62b5cf |

```text
MIT License

Copyright (c) 2015 - present Microsoft Corporation
Copyright (c) 2015 Colorsublime.com
Copyright (c) 2011 Ethan Schoonover
Copyright (c) 2020 Primer
Copyright (c) 2016 Dracula Theme
Copyright (c) 2016-present Sven Greb
Copyright (c) 2013-2022 Binaryify

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Tool logos - CC0-1.0 and public domain

The logos of the AI tools (`crates/hv-app/ui/logos/`) are unchanged copies from
[gilbarbara/logos](https://github.com/gilbarbara/logos) at commit 875d71c (CC0-1.0) and, for the
full logos of Antigravity and GitHub Copilot, from Wikimedia Commons (public domain, PD-textlogo).
`crates/hv-app/ui/logos/SOURCES.md` in the source tree lists each file. Two figures in `docs/assets/`
draw five of them, also only to name the tool.

Claude and Claude Code are trademarks of Anthropic, PBC. Codex and OpenAI are trademarks of OpenAI. Antigravity and Gemini are trademarks of Google LLC. OpenCode is a trademark of Anomaly. Cursor is a trademark of Anysphere, Inc. GitHub Copilot is a trademark of GitHub, Inc. Windsurf and Devin are trademarks of their owner. Harness View shows each logo only to name the tool a harness file is for. No owner endorses or sponsors Harness View. The licence of each file covers the drawing, not the mark.

## Rust crates

Both executables link the crates listed in `Cargo.lock`, each under its own licence (MIT,
Apache-2.0, BSD, ISC, Zlib, Unicode-3.0 and the like); every one is compatible with AGPL-3.0.
`cargo tree -e normal --prefix none -p <package>` lists what one executable links.
