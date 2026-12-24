# Figure sources

**English** · [日本語](README.ja.md)

Each `.drawio` file here is the source of the SVG of the same name in `docs/assets/`. Edit the
source, never the SVG.

Regenerate a figure from the repository root. The second step is not optional: the raw draw.io
export carries a DOCTYPE that `scripts/check_svg.py` refuses, theme styles that flip the card on
GitHub's dark theme, and no `<title>` or `<desc>`.

```sh
for name in harness-overview security-layers task-flow harness-ports generation-and-constraint memory-hierarchy crash-resume harness-architecture; do
  for f in "$name" "$name.ja"; do
    "C:/Program Files/draw.io/draw.io.exe" -x -f svg --svg-theme light -o raw.svg "docs/assets/src/$f.drawio"
    python scripts/drawio_clean.py "docs/assets/src/$f.drawio" raw.svg "docs/assets/$f.svg"
  done
done
python scripts/check_svg.py
```

On another platform, replace the first path with the local draw.io binary (`drawio` on Linux,
`/Applications/draw.io.app/Contents/MacOS/draw.io` on macOS). The output of draw.io 30.0.4 plus
`drawio_clean.py` has no timestamp and is byte-identical across runs.

The accessible title and description are not drawn. They live in the `figure-title` and
`figure-desc` attributes on each source's `<diagram>` element, and `drawio_clean.py` copies them
into the SVG. Change the drawing and you change those too.

## Style

- The card is light and 830 px wide, which is the width of a README on GitHub: drawn one to one, so
  no text is smaller than 13 px there.
- A box's colour says who acts, as in the Mermaid diagrams: green a person, blue an AI model, violet a
  script, yellow a guard, red the settings, grey a file. A dashed edge means "only sometimes".
- The icon says what kind of part it is, with the app's own icon in the app's own colour. No coloured
  bar beside a box.
- Every figure exists in English and in Japanese.

## Icons and logos

An icon is an image shape in the source: its style holds `image=data:image/svg+xml,` and the base64 of
an SVG file (draw.io drops the `;base64` of such an address because `;` ends a style entry). Copy an
icon that is already in a figure, or insert one from `tools/harness-view/crates/hv-app/ui/icons/` with
its `currentColor` replaced. `drawio_clean.py` puts the shapes inline, so the SVG loads nothing.

The icons are [Heroicons](https://heroicons.com) v2.2.0, Copyright (c) Tailwind Labs, Inc., MIT
licence. The logos of the AI tools are drawings from
[gilbarbara/logos](https://github.com/gilbarbara/logos) (CC0-1.0). They only name the tools; Claude
Code is a trademark of Anthropic, PBC, Codex of OpenAI, Antigravity of Google LLC, OpenCode of Anomaly
and Cursor of Anysphere, Inc. No owner endorses or sponsors this project. The licence texts are in
[`THIRD-PARTY.md`](../../../tools/harness-view/THIRD-PARTY.md).
