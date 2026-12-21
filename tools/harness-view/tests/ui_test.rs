//! The served page is one HTML file plus one JavaScript file spliced into it at
//! serve time. A syntax error in that script does not fail the build, does not
//! fail any other test, and produces a page whose chrome renders perfectly while
//! the canvas stays blank - which is how a broken string literal shipped once
//! already.
//!
//! This shells out to `node --check` rather than pattern-matching the source.
//! A hand-written "does this look balanced" heuristic would have to reimplement
//! JavaScript string, template-literal, comment and regex-literal lexing to be
//! trustworthy, and a heuristic that is wrong in either direction is worse than
//! none: false greens hide real breakage, false reds train people to ignore it.
//! A real parser has neither failure mode. Node is optional here, so the test
//! skips (printing why) when it is absent.
//!
//! The UI script used to live inside a <script> block in ui.html. It now lives
//! in src/ui.js so GitHub detects JavaScript and CodeQL analyses it; the checks
//! below follow it there, because a test that kept scanning ui.html for script
//! blocks would still pass - it would just be checking the empty placeholder
//! block and reporting green on nothing.

use std::io::Write;
use std::process::Command;

const PAGE: &str = include_str!("../src/ui.html");
const UI_JS: &str = include_str!("../src/ui.js");
const UI_STEPS_JS: &str = include_str!("../src/ui-steps.js");
const UI_MARKDOWN_JS: &str = include_str!("../src/ui-markdown.js");

fn node_check(name: &str, js: &str) {
    let mut path = std::env::temp_dir();
    path.push(format!("harness-view-ui-check-{name}.js"));
    {
        let mut f = std::fs::File::create(&path).expect("write temp js");
        f.write_all(js.as_bytes()).expect("write temp js");
    }
    let out = Command::new("node")
        .arg("--check")
        .arg(&path)
        .output()
        .expect("run node --check");
    let _ = std::fs::remove_file(&path);
    assert!(
        out.status.success(),
        "{name} is not valid JavaScript:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn ui_javascript_parses() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("SKIP ui_javascript_parses: node is not on PATH");
        return;
    }
    // A truncated or emptied ui.js parses perfectly. Size is the only thing that
    // separates "the UI parses" from "there is no UI left to parse".
    assert!(
        UI_JS.len() > 50_000,
        "src/ui.js is only {} bytes; the whole viewer UI lives there, so it has \
         been truncated or the wrong file is being checked",
        UI_JS.len()
    );
    node_check("ui-js", UI_JS);
    node_check("ui-steps-js", UI_STEPS_JS);
    node_check("ui-markdown-js", UI_MARKDOWN_JS);
}

/// The page must stay self-contained: a strict offline viewer that silently
/// depends on a CDN is a viewer that breaks on the machine that needs it most.
/// Both halves are checked, because the script is where a fetch would be written.
#[test]
fn page_makes_no_external_requests() {
    for needle in ["http://", "https://", "//cdn", "integrity="] {
        assert!(
            !PAGE.contains(needle),
            "ui.html references an external resource ({needle}); the page must be self-contained"
        );
        assert!(
            !UI_JS.contains(needle),
            "ui.js references an external resource ({needle}); the page must be self-contained"
        );
        assert!(
            !UI_STEPS_JS.contains(needle),
            "ui-steps.js references an external resource ({needle}); the page must be self-contained"
        );
        assert!(
            !UI_MARKDOWN_JS.contains(needle),
            "ui-markdown.js references an external resource ({needle}); the page must be self-contained"
        );
    }
    // A <script src=...> would serve the UI as a second request, which defeats
    // the single-file guarantee even when the URL is same-origin.
    assert!(
        !PAGE.contains("<script src") && !PAGE.contains("<script  src"),
        "ui.html must not load its script over a second request; it is spliced in at serve time"
    );
}

