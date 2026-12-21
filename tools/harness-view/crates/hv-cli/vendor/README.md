# Vendored libraries

Third-party code committed verbatim, inlined into the served page with `include_str!` so the
viewer stays self-contained: it makes no network request, and there is no build step and no
package manager in this repo.

| File | Library | Version | Licence | Source |
|---|---|---|---|---|
| `marked.min.js` | [marked](https://github.com/markedjs/marked) | 12.0.2 | MIT (`LICENSE.marked.txt`) | `https://cdn.jsdelivr.net/npm/marked@12.0.2/marked.min.js` |

## Why marked

`marked` replaced a hand-rolled markdown parser. The hand-rolled one did not implement GFM tables
faithfully, and every fix to it was a fix nobody else had reviewed. It is small, fast, and its
table support is the specific thing that was broken.

Only its **lexer** is used. `src/ui-markdown.js` turns the tokens into DOM nodes with
`createElement` and text nodes, so no HTML string is ever produced from repository text and nothing
needs sanitising. DOMPurify was vendored here until v1.24.0 to clean marked's HTML output before an
`innerHTML` assignment; it was removed with that assignment, because sanitised markup is a weaker
promise than no markup (repository invariant 5).

Raw mode never goes near the library: it is `textContent` and stays byte-exact.

## Updating

Download the new minified file and its LICENSE to this directory, update the version in the table
above, then re-run the checks. `scripts/check_js.py` parses every embedded script, so a corrupt or
truncated download fails there rather than in a browser.

The renderer depends on the token shapes of the vendored version (marked 12 hands back inline text
HTML-escaped, and `ui-markdown.js` decodes it). `tests/ui_test.rs` drives the renderer with this
exact file, so an upgrade that changes those shapes fails there too.
