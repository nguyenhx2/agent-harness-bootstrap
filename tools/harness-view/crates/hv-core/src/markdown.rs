//! Markdown into blocks, for the detail pane and the Plan page (IMPLEMENTATION.md section 3.2,
//! slice B1).
//!
//! The text is repository content, so it is data from start to end:
//!
//! - Every block's inline text is kept as Markdown *source* that this module wrote itself, for
//!   Slint's `StyledText::from_markdown`: emphasis, strong, strike-through, code spans and links
//!   survive, and every other character of the original is backslash-escaped, so nothing in the
//!   file can be read as markup the renderer did not get from here. `Inline::plain` is the same
//!   text without markup, for the plain-text fallback when the renderer refuses the source.
//! - Raw HTML, inline or as a block, is shown as the text it is. It is never interpreted. A block
//!   that is one comment is a block of its own kind, for a quieter look.
//! - A link stays a link only when it goes to `http://` or `https://`, or to a path inside the
//!   repository (`link_target`). Anything else - `javascript:`, `file:`, `data:`, an absolute
//!   path, a `..` that climbs out of the root - keeps its text and loses its target.
//!
//! Nothing here can panic on input: pulldown-cmark accepts every string, and the walk below only
//! pushes and pops its own stack.

use crate::code::{Code, Lang};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::sync::Arc;

/// Text with its inline formatting, in two forms.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inline {
    /// Markdown source written by this module: safe for `StyledText::from_markdown`.
    pub md: String,
    /// The same text with no markup.
    pub plain: String,
}

impl Inline {
    pub fn plain(text: &str) -> Inline {
        Inline { md: escape(text), plain: text.to_string() }
    }

    pub fn is_empty(&self) -> bool {
        self.plain.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Level 1 to 6.
    Heading { level: u8, text: Inline },
    Paragraph(Inline),
    /// A list entry; `depth` 0 is the outermost list. `marker` is "1." for an ordered list and
    /// "-" for a bullet.
    ListItem { depth: usize, marker: String, text: Inline },
    /// A task-list entry (`- [ ]` or `- [x]`).
    TaskItem { depth: usize, done: bool, text: Inline },
    /// A fenced or indented code block, verbatim. `lang` is the fence's first word, or "".
    Code { lang: String, code: Arc<Code> },
    Table { align: Vec<Align>, header: Vec<Inline>, rows: Vec<Vec<Inline>> },
    /// A paragraph inside a block quote; `depth` is how many quotes deep.
    Quote { depth: usize, text: Inline },
    Rule,
    /// Raw HTML, shown as its source text.
    Html(Arc<Code>),
    /// What an HTML comment says, without its signs.
    Comment(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

/// Where a link may take the reader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// An `http://` or `https://` address, opened in the browser.
    Web(String),
    /// A repository-relative path, `/`-separated, never climbing above the root; opened in the
    /// detail pane (where `preview::read` applies the access boundary again).
    File(String),
}

/// What `href`, found in the file at `base` (repository-relative), may open; `None` keeps the
/// link's text and drops its target.
pub fn link_target(base: &str, href: &str) -> Option<LinkTarget> {
    let h = href.trim();
    if h.is_empty() || h.chars().any(char::is_control) {
        return None;
    }
    let lower = h.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        // A host is required: `https://` alone opens nothing useful.
        return (h.len() > lower.find("//").unwrap_or(0) + 2).then(|| LinkTarget::Web(h.to_string()));
    }
    // Any other scheme (javascript:, file:, data:, mailto:, vbscript:) is refused. A colon in
    // the first segment is a scheme or a Windows drive; both are refused.
    let first = h.split(['/', '?', '#']).next().unwrap_or("");
    if first.contains(':') || h.starts_with('/') || h.starts_with('\\') || h.starts_with('#') {
        return None;
    }
    // Drop the fragment and the query: the pane opens files, not places in them.
    let path = h.split(['#', '?']).next().unwrap_or("");
    if path.is_empty() || path.contains('\\') {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    parts.pop(); // the file's own name: links are relative to its folder
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(LinkTarget::File(parts.join("/")))
}

/// Open `url` (already checked to be `http(s)://`) in the system browser, without a shell: the
/// address is one argument of a fixed program.
pub fn open_web(url: &str) {
    if cfg!(test) || !matches!(link_target("", url), Some(LinkTarget::Web(_))) {
        return;
    }
    #[cfg(windows)]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = r {
        crate::log::warn(format!("open {url}: {e}"));
    }
}

/// Backslash-escape every ASCII punctuation character, so the text reads as itself in Markdown.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        match c {
            // A line break inside inline text is a space; a block never spans paragraphs here.
            '\n' | '\r' => out.push(' '),
            // NUL marks a link destination while a link is open (`close_link`); text never
            // carries one.
            '\u{0}' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

/// A code span holding `text` exactly: a fence of backticks longer than any run inside it.
fn code_span(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') || text.starts_with(' ') { " " } else { "" };
    let body = text.replace(['\n', '\r'], " ");
    format!("{fence}{pad}{body}{pad}{fence}")
}

/// A link destination that the Markdown parser reads back unchanged.
fn url_source(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '\\' => out.push_str("%5C"),
            c => out.push(c),
        }
    }
    out
}