/// The vendored libraries and the UI script are inlined into the page at serve
/// time by replacing placeholders. If a placeholder is renamed or a file is
/// truncated by a bad download, the page still serves and still looks fine until
/// someone opens it and nothing is there. Catch that here instead.
#[test]
fn inlined_sources_are_present_and_spliced() {
    const MARKED: &str = include_str!("../vendor/marked.min.js");

    assert!(
        PAGE.contains("/*__VENDOR__*/"),
        "ui.html lost the /*__VENDOR__*/ placeholder, so the libraries would never be inlined"
    );
    assert!(
        PAGE.contains("/*__UI_JS__*/"),
        "ui.html lost the /*__UI_JS__*/ placeholder, so the viewer would serve a page with no UI"
    );
    assert!(
        PAGE.contains("/*__UI_STEPS__*/"),
        "ui.html lost the /*__UI_STEPS__*/ placeholder, so the Command Steps panel would never load"
    );
    // The steps parser must be spliced in before the UI that calls it: a `const`
    // in an earlier classic script is what puts it in scope for a later one.
    assert!(
        PAGE.find("/*__UI_STEPS__*/").unwrap() < PAGE.find("/*__UI_JS__*/").unwrap(),
        "the steps-parser placeholder must come before the UI script placeholder"
    );
    // Enough of each file to prove it is the library and not an error page.
    assert!(MARKED.len() > 20_000, "vendor/marked.min.js looks truncated");
    assert!(MARKED.contains("marked"), "vendor/marked.min.js is not marked");

    // Markdown is lexed by marked and BUILT by ui-markdown.js. marked's own HTML
    // renderer must not come back: its output is a string, and the only places a
    // string becomes markup are the sinks invariant 5 forbids.
    assert!(UI_JS.contains("marked.lexer("), "the page does not use the markdown library");
    assert!(UI_JS.contains("mdTokensToDom("), "the page does not build markdown through the DOM");
    assert!(!UI_JS.contains("marked.parse("), "marked's HTML renderer is back in ui.js");

    // A literal `</script>` in the script would close the block early once the
    // splice happens, killing the rest of the UI with no build error at all.
    for (name, js) in [("ui.js", UI_JS), ("ui-steps.js", UI_STEPS_JS), ("ui-markdown.js", UI_MARKDOWN_JS)] {
        assert!(
            !js.contains("</script"),
            "{name} contains a literal closing script tag, which would terminate the \
             inlined block early and silently delete everything after it"
        );
    }
}

