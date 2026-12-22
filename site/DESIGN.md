# Design

Recorded from the built pages (`index.html`, `index.ja.html`, `src/style.css`), not from intention.
The direction contract sits at the top of each page body and survives the production build.

## The world

A schematic-capture canvas. The product's argument is that a claim must be checkable, so the
surface makes each claim something you step through rather than something you read about: five
authored SVG nets on ultramarine plates, three of them driven by a radio group and energizing
segment by segment as the visitor moves along one.

The first screen is the one picture: a paper-cut horse in a harness, a hand on the reins, the reins
running as circuit traces. The horse is the model, the harness is what this project builds, the hand
is the person who decides. `docs/assets/hero/README.md` says where it comes from and how each cut is
made; the README banner, the deck cover and the social preview use the same one.

What it refuses: the developer-tool arrangement of a gradient hero over three identical feature
cards; static exported figures dropped in as pictures; and a kicker above any heading. There is no
card in this system, no gradient, no glass, and no shadow.

## The argument

The page leads with the idea - give an AI agent a repo it can actually understand, and a harness
it cannot escape - and lets the intro clip carry it before anything is explained. Then it earns
the claim, mechanism first, and only then asks the visitor to install:

1. **The idea, in one clip** - `00-intro.mp4` inline, with a link to the intro's own page at `/video/`.
2. **Does any of this sound familiar** - eight symptoms, each with what answers it.
3. **What answers it** - the three pieces, then N1, the delivery net.
4. **Process sized to the change** - N4, the four routing tiers; then verification planned from
   the diff, capped spawns, and task state as one command.
5. **The roster is sized to the purpose** - N2, the tailor, over five purpose presets.
6. **Watch a request get stopped** - N3, the control route.
7. **harness-view reads it back** - N5, what the scanner reads, what the app and the command line
   do with it, the two shipped screenshots.
8. **Install it** - plugin route first, zip second, the viewer last.
9. **Run it** - the first run, day to day, and moving to a new version.
10. **Change the harness, narrowly** - the eight post-bootstrap commands, one line each.

v1.20.0 cut, rather than carried: the long per-command essays in the tuning section (one line each
now; the detail lives in each command file), the "what you will be asked" walk-through, the
harness-view "what is new" list from v1.18 (six features no longer new), the scanned-PDF symptom
(a spec-builder detail, still in the deck), and the separate "Move to a new version" section,
which became a step of "Run it".

Two sections were cut rather than carried forward. **"Every figure has a script behind it"** was a
five-row table of numbers already stated elsewhere on the page; the discipline it advertised is
better shown at the point of each claim, so each figure now names its script inline (`.src`) and
the colophon states the rule once. **"Where to go from here"** was a six-row link table whose rows
had all become sections of this page or footer links; it survived as the footer nav.

The intro is the only clip the project ships. The Manim explainers (01 to 07) and their HTML
animations were retired: every one had drifted from what the skills do, and what only 07
covered (Skill Discovery and Skill Wire) moved to the intro of that time. So the disclosure of "deeper
clips" is gone rather than emptied. The intro plays inline here, and `/video/` is that same clip
given a page of its own, in both languages, not a gallery.

## Ink

Drafting film for the page, one saturated field for the plates. Light is the base declaration; a
machine that asks for dark gets the same drawing at night (`@media (prefers-color-scheme: dark)`).
Every surface paints its background explicitly, so the page holds on any host.