#[derive(Default)]
struct Inl {
    md: String,
    plain: String,
    /// Open links: (kept as a link, destination stashed in `md`).
    links: Vec<(bool, bool)>,
}

impl Inl {
    fn text(&mut self, t: &str) {
        self.md.push_str(&escape(t));
        self.plain.push_str(&t.replace(['\n', '\r'], " ").replace('\u{0}', "\u{fffd}"));
    }
    fn mark(&mut self, m: &str) {
        self.md.push_str(m);
    }
    fn take(&mut self) -> Inline {
        let i = Inline { md: self.md.trim().to_string(), plain: self.plain.trim().to_string() };
        *self = Inl::default();
        i
    }
    fn is_empty(&self) -> bool {
        self.plain.trim().is_empty()
    }
}

/// Where the walk is, innermost last.
enum Ctx {
    /// A list: `Some(next number)` for an ordered one.
    List(Option<u64>),
    /// A list entry: its marker and whether it is a task (and done).
    Item { marker: String, task: Option<bool>, flushed: bool },
    Quote,
    Table,
}

struct Walk<'a> {
    base: &'a str,
    out: Vec<Block>,
    stack: Vec<Ctx>,
    inl: Inl,
    heading: Option<u8>,
    code: Option<(String, String)>,
    html: Option<String>,
    table_align: Vec<Align>,
    table_head: Vec<Inline>,
    table_rows: Vec<Vec<Inline>>,
    row: Vec<Inline>,
    in_head: bool,
    in_cell: bool,
    image: usize,
}

