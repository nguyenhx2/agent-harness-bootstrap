# Tool logos

The logos `ui/common/toollogo.slint` draws, and Slint's badge. `tool-<id>.svg` is the mark of the tool with that id in
`harness-bootstrap/assets/tools.json`; `logo-<id>.svg` is its full logo, where one of the sources has
one. All were downloaded on 2026-12-23.

No file is changed: each is byte for byte as downloaded, only the file name differs. The app draws
them in their own colours on a white plate. `scripts/check_svg.py` checks that each holds drawing
elements only and still has the SHA-256 written here; to update a logo, download it again and write
its new source, date and hash.

| File | Source | Licence of the file | Trademark of | SHA-256 |
|---|---|---|---|---|
| tool-claude-code.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/claude-code.svg) | CC0-1.0 | Claude and Claude Code, Anthropic, PBC | 83adf338548ae9b830ff9f07a60f225b3423a6ef92728dbd6aa3ff5d769ec937 |
| tool-codex.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/codex.svg) | CC0-1.0 | Codex, OpenAI | b1378af095cdcbb5d3e314c2c49ff8f266b708acad7069725755adf4899ddbf6 |
| tool-antigravity.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/antigravity.svg) | CC0-1.0 | Antigravity, Google LLC | ea0d8489c3951807f7935ccb42f5011a5c80f6da952bf0cfd4d3453d68b41a7f |
| logo-antigravity.svg | [Wikimedia Commons, File:Google Antigravity Logo.svg](https://commons.wikimedia.org/wiki/File:Google_Antigravity_Logo.svg), revision 1215983279 | Public domain (PD-textlogo), marked "trademarked" | Antigravity, Google LLC | d4494bf8545c6e553404bcee6a23a7e21f7b3a0017355f88248ff09d5c440cd7 |
| tool-opencode.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/opencode-icon.svg) | CC0-1.0 | OpenCode, Anomaly | f250d78a311aa19334cec1b749fdf70a8e743c37772b0b9e2239f22d38dc3883 |
| logo-opencode.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/opencode.svg) | CC0-1.0 | OpenCode, Anomaly | a0552e742798a91bb4f89fefd92e856f200223a49b5c4aee0ff981b10717fcbc |
| tool-cursor.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/cursor-icon.svg) | CC0-1.0 | Cursor, Anysphere, Inc. | ed543ee6ef3d926b64a7fab613d964edeaf0e258498132eff713976c555fca2d |
| logo-cursor.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/cursor.svg) | CC0-1.0 | Cursor, Anysphere, Inc. | 5d56c7772882a352070b93e1d0811a1942635e9811fde71a318fc4fb51e93379 |
| tool-copilot.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/github-copilot.svg) | CC0-1.0 | GitHub Copilot, GitHub, Inc. | 77edf179bb971917433aee86f802b0af43dcf01ae9a5c11a1edf1f02954309cf |
| logo-copilot.svg | [Wikimedia Commons, File:GitHub Copilot (2025).svg](https://commons.wikimedia.org/wiki/File:GitHub_Copilot_(2025).svg), revision 1114764866 | Public domain (PD-textlogo), marked "trademarked" | GitHub Copilot, GitHub, Inc. | 99a5a70dd13bf74e127a09b3284c666603a010d50abaf3424f2b745f87a5e81f |
| tool-gemini-cli.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/google-gemini-icon.svg) (the Gemini mark; Gemini CLI has no logo of its own there) | CC0-1.0 | Gemini, Google LLC | a7a4032753f2364288c86d0fb96b74861b341540adcac7d8b8ad33566cef40d7 |
| tool-devin.svg | [gilbarbara/logos@875d71c](https://github.com/gilbarbara/logos/blob/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos/devin.svg) | CC0-1.0 | Devin, its owner | ef2b91907e7508b46361c4eb8610193bb9392712b903ea2638126ec56c77262b |
| MadeWithSlint-logo-dark.svg | [slint-ui/slint, crate i-slint-compiler 1.19.1](https://github.com/slint-ui/slint/blob/v1.19.1/internal/compiler/widgets/common/MadeWithSlint-logo-dark.svg) (the badge on About in the light theme: its plate is white) | CC-BY-ND-4.0 | Slint, SixtyFPS GmbH | a994c8ce0e21d008fdd5a6f23b45b5c13a2208ce5c4a8a8e8fd09c0d0cb6175b |
| MadeWithSlint-logo-light.svg | [slint-ui/slint, crate i-slint-compiler 1.19.1](https://github.com/slint-ui/slint/blob/v1.19.1/internal/compiler/widgets/common/MadeWithSlint-logo-light.svg) (the same in the dark theme: its plate is dark) | CC-BY-ND-4.0 | Slint, SixtyFPS GmbH | 304c2c215c30ea0ffab092de14c622d3ead3ae2c77ec89f57b67c2e836bd30f5 |

gilbarbara/logos is CC0-1.0 for the drawings; its licence keeps trademark rights with their owners
(clause 4a) and its README says the logos are the property of their respective owners.

Full logos: none for Claude Code, Codex, Gemini CLI or Devin at either source (a "Claude" or
"Gemini" wordmark would name another product), so those show the mark and the name as text.

## Trademarks

Claude and Claude Code are trademarks of Anthropic, PBC. Codex and OpenAI are trademarks of OpenAI. Antigravity and Gemini are trademarks of Google LLC. OpenCode is a trademark of Anomaly. Cursor is a trademark of Anysphere, Inc. GitHub Copilot is a trademark of GitHub, Inc. Windsurf and Devin are trademarks of their owner. Harness View shows each logo only to name the tool a harness file is for. No owner endorses or sponsors Harness View. The licence of each file covers the drawing, not the mark.
