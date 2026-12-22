// Markdown from a scanned repository, rendered into the DOM without an HTML
// string at any point.
//
// The repository invariant this file exists for (repo-invariants.md, number 5):
// scanned repository text never reaches innerHTML. The previous renderer asked
// marked for an HTML string, sanitised it with DOMPurify and assigned it to
// innerHTML. Sanitised is not the same promise: the allow-list admitted `class`,
// so a file could dress its text in the viewer's own CSS, and its URI pattern
// admitted protocol-relative `//host` links. This renderer asks marked for its
// TOKENS instead (`marked.lexer`) and builds every node with createElement,
// putting text in with createTextNode. There is no markup to sanitise because
// none is ever produced.
//
// What that means for each kind of input:
//   - Text is decoded from marked's HTML-escaped form (`&amp;` -> `&`) and placed
//     as a text node, so it can never become an element.
//   - Raw HTML in the file is shown as the literal text it is. An HTML comment is
//     dropped, as GitHub drops it: it is not content.
//   - A link becomes an <a> only when its target parses as an absolute http or
//     https URL; anything else (javascript:, data:, mailto:, a relative path)
//     stays visible as its link text, with the target in the tooltip.
//   - Images are not fetched: the page makes no network request. The alt text
//     stands in for the picture.
//
// The element structure is the one marked's own HTML renderer produced (p, h1-h6,
// ul/ol/li, table/thead/tbody/tr/th/td with `align`, pre > code, blockquote, hr,
// strong, em, del, code, a, br), and GFM task items keep the inert glyph they had
// (`li.taskitem` > `span.tick`), so ui.html's CSS and the broken-table check in
// ui.js apply unchanged.
//
// Pure until called and DOM-agnostic: every function takes the document to build
// with, so node can require this file and drive it with a small fake document
// (tests/ui_test.rs). Like ui-steps.js it is spliced into the page before ui.js,
// which is what puts mdTokensToDom in scope there.
"use strict";

// The named character references a Markdown file actually uses. marked keeps an
// entity it finds in the source as written, so any name missing here is shown
// literally (`&foo;`), which is wrong-looking but never unsafe.
const MD_ENTITIES = {
  amp: "&", lt: "<", gt: ">", quot: "\"", apos: "'", nbsp: "\u00a0",
  copy: "\u00a9", reg: "\u00ae", trade: "\u2122", hellip: "\u2026",
  mdash: "\u2014", ndash: "\u2013", lsquo: "\u2018", rsquo: "\u2019",
  ldquo: "\u201c", rdquo: "\u201d", laquo: "\u00ab", raquo: "\u00bb",
  middot: "\u00b7", bull: "\u2022", times: "\u00d7", divide: "\u00f7",
  deg: "\u00b0", plusmn: "\u00b1", larr: "\u2190", rarr: "\u2192",
  uarr: "\u2191", darr: "\u2193", harr: "\u2194", sect: "\u00a7",
  para: "\u00b6", euro: "\u20ac", yen: "\u00a5", pound: "\u00a3",
};