impl Walk<'_> {
    fn list_depth(&self) -> usize {
        self.stack.iter().filter(|c| matches!(c, Ctx::List(_))).count().saturating_sub(1)
    }
    fn quote_depth(&self) -> usize {
        self.stack.iter().filter(|c| matches!(c, Ctx::Quote)).count()
    }
    fn in_item(&self) -> bool {
        self.stack.iter().any(|c| matches!(c, Ctx::Item { .. }))
    }

    /// Emit the innermost list entry's text gathered so far, if it has not been emitted yet.
    fn flush_item(&mut self) {
        let depth = self.list_depth();
        let Some(Ctx::Item { marker, task, flushed }) =
            self.stack.iter_mut().rev().find(|c| matches!(c, Ctx::Item { .. }))
        else {
            return;
        };
        if *flushed && self.inl.is_empty() {
            return;
        }
        let text = self.inl.take();
        let block = match task {
            Some(done) => Block::TaskItem { depth, done: *done, text },
            None => Block::ListItem { depth, marker: marker.clone(), text },
        };
        *flushed = true;
        self.out.push(block);
    }

    /// A block-level thing starts inside a list entry: the entry's text so far comes first.
    fn before_block(&mut self) {
        if self.in_item() && !self.inl.is_empty() {
            self.flush_item();
        }
    }

    fn event(&mut self, ev: Event<'_>) {
        if let Some(h) = self.html.as_mut() {
            match ev {
                Event::Html(t) | Event::Text(t) => {
                    h.push_str(&t);
                    return;
                }
                Event::End(TagEnd::HtmlBlock) => {
                    let t = self.html.take().unwrap_or_default();
                    let t = t.trim_end().to_string();
                    if !t.is_empty() {
                        self.out.push(html(t));
                    }
                    return;
                }
                _ => {}
            }
        }
        if let Some((_, text)) = self.code.as_mut() {
            match ev {
                Event::Text(t) => {
                    text.push_str(&t);
                    return;
                }
                Event::End(TagEnd::CodeBlock) => {
                    if let Some((lang, mut text)) = self.code.take() {
                        if text.ends_with('\n') {
                            text.pop();
                        }
                        let code = Arc::new(Code::new(Lang::named(&lang), text));
                        self.out.push(Block::Code { lang, code });
                    }
                    return;
                }
                _ => return,
            }
        }
        match ev {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => self.inl.text(&t),
            Event::Code(t) => {
                let t = t.replace('\u{0}', "\u{fffd}");
                self.inl.md.push_str(&code_span(&t));
                self.inl.plain.push_str(&t);
            }
            Event::InlineHtml(t) | Event::Html(t) | Event::InlineMath(t) | Event::DisplayMath(t) => {
                self.inl.text(&t)
            }
            Event::FootnoteReference(t) => self.inl.text(&format!("[^{t}]")),
            Event::SoftBreak => {
                self.inl.md.push(' ');
                self.inl.plain.push(' ');
            }
            Event::HardBreak => {
                self.inl.md.push(' ');
                self.inl.plain.push(' ');
            }
            Event::Rule => {
                self.before_block();
                self.out.push(Block::Rule);
            }
            Event::TaskListMarker(done) => {
                if let Some(Ctx::Item { task, .. }) = self.stack.last_mut() {
                    *task = Some(done);
                }
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => {
                // Paragraphs of one list entry run together; elsewhere each is its own block.
                if self.in_item() && !self.inl.is_empty() {
                    self.inl.md.push(' ');
                    self.inl.plain.push(' ');
                }
            }
            Tag::Heading { level, .. } => {
                self.before_block();
                self.heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
            }
            Tag::BlockQuote(_) => {
                self.before_block();
                self.stack.push(Ctx::Quote);
            }
            Tag::CodeBlock(kind) => {
                self.before_block();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Tag::HtmlBlock => {
                self.before_block();
                self.html = Some(String::new());
            }
            Tag::List(start) => {
                self.before_block();
                self.stack.push(Ctx::List(start));
            }
            Tag::Item => {
                let marker = match self.stack.iter_mut().rev().find(|c| matches!(c, Ctx::List(_))) {
                    Some(Ctx::List(Some(n))) => {
                        let m = format!("{n}.");
                        *n += 1;
                        m
                    }
                    _ => "-".to_string(),
                };
                self.stack.push(Ctx::Item { marker, task: None, flushed: false });
            }
            Tag::Table(align) => {
                self.before_block();
                self.stack.push(Ctx::Table);
                self.table_align = align
                    .iter()
                    .map(|a| match a {
                        Alignment::None => Align::None,
                        Alignment::Left => Align::Left,
                        Alignment::Center => Align::Center,
                        Alignment::Right => Align::Right,
                    })
                    .collect();
                self.table_head.clear();
                self.table_rows.clear();
            }
            Tag::TableHead => {
                self.in_head = true;
                self.row.clear();
            }
            Tag::TableRow => self.row.clear(),
            Tag::TableCell => {
                self.in_cell = true;
                self.inl = Inl::default();
            }
            Tag::Emphasis => self.inl.mark("*"),
            Tag::Strong => self.inl.mark("**"),
            Tag::Strikethrough => self.inl.mark("~~"),
            Tag::Link { dest_url, .. } => {
                let target = link_target(self.base, &dest_url);
                let keep = target.is_some() && self.image == 0;
                if keep {
                    self.inl.mark("[");
                }
                self.inl.links.push((keep, target.is_some()));
                if let Some(t) = target {
                    // Stash the destination behind a marker the end tag replaces.
                    let url = match t {
                        LinkTarget::Web(u) => u,
                        LinkTarget::File(p) => p,
                    };
                    self.inl.md.push('\u{0}');
                    self.inl.md.push_str(&url_source(&url));
                    self.inl.md.push('\u{0}');
                }
            }
            Tag::Image { .. } => {
                self.image += 1;
            }
            Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_)
            | Tag::Superscript
            | Tag::Subscript => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => {
                if self.in_item() || self.in_cell {
                    return;
                }
                let text = self.inl.take();
                if text.is_empty() {
                    return;
                }
                let q = self.quote_depth();
                self.out.push(if q > 0 { Block::Quote { depth: q, text } } else { Block::Paragraph(text) });
            }
            TagEnd::Heading(_) => {
                let level = self.heading.take().unwrap_or(1);
                let text = self.inl.take();
                self.out.push(Block::Heading { level, text });
            }
            TagEnd::BlockQuote(_) => {
                if let Some(pos) = self.stack.iter().rposition(|c| matches!(c, Ctx::Quote)) {
                    self.stack.truncate(pos);
                }
            }
            TagEnd::List(_) => {
                if let Some(pos) = self.stack.iter().rposition(|c| matches!(c, Ctx::List(_))) {
                    self.stack.truncate(pos);
                }
            }
            TagEnd::Item => {
                self.flush_item();
                if let Some(pos) = self.stack.iter().rposition(|c| matches!(c, Ctx::Item { .. })) {
                    self.stack.truncate(pos);
                }
            }
            TagEnd::TableCell => {
                self.in_cell = false;
                let cell = self.inl.take();
                self.row.push(cell);
            }
            TagEnd::TableHead => {
                self.in_head = false;
                self.table_head = std::mem::take(&mut self.row);
            }
            TagEnd::TableRow => {
                let row = std::mem::take(&mut self.row);
                self.table_rows.push(row);
            }
            TagEnd::Table => {
                if let Some(pos) = self.stack.iter().rposition(|c| matches!(c, Ctx::Table)) {
                    self.stack.truncate(pos);
                }
                self.out.push(Block::Table {
                    align: std::mem::take(&mut self.table_align),
                    header: std::mem::take(&mut self.table_head),
                    rows: std::mem::take(&mut self.table_rows),
                });
            }
            TagEnd::Emphasis => self.inl.mark("*"),
            TagEnd::Strong => self.inl.mark("**"),
            TagEnd::Strikethrough => self.inl.mark("~~"),
            TagEnd::Link => {
                let (keep, stashed) = self.inl.links.pop().unwrap_or((false, false));
                if stashed {
                    let md = std::mem::take(&mut self.inl.md);
                    self.inl.md = close_link(md, keep);
                }
            }
            TagEnd::Image => {
                self.image = self.image.saturating_sub(1);
            }
            _ => {}
        }
    }
}

