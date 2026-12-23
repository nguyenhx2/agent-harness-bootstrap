//! The detail pane (slice B1): callbacks to `view::detail::Msg`, and the view into `DetailState`.
//! The Markdown block mapping here is shared with the Plan page.

use super::Ctx;
use crate::convert::{s, txt};
use crate::state::{Rows, UiState};
use crate::worker::Cmd;
use crate::{AppWindow, DetailFact, DetailLink, DetailState, FactChip, FactRow, MdBlock, MdRow, Selection, TreeLine};
use hv_core::markdown::{Align, Block, Inline};
use hv_core::preview::LineKind;
use hv_core::view::detail::{Msg, Shown, Status, View};
use hv_core::view::facts::{Chip, Fact, Said};
use hv_core::view::links::Go;
use hv_core::view::text::{unbroken, unbroken_md};
use hv_core::view::Msg as PageMsg;
use slint::{ComponentHandle, ModelRc, StyledText, VecModel};
use std::cell::RefCell;

/// The pane's rows, kept on the UI thread and updated in place (ADR 0002). Here rather than in
/// `state.rs`, which belongs to the skeleton.
#[derive(Default)]
struct DetailRows {
    facts: Rows<FactRow>,
    neighbours: Rows<DetailLink>,
    frontmatter: Rows<DetailFact>,
    blocks: Rows<MdBlock>,
    lines: Rows<TreeLine>,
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
        .map(|b| {
            let mut m = MdBlock {
                kind: 1,
                level: 0,
                depth: 0,
                marker: s(""),
                done: false,
                text: empty.clone(),
                code: s(""),
                align: ModelRc::default(),
                header: ModelRc::default(),
                rows: ModelRc::default(),
            };
            match b {
                Block::Heading { level, text } => {
                    m.kind = 0;
                    m.level = i32::from(*level);
                    m.text = styled(text);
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
                Block::Code { text, .. } => {
                    m.kind = 4;
                    m.code = txt(text);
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
                Block::Html(text) => {
                    m.kind = 8;
                    m.code = txt(text);
                }
            }
            m
        })
        .collect()
}

/// hv-core's facts as the rows `FactList` draws.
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
            let mut row = FactRow { label: txt(&f.label), key: txt(&f.key), ..FactRow::default() };
            match &f.said {
                Said::Text(t) => row.text = txt(t),
                Said::Mono(t) => (row.kind, row.text) = (1, txt(t)),
                Said::Rich(b) => (row.kind, row.blocks) = (2, ModelRc::new(VecModel::from(md_blocks(b)))),
                Said::Chips(c) => (row.kind, row.chips) = (3, ModelRc::new(VecModel::from(c.iter().map(chip).collect::<Vec<_>>()))),
            }
            row
        })
        .collect()
}

fn line_kind(k: LineKind) -> i32 {
    match k {
        LineKind::Open => 0,
        LineKind::Close => 1,
        LineKind::String => 2,
        LineKind::Number => 3,
        LineKind::Bool => 4,
        LineKind::Null => 5,
        LineKind::Comment => 6,
        LineKind::Other => 7,
    }
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<DetailState>();
    ROWS.with(|r| {
        let r = r.borrow();
        g.set_facts(r.facts.model());
        g.set_neighbours(r.neighbours.model());
        g.set_frontmatter(r.frontmatter.model());
        g.set_blocks(r.blocks.model());
        g.set_lines(r.lines.model());
    });
    let send = |ctx: &Ctx, m: Msg| ctx.send(Cmd::Page(PageMsg::Detail(m)));
    let c = ctx.clone();
    g.on_select(move |id| send(&c, Msg::Select(id.to_string())));
    let c = ctx.clone();
    g.on_show_raw(move |on| send(&c, Msg::ShowRaw(on)));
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
    g.set_can_toggle(v.actions.toggle.is_some());
    g.set_toggle_enables(v.actions.toggle == Some(true));
    g.set_can_steps(v.actions.steps);
    g.set_can_roster(v.actions.roster);
    g.set_can_instruction(v.actions.instruction);
    let (shown, mut front, mut blocks, mut lines, mut text, mut note) =
        (0, Vec::new(), Vec::new(), Vec::new(), String::new(), String::new());
    let shown = match &v.shown {
        Shown::None => shown,
        Shown::Markdown { frontmatter, blocks: b } => {
            front = frontmatter
                .iter()
                .map(|(k, val)| DetailFact { label: txt(k), value: txt(val), mono: false })
                .collect();
            blocks = md_blocks(b);
            1
        }
        Shown::Tree(l) => {
            lines = l
                .iter()
                .map(|x| TreeLine { depth: x.depth as i32, key: txt(&x.key), value: txt(&x.value), kind: line_kind(x.kind) })
                .collect();
            2
        }
        Shown::Text(t) => {
            text = t.clone();
            3
        }
        Shown::Note(n) => {
            note = n.clone();
            4
        }
    };
    g.set_shown(shown);
    g.set_text(txt(&text));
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
        r.frontmatter.sync(front);
        r.blocks.sync(blocks);
        r.lines.sync(lines);
    });
}
