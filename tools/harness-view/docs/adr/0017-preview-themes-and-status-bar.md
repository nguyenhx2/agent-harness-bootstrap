# ADR 0017: Themes for previewed files, and a status bar

- Status: proposed
- Date: 2026-12-23
- Issue: #117
- Amends: ADR 0014, point 2 (the status bar comes back, with another job)

## Context

A file is shown as plain text in one colour: the detail pane, the raw view, the code blocks of
Markdown, the diffs before a write. The owner asked for themes as in VS Code (colours, format, line
numbers), chosen from a status bar and previewed while choosing. The status bar of 1.24 was removed
in 2.1.0 because it repeated the About page.

Three facts bound the design:

- The preview reads up to 256 KB (`preview::CAP`). As one `Text` that is one long layout; as one
  element a line it is about eight thousand elements.
- Text from a repository never becomes markup of ours (invariant 5).
- Another change makes resizing fast (feat/smooth). Nothing here may lay the window out again when a
  value changes, or do work for every line on every pixel of a drag.

## Decision

### Colours

1. **A tokenizer of our own, `hv_core::code`,** and not syntect. It gives each stretch of a line a
   *class* (comment, string, keyword, key, heading, ...), never a colour. Nine small scanners cover
   Markdown, JSON (with comments), YAML, TOML, shell, PowerShell, Python, JavaScript and TypeScript,
   Rust, HTML and CSS. Anything else is plain. They are single forward passes: no regular expression
   and no backtracking, so the time is linear in the size whatever the file holds. A test holds that
   on hostile input. "Why not syntect" below has the comparison.
2. **It runs on the worker**, where the file is read, and is cached with it. The UI thread gets an
   `Arc<Code>`: the text, where its lines start, and the classed spans.
3. **A theme is a table in `hv_core::themes`:** a name, light or dark, ground, text, selection, and
   one colour for each class. So choosing another theme reads nothing and tokenizes nothing. It draws
   the rows on screen again, which is what makes the live preview cheap.
4. **Ten themes, each from its published source at a pinned commit,** all MIT: Light+, Dark+,
   Monokai and Solarized Light and Dark (microsoft/vscode; Monokai and Solarized came there from
   Colorsublime, MIT, and altercation/solarized, MIT), GitHub Light and Dark
   (primer/github-vscode-theme), Dracula (dracula/visual-studio-code), Nord
   (nordtheme/visual-studio-code) and One Dark (Binaryify/OneDark-Pro). The licences go to
   `THIRD-PARTY.md` and the About page, as for the icons.
5. **The defaults are Light+ and Dark+.** Every class of both has a contrast of at least 4.5 to 1 on
   its ground, and a test measures it. GitHub Dark was the first idea and fails with its comments
   (3.05). The other themes are drawn as published: a person who picks Solarized wants Solarized.
   Line numbers are ours, so they are lifted to 4.5 in every theme.
6. **Two choices are kept** (`preview_light`, `preview_dark` in `config.json`), one for each look of
   the app, and the look decides which one is used. Choosing sets the one of the look on screen. Any
   theme may be chosen for either; those that fit the look are listed first.

### Drawing

7. **One component, `CodeView`** (`ui/parts/code.slint`), for every place that shows code. It gets the
   document as a model (`[string]`, its lines) that is our own Rust type, so the document lives as
   long as something shows it and there is no table of ids to clean.
8. **Rust breaks the lines, not the layout engine.** The font is monospaced: its advance is measured
   once, and a line of n columns takes `ceil(n / columns)` rows, broken at a space or after a
   separator where there is one. So the height of the whole view is a multiplication, known without
   shaping any text, and it changes only when the number of whole columns does. A wide character
   counts by its own measured width. A row is never longer than 1000 columns, also with wrapping off.
9. **Only the rows inside the window exist.** The view knows its place in the window
   (`absolute-position`) and creates the rows between the window's top and bottom edge. A file at the
   limit costs the same sixty elements as a short one, in any scroll view, with no `ListView`, which
   could not stand inside a page that scrolls as a whole.
10. **A row is `StyledText` built by interpolation.** The format string holds only our colours and
    placeholders (`<font color="#...">{}</font>`), and the text goes in as arguments made with
    `from_plain_text`. It is never parsed, so there is nothing to escape and nothing to get wrong. The
    function behind Slint's own `@markdown` does this. It is public only under
    `slint::private_unstable_api`; Slint is pinned to one exact version (ADR 0001), one function of
    ours calls it, and a test shows markup in a file as text. If it goes, that function writes escaped
    text for `from_markdown`, as `hv_core::markdown` does.