/// A block of raw HTML: a comment and nothing else, or code.
fn html(text: String) -> Block {
    match text.trim().strip_prefix("<!--").and_then(|t| t.split_once("-->")) {
        Some((inside, "")) => Block::Comment(inside.trim().to_string()),
        _ => Block::Html(Arc::new(Code::new(Lang::Html, text))),
    }
}

/// Finish the innermost open link in `md`: move its stashed destination to the end as
/// `](url)`, or drop the destination when the link is not kept.
fn close_link(md: String, keep: bool) -> String {
    // The destination sits between the last two NUL markers.
    let Some(end) = md.rfind('\u{0}') else { return md };
    let Some(start) = md.get(..end).and_then(|s| s.rfind('\u{0}')) else { return md };
    let url = md.get(start + 1..end).unwrap_or("").to_string();
    let mut out = String::with_capacity(md.len() + 4);
    out.push_str(md.get(..start).unwrap_or(""));
    out.push_str(md.get(end + 1..).unwrap_or(""));
    if keep {
        out.push_str("](");
        out.push_str(&url);
        out.push(')');
    }
    out
}

/// Parse `text` (a Markdown file without its frontmatter) found at repository path `base` into
/// blocks. Links are resolved against `base`'s folder.
pub fn parse_at(base: &str, text: &str) -> Vec<Block> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let mut w = Walk {
        base,
        out: Vec::new(),
        stack: Vec::new(),
        inl: Inl::default(),
        heading: None,
        code: None,
        html: None,
        table_align: Vec::new(),
        table_head: Vec::new(),
        table_rows: Vec::new(),
        row: Vec::new(),
        in_head: false,
        in_cell: false,
        image: 0,
    };
    for ev in Parser::new_ext(text, opts) {
        w.event(ev);
    }
    // A document that ends inside an open entry (it cannot, but cheaply) keeps its text.
    if !w.inl.is_empty() {
        let text = w.inl.take();
        w.out.push(Block::Paragraph(text));
    }
    w.out
}