/// Runs `body` in node with `md(text)` rendering Markdown through the real
/// vendored marked lexer and ui-markdown.js into a small fake document, and
/// `html(node)` serialising the result. The fake document has createElement and
/// createTextNode and nothing else: a renderer that reached for innerHTML,
/// insertAdjacentHTML or a DOMParser would throw here rather than pass.
fn run_markdown_js(body: &str) {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("SKIP markdown renderer test: node is not on PATH");
        return;
    }
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let marked = dir.join("vendor/marked.min.js").to_string_lossy().replace('\\', "/");
    let module = dir.join("src/ui-markdown.js").to_string_lossy().replace('\\', "/");
    let src = format!(
        r#"
"use strict";
const assert = require("assert");
const marked = require("{marked}");
const R = require("{module}");
marked.setOptions({{ gfm: true, breaks: false }});
const TAGS = new Set(["P","BR","HR","STRONG","EM","DEL","CODE","PRE","BLOCKQUOTE","H1","H2",
  "H3","H4","H5","H6","UL","OL","LI","TABLE","THEAD","TBODY","TR","TH","TD","A","SPAN","DIV"]);
const ATTRS = new Set(["href","target","rel","title","align","start"]);
class El {{
  constructor(tag) {{ this.tagName = tag; this.childNodes = []; this.attrs = {{}}; this.className = ""; }}
  appendChild(c) {{ this.childNodes.push(c); return c; }}
  setAttribute(k, v) {{ this.attrs[k] = String(v); }}
  get textContent() {{ return this.childNodes.map(c => c.textContent).join(""); }}
}}
const doc = {{
  createElement: t => new El(String(t).toUpperCase()),
  createTextNode: s => ({{ nodeType: 3, textContent: String(s) }}),
}};
const esc = s => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
function html(n) {{
  if (n.nodeType === 3) return esc(n.textContent);
  const t = n.tagName.toLowerCase();
  let a = n.className ? ` class="${{n.className}}"` : "";
  for (const k of Object.keys(n.attrs).sort()) a += ` ${{k}}="${{n.attrs[k]}}"`;
  return `<${{t}}${{a}}>` + n.childNodes.map(html).join("") + `</${{t}}>`;
}}
// Every element is one the renderer is allowed to make, every attribute is one
// of the known few, every class is one of the renderer's own, and every link
// target is an absolute http(s) URL.
function audit(n) {{
  if (n.nodeType === 3) return;
  assert(TAGS.has(n.tagName), "unexpected element " + n.tagName);
  for (const k of Object.keys(n.attrs)) assert(ATTRS.has(k), "unexpected attribute " + k);
  if (n.className) assert(/^(taskitem|tick (done|todo)|mdraw|language-[A-Za-z0-9_+-]+)$/.test(n.className),
    "unexpected class " + n.className);
  if ("href" in n.attrs) assert(/^https?:\/\//.test(n.attrs.href), "unsafe href " + n.attrs.href);
  n.childNodes.forEach(audit);
}}
function md(text) {{
  const root = doc.createElement("div");
  R.mdTokensToDom(doc, root, marked.lexer(text));
  audit(root);
  return html(root);
}}
{body}
console.log("OK");
"#
    );
    let out = Command::new("node").arg("-e").arg(&src).output().expect("run node");
    assert!(
        out.status.success(),
        "node rejected the assertion:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Everything the old marked + DOMPurify path rendered still renders, with the
/// same element structure, so ui.html's CSS and the broken-table check apply.
#[test]
fn markdown_features_render_through_the_dom() {
    run_markdown_js(
        r###"
const h = md([
  "# Title & more", "", "## Sub", "",
  "Text with **bold**, _em_, ~~gone~~, `co<de>` and [a link](https://example.com/x \"tip\").",
  "line two  ", "hard break", "",
  "- [ ] todo item", "- [x] done item", "  - nested", "",
  "3. three", "4. four", "",
  "| Left | Right | Mid |", "|:-----|------:|:---:|", "| a & b | `x` | **y** |", "",
  "```js", "if (a < b && c) {}", "```", "",
  "> quoted", "", "---", "",
].join("\n"));
for (const want of [
  "<h1>Title &amp; more</h1>", "<h2>Sub</h2>",
  "<strong>bold</strong>", "<em>em</em>", "<del>gone</del>", "<code>co&lt;de&gt;</code>",
  '<a href="https://example.com/x" rel="noopener noreferrer" target="_blank" title="tip">a link</a>',
  "<br></br>",
  '<li class="taskitem"><span class="tick todo">\u2610</span> todo item</li>',
  '<span class="tick done">\u2611</span> done item<ul><li>nested</li></ul>',
  '<ol start="3"><li>three</li><li>four</li></ol>',
  '<thead><tr><th align="left">Left</th><th align="right">Right</th><th align="center">Mid</th></tr></thead>',
  '<tbody><tr><td align="left">a &amp; b</td><td align="right"><code>x</code></td>',
  '<pre><code class="language-js">if (a &lt; b &amp;&amp; c) {}</code></pre>',
  "<blockquote><p>quoted</p></blockquote>", "<hr></hr>",
]) assert(h.includes(want), "missing " + want + "\nin " + h);
// A table broken by a blank line: the trailing rows stay a paragraph whose text
// keeps its line breaks, which is what markBrokenTables in ui.js reads.
const broken = md("| a | b |\n|---|---|\n| 1 | 2 |\n\n| 3 | 4 |\n| 5 | 6 |\n");
assert(broken.includes("<p>| 3 | 4 |\n| 5 | 6 |</p>"), broken);
// Entities decode to characters; a code span keeps what the author typed.
const e = md("a &amp; b &lt;c&gt; &copy; &#169; &#x1F600; &bogus; `&amp;` &#0;");
assert(e.includes("a &amp; b &lt;c&gt; \u00a9 \u00a9 \u{1F600} &amp;bogus; <code>&amp;amp;</code> \ufffd"), e);
"###,
    );
}

/// Raw HTML is shown as text, never parsed; a link is a link only when it is
/// an absolute http(s) URL; nothing in the file chooses a class. `audit` in the
/// harness fails on any element, attribute, class or href outside the closed
/// sets, so each line below is checked twice.
#[test]
fn hostile_markdown_stays_text() {
    run_markdown_js(
        r###"
const h = md([
  "<script>alert(1)</script>", "",
  "<img src=x onerror=alert(1)> and <span class=\"btn primary\">fake button</span>", "",
  "[js](javascript:alert(1)) [rel](//evil.example/x) [data](data:text/html,hi) [path](../x.md) [mail](mailto:a@b.c)", "",
  "<a href=\"javascript:alert(1)\">inline anchor</a>", "",
  "<!-- a comment is not content -->", "",
  "![pic](https://example.com/p.png)", "",
  "<div>", "block *html*", "</div>",
].join("\n"));
assert(h.includes('<div class="mdraw">&lt;script&gt;alert(1)&lt;/script&gt;</div>'), h);
assert(h.includes("&lt;img src=x onerror=alert(1)&gt;"), h);
assert(h.includes("&lt;span class=\"btn primary\"&gt;fake button&lt;/span&gt;"), h);
assert(h.includes('<span title="javascript:alert(1)">js</span>'), h);
assert(h.includes('<span title="//evil.example/x">rel</span>'), h);
assert(h.includes('<span title="../x.md">path</span>'), h);
assert(h.includes("&lt;a href=\"javascript:alert(1)\"&gt;inline anchor&lt;/a&gt;"), h);
assert(!h.includes("comment is not content"), "an HTML comment was shown: " + h);
assert(h.includes("<p>pic</p>"), "an image must fall back to its alt text: " + h);
assert(!/<(script|img|iframe|input)/i.test(h.replace(/&lt;/g, "")), h);
assert.strictEqual(R.mdSafeHref("https://example.com/a b"), "https://example.com/a%20b");
for (const bad of ["javascript:alert(1)", " JAVASCRIPT:x", "//evil.example", "/abs", "x.md", "data:x", "", null])
  assert.strictEqual(R.mdSafeHref(bad), null, String(bad));
"###,
    );
}
