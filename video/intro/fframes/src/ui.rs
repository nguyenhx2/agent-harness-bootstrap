//! A small box model for the clip: elements with CSS-like styles, laid out by taffy (flexbox,
//! grid and block layout, the same algorithms a browser runs) and written out as SVG for fframes to
//! draw. Text is measured with the fonts the renderer draws with (see fonts.rs), wrapped the way
//! CSS wraps it (at spaces; between CJK characters except before closing and after opening
//! punctuation), and set line by line on the baseline a CSS line box would give it.

use crate::anim;
use crate::fonts::{Face3, fonts};
use crate::icons;
use std::fmt::Write as _;
use taffy::prelude::*;

// ---------------------------------------------------------------- text properties

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fam {
    Sans,
    Mono,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LineH {
    Normal,
    Factor(f32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ws {
    Normal,
    NoWrap,
    PreLine,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
}

/// Inherited text properties an element sets; `None` inherits from the parent.
#[derive(Clone, Default, Debug)]
pub struct Tp {
    pub size: Option<f32>,
    pub weight: Option<u16>,
    pub fam: Option<Fam>,
    pub color: Option<String>,
    pub lh: Option<LineH>,
    pub ls: Option<f32>,
    pub ws: Option<Ws>,
    pub align: Option<Align>,
}

/// Resolved text properties.
#[derive(Clone, Debug)]
pub struct Tc {
    pub size: f32,
    pub weight: u16,
    pub fam: Fam,
    pub color: String,
    pub lh: LineH,
    pub ls: f32,
    pub ws: Ws,
    pub align: Align,
}

impl Tc {
    pub fn root(color: &str) -> Tc {
        Tc {
            size: 16.0,
            weight: 400,
            fam: Fam::Sans,
            color: color.to_string(),
            lh: LineH::Normal,
            ls: 0.0,
            ws: Ws::Normal,
            align: Align::Left,
        }
    }
    fn with(&self, p: &Tp) -> Tc {
        Tc {
            size: p.size.unwrap_or(self.size),
            weight: p.weight.unwrap_or(self.weight),
            fam: p.fam.unwrap_or(self.fam),
            color: p.color.clone().unwrap_or_else(|| self.color.clone()),
            lh: p.lh.unwrap_or(self.lh),
            ls: p.ls.unwrap_or(self.ls),
            ws: p.ws.unwrap_or(self.ws),
            align: p.align.unwrap_or(self.align),
        }
    }
}

/// A run of text inside a text element, with its own overrides (a `<span>`).
#[derive(Clone, Debug)]
pub struct Span {
    pub text: String,
    pub tp: Tp,
    /// `font-size: 0.9em`: a size relative to the element's.
    pub em: Option<f32>,
    /// `margin-right` after the span.
    pub mr: f32,
}

pub fn span(text: impl Into<String>) -> Span {
    Span {
        text: text.into(),
        tp: Tp::default(),
        em: None,
        mr: 0.0,
    }
}

impl Span {
    pub fn color(mut self, c: &str) -> Self {
        self.tp.color = Some(c.to_string());
        self
    }
    pub fn mono(mut self) -> Self {
        self.tp.fam = Some(Fam::Mono);
        self
    }
    pub fn sans(mut self) -> Self {
        self.tp.fam = Some(Fam::Sans);
        self
    }
    pub fn size(mut self, s: f32) -> Self {
        self.tp.size = Some(s);
        self
    }
    pub fn em(mut self, k: f32) -> Self {
        self.em = Some(k);
        self
    }
    pub fn weight(mut self, w: u16) -> Self {
        self.tp.weight = Some(w);
        self
    }
    pub fn mr(mut self, m: f32) -> Self {
        self.mr = m;
        self
    }
}

// ---------------------------------------------------------------- elements

#[derive(Clone, Debug)]
pub enum Kind {
    Box,
    Text(Vec<Span>),
    /// Raw SVG drawn in a box of the given size, its origin at the box's top left.
    Svg {
        body: String,
    },
}

#[derive(Clone, Debug)]
pub struct El {
    pub style: Style,
    pub tp: Tp,
    pub bg: Option<String>,
    pub border: Option<(f32, String)>,
    pub dashed: bool,
    pub radius: f32,
    pub circle: bool,
    pub opacity: f32,
    pub tx: f32,
    pub ty: f32,
    /// translate(p%, p%) of the element's own size, then scale(s) about its top left.
    pub pct_scale: Option<(f32, f32)>,
    /// The speech bubble's tail, drawn on its left edge.
    pub tail: Option<(String, String)>,
    /// Children are cut off at the element's own (rounded) edge.
    pub clip: bool,
    pub kind: Kind,
    pub children: Vec<El>,
}

fn base(display: Display) -> El {
    El {
        style: Style {
            display,
            ..Default::default()
        },
        tp: Tp::default(),
        bg: None,
        border: None,
        dashed: false,
        radius: 0.0,
        circle: false,
        opacity: 1.0,
        tx: 0.0,
        ty: 0.0,
        pct_scale: None,
        tail: None,
        clip: false,
        kind: Kind::Box,
        children: Vec::new(),
    }
}

/// `display: block`.
pub fn div() -> El {
    base(Display::Block)
}
/// `display: flex` (a row).
pub fn row() -> El {
    let mut e = base(Display::Flex);
    e.style.flex_direction = FlexDirection::Row;
    e
}
/// `display: flex; flex-direction: column`.
pub fn col() -> El {
    let mut e = base(Display::Flex);
    e.style.flex_direction = FlexDirection::Column;
    e
}
pub fn grid(cols: Vec<TrackSizingFunction>) -> El {
    let mut e = base(Display::Grid);
    e.style.grid_template_columns = cols.into_iter().map(GridTemplateComponent::Single).collect();
    e
}
/// Remotion's AbsoluteFill: absolute, the size of its parent, a flex column.
pub fn fill() -> El {
    let mut e = col();
    e.style.position = Position::Absolute;
    e.style.inset = Rect {
        left: length(0.0),
        right: length(0.0),
        top: length(0.0),
        bottom: length(0.0),
    };
    e
}
pub fn text(s: impl Into<String>) -> El {
    rich(vec![span(s)])
}
pub fn rich(spans: Vec<Span>) -> El {
    let mut e = base(Display::Block);
    e.kind = Kind::Text(spans);
    e
}
/// A Heroicons outline icon (24 x 24 grid, stroke 1.5), vendored in icons.rs.
pub fn icon(name: &str, size: f32, color: &str) -> El {
    let k = size / 24.0;
    let mut body = format!(
        "<g transform=\"scale({k})\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">"
    );
    for d in icons::icon(name) {
        let _ = write!(body, "<path d=\"{d}\"/>");
    }
    body.push_str("</g>");
    svg(size, size, body)
}
/// The project's mark, `w` wide and three quarters as tall: the drawing of
/// tools/harness-view/assets/icon.svg without its margins. Change it there and here together.
/// `on` slides the switch in the eye from off (0, grey) to on (1, as the mark is drawn).
pub fn mark(w: f32, on: f32) -> El {
    let k = w / 1024.0;
    let knob = 384.0 + 256.0 * on;
    let part = |o: f32, lens: &str| {
        format!(
            "<path fill=\"{lens}\" opacity=\"{o:.3}\" d=\"M0 512C0 504.704 13.824 477.939 30.72 450.56C158.72 243.2 317.44 128 512 128C706.56 128 865.28 243.2 993.28 450.56C1010.18 477.939 1024 504.704 1024 512C1024 519.296 1010.18 546.061 993.28 573.44C865.28 780.8 706.56 896 512 896C317.44 896 158.72 780.8 30.72 573.44C13.824 546.061 0 519.296 0 512Z\"/>"
        )
    };
    svg(
        w,
        w * 0.75,
        format!(
            "<g transform=\"scale({k}) translate(0 -128)\">{}{}<rect x=\"192\" y=\"320\" width=\"640\" height=\"384\" rx=\"192\" fill=\"#101B33\"/><circle cx=\"{knob:.1}\" cy=\"512\" r=\"128\" fill=\"#EAF4FC\"/></g>",
            part(1.0, "#465069"),
            part(on.clamp(0.0, 1.0), "#3B6FE0"),
        ),
    )
}
pub fn svg(w: f32, h: f32, body: String) -> El {
    let mut e = base(Display::Block);
    e.style.size = Size {
        width: length(w),
        height: length(h),
    };
    e.style.flex_shrink = 0.0;
    e.kind = Kind::Svg { body };
    e
}

impl El {
    pub fn kid(mut self, c: El) -> Self {
        self.children.push(c);
        self
    }
    pub fn kids(mut self, cs: impl IntoIterator<Item = El>) -> Self {
        self.children.extend(cs);
        self
    }
    pub fn opt(mut self, c: Option<El>) -> Self {
        if let Some(c) = c {
            self.children.push(c);
        }
        self
    }

    // layout
    pub fn gap(mut self, g: f32) -> Self {
        self.style.gap = Size {
            width: length(g),
            height: length(g),
        };
        self
    }
    pub fn gap2(mut self, row_gap: f32, col_gap: f32) -> Self {
        self.style.gap = Size {
            width: length(col_gap),
            height: length(row_gap),
        };
        self
    }
    pub fn items(mut self, a: AlignItems) -> Self {
        self.style.align_items = a;
        self
    }
    pub fn justify(mut self, j: JustifyContent) -> Self {
        self.style.justify_content = j;
        self
    }
    pub fn pad(mut self, v: f32, h: f32) -> Self {
        self.style.padding = Rect {
            top: length(v),
            bottom: length(v),
            left: length(h),
            right: length(h),
        };
        self
    }
    pub fn pad4(mut self, t: f32, r: f32, b: f32, l: f32) -> Self {
        self.style.padding = Rect {
            top: length(t),
            bottom: length(b),
            left: length(l),
            right: length(r),
        };
        self
    }
    pub fn w(mut self, w: f32) -> Self {
        self.style.size.width = length(w);
        self
    }
    /// A share of the parent's width, 0 to 1.
    pub fn w_pct(mut self, k: f32) -> Self {
        self.style.size.width = percent(k);
        self
    }
    pub fn h(mut self, h: f32) -> Self {
        self.style.size.height = length(h);
        self
    }
    pub fn min_h(mut self, h: f32) -> Self {
        self.style.min_size.height = length(h);
        self
    }
    pub fn max_w(mut self, w: f32) -> Self {
        self.style.max_size.width = length(w);
        self
    }
    pub fn mt(mut self, m: f32) -> Self {
        self.style.margin.top = length(m);
        self
    }
    pub fn mb(mut self, m: f32) -> Self {
        self.style.margin.bottom = length(m);
        self
    }
    pub fn ml_auto(mut self) -> Self {
        self.style.margin.left = auto();
        self
    }
    pub fn mt_auto(mut self) -> Self {
        self.style.margin.top = auto();
        self
    }
    pub fn ml(mut self, m: f32) -> Self {
        self.style.margin.left = length(m);
        self
    }
    pub fn mx_auto(mut self) -> Self {
        self.style.margin.left = auto();
        self.style.margin.right = auto();
        self
    }
    pub fn no_shrink(mut self) -> Self {
        self.style.flex_shrink = 0.0;
        self
    }
    /// `position: absolute` with the given insets (None = auto).
    pub fn abs(mut self, top: Option<f32>, right: Option<f32>, bottom: Option<f32>, left: Option<f32>) -> Self {
        let f = |v: Option<f32>| v.map(length).unwrap_or(auto());
        self.style.position = Position::Absolute;
        self.style.inset = Rect {
            top: f(top),
            right: f(right),
            bottom: f(bottom),
            left: f(left),
        };
        self
    }
    /// `position: relative`: the box its absolute children are placed in.
    pub fn relative(mut self) -> Self {
        self.style.position = Position::Relative;
        self
    }

    // paint
    pub fn bg(mut self, c: &str) -> Self {
        self.bg = Some(c.to_string());
        self
    }
    pub fn border(mut self, w: f32, c: &str) -> Self {
        self.border = Some((w, c.to_string()));
        self.style.border = Rect {
            top: length(w),
            bottom: length(w),
            left: length(w),
            right: length(w),
        };
        self
    }
    /// Turn a block into a flex row (`display: flex` on a card).
    pub fn into_row(mut self, gap: f32) -> Self {
        self.style.display = Display::Flex;
        self.style.flex_direction = FlexDirection::Row;
        self.gap(gap)
    }
    /// Turn a block into a flex column.
    pub fn into_col(mut self, gap: f32) -> Self {
        self.style.display = Display::Flex;
        self.style.flex_direction = FlexDirection::Column;
        self.gap(gap)
    }
    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }
    /// Take the room the siblings leave (`flex: 1`), without growing past it.
    pub fn grow(mut self) -> Self {
        self.style.flex_grow = 1.0;
        self.style.flex_shrink = 1.0;
        self.style.min_size.width = length(0.0);
        self
    }
    /// The same in a column.
    pub fn grow_v(mut self) -> Self {
        self.style.flex_grow = 1.0;
        self.style.flex_shrink = 1.0;
        self.style.min_size.height = length(0.0);
        self
    }
    pub fn dashed(mut self) -> Self {
        self.dashed = true;
        self
    }
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    pub fn circle(mut self) -> Self {
        self.circle = true;
        self
    }
    pub fn op(mut self, o: f32) -> Self {
        self.opacity *= o;
        self
    }
    pub fn ty(mut self, y: f32) -> Self {
        self.ty += y;
        self
    }
    pub fn tx(mut self, x: f32) -> Self {
        self.tx += x;
        self
    }
    /// The standard entrance (see anim::enter): fade plus a short rise.
    pub fn enter(self, t: f32, a: f32, dur: f32, dist: f32) -> Self {
        let (k, y) = anim::enter(t, a, dur, dist);
        self.op(k).ty(y)
    }
    pub fn pct_scale(mut self, pct: f32, scale: f32) -> Self {
        self.pct_scale = Some((pct, scale));
        self
    }
    pub fn tail(mut self, fill: &str, stroke: &str) -> Self {
        self.tail = Some((fill.to_string(), stroke.to_string()));
        self
    }

    // text
    pub fn size(mut self, s: f32) -> Self {
        self.tp.size = Some(s);
        self
    }
    pub fn weight(mut self, w: u16) -> Self {
        self.tp.weight = Some(w);
        self
    }
    pub fn mono(mut self) -> Self {
        self.tp.fam = Some(Fam::Mono);
        self
    }
    pub fn sans(mut self) -> Self {
        self.tp.fam = Some(Fam::Sans);
        self
    }
    pub fn color(mut self, c: &str) -> Self {
        self.tp.color = Some(c.to_string());
        self
    }
    /// Set this text inline in its parent: its own text properties move onto its spans, so the
    /// line box takes the parent's strut (a `<span style="font-size: 27px">` inside a 33 px div).
    pub fn inline(mut self) -> Self {
        if let Kind::Text(spans) = &mut self.kind {
            let own = std::mem::take(&mut self.tp);
            for sp in spans.iter_mut() {
                let t = &mut sp.tp;
                if t.size.is_none() && sp.em.is_none() {
                    t.size = own.size;
                }
                t.weight = t.weight.or(own.weight);
                t.fam = t.fam.or(own.fam);
                if t.color.is_none() {
                    t.color = own.color.clone();
                }
                t.ls = t.ls.or(own.ls);
            }
            self.tp.ws = own.ws;
            self.tp.align = own.align;
            self.tp.lh = own.lh;
        }
        self
    }
    pub fn lh(mut self, k: f32) -> Self {
        self.tp.lh = Some(LineH::Factor(k));
        self
    }
    pub fn lh_px(mut self, px: f32) -> Self {
        // A line-height in px is a factor of the element's own size; resolved at layout.
        self.tp.lh = Some(LineH::Factor(-px));
        self
    }
    pub fn ls(mut self, px: f32) -> Self {
        self.tp.ls = Some(px);
        self
    }
    pub fn nowrap(mut self) -> Self {
        self.tp.ws = Some(Ws::NoWrap);
        self
    }
    pub fn preline(mut self) -> Self {
        self.tp.ws = Some(Ws::PreLine);
        self
    }
    pub fn center(mut self) -> Self {
        self.tp.align = Some(Align::Center);
        self
    }
}

// ---------------------------------------------------------------- text layout

#[derive(Clone, Debug)]
struct RSpan {
    fam: Fam,
    size: f32,
    weight: u16,
    color: String,
    ls: f32,
    lh: LineH,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum TokKind {
    Word,
    Space,
    Cjk,
    Newline,
}

#[derive(Clone, Debug)]
struct Tok {
    text: String,
    span: usize,
    kind: TokKind,
    width: f32,
}

#[derive(Clone, Debug)]
pub struct TextData {
    tc: Tc,
    spans: Vec<RSpan>,
    toks: Vec<Tok>,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x9FFF | 0xFF00..=0xFFEF)
}
fn no_break_before(c: char) -> bool {
    "、。，．」』）〕】ー々ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ・：；？！)]}〜".contains(c)
}
fn no_break_after(c: char) -> bool {
    "「『（〔【([{".contains(c)
}

/// Faces for a run of text: the family's own face, Noto Sans JP for what it has no glyph for.
fn runs(fam: Fam, text: &str) -> Vec<(Face3, String)> {
    let f = fonts();
    let primary = match fam {
        Fam::Sans => Face3::Inter,
        Fam::Mono => Face3::Mono,
    };
    let mut out: Vec<(Face3, String)> = Vec::new();
    for c in text.chars() {
        let face = if c == ' ' || f.has(primary, c) {
            primary
        } else {
            Face3::Jp
        };
        match out.last_mut() {
            Some((lf, s)) if *lf == face => s.push(c),
            _ => out.push((face, c.to_string())),
        }
    }
    out
}

fn run_width(sp: &RSpan, text: &str) -> f32 {
    let f = fonts();
    let w: f32 = runs(sp.fam, text)
        .iter()
        .map(|(face, s)| f.em_width(*face, face.weight(sp.weight), s) * sp.size)
        .sum();
    w + sp.ls * text.chars().count() as f32
}

impl TextData {
    fn new(tc: Tc, spans: &[Span]) -> TextData {
        let mut rs = Vec::new();
        let mut toks: Vec<Tok> = Vec::new();
        for (i, s) in spans.iter().enumerate() {
            let c = tc.with(&s.tp);
            let size = s.em.map(|k| k * tc.size).unwrap_or(c.size);
            rs.push(RSpan {
                fam: c.fam,
                size,
                weight: c.weight,
                color: c.color.clone(),
                ls: c.ls,
                lh: c.lh,
            });
            let mut cur = String::new();
            let flush = |cur: &mut String, toks: &mut Vec<Tok>| {
                if !cur.is_empty() {
                    toks.push(Tok {
                        text: std::mem::take(cur),
                        span: i,
                        kind: TokKind::Word,
                        width: 0.0,
                    });
                }
            };
            for ch in s.text.chars() {
                if ch == '\n' && tc.ws == Ws::PreLine {
                    flush(&mut cur, &mut toks);
                    toks.push(Tok {
                        text: String::new(),
                        span: i,
                        kind: TokKind::Newline,
                        width: 0.0,
                    });
                } else if ch == ' ' || ch == '\n' {
                    flush(&mut cur, &mut toks);
                    // Spaces collapse to one.
                    if toks.last().map(|t| t.kind != TokKind::Space).unwrap_or(true) {
                        toks.push(Tok {
                            text: " ".into(),
                            span: i,
                            kind: TokKind::Space,
                            width: 0.0,
                        });
                    }
                } else if is_cjk(ch) {
                    flush(&mut cur, &mut toks);
                    toks.push(Tok {
                        text: ch.to_string(),
                        span: i,
                        kind: TokKind::Cjk,
                        width: 0.0,
                    });
                } else {
                    cur.push(ch);
                }
            }
            flush(&mut cur, &mut toks);
        }
        // A space at the very start of a line never shows.
        while toks.first().map(|t| t.kind == TokKind::Space).unwrap_or(false) {
            toks.remove(0);
        }
        for t in toks.iter_mut() {
            t.width = run_width(&rs[t.span], &t.text);
        }
        // A span's margin-right widens its last token.
        for (i, sp) in spans.iter().enumerate() {
            if sp.mr != 0.0 {
                if let Some(t) = toks.iter_mut().rev().find(|t| t.span == i && t.kind != TokKind::Space) {
                    t.width += sp.mr;
                }
            }
        }
        TextData { tc, spans: rs, toks }
    }

    /// May the line break before token i?
    fn break_before(&self, i: usize) -> bool {
        if i == 0 || self.tc.ws == Ws::NoWrap {
            return false;
        }
        let prev = &self.toks[i - 1];
        let cur = &self.toks[i];
        if cur.kind == TokKind::Space {
            return false;
        }
        let first = cur.text.chars().next().unwrap_or(' ');
        let last = prev.text.chars().last().unwrap_or(' ');
        match (prev.kind, cur.kind) {
            (TokKind::Space, _) => true,
            (TokKind::Cjk, _) | (_, TokKind::Cjk) => !no_break_before(first) && !no_break_after(last),
            _ => false,
        }
    }

    /// Lines as token ranges, wrapped at `max` px (None: no limit).
    fn lines(&self, max: Option<f32>) -> Vec<(usize, usize)> {
        let mut lines = Vec::new();
        let mut start = 0;
        let mut i = 0;
        let n = self.toks.len();
        // Units: runs of tokens between break opportunities.
        let mut line_w = 0.0f32;
        while i < n {
            if self.toks[i].kind == TokKind::Newline {
                lines.push((start, i));
                start = i + 1;
                i += 1;
                line_w = 0.0;
                continue;
            }
            // The unit starting at i: up to the next break opportunity.
            let mut j = i + 1;
            while j < n && !self.break_before(j) && self.toks[j].kind != TokKind::Newline {
                j += 1;
            }
            let unit_w: f32 = self.toks[i..j].iter().map(|t| t.width).sum();
            let trailing: f32 = self.toks[i..j]
                .iter()
                .rev()
                .take_while(|t| t.kind == TokKind::Space)
                .map(|t| t.width)
                .sum();
            if let Some(m) = max {
                if line_w > 0.0 && line_w + unit_w - trailing > m + 0.01 {
                    lines.push((start, i));
                    start = i;
                    line_w = 0.0;
                }
            }
            line_w += unit_w;
            i = j;
        }
        if start < n || lines.is_empty() {
            lines.push((start, n));
        }
        lines
    }

    fn line_width(&self, (a, b): (usize, usize)) -> f32 {
        let toks = &self.toks[a..b];
        let trailing = toks.iter().rev().take_while(|t| t.kind == TokKind::Space).count();
        let leading = toks.iter().take_while(|t| t.kind == TokKind::Space).count();
        if leading >= toks.len() {
            return 0.0;
        }
        toks[leading..toks.len() - trailing].iter().map(|t| t.width).sum()
    }

    /// (above, below) the baseline for one line, as a CSS line box computes it: every inline box
    /// of the line (and the element's strut) is its font's ascent and descent plus half the
    /// leading, and the line is the union of them.
    fn line_box(&self, (a, b): (usize, usize)) -> (f32, f32) {
        let f = fonts();
        let strut_face = match self.tc.fam {
            Fam::Sans => Face3::Inter,
            Fam::Mono => Face3::Mono,
        };
        let mut boxes = vec![(strut_face, self.tc.size, self.tc.lh)];
        for t in &self.toks[a..b] {
            if t.kind == TokKind::Space || t.kind == TokKind::Newline {
                continue;
            }
            let sp = &self.spans[t.span];
            let primary = match sp.fam {
                Fam::Sans => Face3::Inter,
                Fam::Mono => Face3::Mono,
            };
            boxes.push((primary, sp.size, sp.lh));
            // A numeric line-height sizes an inline box from its first font alone; `normal` also
            // makes room for the fallback font a run of it is set in (Chrome's behaviour).
            if sp.lh == LineH::Normal {
                for (face, _) in runs(sp.fam, &t.text) {
                    boxes.push((face, sp.size, sp.lh));
                }
            }
        }
        let mut above = 0.0f32;
        let mut below = 0.0f32;
        for (face, size, lh) in boxes {
            let (asc, desc) = f.ascent_descent(face, size);
            let hl = match lh {
                LineH::Normal => 0.0,
                LineH::Factor(k) if k < 0.0 => (-k - (asc + desc)) / 2.0,
                LineH::Factor(k) => (k * size - (asc + desc)) / 2.0,
            };
            above = above.max(asc + hl);
            below = below.max(desc + hl);
        }
        (above, below)
    }

    fn measure(&self, max: Option<f32>) -> (f32, f32) {
        if self.toks.is_empty() {
            return (0.0, 0.0);
        }
        let lines = self.lines(max);
        let w = lines.iter().map(|l| self.line_width(*l)).fold(0.0, f32::max);
        let h = lines.iter().map(|l| {
            let (a, b) = self.line_box(*l);
            a + b
        });
        (w, h.sum())
    }

    /// The text as SVG, each run of one style its own `<text>` at the x the measurement gives it.
    fn emit(&self, out: &mut String, x: f32, y: f32, w: f32) {
        let lines = self.lines(if self.tc.ws == Ws::NoWrap { None } else { Some(w + 0.5) });
        let mut top = y;
        for l in lines {
            let (above, below) = self.line_box(l);
            let base = top + above;
            let toks = &self.toks[l.0..l.1];
            let lead = toks.iter().take_while(|t| t.kind == TokKind::Space).count();
            let trail = toks.iter().rev().take_while(|t| t.kind == TokKind::Space).count();
            let toks = if lead >= toks.len() {
                &toks[0..0]
            } else {
                &toks[lead..toks.len() - trail]
            };
            // Breaking measures token by token; a drawn group is shaped whole, as a browser
            // shapes it (kana kerning makes it a little narrower), so it advances by that width.
            let mut groups = Vec::new();
            let mut i = 0;
            while i < toks.len() {
                let mut j = i;
                while j < toks.len() && toks[j].span == toks[i].span {
                    j += 1;
                }
                let sp = &self.spans[toks[i].span];
                let group: String = toks[i..j].iter().map(|t| t.text.as_str()).collect();
                let margin: f32 = toks[i..j].iter().map(|t| t.width - run_width(sp, &t.text)).sum();
                groups.push((i, j, run_width(sp, &group) + margin));
                i = j;
            }
            let lw: f32 = groups.iter().map(|g| g.2).sum();
            let mut cx = x + match self.tc.align {
                Align::Left => 0.0,
                Align::Center => (w - lw) / 2.0,
            };
            // Group consecutive tokens of one span into one <text> per face; the next group starts
            // where the measured widths of this one end.
            for &(i, j, advance) in &groups {
                let sp = &self.spans[toks[i].span];
                let group: String = toks[i..j].iter().map(|t| t.text.as_str()).collect();
                let lead = group.len() - group.trim_start().len();
                let mut gx = cx + if lead > 0 { run_width(sp, &group[..lead]) } else { 0.0 };
                for (face, run) in runs(sp.fam, group.trim()) {
                    let rw = run_width(sp, &run);
                    let body = run.trim();
                    if !body.is_empty() {
                        let off = run_width(sp, &run[..run.len() - run.trim_start().len()]);
                        let _ = write!(
                            out,
                            "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"{}\" font-size=\"{}\" font-weight=\"{}\" fill=\"{}\"{} font-optical-sizing=\"none\">{}</text>",
                            gx + off,
                            base,
                            face.family(),
                            sp.size,
                            face.weight(sp.weight),
                            sp.color,
                            if sp.ls != 0.0 {
                                format!(" letter-spacing=\"{}\"", sp.ls)
                            } else {
                                String::new()
                            },
                            escape(body)
                        );
                    }
                    gx += rw;
                }
                cx += advance;
            }
            top = base + below;
        }
    }
}

/// Width of one line of text set in one style, as the layout measures it.
/// The width layout gives `text` on one line: measured token by token, as the line breaker
/// measures it, so a box sized from this never wraps its own text.
pub fn line_width(fam: Fam, size: f32, weight: u16, text: &str) -> f32 {
    let mut tc = Tc::root("#000");
    tc.fam = fam;
    tc.size = size;
    tc.weight = weight;
    let td = TextData::new(tc, &[span(text)]);
    td.line_width((0, td.toks.len()))
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ---------------------------------------------------------------- layout and SVG

struct Built {
    node: NodeId,
    text: Option<usize>,
    children: Vec<Built>,
}

fn build(tree: &mut TaffyTree<usize>, texts: &mut Vec<TextData>, el: &El, parent: &Tc) -> Built {
    let tc = parent.with(&el.tp);
    match &el.kind {
        Kind::Text(spans) => {
            let td = TextData::new(tc, spans);
            texts.push(td);
            let idx = texts.len() - 1;
            let node = tree.new_leaf_with_context(el.style.clone(), idx).unwrap();
            Built {
                node,
                text: Some(idx),
                children: vec![],
            }
        }
        _ => {
            let children: Vec<Built> = el.children.iter().map(|c| build(tree, texts, c, &tc)).collect();
            let ids: Vec<NodeId> = children.iter().map(|b| b.node).collect();
            let node = tree.new_with_children(el.style.clone(), &ids).unwrap();
            Built {
                node,
                text: None,
                children,
            }
        }
    }
}

/// Lay `root` out in a `w` x `h` canvas and write it as SVG.
pub fn render(root: &El, w: f32, h: f32, root_tc: &Tc) -> String {
    let mut tree: TaffyTree<usize> = TaffyTree::new();
    let mut texts = Vec::new();
    let built = build(&mut tree, &mut texts, root, root_tc);
    tree.compute_layout_with_measure(
        built.node,
        Size {
            width: AvailableSpace::Definite(w),
            height: AvailableSpace::Definite(h),
        },
        |inputs, _id, ctx, style| {
            taffy::compute_leaf_layout(
                inputs,
                style,
                |_, _| 0.0,
                |known, avail| {
                    let Some(idx) = ctx else { return Size::ZERO };
                    let td = &texts[*idx];
                    let max = match (known.width, avail.width) {
                        (Some(w), _) => Some(w),
                        (None, AvailableSpace::Definite(w)) => Some(w),
                        (None, AvailableSpace::MinContent) => Some(0.0),
                        (None, AvailableSpace::MaxContent) => None,
                    };
                    let max = if td.tc.ws == Ws::NoWrap { None } else { max };
                    let (mw, mh) = td.measure(max);
                    Size {
                        width: known.width.unwrap_or(mw.ceil()),
                        height: known.height.unwrap_or(mh),
                    }
                },
            )
        },
    )
    .unwrap();
    // INTRO_DEBUG_LAYOUT=1 prints every box the layout placed: the first thing to read when a
    // frame does not match the old render.
    if std::env::var_os("INTRO_DEBUG_LAYOUT").is_some() {
        tree.print_tree(built.node);
    }
    let mut out = String::new();
    emit(&tree, &texts, root, &built, 0.0, 0.0, &mut out);
    out
}

fn emit(tree: &TaffyTree<usize>, texts: &[TextData], el: &El, b: &Built, px: f32, py: f32, out: &mut String) {
    if el.opacity <= 0.001 {
        return;
    }
    let l = tree.layout(b.node).unwrap();
    let x = px + l.location.x;
    let y = py + l.location.y;
    let (w, h) = (l.size.width, l.size.height);
    let mut tf = String::new();
    if let Some((pct, s)) = el.pct_scale {
        let _ = write!(
            tf,
            "translate({:.3} {:.3}) scale({s:.5}) translate({:.3} {:.3})",
            x + el.tx + pct / 100.0 * w,
            y + el.ty + pct / 100.0 * h,
            -x,
            -y
        );
    } else if el.tx != 0.0 || el.ty != 0.0 {
        let _ = write!(tf, "translate({:.3} {:.3})", el.tx, el.ty);
    }
    let group = !tf.is_empty() || el.opacity < 0.999;
    if group {
        out.push_str("<g");
        if !tf.is_empty() {
            let _ = write!(out, " transform=\"{tf}\"");
        }
        if el.opacity < 0.999 {
            let _ = write!(out, " opacity=\"{:.4}\"", el.opacity);
        }
        out.push('>');
    }
    let r = if el.circle { w.min(h) / 2.0 } else { el.radius };
    if let Some(bg) = &el.bg {
        let _ = write!(
            out,
            "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{r}\" fill=\"{bg}\"/>"
        );
    }
    if let Some((bw, bc)) = &el.border {
        let dash = if el.dashed {
            format!(" stroke-dasharray=\"{} {}\"", bw * 3.0, bw * 3.0)
        } else {
            String::new()
        };
        let _ = write!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"none\" stroke=\"{bc}\" stroke-width=\"{bw}\"{dash}/>",
            x + bw / 2.0,
            y + bw / 2.0,
            (w - bw).max(0.0),
            (h - bw).max(0.0),
            (r - bw / 2.0).max(0.0)
        );
    }
    match &el.kind {
        Kind::Text(_) => {
            if let Some(i) = b.text {
                // Text sits in the content box, inside any border and padding of its own.
                let (bl, pl, br, pr) = (l.border.left, l.padding.left, l.border.right, l.padding.right);
                let (bt, pt) = (l.border.top, l.padding.top);
                texts[i].emit(out, x + bl + pl, y + bt + pt, w - bl - pl - br - pr);
            }
        }
        Kind::Svg { body, .. } => {
            let _ = write!(out, "<g transform=\"translate({x} {y})\">{body}</g>");
        }
        Kind::Box => {}
    }
    if el.clip {
        // A frame is made of several documents, so the id is unique across them all.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _ = write!(
            out,
            "<clipPath id=\"c{id}\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{r}\"/></clipPath><g clip-path=\"url(#c{id})\">"
        );
    }
    for (c, cb) in el.children.iter().zip(b.children.iter()) {
        emit(tree, texts, c, cb, x, y, out);
    }
    if el.clip {
        out.push_str("</g>");
    }
    if let Some((fill, stroke)) = &el.tail {
        // The tail leaves the bubble's left edge; its fill reaches past the bubble's border so the
        // border is open where the tail joins. Geometry of the Remotion bubble: 30 px gap to the
        // avatar, 3 px border, 44 px tall, centred on the avatar.
        let (gap, bw, th) = (30.0, 3.0, 44.0);
        let tw = gap + bw * 2.0;
        let tx = x - gap;
        let ty = y + h - bw - (104.0 / 2.0 - bw - th / 2.0) - th;
        let _ = write!(
            out,
            "<g transform=\"translate({tx} {ty})\"><path d=\"M {tw} 3 L 1.5 {} L {tw} {} Z\" fill=\"{fill}\"/><path d=\"M {} 3 L 1.5 {} L {} {}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{bw}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/></g>",
            th / 2.0,
            th - 3.0,
            gap + bw / 2.0,
            th / 2.0,
            gap + bw / 2.0,
            th - 3.0
        );
    }
    if group {
        out.push_str("</g>");
    }
}
