//! The detail pane (slice B1): callbacks to `view::detail::Msg`, and the view into `DetailState`.
//! The Markdown block mapping here is shared with the Plan page.

use super::Ctx;
use crate::convert::{s, txt};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{AppWindow, DetailFact, DetailLink, DetailState, FrontField, MdBlock, MdRow};
use hv_core::frontmatter::{Field, Value};
use hv_core::markdown::{Align, Block, Inline};
use hv_core::view::detail::{Msg, Shown, Status, View};
use hv_core::view::text::{unbroken, unbroken_md};
use hv_core::view::Msg as PageMsg;
use slint::{ComponentHandle, ModelRc, StyledText, VecModel};
use std::cell::RefCell;

/// The pane's rows, kept on the UI thread and updated in place (ADR 0002). Here rather than in
/// `state.rs`, which belongs to the skeleton.
#[derive(Default)]
struct DetailRows {
    facts: Rows<DetailFact>,
    neighbours: Rows<DetailLink>,
    frontmatter: Rows<FrontField>,
    blocks: Rows<MdBlock>,
}

thread_local! {
    static ROWS: RefCell<DetailRows> = RefCell::new(DetailRows::default());
}

/// Inline text for Slint: the Markdown hv-core wrote, or the plain text when the renderer refuses
/// it (rule 7 of IMPLEMENTATION.md section 1). Either way a hyphenated token stays whole
/// (`hv_core::view::text`); a link destination is left as it was.
pub fn styled(i: &Inline) -> StyledText {
    StyledText::from_markdown(&unbroken_md(&i.md)).unwrap_or_else(|_| StyledText::from_plain_text(&unbroken(&i.plain)))
}

fn styled_list(list: &[Inline]) -> ModelRc<StyledText> {
    ModelRc::new(VecModel::from(list.iter().map(styled).collect::<Vec<_>>()))
}

/// hv-core's blocks as the rows `MarkdownBlocks` draws.
pub fn md_blocks(blocks: &[Block]) -> Vec<MdBlock> {
    let empty = StyledText::from_plain_text("");
    blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut m = MdBlock {
                kind: 1,
                level: 0,
                depth: 0,
                marker: s(""),
                done: false,
                text: empty.clone(),
                note: s(""),
                above: 2,
                code: ModelRc::default(),
                lang: s(""),
                align: ModelRc::default(),
                header: ModelRc::default(),
                rows: ModelRc::default(),
            };
            match b {
                Block::Heading { level, text } => {
                    m.kind = 0;
                    m.level = i32::from(*level);
                    m.text = crate::code::bold(&styled(text));
                    m.above = 3;
                }
                Block::Paragraph(text) => m.text = styled(text),
                Block::ListItem { depth, marker, text } => {
                    m.kind = 2;
                    m.depth = *depth as i32;
                    m.marker = s(marker);
                    m.text = styled(text);
                }
                Block::TaskItem { depth, done, text } => {
                    m.kind = 3;
                    m.depth = *depth as i32;
                    m.done = *done;
                    m.text = styled(text);
                }
                Block::Code { lang, code } => {
                    m.kind = 4;
                    m.lang = s(lang);
                    m.code = crate::code::doc(code);
                }
                Block::Table { align, header, rows } => {
                    m.kind = 5;
                    m.align = ModelRc::new(VecModel::from(
                        align
                            .iter()
                            .map(|a| match a {
                                Align::Center => 1,
                                Align::Right => 2,
                                _ => 0,
                            })
                            .collect::<Vec<i32>>(),
                    ));
                    m.header = styled_list(header);
                    m.rows = ModelRc::new(VecModel::from(
                        rows.iter().map(|r| MdRow { cells: styled_list(r) }).collect::<Vec<_>>(),
                    ));
                }
                Block::Quote { depth, text } => {
                    m.kind = 6;
                    m.depth = *depth as i32;
                    m.text = styled(text);
                }
                Block::Rule => m.kind = 7,
                Block::Html(code) => {
                    m.kind = 8;
                    m.lang = s("HTML");
                    m.code = crate::code::doc(code);
                }
                Block::Comment(text) => {
                    m.kind = 9;
                    m.note = txt(text);
                }
            }
            let entry = |b: Option<&Block>| matches!(b, Some(Block::ListItem { .. } | Block::TaskItem { .. }));
            if i == 0 {
                m.above = 0;
            } else if entry(Some(b)) && entry(blocks.get(i - 1)) {
                m.above = 1;
            }
            m
        })
        .collect()
}