11. **Line numbers stand in a column of their own,** outside the text. The text can be selected with
    the mouse and copied (Ctrl+C, Ctrl+A), and what is copied is cut from the source: no numbers, no
    breaks that only wrapping made. A switch turns the numbers off, another turns wrapping off; then
    the text scrolls sideways under numbers that stay. Both are kept, and both are in the theme picker
    and in Settings. Code blocks inside rendered Markdown have no numbers.
12. **JSON and YAML lose their tree.** Rendered JSON is the value printed with two spaces, in colour;
    YAML is its text. That says the same as the tree did and costs the rows on screen, not one element
    a line. A diff is coloured line by line from the two whole texts, so a line inside a long string
    or comment is coloured as what it is, and added and removed lines keep their ground and sign.

### Markdown

13. **Two components with stable names**, for every page: `MarkdownBlocks` (`ui/parts/markdown.slint`,
    fed by `pages::detail::md_blocks`) and `FrontMatter` (`ui/parts/frontmatter.slint`, fed by
    `pages::detail::front_fields` from `hv_core::frontmatter::fields`).
14. Front matter is read into values: a text, a list (drawn as chips), or a nested block (drawn as
    YAML in colour). It is a reader for showing, not a YAML parser: what it does not know it shows as
    written. An HTML comment is one quiet line of muted text, not a code box.

### The picker

15. **One layer in the window** (`ThemeLayer`), opened from the status bar and from Settings. Arrows
    and the pointer set the theme that is drawn (`Code.look`), and nothing else. Enter or a click
    keeps it and only then writes the config. Esc, or a click outside, sets the one before. Where the
    page shows no code, a small sample of ours stands under the list.

### The status bar

16. **It is 26 px high, on every page, outside the window's layout.** The bar has a fixed place and
    size at the bottom edge and the shell is that much shorter. Its items are placed by arithmetic on
    their own preferred widths. So a new value moves items in the bar and lays nothing else out; a
    test counts that.
17. **What it says.** Left: a running operation (opens Operations), when the folder was last read or
    that it is being read (click reads it again), score and findings (opens Assess), nodes and links
    (opens Harness), activity on or off (opens Activity). Right: the preview theme (opens the picker),
    the language, the look, the version or what an update waits for (opens About). An item is left out
    on the page whose header or body leads with the same fact. The time is a clock time, so it never
    goes stale by itself and needs no timer.
18. **What gives way.** Each item has a rank. An item is shown when it fits together with all items of
    a higher rank, so a word is never cut: the operation, a waiting update, the preview theme, the
    score, the time of reading, nodes and links, activity, the version, the look, the language. The
    ones left out are all reachable from the navigation or Settings.
19. **It is told, it does not ask.** The worker builds `hv_core::view::status::View` after what can
    change it (a scan starts or ends, a build, an operation, an update, the config) and posts it only
    when it differs from the last one. The bar is a `region` named "Status bar"; each item is a button
    with its full words, a stop for Tab, with the focus ring of the app.

## Why not syntect

| | syntect 5, `default-fancy` | `hv_core::code` |
|---|---|---|
| Languages it brings | MEASURED_LANGS | all of the list |
| Size of a release build | MEASURED_SIZE | none that a dependency brings; about 1000 lines |
| Added crates | MEASURED_CRATES | 0 |
| 250 KB of Rust, Markdown, Python | MEASURED_TIME | a test holds it under 100 ms in a debug build |
| Licences | the syntaxes are Sublime's packages, each with terms of its own | ours |

syntect is the better colourer: it knows whole grammars. We show configuration files and short
scripts to a reader, where the classes above are what the eye uses, and the three grammars missing
from its default set are three we need. A set that has them (the one `bat` builds) is larger and
brings the licence of every grammar into ours.

## Consequences

- A new language is one scanner and its tests; a new theme one table row and its licence.
- `CodeView` measures in columns, so it needs a monospaced face: Cascadia Mono on Windows, Menlo on
  macOS, DejaVu Sans Mono on Linux. Where the face is missing the width of a wide letter is used, so
  a row can end early and never runs out of its box.
- Code in the plan of an operation, a command to copy and a file in a table stay plain: they are
  names, not files.