| Token | Light (base) | Dark | Role |
|---|---|---|---|
| `--paper` | `#eceff3` | `#0b0e14` | the film |
| `--paper-2` | `#ffffff` | `#131824` | raised |
| `--paper-3` | `#dfe4ea` | `#070a0f` | listings |
| `--ink` | `#0f141b` | `#e8edf4` | body and headings |
| `--ink-2` | `#3d4956` | `#a3aebd` | secondary prose |
| `--ink-3` | `#566270` | `#7e8996` | labels, provenance |
| `--line` | `#ccd4dc` | `#232b39` | hairlines |
| `--edge` | `#6c7885` | `#7e8996` | control boundaries and scrollbars |
| `--accent-text` | `#22318c` | `#93a4ee` | the field colour used as ink |
| `--block-text` | `#a8351a` | `#ff8f74` | a refusal said on film, in a readout |
| `--field` | `#182a7a` | `#131f5e` | the plate |
| `--field-lit` | `#2c3f9e` | `#24358c` | an energized node |
| `--field-line` | `#7a8ad4` | `#6f7ecb` | route metal |
| `--on-field` | `#eef1fb` | `#e4eafb` | text on the plate |
| `--on-field-2` | `#b3bee9` | `#a5b2e2` | secondary text on the plate |
| `--live` | `#ffc94d` | `#ffc94d` | a live signal |
| `--block` | `#ff7a5c` | `#ff7f61` | a refusal |
| `--night` | `#09162f` | same | the ground of the key visual |
| `--night-lit` | `#1b2c5c` | same | an action under the pointer, on the night |
| `--on-night` | `#eef1fb` | same | the claim and the actions on the night |
| `--on-night-2` | `#c9d4e2` | same | the lede on the night |
| `--block-night` | `#ff8f74` | same | the refusal word in the headline |

Two laws hold the world together. Inside a plate, gold means a live signal and coral means a
refusal; nothing else may use either. The key visual's plate carries no signals: its gold is part of
the picture, and its only coral is the refusal word in the headline. Outside a plate, the field
colour is the only accent.

Every text pair clears WCAG AA against its own ground (lowest measured: 4.9:1, `--ink-3` on
`--paper-3`). `--edge`, `--field-line` and the plate's route metal clear 3:1 as non-text
boundaries. The measured pairs are recorded as comments beside the tokens.

## Type

- **`--serif` (`--body`)**: Andada Pro, vendored as three unicode-range subsets in `src/fonts/`,
  variable weight 400-840, OFL 1.1 (`public/OFL-AndadaPro.txt`). Kept from the previous world on
  purpose: it is the presentation deck's face, so site and deck still read as one press, and a
  serif over a technical canvas refuses the reflex that technical subjects want a mono display.
- **`--mono`**: the platform mono stack, used where there is a value or a designator: figures,
  listings, net labels, controls, the document register.
- Japanese sets Andada Pro over a mincho stack (`Hiragino Mincho ProN`, `Yu Mincho`,
  `Noto Serif JP`) at 1.9 leading and no Latin tracking.

Six fluid steps, `--t--2` through `--t-3`, all `clamp()` except the smallest, which is 12px: no
text on the page, inline code included, sets below it. Display tracking is `-0.032em`; the floor is
`-0.04em`.

No text block caps its own width. An intro, note, caption or list takes its container, so a line
breaks only where the room ends; a narrower column is made on the grid. Prose uses
`text-wrap: pretty`.
Japanese text breaks by phrase (`word-break: auto-phrase`, with `line-break: strict`), so a word
never splits and a paragraph never ends on a stranded 「す。」. A source newline between two CJK
characters renders as a space in Chromium, so Japanese sentences are kept on one source line.

## Space and the sheet

`--s-0` through `--s-3`, all `clamp()` above the first two. One rhythm throughout, with more space
above a heading than below it. A section's inset and the plate's padding take those steps as two or
three literal stops on the same curve rather than through `clamp()`, because the vendored design
detector resolves neither `clamp()` nor logical properties and read every section as text flush
against its rule.

`.wrap` is `max-width: 76rem` with `padding-inline: var(--gutter)`, where
`--gutter: max(20px, env(safe-area-inset-left, 0px))`. No other rule sets `padding-inline` on a
`.wrap`, so the gutter has no path to zero. Measured at 390, 768, 1024, 1280 and 1440px on both
pages, `document.scrollWidth` equals `clientWidth` with no `overflow` clip on `body`, so the skip
link and the copy controls are never cut off.

## Components

- **`.toc`** - the section navigation: one ordered list of the page's ten sections, numbered in
  mono, then the deck and the intro page. From 64rem it is a sticky column of its own (15.5rem) left
  of the sheet, the full height under the masthead, and the masthead spans both columns so the
  brand sits over the list. Below 64rem it is a drawer under the masthead, opened by `.menu`.
  The section being read carries `aria-current="true"`, set by an IntersectionObserver in
  `src/main.js`, and is drawn as a 2px field-colour rule down the left edge: no fill, no card.