/// The head of a Markdown file as the rows `FrontMatter` draws.
pub fn front_fields(fields: &[Field]) -> Vec<FrontField> {
    fields
        .iter()
        .map(|f| {
            let mut row = FrontField { key: txt(&f.key), note: txt(&f.note), ..FrontField::default() };
            match &f.value {
                Value::Text(t) => row.text = txt(t),
                Value::List(items) => {
                    row.kind = 1;
                    row.items = ModelRc::new(VecModel::from(items.iter().map(txt).collect::<Vec<_>>()));
                }
                Value::Block(code) => {
                    row.kind = 2;
                    row.code = crate::code::doc(code);
                }
                Value::Note(t) => {
                    row.kind = 3;
                    row.text = txt(t);
                }
            }
            row
        })
        .collect()
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<DetailState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_facts(r.facts.model());
        g.set_neighbours(r.neighbours.model());
        g.set_frontmatter(r.frontmatter.model());
        g.set_blocks(r.blocks.model());
    });
    let send = |ctx: &Ctx, m: Msg| ctx.send(Cmd::Page(PageMsg::Detail(m)));
    let c = ctx.clone();
    g.on_select(move |id| send(&c, Msg::Select(id.to_string())));
    let c = ctx.clone();
    g.on_show_raw(move |on| send(&c, Msg::ShowRaw(on)));
    let c = ctx.clone();
    g.on_show_tidy(move |on| send(&c, Msg::Tidy(on)));
    let c = ctx.clone();
    g.on_open_link(move |href| send(&c, Msg::OpenLink(href.to_string())));
    let c = ctx.clone();
    g.on_back(move || send(&c, Msg::Back));
}

pub fn apply(ui: &AppWindow, _st: &mut UiState, v: View) {
    let g = ui.global::<DetailState>();
    g.set_status(match v.status {
        Status::Loading => 0,
        Status::Empty => 1,
        Status::Unselected => 2,
        Status::Normal => 3,
        Status::Error => 4,
    });
    g.set_message(txt(&v.message));
    g.set_id(s(&v.id));
    g.set_kind(s(&v.kind));
    g.set_kind_label(txt(&v.kind_label));
    g.set_label(txt(&v.label));
    g.set_disabled(v.disabled);
    g.set_file(txt(&v.file));
    g.set_followed(v.followed);
    g.set_raw(v.raw);
    g.set_can_raw(v.can_raw);
    g.set_tidy(v.tidy);
    g.set_can_tidy(v.can_tidy);
    g.set_can_toggle(v.actions.toggle.is_some());
    g.set_toggle_enables(v.actions.toggle == Some(true));
    g.set_can_steps(v.actions.steps);
    g.set_can_roster(v.actions.roster);
    g.set_can_instruction(v.actions.instruction);
    let (shown, mut front, mut blocks, mut code, mut note) = (0, Vec::new(), Vec::new(), ModelRc::default(), String::new());
    let shown = match &v.shown {
        Shown::None => shown,
        Shown::Markdown { frontmatter, blocks: b } => {
            front = front_fields(frontmatter);
            blocks = md_blocks(b);
            1
        }
        Shown::Code(c) => {
            code = crate::code::doc(c);
            3
        }
        Shown::Note(n) => {
            note = n.clone();
            4
        }
    };
    g.set_shown(shown);
    g.set_code(code);
    g.set_note(txt(&note));
    ROWS.with(|r| {
        let r = r.borrow();
        r.facts.sync(v.facts.iter().map(|f| DetailFact { label: txt(&f.label), value: txt(&f.value), mono: f.mono }).collect());
        r.neighbours.sync(
            v.neighbours
                .iter()
                .map(|n| DetailLink { id: s(&n.id), label: txt(&n.label), kind: s(&n.kind), edge: txt(&n.edge), outgoing: n.outgoing })
                .collect(),
        );
        r.frontmatter.sync(front);
        r.blocks.sync(blocks);
    });
}
