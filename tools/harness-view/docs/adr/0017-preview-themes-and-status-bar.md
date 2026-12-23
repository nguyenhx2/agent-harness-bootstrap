# ADR 0017: Themes for previewed files, and a status bar

- Status: accepted
- Date: 2026-12-23
- Issue: #117
- Amends: ADR 0014, point 2 (the status bar comes back, with another job)

## Context

A file is shown as plain text in one colour: the detail pane, the raw view, the code blocks of
Markdown, the diffs before a write. The owner asked for themes as in VS Code (colours, format, line
numbers), chosen from a status bar and previewed while choosing. "Format" is read as two things: the
type styles a theme publishes (bold, italic), and tidy code. The status bar of 1.24 was removed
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
   on hostile input, and another that the spans of a line, joined, are the line. What crosses a line
   end is a state of the scanner: a block comment, a string that may span lines, a heredoc or a
   PowerShell here-string, a YAML block text, a fence and the front matter in Markdown. "Why not syntect" below has the comparison.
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
   the app, and the look decides which one is used. The list for a look holds the themes of that look
   first. A theme with a class under 4.5 to 1 says "low contrast" in the list.
   Bold and italic come from the theme. Both have the advance of the upright letter in the faces we
   use; the measuring element takes the widest of them, so a face where they differ still fits.

### Drawing

7. **One component, `CodeView`** (`ui/parts/code.slint`), for every place that shows code. It gets the
   document as a model (`[string]`, its lines) that is our own Rust type, so the document lives as
   long as something shows it and there is no table of ids to clean.
8. **Rust breaks the lines, not the layout engine.** One hidden element in the window measures the
   advance of a letter, of a full-width character and of an emoji in the face in use, on the UI
   thread, when the font is known. From those numbers a line is broken into rows at a space or after a
   separator where there is one, and the rest of a line is indented under it. The height of the view
   is a multiplication, known without shaping any text. Tabs become spaces in Rust. `StyledText` has
   no way to say "do not wrap", so a row gets twice the width it needs; a test lays out Japanese,
   emoji and tabs at 375 px and holds that every row is one line high. A line over 1000 columns is
   broken and never cut, also with wrapping off; it keeps its one number.
9. **Only the rows inside the window exist.** The view knows its place in the window
   (`absolute-position`) and creates the rows between the window's top and bottom edge. A file at the
   limit costs the same sixty elements as a short one, in any scroll view, with no `ListView`, which
   could not stand inside a page that scrolls as a whole.
10. **A row is `StyledText` built by interpolation.** One module, `code::compose` in hv-app, takes the
    classed pieces of a line and builds the format itself, from colours that are numbers and from
    placeholders. The text goes in as arguments made with `from_plain_text`. It is never parsed, so
    there is nothing to escape and nothing to get wrong, and no caller can hand in a format. The
    function behind Slint's own `@markdown` does this. It is public only under
    `slint::private_unstable_api`; Slint is pinned to one exact version (ADR 0001), and a test shows
    markup in a file as text. If it goes, that module writes escaped text for `from_markdown`, as
    `hv_core::markdown` does. Invariant 5 names the module.
11. **Line numbers stand in a column of their own,** outside the text, and one switch turns them off
    and another wrapping. Without wrapping the text moves sideways under numbers that stay. Both
    switches live in the theme list and nowhere else; Settings opens that list. Code blocks inside
    rendered Markdown have no numbers.
12. **The selection is ours, in places of the text** (byte offsets), because rows off the screen do
    not exist and Slint selects inside one element only. The pointer's row and column become a place
    by the same arithmetic that broke the line, so the two cannot disagree. A drag goes on past the
    edge and scrolls the page; Shift and a click extend; a double click takes a word; Ctrl+A takes all.
    Ctrl+C cuts the text from the source: no numbers, no breaks that only wrapping made. The view that
    was clicked holds the focus, so under a dialog the shortcuts of the window do not see these keys.
    The selection outlives another theme, another width and wrapping, and goes with its text.