- **`.menu`** - the drawer button, `hidden` in the markup and revealed by the script, so a page
  without JavaScript never shows a button that does nothing; that page shows the list open under
  the masthead instead. It carries `aria-expanded` and `aria-controls="toc"`. Opening moves focus to
  the first section and keeps Tab inside the drawer; Escape, the scrim or the button close it and
  return focus to the button; following a link closes it and leaves focus at the target. The page
  behind does not scroll while it is open, and widening past 64rem closes it.
- **`.masthead`** - sticky, hairline-bottomed, opaque. The outbound links never break mid-word; the
  product name may, because at 360px something has to give and it should not be the page width.
- **`.hero__plate`** - the key visual on its own indigo (`--night`), the same by day and at night.
  From 48rem the claim, the lede and the four actions take the left half and the picture stands on
  the bottom right; below that the picture is cut wider and sits above the words. Text never runs
  over the picture. The box has its height before the picture loads, so nothing shifts.
- **`.record`** - the four-field register under the plate, on the film: one row, or two and two.
- **`.plate`** - the ultramarine field a net is drawn on: a mono head carrying the net's designator,
  the picker, then the diagram.
- **`.pick`** - a `<fieldset>` of radios with styled labels. This is the whole interaction layer:
  the flows use `:has()` and no script at all, so they work with JavaScript off and give keyboard
  users native arrow-key traversal. Without `:has()` the picker is hidden and every readout stays
  open, which degrades the page into a plain, complete document.
- **`.rd`** - the readout a selection resolves to: which stage, what it is, and a `writes` or
  `result` line naming the artifact or the refusal.
- **`.seat`** - one of the 18 roster pads, dashed when empty and solid gold-edged when installed.
  A purpose profile is not a prefix of a larger one, so each pad names the presets that install it
  in `data-p` and the picker selects `[data-p~="n"]`, not an `nth-child` count.
- **`.symp`** - the opening question. One ruled row per symptom: an icon, the complaint in the
  reader's own voice, and what answers it. Three columns from 56rem, where two measures fit side by
  side; below that the icon keeps its column and the two paragraphs stack.
- **`.pieces`** - the three parts, each under a 2px accent rule. Not cards: a rule and text.
- **`.clips`** - the intro clip, inline, preloading metadata only. Its links open the MP4, the GIF
  and the intro's own page.
- **`.shot`** - a shipped screenshot with its caption. The two `docs/assets/harness-view-*.png`
  files are referenced relatively, carry their real intrinsic size so nothing shifts on load, and
  quote only the figures pinned in `docs/assets/CAPTURED.json`.
- **`.states`** - what a re-scaffold reports per file. This was a two-column table and it had to
  side-scroll on a phone to say three short things, so it is a `<dl>` that reflows instead.
- **`.src`** - where a figure came from, said beside the figure rather than in a trophy cabinet at
  the end of the page.
- **`.scroller`** - every listing and every table sits inside one, `overflow-x: auto`,
  `tabindex="0"`, `role="region"` with a label.
- **`.listing` / `.copy`** - the copy control sits above a listing, never over it, because a code
  block scrolls and a floating button covers a different character every time.

Icons are authored inline SVG symbols, 1.5 stroke, `currentColor`, round joins. No icon font, no
emoji, no external request of any kind.

The project mark in the masthead (`#i-mark`, 28 by 21) is the one symbol with colours of its own: a
blue lens (`#3B6FE0`), a navy track and a pale knob, the same in light and dark. The lens clears 3:1
on both papers. `scripts/make_icons.py` writes the symbol from the app icon and its `--check` fails
when it differs, so it is never redrawn here.

## The nets

Five authored SVG diagrams, inline in the markup so CSS can reach their internals.

- **N1, the delivery net** - five stages from raw input to `harness-view`, wide above 56rem and
  vertical below. Each node carries a designator, a name, a sub-line and a tap naming what the
  stage writes to disk.
- **N2, the tailor** - contract and codebase feeding one junction that emits roster, skills and
  rules, over the 18 seat pads the roster resolves against. Its inputs are the purpose and the
  evidence (specs and modules); its five presets run from a docs site to a long-running monorepo.
