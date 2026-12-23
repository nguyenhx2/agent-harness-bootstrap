// natural_cmp and digit_run are adapted from ccsk (MIT), src/table.rs.
//! Data tables: which rows show, in which order and on which page. The window draws the page it is
//! given and decides nothing, so all of this is tested without one.
//!
//! A row carries its cells as text, the key of its filter chip, its group, and a rank that puts the
//! rows that matter first until a header is clicked.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use unicode_width::UnicodeWidthStr;

/// Rows on a page. A list that fits one page shows no pager.
pub const PAGE_SIZE: usize = 50;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub key: String,
    /// The text of each column; the first is the name.
    pub cells: Vec<String>,
    /// The name inside its group, where the group says the rest of it. Empty: the first cell.
    pub short: String,
    /// The column to sort by its `rank` instead of its text (a status), if any.
    pub ranked: Option<usize>,
    pub rank: i64,
    /// Other columns whose text does not sort by itself ("1.2M", "3 h ago"), with the value to sort by.
    pub order: Vec<(usize, i64)>,
    /// The filter chip the row belongs to.
    pub filter: String,
    pub group: String,
    /// How the status is drawn: "success", "caution", "attention" or "neutral".
    pub tone: String,
    /// What is odd about its status, in words: a mark beside it, with this in the tooltip.
    pub note: String,
}

/// What the user asked of a table: kept in the page's state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub search: String,
    /// The chosen filter chip, "" for all.
    pub filter: String,
    /// The sorted column and whether it runs backwards; `None` is the order the ranks give.
    pub sort: Option<(usize, bool)>,
    pub grouped: bool,
    pub folded: BTreeSet<String>,
    pub page: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Search(String),
    /// Choose a filter chip; the chosen one again clears it.
    Filter(String),
    /// A header was clicked: sort by it, or turn the order around.
    Sort(usize),
    Group(bool),
    /// Fold or unfold one group.
    Fold(String),
    Page(usize),
    /// Back to every row: no search, no filter.
    Clear,
}

impl Query {
    pub fn grouped() -> Query {
        Query { grouped: true, ..Query::default() }
    }

    pub fn update(&mut self, msg: Msg) {
        // Anything that changes which rows show starts again at the first page.
        if !matches!(msg, Msg::Page(_) | Msg::Fold(_)) {
            self.page = 0;
        }
        match msg {
            Msg::Search(s) => self.search = s,
            Msg::Filter(f) => self.filter = if self.filter == f { String::new() } else { f },
            Msg::Sort(col) => self.sort = Some((col, self.sort.is_some_and(|(c, desc)| c == col && !desc))),
            Msg::Group(on) => self.grouped = on,
            Msg::Fold(g) => {
                if !self.folded.remove(&g) {
                    self.folded.insert(g);
                }
            }
            Msg::Page(n) => self.page = n,
            Msg::Clear => {
                self.search.clear();
                self.filter.clear();
            }
        }
    }
}

/// One line of the page: a group's header or a row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub group: bool,
    pub key: String,
    /// A group's header has one cell, its name.
    pub cells: Vec<String>,
    pub tone: String,
    /// `Row::note`.
    pub note: String,
    /// Ticked by the user (`View::tick`).
    pub ticked: bool,
    /// The rows of a group that match.
    pub count: usize,
    /// The headers of groups before this line: they are lower than a row of two lines.
    pub heads: usize,
    pub folded: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub lines: Vec<Line>,
    /// Every row, and those that match the search and the filter.
    pub total: usize,
    pub matched: usize,
    pub page: usize,
    pub pages: usize,
    /// The longest text of each column on this page: a long value on another page takes no room from
    /// the names here. The window measures it in the font it draws with.
    pub widest: Vec<String>,
    pub search: String,
    pub filter: String,
    /// The sorted column, -1 for none.
    pub sort: i32,
    pub desc: bool,
    pub grouped: bool,
}