13. **A file is shown as it is on disk, so its line numbers are true.** JSON gets a "Format" button
    that prints it with two spaces; then the numbers count the lines shown and the view says
    "Formatted". The tree of JSON and YAML goes: the coloured text says the same and costs the rows on
    screen, not one element a line. A diff is coloured line by line from the two whole texts, so a
    line inside a long string or comment is coloured as what it is, and added and removed lines keep
    their ground and sign.

### Markdown

14. **Two components with stable names**, for every page: `MarkdownBlocks` (`ui/parts/markdown.slint`,
    fed by `pages::detail::md_blocks`) and `FrontMatter` (`ui/parts/facts.slint`, fed by
    `pages::detail::fact_rows` from `hv_core::frontmatter::fields` through `facts::of_field`: one
    component with the facts of a node, ADR 0018 point 23). A table is as wide as its columns like
    and never wider than the pane: the long columns give way by their content
    (`hv_core::view::text::give_way`), none below its longest word, and only when the words do not
    fit side by side does the table move sideways in its own frame, by its bar or by Shift and the
    wheel. Code in a cell may break after `/`, `,`, `{` and a dot between names (`cell_md`).
15. Front matter is read into values: a text, a list (drawn as chips), or a nested block (drawn as
    YAML in colour). It is a reader for showing, not a YAML parser: what it does not know it shows as
    written, and a test holds that nothing of the head is lost. An HTML comment is one quiet line of muted text, not a code box.

### The picker

16. **One layer in the window** (`ThemePicker`), opened from the status bar and from Settings, with a
    small sample of ours in it where the window is high enough. Arrows and the pointer change the
    theme that is drawn and nothing else: the rows on screen of every view are built again. Enter or a
    click keeps it and only then writes the config. Esc, or a click outside, puts the old one back. If
    the look of the app changes while the list is open, the list closes and the old choice stays.

### The status bar

17. **It is 26 px high, on every page, outside the window's layout.** The bar has a fixed place and
    size at the bottom edge and the shell is that much shorter. Its items are placed by arithmetic on
    their own preferred widths. So a new value moves items in the bar and lays nothing else out; a
    test counts that.
18. **What it says**, and why each is there: a running operation (it goes on while other pages are
    open), when the folder was read (what is shown is as old as that; a click reads it again), score
    and findings (the one judgement on the folder), nodes and links (its size), activity on or off
    (it is a listener, so its state must be seen). On the right the preview theme (opens the list), the
    language and the look (a click opens Settings, where they are changed), and the version or the
    update that waits (opens About). An item is left out on the page whose own header says the same.
    The time is a clock time, so it does not go stale by itself and needs no timer.
19. **What gives way.** Each item has a rank. An item is shown when it fits together with all items of
    a higher rank, so a word is never cut: the operation, a waiting update, the preview theme, the
    score, the time of reading, nodes and links, activity, the version, the look, the language. The
    ones left out are all reachable from the navigation or Settings.
20. **It is told, it does not ask.** The worker builds `hv_core::view::status::View` after each message
    it has handled and posts it only when it differs from the last one. The bar is a `region` named
    "Status bar"; each item is a button with its words and, as its description, the whole sentence.
    It is the last stop of the Tab key, and no key or click reaches it under a dialog or the theme
    list. Toasts and the "Copied" note stand above it.

## Why not syntect

| | syntect 5, `default-fancy` | `hv_core::code` |
|---|---|---|
| Languages it brings | 75 syntaxes; TOML, PowerShell and TypeScript are not among them | all of the list |
| Size of a release build | 1.8 MB more (a test program: 0.1 MB without, 1.95 MB with) | no dependency; about 1300 lines of source |
| Added crates | about 50 in the tree | 0 |
| 250 KB of Rust, Markdown, Python | 1.0 s, 0.8 s, 1.1 s (release build) | 16 ms, 3 ms, 9 ms (debug build, not optimised) |
| Text made to be slow | backtracking expressions: no bound, so one file can hold the worker | linear, held by a test |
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
- The pictures of the app in the documentation, in both languages, show a window without the bar and
  are taken again with the release.
- Code in the plan of an operation, a command to copy and a file in a table stay plain: they are
  names, not files.