- **N3, the control route** - a request descending through five layers to a result, with a bar that
  closes across the route at whichever layer refuses it.
- **N4, the routing tier** - one change fanning into four alternative lanes, Inline, Direct,
  Standard and Guarded, converging on the branch gate and one reviewed MR. Unlike N1 and N3 the picker chooses
  *between* lanes rather than *along* a run, so exactly one lane lights. The gate and the MR below
  it stay live under every tier: lighting the result while leaving the gate between it dark read as
  a change that reached the MR without passing the gate, which is the one thing this drawing must
  not say. Like N1 it is drawn twice: four lanes side by side from 56rem, and below that the lanes
  stacked between two rails, because four lanes across a phone shrink their labels past reading.
- **N5, the viewer route** - `.claude/` on disk into `scan`, out to the app, `assess` and `watch`,
  and back to disk only on a click, by bare file name. It carries no picker, so it ships
  energized (`style="--on:1"`) like N2.

Each net is `aria-hidden`; the accessible content is the picker plus the readout, which states in
words everything the drawing states in colour. N5 has no picker, so its figcaption carries the
whole statement.

Japanese needs its own labels inside a net, not a translation dropped in: a CJK glyph is full-width,
so "owning agent" at 12 narrow characters became 8 full ones and ran into the box edge. The
Japanese N4 uses shorter labels and gives the orchestrator its long name back in the readout beside
the drawing.

## Where the motion practice came from

Recorded because it is not in this repository and a future change to the nets will want it.
`impeccable` is vendored at `.claude/skills/impeccable/` and travels with a clone; the motion
practice does not, and was installed as a plugin:

```bash
claude plugin marketplace add iart-ai/web-animation-skills
claude plugin install web-animation-skills@web-animation-skills
```

Four of its skills shaped what is here: `svg-animation` (the nets are authored inline SVG, drawn
with the `pathLength="1"` normalisation so one scalar drives a whole route), `60fps-animation`
(transform and opacity only; the single non-composited property is `stroke-dashoffset`, fired
once per state change), `micro-interaction` (the 140 to 260 ms band, and the copy control's
idle-copied-idle cycle), and `accessible-animation` (durations collapse rather than vanish, so
states land instead of teleporting halfway). `glassmorphism` and `ascii-animation` were read and
deliberately not used: the first failed contrast over scrolling content, the second fought the
drawn schematic.

## Motion

One idiom, everywhere: **a signal travels the net**. Two registered custom properties carry it.
`--on` (0 to 1) is set by `:has()` on every group up to the selected stage; every derived property
reads it, so one transition on the scalar drives node fill, node stroke, label ink and the
`stroke-dashoffset` that draws a route segment on. `pathLength="1"` normalizes every path, so one
expression serves a 16-unit stub and a 300-unit run alike. A per-level `--i` staggers segment
before node, which is what makes a jump from the first stage to the last read as one run down the
net rather than five things changing at once. `--blk` does the same job for a refusal, and the bar
that closes across the route is a `transform: scaleX()` on the compositor.

Everything else is micro-interaction in the 140-260ms band: a 1px lift and a border change on
hover, a scale-down on press, a dot that grows when a control is selected.

Under `prefers-reduced-motion: reduce` the durations collapse to `0.01ms` and the delays to `0`, so
every state still lands and nothing teleports halfway. Verified by driving the page with the
preference emulated: selecting the last stage leaves all eight route segments at `stroke-dashoffset:
0`, blocking a request leaves `--blk: 1` with the bar at full scale, and the largest roster preset
lights 15 of the 18 seats - and each of those states is also written in the readout, so nothing depends on
having seen the movement.

## Browser surfaces

Selection, scrollbars (track and thumb), caret, accent colour, focus rings (`:focus-visible`, 2px,
3px offset), underline offset and tabular numerals are all themed from the palette.

## Script

`src/main.js` is the only script and no flow depends on it. It adds a copy control to each install
listing, and only once `navigator.clipboard.writeText` is known to exist, so a button that could not
work is never drawn. Its labels follow the page language.
