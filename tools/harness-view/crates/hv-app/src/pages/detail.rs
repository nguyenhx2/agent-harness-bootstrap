//! The detail pane (slice B1): callbacks to `view::detail::Msg`, and the view into `DetailState`.
//! The Markdown block mapping here is shared with the Plan page.

use super::Ctx;
use crate::convert::{s, txt};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{AppWindow, DetailLink, DetailState, FactChip, FactRow, MdBlock, MdRow, Selection};
use hv_core::markdown::{Align, Block, Inline};
use hv_core::view::detail::{Msg, Shown, Status, View};
use hv_core::view::facts::{Chip, Fact, Said};
use hv_core::view::links::Go;
use hv_core::view::text::{cell_md, give_way, letters, unbroken, unbroken_md};
use hv_core::view::Msg as PageMsg;
use slint::{ComponentHandle, Model, ModelRc, StyledText, VecModel};
use std::cell::RefCell;

/// The pane's rows, kept on the UI thread and updated in place (ADR 0002). Here rather than in
/// `state.rs`, which belongs to the skeleton.
#[derive(Default)]
struct DetailRows {
    facts: Rows<FactRow>,
    neighbours: Rows<DetailLink>,
    head: Rows<FactRow>,
    blocks: Rows<MdBlock>,
}

thread_local! {
    static ROWS: RefCell<DetailRows> = RefCell::new(DetailRows::default());
}

/// Inline text for Slint: the Markdown hv-core wrote, or the plain text when the renderer refuses
/// it (rule 7 of IMPLEMENTATION.md section 1). Either way a hyphenated token stays whole
/// (`hv_core::view::text`); a link destination is left as it was.
pub fn styled(i: &Inline) -> StyledText {
    styled_as(i, unbroken_md)
}

fn styled_as(i: &Inline, held: fn(&str) -> String) -> StyledText {
    StyledText::from_markdown(&held(&i.md)).unwrap_or_else(|_| StyledText::from_plain_text(&unbroken(&i.plain)))
}

fn cells(list: &[Inline]) -> ModelRc<StyledText> {
    ModelRc::new(VecModel::from(list.iter().map(|i| styled_as(i, cell_md)).collect::<Vec<_>>()))
}

/// About how wide each column of a table would like to be, in letters.
fn wishes(header: &[Inline], rows: &[Vec<Inline>]) -> ModelRc<i32> {
    let of = |r: &[Inline], i: usize| r.get(i).map_or(0, |c| letters(&c.plain) as i32);
    ModelRc::new(VecModel::from((0..header.len()).map(|i| rows.iter().map(|r| of(r, i)).fold(of(header, i), i32::max)).collect::<Vec<_>>()))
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
                letters: ModelRc::default(),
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
                    m.letters = wishes(header, rows);
                    m.header = cells(header);
                    m.rows = ModelRc::new(VecModel::from(
                        rows.iter().map(|r| MdRow { cells: cells(r) }).collect::<Vec<_>>(),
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

/// hv-core's facts as the rows `FactList` and `FrontMatter` draw.
pub fn fact_rows(facts: &[Fact]) -> Vec<FactRow> {
    let chip = |c: &Chip| FactChip {
        text: txt(&c.text),
        go: s(&c.go),
        kind: s(&c.kind),
        menu_kind: s(&c.menu.0),
        menu_key: s(&c.menu.1),
        tip: txt([c.tip.as_str(), c.missing.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")),
        missing: !c.missing.is_empty(),
    };
    facts
        .iter()
        .map(|f| {
            let mut row = FactRow { label: txt(&f.label), key: txt(&f.key), note: txt(&f.note), ..FactRow::default() };
            match &f.said {
                Said::Text(t) => row.text = txt(t),
                Said::Mono(t) => (row.kind, row.text) = (1, txt(t)),
                Said::Rich(b) => (row.kind, row.blocks) = (2, ModelRc::new(VecModel::from(md_blocks(b)))),
                Said::Chips(c) => (row.kind, row.chips) = (3, ModelRc::new(VecModel::from(c.iter().map(chip).collect::<Vec<_>>()))),
                Said::Code(c) => (row.kind, row.code) = (4, crate::code::doc(c)),
                Said::Comment(t) => (row.kind, row.text) = (5, txt(t)),
            }
            row
        })
        .collect()
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    ui.global::<crate::Tables>().on_give_way(|letters, pane| {
        // The usual letter of the body text, and the room beside it in a cell. The layout knows the real widths.
        let likes: Vec<f32> = letters.iter().map(|n| n as f32 * 7.0 + 24.0).collect();
        ModelRc::new(VecModel::from(give_way(&likes, pane)))
    });
    let g = ui.global::<DetailState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_facts(r.facts.model());
        g.set_neighbours(r.neighbours.model());
        g.set_head(r.head.model());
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
    let (c, weak) = (ctx.clone(), ui.as_weak());
    g.on_go(move |to| match (Go::parse(&to), weak.upgrade()) {
        (Some(Go::Node(id)), Some(ui)) => ui.global::<Selection>().invoke_select(s(id)),
        (Some(Go::File(rel)), _) => send(&c, Msg::OpenLink(rel)),
        _ => {}
    });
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
    let (shown, mut head, mut blocks, mut code, mut note) = (0, Vec::new(), Vec::new(), ModelRc::default(), String::new());
    let shown = match &v.shown {
        Shown::None => shown,
        Shown::Markdown { head: h, blocks: b } => {
            head = fact_rows(h);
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
        r.facts.sync(fact_rows(&v.facts));
        r.neighbours.sync(
            v.neighbours
                .iter()
                .map(|n| DetailLink { id: s(&n.id), label: txt(&n.label), kind: s(&n.kind), edge: txt(&n.edge), outgoing: n.outgoing })
                .collect(),
        );
        r.head.sync(head);
        r.blocks.sync(blocks);
    });
}