/// marked hands back inline text HTML-escaped (`<` as `&lt;`, and an entity the
/// author wrote kept as written). A text node wants the characters themselves.
function mdDecodeEntities(s) {
  return String(s == null ? "" : s).replace(/&(#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|[A-Za-z][A-Za-z0-9]{1,31});/g,
    (m, e) => {
      if (e[0] === "#") {
        const n = (e[1] === "x" || e[1] === "X") ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
        // NUL, surrogates and out-of-range code points become U+FFFD, as in HTML.
        if (!(n > 0 && n <= 0x10ffff) || (n >= 0xd800 && n <= 0xdfff)) return "\ufffd";
        return String.fromCodePoint(n);
      }
      return Object.prototype.hasOwnProperty.call(MD_ENTITIES, e) ? MD_ENTITIES[e] : m;
    });
}

/// The only value a browser would ACT on rather than show is a link target, so
/// it is a closed set: an absolute http or https URL, decided by the URL parser
/// rather than by a pattern. Returns the normalised URL, or null.
function mdSafeHref(raw) {
  const s = String(raw == null ? "" : raw).trim();
  if (!s) return null;
  let u;
  try { u = new URL(s); } catch (_) { return null; }
  return (u.protocol === "http:" || u.protocol === "https:") ? u.href : null;
}

// True when the text is one or more HTML comments and nothing else. A loop, not a regex: the
// nested `(?:<!--[\s\S]*?-->\s*)+$` form backtracks exponentially on an unclosed `<!--`.
function onlyComments(raw) {
  let t = String(raw).trim();
  if (!t.startsWith("<!--")) return false;
  while (t.startsWith("<!--")) {
    const end = t.indexOf("-->", 4);
    if (end < 0) return false;
    t = t.slice(end + 3).trimStart();
  }
  return t === "";
}

function mdText(doc, parent, s) {
  if (s) parent.appendChild(doc.createTextNode(s));
}

function mdEl(doc, parent, tag, cls) {
  const e = doc.createElement(tag);
  if (cls) e.className = cls;
  parent.appendChild(e);
  return e;
}

/// Inline tokens into `parent`.
function mdInline(doc, parent, tokens) {
  for (const t of tokens || []) {
    switch (t.type) {
      case "text":
        if (t.tokens && t.tokens.length) mdInline(doc, parent, t.tokens);
        else mdText(doc, parent, mdDecodeEntities(t.text));
        break;
      case "escape":
        mdText(doc, parent, mdDecodeEntities(t.text));
        break;
      case "strong": case "em": case "del":
        mdInline(doc, mdEl(doc, parent, t.type), t.tokens);
        break;
      case "codespan":
        mdText(doc, mdEl(doc, parent, "code"), mdDecodeEntities(t.text));
        break;
      case "br":
        mdEl(doc, parent, "br");
        break;
      case "link": {
        const href = mdSafeHref(t.href);
        const a = mdEl(doc, parent, href ? "a" : "span");
        if (href) {
          a.setAttribute("href", href);
          a.setAttribute("target", "_blank");
          a.setAttribute("rel", "noopener noreferrer");
        }
        const title = t.title ? mdDecodeEntities(t.title) : (href ? "" : String(t.href || ""));
        if (title) a.setAttribute("title", title);
        mdInline(doc, a, t.tokens);
        break;
      }
      case "image":
        // No fetch: the page is offline by contract. The alt text stands in.
        mdText(doc, parent, mdDecodeEntities(t.text));
        break;
      case "html":
        if (!onlyComments(t.text || "")) mdText(doc, parent, t.text || t.raw || "");
        break;
      default:
        mdText(doc, parent, t.raw || mdDecodeEntities(t.text));
    }
  }
}

/// The children of one list item. A tight item's text sits directly in the
/// <li>; a loose one gets a paragraph, exactly as marked's renderer did.
function mdListItem(doc, li, item, loose) {
  for (const t of item.tokens || []) {
    if (t.type === "text") {
      const host = loose ? mdEl(doc, li, "p") : li;
      if (t.tokens && t.tokens.length) mdInline(doc, host, t.tokens);
      else mdText(doc, host, mdDecodeEntities(t.text));
    } else {
      mdBlocks(doc, li, [t]);
    }
  }
}

function mdTable(doc, parent, t) {
  const table = mdEl(doc, parent, "table");
  const align = t.align || [];
  const row = (host, cells, tag) => {
    const tr = mdEl(doc, host, "tr");
    (cells || []).forEach((c, i) => {
      const cell = mdEl(doc, tr, tag);
      // `align` is one of a fixed set from the delimiter row, never file text.
      if (align[i] === "left" || align[i] === "right" || align[i] === "center") {
        cell.setAttribute("align", align[i]);
      }
      mdInline(doc, cell, c.tokens);
    });
  };
  row(mdEl(doc, table, "thead"), t.header, "th");
  if (t.rows && t.rows.length) {
    const tbody = mdEl(doc, table, "tbody");
    for (const r of t.rows) row(tbody, r, "td");
  }
}

/// Block tokens into `parent`.
function mdBlocks(doc, parent, tokens) {
  for (const t of tokens || []) {
    switch (t.type) {
      case "space": case "def":
        break;
      case "paragraph":
        mdInline(doc, mdEl(doc, parent, "p"), t.tokens);
        break;
      case "heading": {
        const d = Math.min(6, Math.max(1, Number(t.depth) || 1));
        mdInline(doc, mdEl(doc, parent, "h" + d), t.tokens);
        break;
      }
      case "code": {
        const code = mdEl(doc, mdEl(doc, parent, "pre"), "code");
        // the language tag is file text too, so it is reduced to a class-safe word
        const lang = String(t.lang || "").match(/^[A-Za-z0-9_+-]+/);
        if (lang) code.className = "language-" + lang[0];
        mdText(doc, code, t.text);
        break;
      }
      case "blockquote":
        mdBlocks(doc, mdEl(doc, parent, "blockquote"), t.tokens);
        break;
      case "hr":
        mdEl(doc, parent, "hr");
        break;
      case "list": {
        const list = mdEl(doc, parent, t.ordered ? "ol" : "ul");
        const start = Number(t.start);
        if (t.ordered && Number.isInteger(start) && start !== 1) list.setAttribute("start", String(start));
        for (const item of t.items || []) {
          const li = mdEl(doc, list, "li");
          if (item.task) {
            li.className = "taskitem";
            const tick = mdEl(doc, li, "span", item.checked ? "tick done" : "tick todo");
            mdText(doc, tick, item.checked ? "\u2611" : "\u2610");
            mdText(doc, li, " ");
          }
          mdListItem(doc, li, item, !!(t.loose || item.loose));
        }
        break;
      }
      case "table":
        mdTable(doc, parent, t);
        break;
      case "html":
        // Raw HTML is shown as the source text it is, never parsed. A block that
        // is only comments is dropped, as GitHub drops it.
        if (!onlyComments(t.text || "")) {
          mdText(doc, mdEl(doc, parent, "div", "mdraw"), String(t.text || "").replace(/\s+$/, ""));
        }
        break;
      case "text":
        if (t.tokens && t.tokens.length) mdInline(doc, mdEl(doc, parent, "p"), t.tokens);
        else mdText(doc, mdEl(doc, parent, "p"), mdDecodeEntities(t.text));
        break;
      default:
        // A token type this renderer does not know is shown as its source.
        if (t.raw) mdText(doc, mdEl(doc, parent, "div", "mdraw"), t.raw);
    }
  }
}

/// Render marked's token list into `parent`, using `doc` to create nodes.
function mdTokensToDom(doc, parent, tokens) {
  mdBlocks(doc, parent, tokens);
  return parent;
}

if (typeof module !== "undefined" && module.exports) {
  module.exports = { mdTokensToDom, mdDecodeEntities, mdSafeHref };
}
