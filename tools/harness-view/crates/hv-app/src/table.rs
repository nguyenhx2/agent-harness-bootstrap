//! A table of hv-core as the window draws it (ui/common/tablepane.slint), and what the user asked
//! of it back as a message. One pair for every page, so no page maps a table by hand.

use crate::convert::{s, txt};
use crate::state::Rows;
use crate::{Fact, TableChip, TableData, TableLine};
use hv_core::table::{Line, Msg, View};
use hv_core::view::assess::Chip;
use slint::{ModelRc, SharedString, VecModel};

/// The rows of one table, kept so that a change redraws only the lines it changed.
#[derive(Default)]
pub struct Table {
    lines: Rows<TableLine>,
    widest: Rows<SharedString>,
    chips: Rows<TableChip>,
}

impl Table {
    /// `name`: the column a screen reader starts a line with, and the others it goes on with.
    pub fn data(&self, v: &View, chips: &[Chip], name: usize) -> TableData {
        self.lines.sync(v.lines.iter().map(|l| line(l, name)).collect());
        self.widest.sync(v.widest.iter().map(txt).collect());
        self.chips.sync(chips.iter().map(|c| TableChip { key: s(&c.key), label: txt(&c.label), count: c.count as i32, on: c.on }).collect());
        TableData {
            of: s(crate::state::shown().map(|t| t.0.to_string()).unwrap_or_default()),
            lines: self.lines.model(),
            widest: self.widest.model(),
            chips: self.chips.model(),
            search: s(&v.search),
            grouped: v.grouped,
            noted: v.lines.iter().any(|l| !l.note.is_empty()),
            sort: v.sort,
            descending: v.desc,
            page: v.page as i32,
            pages: v.pages as i32,
            total: v.total as i32,
            matched: v.matched as i32,
        }
    }
}

/// `key` goes back as it came; the rest is display text.
fn line(l: &Line, name: usize) -> TableLine {
    let spoken = if l.group {
        format!("{}, {}", l.key, l.count)
    } else {
        let rest = l.cells.iter().enumerate().filter(|(i, _)| *i != name).map(|(_, c)| c).chain([&l.note]).filter(|c| !c.is_empty()).map(String::as_str);
        l.cells.get(name).map(String::as_str).into_iter().chain(rest).collect::<Vec<_>>().join(", ")
    };
    TableLine {
        group: l.group,
        key: s(&l.key),
        shown: txt(&l.key),
        cells: ModelRc::new(VecModel::from(l.cells.iter().map(txt).collect::<Vec<_>>())),
        tone: s(&l.tone),
        note: txt(&l.note),
        count: l.count as i32,
        heads: l.heads as i32,
        folded: l.folded,
        ticked: l.ticked,
        spoken: s(spoken),
    }
}

/// What `TablePane.ask` said.
pub fn asked(what: &str, value: &str) -> Option<Msg> {
    let n = || value.parse::<usize>().ok();
    Some(match what {
        "filter" => Msg::Filter(value.into()),
        "search" => Msg::Search(value.into()),
        "group" => Msg::Group(!value.is_empty()),
        "sort" => Msg::Sort(n()?),
        "fold" => Msg::Fold(value.into()),
        "page" => Msg::Page(n()?),
        "clear" => Msg::Clear,
        _ => return None,
    })
}

pub fn facts(list: &[(String, String)]) -> Vec<Fact> {
    list.iter().map(|(name, value)| Fact { name: txt(name), value: txt(value) }).collect()
}