/// True when every word of `query` is somewhere in `text`, whatever the case.
pub fn matches(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

/// The rows the search and the filter of `q` leave, on every page: what "select all that is shown"
/// selects.
pub fn matching<'a>(rows: &'a [Row], q: &Query) -> Vec<&'a Row> {
    rows.iter()
        .filter(|r| q.filter.is_empty() || r.filter == q.filter)
        .filter(|r| matches(&format!("{}\n{}", r.cells.join("\n"), r.note), &q.search))
        .collect()
}

impl View {
    /// Mark the rows of this page whose key is in `keys`.
    pub fn tick(&mut self, keys: &BTreeSet<String>) {
        for l in self.lines.iter_mut().filter(|l| !l.group) {
            l.ticked = keys.contains(&l.key);
        }
    }
}

/// The page of `rows` that `q` asks for.
pub fn view(rows: &[Row], q: &Query, page_size: usize) -> View {
    let mut shown = matching(rows, q);
    let text = |r: &Row, col: usize| r.cells.get(col).cloned().unwrap_or_default();
    let by_name = |a: &Row, b: &Row| natural_cmp(&text(a, 0), &text(b, 0));
    shown.sort_by(|a, b| match q.sort {
        None => a.rank.cmp(&b.rank).then_with(|| by_name(a, b)),
        Some((col, desc)) => {
            let value = |r: &Row| if r.ranked == Some(col) { Some(r.rank) } else { r.order.iter().find(|o| o.0 == col).map(|o| o.1) };
            let o = match (value(a), value(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                _ => natural_cmp(&text(a, col), &text(b, col)),
            };
            (if desc { o.reverse() } else { o }).then_with(|| by_name(a, b))
        }
    });
    let matched = shown.len();

    // A group stands where its first row does, so the group with the rows that matter comes first.
    enum Item<'a> {
        Row(&'a Row),
        Folded(&'a str),
    }
    let mut groups: Vec<(&str, Vec<&Row>)> = Vec::new();
    if q.grouped {
        let mut at = std::collections::HashMap::new();
        for r in shown.iter().copied() {
            let i = *at.entry(r.group.as_str()).or_insert_with(|| {
                groups.push((r.group.as_str(), Vec::new()));
                groups.len() - 1
            });
            groups[i].1.push(r);
        }
    }
    let items: Vec<Item> = if q.grouped {
        groups
            .iter()
            .flat_map(|(name, rows)| -> Vec<Item> {
                if q.folded.contains(*name) { vec![Item::Folded(name)] } else { rows.iter().map(|r| Item::Row(r)).collect() }
            })
            .collect()
    } else {
        shown.iter().map(|r| Item::Row(r)).collect()
    };

    let size = page_size.max(1);
    let pages = items.len().div_ceil(size).max(1);
    let page = q.page.min(pages - 1);
    let header = |name: &str| Line {
        group: true,
        key: name.to_string(),
        cells: vec![name.to_string()],
        count: groups.iter().find(|g| g.0 == name).map_or(0, |g| g.1.len()),
        folded: q.folded.contains(name),
        ..Line::default()
    };
    let mut lines = Vec::new();
    let mut last: Option<&str> = None;
    for item in items.iter().skip(page * size).take(size) {
        match item {
            Item::Folded(name) => {
                lines.push(header(name));
                last = Some(name);
            }
            Item::Row(r) => {
                // A page that starts inside a group says which one.
                if q.grouped && last != Some(r.group.as_str()) {
                    lines.push(header(&r.group));
                    last = Some(r.group.as_str());
                }
                let mut cells = r.cells.clone();
                if q.grouped && !r.short.is_empty() && !cells.is_empty() {
                    cells[0] = r.short.clone();
                }
                lines.push(Line { key: r.key.clone(), cells, tone: r.tone.clone(), note: r.note.clone(), ..Line::default() });
            }
        }
    }

    let mut heads = 0;
    for l in &mut lines {
        l.heads = heads;
        heads += usize::from(l.group);
    }
    let columns = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    let widest = (0..columns)
        .map(|c| {
            let cells = lines.iter().filter(|l| !l.group).filter_map(|l| l.cells.get(c));
            cells.max_by_key(|t| UnicodeWidthStr::width(t.as_str())).cloned().unwrap_or_default()
        })
        .collect();
    View {
        lines,
        total: rows.len(),
        matched,
        page,
        pages,
        widest,
        search: q.search.clone(),
        filter: q.filter.clone(),
        sort: q.sort.map_or(-1, |s| s.0 as i32),
        desc: q.sort.is_some_and(|s| s.1),
        grouped: q.grouped,
    }
}

/// Names the way people read them: case does not matter, and a run of digits counts as a number,
/// so `file2` comes before `file10`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (n, m) = (digit_run(&mut x), digit_run(&mut y));
                let (nt, mt) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = nt.len().cmp(&mt.len()).then_with(|| nt.cmp(mt));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

fn digit_run(it: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str, status: &str, rank: i64) -> Row {
        let (group, short) = path.rsplit_once('/').unwrap_or(("", path));
        Row {
            key: path.into(),
            cells: vec![path.into(), status.into()],
            short: short.into(),
            ranked: Some(1),
            rank,
            filter: status.into(),
            group: group.into(),
            tone: "neutral".into(),
            ..Row::default()
        }
    }

    fn rows() -> Vec<Row> {
        vec![
            row("a/file10.md", "new", 1),
            row("a/file2.md", "new", 1),
            row("a/File1.md", "same", 2),
            row("b/mine.md", "yours", 0),
            row("b/other.md", "new", 1),
            row("README.md", "same", 2),
        ]
    }

    fn names(v: &View) -> Vec<String> {
        v.lines.iter().map(|l| if l.group { format!("[{} {}]", l.key, l.count) } else { l.cells[0].clone() }).collect()
    }

    #[test]
    fn names_sort_the_way_people_read_them() {
        let mut n = vec!["v10", "V2", "v1", "a", "v02b"];
        n.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(n, ["a", "v1", "V2", "v02b", "v10"]);
    }

    #[test]
    fn what_matters_comes_first_and_brings_its_group() {
        let flat = view(&rows(), &Query::default(), 50);
        assert_eq!(names(&flat), ["b/mine.md", "a/file2.md", "a/file10.md", "b/other.md", "a/File1.md", "README.md"]);
        let v = view(&rows(), &Query::grouped(), 50);
        assert_eq!(names(&v), ["[b 2]", "mine.md", "other.md", "[a 3]", "file2.md", "file10.md", "File1.md", "[ 1]", "README.md"]);
    }

    #[test]
    fn a_header_sorts_and_the_second_click_turns_it_around() {
        let mut q = Query::default();
        q.update(Msg::Sort(0));
        assert_eq!(names(&view(&rows(), &q, 50))[..3], ["a/File1.md", "a/file2.md", "a/file10.md"]);
        q.update(Msg::Sort(0));
        let v = view(&rows(), &q, 50);
        assert_eq!((names(&v)[0].as_str(), v.sort, v.desc), ("README.md", 0, true));
        // Another column starts forwards again; a status sorts by its rank, not its word.
        q.update(Msg::Sort(1));
        let v = view(&rows(), &q, 50);
        assert_eq!((names(&v)[0].as_str(), v.sort, v.desc), ("b/mine.md", 1, false));
    }

    #[test]
    fn a_column_of_amounts_sorts_by_its_value_and_not_by_its_text() {
        let amount = |key: &str, text: &str, value: i64| Row { key: key.into(), cells: vec![key.into(), text.into()], order: vec![(1, value)], ..Row::default() };
        let rows = [amount("a", "940.0k", 940_000), amount("b", "1.2M", 1_200_000), amount("c", "87", 87)];
        let mut q = Query::default();
        q.update(Msg::Sort(1));
        assert_eq!(names(&view(&rows, &q, 50)), ["c", "a", "b"]);
        q.update(Msg::Sort(1));
        assert_eq!(names(&view(&rows, &q, 50)), ["b", "a", "c"]);
    }

    #[test]
    fn all_that_is_shown_is_every_page_of_the_filter_and_ticks_follow_the_key() {
        let mut q = Query { filter: "new".into(), ..Query::default() };
        let rows = rows();
        assert_eq!(matching(&rows, &q).len(), 3);
        let keys: BTreeSet<String> = matching(&rows, &q).iter().map(|r| r.key.clone()).collect();
        assert_eq!(view(&rows, &q, 1).lines.len(), 1, "one page has one of them");
        q.update(Msg::Clear);
        q.update(Msg::Group(true));
        let mut v = view(&rows, &q, 50);
        v.tick(&keys);
        assert_eq!(v.lines.iter().filter(|l| l.ticked).map(|l| l.key.as_str()).collect::<Vec<_>>(), ["b/other.md", "a/file2.md", "a/file10.md"]);
        assert!(v.lines.iter().all(|l| !(l.group && l.ticked)));
    }

    #[test]
    fn search_and_filter_narrow_together_and_go_back_to_the_first_page() {
        let mut q = Query { page: 3, ..Query::default() };
        q.update(Msg::Search("FILE new".into()));
        assert_eq!(q.page, 0);
        let v = view(&rows(), &q, 50);
        assert_eq!((v.matched, v.total), (2, 6), "every word must match, in any column and any case");
        q.update(Msg::Search("md".into()));
        q.update(Msg::Filter("same".into()));
        assert_eq!(view(&rows(), &q, 50).matched, 2);
        q.update(Msg::Filter("same".into()));
        assert_eq!(view(&rows(), &q, 50).matched, 6, "the chosen chip again clears it");
        q.update(Msg::Search("nothing like it".into()));
        let v = view(&rows(), &q, 50);
        assert_eq!((v.matched, v.lines.len(), v.pages), (0, 0, 1));
        q.update(Msg::Clear);
        assert_eq!(view(&rows(), &q, 50).matched, 6);
    }

    #[test]
    fn pages_hold_rows_and_repeat_the_header_of_a_group_they_start_in() {
        let mut q = Query::grouped();
        let v = view(&rows(), &q, 3);
        assert_eq!((names(&v), v.pages), (vec!["[b 2]".into(), "mine.md".into(), "other.md".into(), "[a 3]".into(), "file2.md".into()], 2));
        q.update(Msg::Page(1));
        assert_eq!(names(&view(&rows(), &q, 3)), ["[a 3]", "file10.md", "File1.md", "[ 1]", "README.md"]);
        q.update(Msg::Page(99));
        assert_eq!(view(&rows(), &q, 3).page, 1, "past the end is the last page");
        // Every row is on exactly one page.
        let big: Vec<Row> = (0..130).map(|i| row(&format!("d{}/f{i}.md", i % 7), "new", 0)).collect();
        let mut seen = 0;
        for page in 0..3 {
            let v = view(&big, &Query { page, ..Query::grouped() }, 50);
            assert_eq!(v.pages, 3);
            seen += v.lines.iter().filter(|l| !l.group).count();
        }
        assert_eq!(seen, 130);
    }

    #[test]
    fn a_folded_group_keeps_its_header_and_count() {
        let mut q = Query::grouped();
        q.update(Msg::Fold("a".into()));
        let v = view(&rows(), &q, 50);
        assert_eq!(names(&v), ["[b 2]", "mine.md", "other.md", "[a 3]", "[ 1]", "README.md"]);
        assert!(v.lines[3].folded && v.matched == 6);
        q.update(Msg::Fold("a".into()));
        assert_eq!(view(&rows(), &q, 50).lines.len(), 9);
    }

    #[test]
    fn columns_are_as_wide_as_their_longest_text_on_this_page() {
        let all = view(&rows(), &Query::default(), 50);
        assert_eq!(all.widest, ["a/file10.md", "yours"]);
        assert_eq!(view(&rows(), &Query::grouped(), 50).widest[0].len(), "file10.md".len());
        for page in 0..all.lines.len() {
            let v = view(&rows(), &Query { page, ..Query::default() }, 1);
            assert_eq!(v.widest, v.lines[0].cells, "page {page} is as wide as another one");
        }
        assert_eq!(view(&[], &Query::default(), 50), View { pages: 1, sort: -1, ..View::default() });
    }
}