/// `parse_at` for text with no file of its own: only web links stay active.
pub fn parse(text: &str) -> Vec<Block> {
    parse_at("", text)
}

/// Split a leading `---` frontmatter block off `text`: (frontmatter lines, body). The body is the
/// whole text when there is no closed frontmatter.
pub fn split_frontmatter(text: &str) -> (Option<&str>, &str) {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = t.strip_prefix("---\n").or_else(|| t.strip_prefix("---\r\n")) else {
        return (None, text);
    };
    let mut pos = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            let fm = rest.get(..pos).unwrap_or("");
            let body = rest.get(pos + line.len()..).unwrap_or("");
            return (Some(fm), body);
        }
        pos += line.len();
    }
    (None, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md_of(b: &Block) -> &str {
        match b {
            Block::Paragraph(i) | Block::Heading { text: i, .. } | Block::Quote { text: i, .. } => &i.md,
            Block::ListItem { text, .. } | Block::TaskItem { text, .. } => &text.md,
            _ => "",
        }
    }

    #[test]
    fn headings_lists_tasks_code_and_rules() {
        let b = parse("# Title\n\nSome *em* and **strong**.\n\n- one\n  - nested\n- two\n\n1. first\n2. second\n\n- [ ] todo\n- [x] done\n\n```rust\nfn main() {}\n```\n\n---\n\n> quoted\n");
        assert_eq!(b[0], Block::Heading { level: 1, text: Inline { md: "Title".into(), plain: "Title".into() } });
        assert_eq!(md_of(&b[1]), "Some *em* and **strong**\\.");
        assert!(matches!(&b[2], Block::ListItem { depth: 0, marker, text } if marker == "-" && text.plain == "one"));
        assert!(matches!(&b[3], Block::ListItem { depth: 1, text, .. } if text.plain == "nested"));
        assert!(matches!(&b[4], Block::ListItem { depth: 0, text, .. } if text.plain == "two"));
        assert!(matches!(&b[5], Block::ListItem { marker, .. } if marker == "1."));
        assert!(matches!(&b[6], Block::ListItem { marker, .. } if marker == "2."));
        assert!(matches!(&b[7], Block::TaskItem { done: false, text, .. } if text.plain == "todo"));
        assert!(matches!(&b[8], Block::TaskItem { done: true, .. }));
        assert!(matches!(&b[9], Block::Code { lang, code } if lang == "rust" && code.lang() == Lang::Rust && code.text() == "fn main() {}"));
        assert_eq!(b[10], Block::Rule);
        assert!(matches!(&b[11], Block::Quote { depth: 1, text } if text.plain == "quoted"));
    }

    #[test]
    fn a_table_keeps_its_cells_and_alignment() {
        let b = parse("| Task | Status |\n|:-----|------:|\n| T-1 | `Active` |\n| T-2 | Done |\n");
        let Block::Table { align, header, rows } = &b[0] else { panic!("{b:?}") };
        assert_eq!(align, &[Align::Left, Align::Right]);
        assert_eq!(header[0].plain, "Task");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1].md, "`Active`");
        assert_eq!(rows[1][0].plain, "T-2");
    }

    /// The acceptance case of slice B1: a `javascript:` link and raw HTML are text, and only
    /// `https?://` and in-root links stay active.
    #[test]
    fn only_web_and_in_root_links_stay_links_and_html_is_text() {
        let src = "[x](javascript:alert(1)) [w](<https://example.com/a b>) [r](../rules/x.md) \
                   [up](../../../etc/passwd) [f](file:///etc/passwd) [d](data:text/html,hi) \
                   [abs](/etc/passwd) <script>alert(1)</script> <b>bold</b>\n\n<div onclick=\"x\">block</div>\n";
        let b = parse_at(".claude/agents/a.md", src);
        let p = md_of(&b[0]);
        assert!(!p.contains("javascript"), "{p}");
        assert!(p.contains("[w](https://example.com/a%20b)"), "{p}");
        assert!(p.contains("[r](.claude/rules/x.md)"), "{p}");
        assert!(!p.contains("passwd)"), "a link out of the root survived: {p}");
        assert!(!p.contains("file:") && !p.contains("](data:"), "{p}");
        // the HTML is escaped text, not a tag
        assert!(p.contains("\\<script\\>"), "{p}");
        let Block::Paragraph(i) = &b[0] else { panic!() };
        assert!(i.plain.contains("<script>alert(1)</script>"));
        assert!(matches!(&b[1], Block::Html(c) if c.text() == "<div onclick=\"x\">block</div>"));
    }

    #[test]
    fn a_comment_alone_is_a_comment_and_one_with_more_is_html() {
        let b = parse("<!-- one\ntwo -->\n\ntext\n\n<!-- a --> <b>c</b>\n\n<!-- open\n");
        assert_eq!(b[0], Block::Comment("one\ntwo".into()));
        assert!(matches!(&b[2], Block::Html(c) if c.text() == "<!-- a --> <b>c</b>"));
        assert!(matches!(&b[3], Block::Html(c) if c.text() == "<!-- open"));
    }

    #[test]
    fn link_targets() {
        assert_eq!(link_target("docs/a.md", "b.md"), Some(LinkTarget::File("docs/b.md".into())));
        assert_eq!(link_target("docs/a.md", "./x/../b.md#part"), Some(LinkTarget::File("docs/b.md".into())));
        assert_eq!(link_target("docs/a.md", "../AGENTS.md"), Some(LinkTarget::File("AGENTS.md".into())));
        assert_eq!(link_target("docs/a.md", "../../x"), None);
        assert_eq!(link_target("docs/a.md", "HTTPS://e.org"), Some(LinkTarget::Web("HTTPS://e.org".into())));
        for bad in ["javascript:alert(1)", "JaVaScRiPt:x", "file:///c", "c:/x", "/abs", "#frag", "", "https://", "mailto:a@b", "a\u{0}b"] {
            assert_eq!(link_target("docs/a.md", bad), None, "{bad}");
        }
    }

    #[test]
    fn escaped_text_reads_back_as_itself() {
        let b = parse("a `b`` c` d \\*e\\* [not a link] 1. x");
        let Block::Paragraph(i) = &b[0] else { panic!() };
        // re-parsing the generated source gives the same plain text
        let again = parse(&i.md);
        let Block::Paragraph(j) = &again[0] else { panic!() };
        assert_eq!(i.plain, j.plain);
    }

    #[test]
    fn frontmatter_is_split_off() {
        assert_eq!(split_frontmatter("---\na: 1\n---\nbody\n"), (Some("a: 1\n"), "body\n"));
        assert_eq!(split_frontmatter("---\r\na: 1\r\n---\r\nbody"), (Some("a: 1\r\n"), "body"));
        assert_eq!(split_frontmatter("no\n---\n"), (None, "no\n---\n"));
        assert_eq!(split_frontmatter("---\nnever closed\n"), (None, "---\nnever closed\n"));
    }

    #[test]
    fn hostile_input_does_not_panic() {
        for s in ["[", "]()", "[a](", "`", "|", "| a |\n|", "- [", "> > >", "\u{0}", "[a](\u{0}b)", "***", "<", "![i](javascript:x)"] {
            let _ = parse_at("a/b.md", s);
        }
    }
}
