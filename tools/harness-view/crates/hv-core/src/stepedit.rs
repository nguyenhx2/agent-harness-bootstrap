//! The step editor (ADR 0019): the lists of a command file as they are being changed, the step
//! being typed, the chosen one, and the history. Plain data: no window, no disk. `crate::steps`
//! reads and writes the file; here is what a key, a drop or a menu entry does to it.
//!
//! A row is known by a key: a step by its id (from 1), the "add a step" line at the end of list `g`
//! by `-(g + 1)`. 0 is no row. Carets are CHAR indices.
//!
//! The step being typed is laid over the lists (`laid`) and put into them when it is left, so one
//! without text is never written.

use crate::i18n::tr;
use crate::steps::{self, Group, Parsed, Step};
use std::sync::Arc;

/// What the history may hold, in bytes of the file it is about; at least 200 changes.
const HISTORY: usize = 64 * 1024 * 1024;

/// What a menu entry or a shortcut does to a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    Up,
    Down,
    Top,
    Bottom,
    Duplicate,
    Above,
    Below,
    Off,
    On,
    Delete,
    /// To another list, by its number: the end of one above, the start of one below.
    List(usize),
}

/// What Enter does in a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Enter {
    /// Nothing is written there: leave the field.
    Leave,
    /// A line break: a table, a fence or a nested list would be cut in two.
    Line,
    /// A new step above; the caret goes there.
    Above,
    /// The step ends at the caret; the next one starts with this.
    Split(String),
}

/// Where a step that is not in a list yet will stand.
#[derive(Debug, Clone, PartialEq)]
struct New {
    group: usize,
    index: usize,
    /// It without its text. The second half of a split step has the lines it came from, so those
    /// that were not touched keep their bytes.
    step: Step,
}

#[derive(Debug, Clone, PartialEq)]
struct Typing {
    id: i32,
    text: String,
    caret: usize,
    new: Option<New>,
}

#[derive(Debug, Clone)]
struct Snap {
    groups: Arc<Vec<Group>>,
    typing: Option<Typing>,
    chosen: i32,
    /// It is what typing began from. These go first when the history is full.
    typed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub key: i32,
    pub group: usize,
    /// The number the file will have; empty for a step that is off, which has no place in the
    /// procedure.
    pub num: String,
    pub text: String,
    pub enabled: bool,
    /// Its text is in the field.
    pub typing: bool,
    /// The line that adds a step at the end of the list.
    pub add: bool,
    /// The first row of its list.
    pub first: bool,
}

#[derive(Debug, Default)]
pub struct Editor {
    /// The file as read. Its groups are only the start of `groups`.
    file: Parsed,
    groups: Arc<Vec<Group>>,
    next: i32,
    typing: Option<Typing>,
    chosen: i32,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    depth: usize,
    /// The last change was typing that may go on, and is undone together with what comes.
    burst: bool,
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

fn cut(s: &str, from: usize, to: usize) -> String {
    s.chars().skip(from).take(to.saturating_sub(from)).collect()
}

/// The text as a step can hold it.
fn tidy(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_string()
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// A line that only means something with the lines around it.
fn of_a_block(line: &str) -> bool {
    let t = line.trim_start();
    let marked = t.strip_prefix(['-', '*', '+']).or_else(|| {
        let rest = t.trim_start_matches(|c: char| c.is_ascii_digit());
        rest.strip_prefix(['.', ')']).filter(|_| rest.len() < t.len())
    });
    t.starts_with('|') || t.starts_with("```") || t.starts_with("~~~") || marked.is_some_and(|m| m.is_empty() || m.starts_with([' ', '\t']))
}

/// Whether the caret stands in a table, a fence or a nested list. The first line is the step's own.
fn in_a_block(text: &str, at: usize) -> bool {
    let head = cut(text, 0, at);
    let line = head.matches('\n').count();
    let lines: Vec<&str> = text.split('\n').collect();
    let is_fence = |l: &&&str| l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~");
    if lines.iter().take(line).filter(is_fence).count() % 2 == 1 {
        return true;
    }
    // A wrapped line belongs to the entry above it; a blank line ends the list.
    let own = lines.iter().take(line + 1).skip(1).rev().take_while(|l| !blank(l)).find(|l| of_a_block(l) || !l.starts_with([' ', '\t']));
    own.is_some_and(|l| of_a_block(l))
}

/// What Enter over `from..to` of `text` does. The window does it at once, and the editor after it.
pub fn on_enter(text: &str, from: usize, to: usize) -> Enter {
    if blank(text) {
        return Enter::Leave;
    }
    if blank(&cut(text, 0, from)) {
        return Enter::Above;
    }
    let after = cut(text, to, usize::MAX).trim_start_matches(['\n', '\r', ' ', '\t']).to_string();
    if in_a_block(text, from) || in_a_block(text, to) || of_a_block(after.lines().next().unwrap_or_default()) {
        return Enter::Line;
    }
    Enter::Split(after)
}

fn find(groups: &[Group], id: i32) -> Option<(usize, usize)> {
    groups.iter().enumerate().find_map(|(g, x)| x.steps.iter().position(|s| s.id == id).map(|i| (g, i)))
}

/// Give a step its text, unless it has it.
fn write(st: &mut Step, text: &str) {
    if st.text_body != text {
        steps::set_step_text(st, &tidy(text));
        // Typed back to what the file says: it is written as the file has it.
        st.edited = st.inserted || st.text_body != st.source;
    }
}

/// Lay the step being typed over the lists. `show`: one without text stands where it will be;
/// otherwise it is not there, as in the file.
fn lay(groups: &mut [Group], t: &Typing, show: bool) {
    match &t.new {
        Some(n) => {
            let Some(g) = groups.get_mut(n.group) else { return };
            if show || !blank(&t.text) {
                let mut st = n.step.clone();
                write(&mut st, &t.text);
                steps::put_step(g, n.index, st);
            }
        }
        None => {
            let Some((g, i)) = find(groups, t.id) else { return };
            let st = &mut groups[g].steps[i];
            if !blank(&t.text) || t.text == st.text_body {
                write(st, &t.text);
            } else if !show {
                steps::take_step(&mut groups[g], i);
            }
        }
    }
}

impl Editor {
    pub fn new(mut file: Parsed) -> Editor {
        let groups = std::mem::take(&mut file.groups);
        let next = groups.iter().flat_map(|g| &g.steps).map(|s| s.id).max().unwrap_or(0) + 1;
        let size: usize = file.lines.iter().map(|l| l.len() + 1).sum();
        let mut e = Editor { depth: (HISTORY / size.max(1)).max(200), file, groups: Arc::new(groups), next, ..Editor::default() };
        e.chosen = e.keys().first().copied().unwrap_or(0);
        e
    }

    pub fn has_steps(&self) -> bool {
        self.file.has_steps
    }

    /// What the file says when it has no list.
    pub fn body(&self) -> &str {
        &self.file.body
    }

    pub fn chosen(&self) -> i32 {
        self.chosen
    }

    /// The step in the field: its key, text and caret.
    pub fn typing(&self) -> Option<(i32, &str, usize)> {
        self.typing.as_ref().map(|t| (t.id, t.text.as_str(), t.caret))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn laid(&self, show: bool) -> Arc<Vec<Group>> {
        let mut groups = self.groups.clone();
        if let Some(t) = &self.typing {
            lay(Arc::make_mut(&mut groups).as_mut_slice(), t, show);
        }
        groups
    }

    /// The file as a save would write it, or why it cannot be written.
    pub fn text(&self) -> Result<String, String> {
        let groups = self.laid(false);
        if groups.iter().flat_map(|g| &g.steps).any(|s| s.disabled && s.edited && !steps::can_disable_step(s)) {
            return Err(tr("A step that is off has --> in its text, which would end the comment that hides it. Take it out, or switch the step on."));
        }
        Ok(steps::serialize_groups(&self.file, &groups))
    }

    /// The heading and the opening prose of each list, by its number.
    pub fn heading(&self, group: usize) -> (&str, &str) {
        self.groups.get(group).map_or(("", ""), |g| (g.heading.as_deref().unwrap_or_default(), g.intro.as_str()))
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for (gi, g) in self.laid(true).iter().enumerate().filter(|(_, g)| g.span.is_some()) {
            let mut n = 0;
            for (i, s) in g.steps.iter().enumerate() {
                n += usize::from(!s.disabled);
                let num = if s.disabled {
                    String::new()
                } else if g.dirty {
                    n.to_string()
                } else {
                    s.num.clone()
                };
                let typing = self.typing.as_ref().is_some_and(|t| t.id == s.id);
                out.push(Row { key: s.id, group: gi, num, text: s.text_body.clone(), enabled: !s.disabled, typing, add: false, first: i == 0 });
            }
            out.push(Row { key: -(gi as i32 + 1), group: gi, add: true, first: g.steps.is_empty(), enabled: true, ..Row::default() });
        }
        out
    }

    fn keys(&self) -> Vec<i32> {
        self.rows().iter().map(|r| r.key).collect()
    }

    // --- history ---------------------------------------------------------------------------------

    fn snap(&self) -> Snap {
        Snap { groups: self.groups.clone(), typing: self.typing.clone(), chosen: self.chosen, typed: false }
    }

    fn keep(&mut self, s: Snap) {
        if self.undo.len() >= self.depth {
            // However much is typed after it, a step that was deleted comes back.
            match self.undo.iter().position(|x| x.typed) {
                Some(i) => drop(self.undo.remove(i)),
                None if s.typed => {}
                None => drop(self.undo.remove(0)),
            }
        }
        self.undo.push(s);
        self.redo.clear();
        self.burst = false;
    }

    fn step_back(&mut self, back: bool) {
        self.burst = false;
        let editing = self.typing.is_some();
        let before = self.groups.clone();
        loop {
            let now = self.snap();
            let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
            let Some(s) = from.pop() else { return };
            to.push(now);
            (self.groups, self.typing, self.chosen) = (s.groups, s.typing, s.chosen);
            if editing {
                return;
            }
            // From the list, undo stays in the list, and never does nothing that can be seen.
            self.settle();
            if self.groups != before {
                return;
            }
        }
    }

    pub fn undo(&mut self) {
        self.step_back(true);
    }

    pub fn redo(&mut self) {
        self.step_back(false);
    }

    // --- the field -------------------------------------------------------------------------------

    /// Put what is in the field into the lists and close it. The chosen row is one that is there.
    fn settle(&mut self) {
        let Some(t) = self.typing.take() else { return };
        let before = { self.typing = Some(t.clone()); let k = self.keys(); self.typing = None; k };
        lay(Arc::make_mut(&mut self.groups).as_mut_slice(), &t, false);
        if find(&self.groups, t.id).is_none() && self.chosen == t.id {
            self.chosen = self.beside(&before, t.id);
        }
    }

    /// The row to choose when `gone` left `before`: the step above it in its place, or the one
    /// below.
    fn beside(&self, before: &[i32], gone: i32) -> i32 {
        let at = before.iter().position(|k| *k == gone).unwrap_or(0);
        let there = self.keys();
        let ok = |k: &&i32| there.contains(k);
        before[..at].iter().rev().find(ok).filter(|k| **k > 0).or_else(|| before[at..].iter().find(ok)).copied().unwrap_or(0)
    }

    pub fn leave(&mut self) {
        self.settle();
        self.burst = false;
    }

    /// Edit a step, or add one from the line at the end of a list.
    pub fn open(&mut self, key: i32) {
        if self.typing.as_ref().is_some_and(|t| t.id == key) {
            return;
        }
        let snap = self.snap();
        self.leave();
        if key < 0 {
            let g = (-key - 1) as usize;
            if self.groups.get(g).is_some_and(|x| x.span.is_some()) {
                self.keep(snap);
                self.start(g, usize::MAX, String::new(), None);
            }
        } else if let Some((g, i)) = find(&self.groups, key) {
            let text = self.groups[g].steps[i].text_body.clone();
            self.chosen = key;
            self.typing = Some(Typing { id: key, caret: chars(&text), text, new: None });
        }
    }

    /// Open the field for a new step in list `g` at `index`.
    fn start(&mut self, g: usize, index: usize, text: String, from: Option<Step>) {
        let id = self.next;
        self.next += 1;
        let group = &self.groups[g];
        let index = index.min(group.steps.len());
        let step = Step {
            id,
            // The list is numbered again; without any number there is nothing to renumber.
            num: (index + 1).to_string(),
            indent: Some(steps::list_indent(group)),
            edited: true,
            inserted: true,
            ..from.unwrap_or_default()
        };
        self.chosen = id;
        self.typing = Some(Typing { id, text, caret: 0, new: Some(New { group: g, index, step }) });
    }

    /// The typing paused: what comes is undone by itself.
    pub fn pause(&mut self) {
        self.burst = false;
    }

    /// The field says `text` now.
    pub fn type_text(&mut self, text: &str, caret: usize) {
        let Some(t) = &self.typing else { return };
        if t.text == text {
            if t.caret != caret {
                self.burst = false;
            }
            if let Some(t) = &mut self.typing {
                t.caret = caret;
            }
            return;
        }
        // The change is where the caret was: one run, undone together. Up to the caret, as letters
        // that repeat do not say where they were typed.
        let (old, new) = (chars(&t.text), chars(text));
        let start = t.text.chars().zip(text.chars()).take(t.caret.min(caret)).take_while(|(a, b)| a == b).count();
        let most = old.min(new) - start;
        let end = t.text.chars().rev().zip(text.chars().rev()).take(most).take_while(|(a, b)| a == b).count();
        if !self.burst || !(start..=old - end).contains(&t.caret) {
            self.keep(Snap { typed: true, ..self.snap() });
        }
        self.burst = true;
        if let Some(t) = &mut self.typing {
            t.text = text.to_string();
            t.caret = caret;
        }
    }

    /// Enter over `from..to` of what the field says. A line break is typed, not entered.
    pub fn enter(&mut self, text: &str, from: usize, to: usize) {
        self.type_text(text, from);
        let (above, after) = match on_enter(text, from, to) {
            Enter::Leave => return self.leave(),
            Enter::Line => return,
            Enter::Above => (true, String::new()),
            Enter::Split(after) => (false, after),
        };
        let snap = self.snap();
        let Some(t) = self.typing.as_mut() else { return };
        if !above {
            t.text = cut(text, 0, from).trim_end().to_string();
        }
        let id = t.id;
        let came_from = match &t.new {
            Some(n) => Some(n.step.clone()),
            None => find(&self.groups, id).map(|(g, i)| self.groups[g].steps[i].clone()),
        };
        self.settle();
        let Some((g, i)) = find(&self.groups, id) else { return };
        self.keep(snap);
        // The second half has the lines of the whole, without the section's closing prose, and is
        // off when the whole was.
        let half = came_from.filter(|_| !above && !after.is_empty()).map(|mut s| {
            s.raw.truncate(s.raw.len().saturating_sub(s.tail.len()));
            Step { raw: s.raw, source: s.source, disabled: s.disabled, ..Step::default() }
        });
        self.start(g, if above { i } else { i + 1 }, after, half);
    }

    /// Backspace in a field without text: the step goes, and the one above is edited at its end.
    pub fn backspace(&mut self) {
        let Some(t) = self.typing.as_ref().filter(|t| t.text.is_empty()) else { return };
        let (id, keys) = (t.id, self.keys());
        let at = keys.iter().position(|k| *k == id).unwrap_or(0);
        let above = keys[..at].iter().rev().find(|k| **k > 0).copied();
        self.keep(self.snap());
        self.settle();
        // A step the file has without text stays when it is only left.
        if let Some((g, i)) = find(&self.groups, id) {
            steps::take_step(&mut Arc::make_mut(&mut self.groups)[g], i);
            self.chosen = self.beside(&keys, id);
        }
        if let Some(k) = above {
            self.open(k);
        }
    }

    // --- the list --------------------------------------------------------------------------------

    pub fn choose(&mut self, key: i32) {
        self.leave();
        if self.keys().contains(&key) {
            self.chosen = key;
        }
    }

    /// Choose the row `by` further on, or the first or last for more than there are.
    pub fn go(&mut self, by: i32) {
        self.leave();
        let keys = self.keys();
        let at = keys.iter().position(|k| *k == self.chosen).unwrap_or(0) as i32;
        let last = keys.len() as i32 - 1;
        self.chosen = keys.get(at.saturating_add(by).clamp(0, last.max(0)) as usize).copied().unwrap_or(0);
    }

    /// The other lists a step can go to: number and heading.
    pub fn other_lists(&self, id: i32) -> Vec<(usize, String)> {
        let here = find(&self.laid(true), id).map(|(g, _)| g);
        let lists = self.groups.iter().enumerate().filter(|(i, g)| g.span.is_some() && Some(*i) != here);
        lists.map(|(i, g)| (i, g.heading.clone().unwrap_or_default())).collect()
    }

    /// Why this cannot be done to that step now; empty when it can. None: there is no such step.
    pub fn why(&self, id: i32, what: Do) -> Option<String> {
        let groups = self.laid(true);
        let (g, i) = find(&groups, id)?;
        let (list, st) = (&groups[g].steps, &groups[g].steps[i]);
        Some(match what {
            // Not into the next list: a key held down would make an action of a precondition.
            Do::Up | Do::Top if i == 0 => tr("It is the first step of its list."),
            Do::Down | Do::Bottom if i + 1 == list.len() => tr("It is the last step of its list."),
            Do::Off if !steps::can_disable_step(st) => tr("Its text has -->, which would end the comment that hides a step that is off."),
            Do::Off if st.disabled => tr("It is off."),
            Do::On if !st.disabled => tr("It is on."),
            Do::List(to) if to == g || groups.get(to).is_none_or(|x| x.span.is_none()) => tr("That list is not there."),
            _ => String::new(),
        })
    }

    /// Whether the step is switched on.
    pub fn is_on(&self, id: i32) -> Option<bool> {
        let groups = self.laid(true);
        find(&groups, id).map(|(g, i)| !groups[g].steps[i].disabled)
    }

    /// Do it, or say why not. A step that is moved while it is edited stays in the field.
    pub fn act(&mut self, id: i32, what: Do) -> String {
        match self.why(id, what) {
            None => return String::new(),
            Some(w) if !w.is_empty() => return w,
            _ => {}
        }
        let snap = self.snap();
        let field = self.typing.as_ref().filter(|t| t.id == id).map(|t| t.caret);
        self.settle();
        // It had no text: there is nothing to move, and nothing was lost.
        let Some((g, i)) = find(&self.groups, id) else { return String::new() };
        self.keep(snap);
        self.chosen = id;
        let last = self.groups[g].steps.len() - 1;
        match what {
            Do::List(to) => self.carry((g, i), (to, if to < g { usize::MAX } else { 0 })),
            Do::Up => self.carry((g, i), (g, i - 1)),
            Do::Down => self.carry((g, i), (g, i + 1)),
            Do::Top => self.carry((g, i), (g, 0)),
            Do::Bottom => self.carry((g, i), (g, last)),
            Do::Above => return self.start_blank(g, i),
            Do::Below => return self.start_blank(g, i + 1),
            Do::Off | Do::On => {
                let list = &mut Arc::make_mut(&mut self.groups)[g];
                list.steps[i].disabled = what == Do::Off;
                list.dirty = true;
            }
            Do::Duplicate => {
                let list = &mut Arc::make_mut(&mut self.groups)[g];
                let mut copy = list.steps[i].clone();
                copy.raw.truncate(copy.raw.len().saturating_sub(copy.tail.len()));
                copy.tail.clear();
                copy.text = copy.text_body.clone();
                (copy.id, copy.inserted) = (self.next, true);
                self.next += 1;
                self.chosen = copy.id;
                steps::put_step(list, i + 1, copy);
            }
            Do::Delete => {
                let before = self.keys();
                let list = &mut Arc::make_mut(&mut self.groups)[g];
                steps::take_step(list, i);
                // The one that took its place, so Delete again takes the next.
                self.chosen = list.steps.get(i).map_or(0, |s| s.id);
                if self.chosen == 0 {
                    self.chosen = self.beside(&before, id);
                }
            }
        }
        if let Some(caret) = field.filter(|_| !matches!(what, Do::Duplicate | Do::Delete)) {
            self.open(id);
            if let Some(t) = &mut self.typing {
                t.caret = caret;
            }
        }
        String::new()
    }

    fn start_blank(&mut self, g: usize, index: usize) -> String {
        self.start(g, index, String::new(), None);
        String::new()
    }

    /// Move the step at `from` to be at `to`, counted without it.
    fn carry(&mut self, from: (usize, usize), to: (usize, usize)) {
        let groups = Arc::make_mut(&mut self.groups);
        if from.0 == to.0 {
            let g = &mut groups[from.0];
            let st = g.steps.remove(from.1);
            g.steps.insert(to.1.min(g.steps.len()), st);
            g.dirty = true;
        } else if let Some(st) = steps::take_step(&mut groups[from.0], from.1) {
            steps::put_step(&mut groups[to.0], to.1, st);
        }
    }

    /// Drop the step before or after another row; on the line that adds a step, at the end of its
    /// list. Where it already is, nothing changes.
    pub fn drop_at(&mut self, id: i32, over: i32, after: bool) {
        let snap = self.snap();
        self.leave();
        let Some(from) = find(&self.groups, id) else { return };
        let to = if over < 0 {
            let g = (-over - 1) as usize;
            match self.groups.get(g).filter(|x| x.span.is_some()) {
                Some(x) => (g, x.steps.len()),
                None => return,
            }
        } else {
            match find(&self.groups, over) {
                Some((g, i)) => (g, i + usize::from(after)),
                None => return,
            }
        };
        self.chosen = id;
        // Counted without the step itself.
        let to = if to.0 == from.0 && to.1 > from.1 { (to.0, to.1 - 1) } else { to };
        if to != from {
            self.keep(snap);
            self.carry(from, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEPLOY: &str = include_str!("../../../tests/fixture/.claude/commands/deploy.md");

    fn open(text: &str) -> Editor {
        Editor::new(steps::parse(text))
    }

    /// Both line ends: nothing here may depend on the checkout.
    fn deploy() -> [String; 2] {
        let lf = DEPLOY.replace("\r\n", "\n");
        [lf.clone(), lf.replace('\n', "\r\n")]
    }

    fn texts(e: &Editor) -> Vec<String> {
        e.rows().iter().filter(|r| !r.add).map(|r| format!("{} {}", r.num, r.text.lines().next().unwrap_or_default())).collect()
    }

    fn undo_all(e: &mut Editor) {
        while e.can_undo() {
            e.undo();
        }
    }

    /// Lines of `a` that are not in `b`.
    fn missing<'a>(a: &'a str, b: &str) -> Vec<&'a str> {
        let b: Vec<&str> = b.split('\n').collect();
        a.split('\n').filter(|l| !b.contains(l)).collect()
    }

    #[test]
    fn a_step_goes_to_another_list_and_only_numbers_change_around_it() {
        for raw in deploy() {
            let mut e = open(&raw);
            // The second precondition, which wraps, before the first step of the procedure.
            e.drop_at(2, 4, false);
            let out = e.text().unwrap();
            let p = steps::parse(&out);
            let lists: Vec<_> = p.groups.iter().filter(|g| !g.steps.is_empty()).collect();
            assert_eq!(lists.iter().map(|g| g.steps.len()).collect::<Vec<_>>(), [2, 4], "{out}");
            assert!(lists[1].steps[0].text_body.starts_with("The pipeline on `main`"));
            assert_eq!(lists[1].steps.iter().map(|s| s.num.as_str()).collect::<Vec<_>>(), ["1", "2", "3", "4"]);
            assert!(out.contains("   and presumed-green is not green."), "a wrapped line lost its indent");
            assert_eq!(raw.contains('\r'), out.contains('\r'));
            assert_eq!(out.matches('\n').count(), raw.matches('\n').count());
            assert_eq!(out.matches("\r\n").count(), raw.matches("\r\n").count());
            e.undo();
            assert_eq!(e.text().unwrap(), raw);
            // The last step, which the closing prose hangs on, the other way.
            e.drop_at(6, 1, false);
            let out = e.text().unwrap();
            let end = if raw.contains('\r') { "Do not retry a failed deploy.\r\n" } else { "Do not retry a failed deploy.\n" };
            assert!(out.ends_with(end) && out.matches("On failure").count() == 1, "{out}");
            assert!(out.find("Verify the health endpoint") < out.find("## Steps"));
            undo_all(&mut e);
            assert_eq!(e.text().unwrap(), raw);
        }
    }

    #[test]
    fn enter_in_the_middle_splits_the_step_and_keeps_its_other_lines() {
        let raw = "1. one\n2. two and a half\n     - odd   \n   - even\n3. three\n";
        let mut e = open(raw);
        e.open(2);
        // In the nested list Enter is a line of the list.
        assert_eq!(on_enter("two\n- odd", 9, 9), Enter::Line);
        e.enter("two and a half\n  - odd   \n- even", 3, 3);
        assert_eq!(e.typing(), Some((4, "and a half\n  - odd   \n- even", 0)));
        assert_eq!(texts(&e), ["1 one", "2 two", "3 and a half", "4 three"]);
        assert_eq!(e.text().unwrap(), "1. one\n2. two\n3. and a half\n     - odd   \n   - even\n4. three\n");
        // On the empty line under it: an empty one, not in the file until it says something.
        e.enter("and a half\n  - odd   \n- even\n", 29, 29);
        assert_eq!(e.typing().unwrap().1, "");
        let without = e.text().unwrap();
        assert!(!without.contains("4. \n"), "{without}");
        e.type_text("x", 1);
        assert!(e.text().unwrap().contains("   - even\n4. x\n5. three\n"), "{}", e.text().unwrap());
        // At the start: above.
        e.enter("x", 0, 0);
        assert_eq!(texts(&e)[3..], ["4 ", "5 x", "6 three"]);
        // Enter in one without text leaves the field.
        e.enter("", 0, 0);
        assert!(e.typing().is_none() && texts(&e).len() == 5);
        undo_all(&mut e);
        assert_eq!(e.text().unwrap(), raw);
    }

    /// Wherever Enter splits, both halves come back from the file as they were shown.
    #[test]
    fn a_split_reads_back_as_two_steps_wherever_the_caret_is() {
        let nested = "1. Do:\n   - a\n     more\n\n   Then\n\n   ```sh\n   x\n\n   y\n   ```\n\n   | a |\n   |---|\n   | b |\n\n   End here.\n2. \u{65e5}\u{672c}\u{8a9e} text\n";
        let mut files = vec![nested.to_string()];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixture/.claude/commands");
        files.extend(std::fs::read_dir(dir).unwrap().map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap()));
        // Every place in ours, and some in the long ones, or this takes most of a minute.
        let every = files.len();
        files.extend(shipped());
        let (mut split, mut lines) = (0, 0);
        for (n, raw) in files.iter().enumerate() {
            let ids: Vec<(i32, String)> = open(raw).rows().into_iter().filter(|r| !r.add).map(|r| (r.key, r.text)).collect();
            for (id, text) in ids {
                for at in (0..=chars(&text)).step_by(if n < every { 1 } else { 29 }) {
                    let after = match on_enter(&text, at, at) {
                        Enter::Split(after) if !after.is_empty() => after,
                        Enter::Line => {
                            lines += 1;
                            continue;
                        }
                        _ => continue,
                    };
                    let mut e = open(raw);
                    e.open(id);
                    e.enter(&text, at, at);
                    let out = e.text().unwrap();
                    let p = steps::parse(&out);
                    let got: Vec<&str> = p.groups.iter().flat_map(|g| &g.steps).map(|s| s.text_body.as_str()).collect();
                    let before = cut(&text, 0, at);
                    let i = id as usize - 1;
                    // A half without the lines at column zero loses the indent the others share.
                    let want = (steps::dedent(before.trim_end()), steps::dedent(after.trim_end()));
                    assert_eq!((got[i].to_string(), got[i + 1].trim_end().to_string()), want, "at {at}: {out}");
                    split += 1;
                }
            }
        }
        assert!(split > 200 && lines > 20, "{split} {lines}");
        for (text, want) in [("Do:\n- a", 3), ("x\n```\na\n\nb\n```", 8), ("x\n| a |\n|---|\n| b |", 9)] {
            assert_eq!(on_enter(text, want, want), Enter::Line, "{text}");
        }
    }

    #[test]
    fn an_empty_new_step_changes_nothing_and_a_half_written_one_is_in_the_diff() {
        let raw = "1. one\n2. two\n3. three\n5. five\n";
        let mut e = open(raw);
        e.open(4);
        e.enter("five", 4, 4);
        assert_eq!(e.text().unwrap(), raw, "a step without text was written, or the list renumbered for it");
        e.leave();
        assert_eq!((e.text().unwrap().as_str(), e.chosen()), (raw, 4));
        e.open(-1);
        e.type_text("six", 3);
        assert!(e.text().unwrap().ends_with("4. five\n5. six\n"));
    }

    #[test]
    fn backspace_in_an_empty_step_goes_to_the_end_of_the_one_above() {
        let mut e = open("1. one\n2. two\n");
        e.open(2);
        e.type_text("", 0);
        e.backspace();
        assert_eq!(e.typing(), Some((1, "one", 3)));
        assert_eq!(e.text().unwrap(), "1. one\n");
        e.type_text("", 0);
        e.backspace();
        // None is left: the line that adds one is chosen, and the list can start again.
        assert!(e.typing().is_none());
        assert_eq!((e.chosen(), e.text().unwrap().as_str()), (-1, ""));
        e.open(-1);
        e.type_text("again", 5);
        assert_eq!(e.text().unwrap(), "1. again\n");
        undo_all(&mut e);
        assert_eq!(e.text().unwrap(), "1. one\n2. two\n");
    }

    #[test]
    fn every_action_is_undone_and_redone_to_the_byte() {
        use Do::*;
        for raw in deploy() {
            for id in 1..=6 {
                for what in [Up, Down, Top, Bottom, Duplicate, Above, Below, Off, On, Delete] {
                    let mut e = open(&raw);
                    let why = e.act(id, what);
                    let done = e.text().unwrap();
                    assert_eq!(why.is_empty(), e.can_undo(), "{id} {what:?}: {why}");
                    assert!(e.keys().contains(&e.chosen()), "{id} {what:?}: nothing is chosen");
                    undo_all(&mut e);
                    assert_eq!(e.text().unwrap(), raw, "{id} {what:?}");
                    while e.can_redo() {
                        e.redo();
                    }
                    assert_eq!(e.text().unwrap(), done, "{id} {what:?} again");
                }
            }
        }
    }

    #[test]
    fn deleting_all_steps_keeps_every_other_line() {
        for raw in deploy() {
            let mut e = open(&raw);
            for id in 1..=6 {
                assert_eq!(e.act(id, Do::Delete), "");
            }
            let out = e.text().unwrap();
            assert!(missing(&out, &raw).is_empty(), "a line was invented");
            assert_eq!(missing(&raw, &out).len(), 8, "{:?}", missing(&raw, &out));
            assert_eq!(e.rows().len(), 2, "a list without steps cannot get one");
        }
    }

    #[test]
    fn the_keys_stop_at_the_end_of_a_list_and_the_menu_names_the_other() {
        let mut e = open(DEPLOY);
        assert_eq!(e.act(1, Do::Up), "It is the first step of its list.");
        assert_eq!(e.act(3, Do::Down), "It is the last step of its list.", "a key took a precondition into the procedure");
        assert!(!e.can_undo());
        // While it is edited: the field and the caret go with it.
        e.open(4);
        e.type_text("Changed", 3);
        let lists = e.other_lists(4);
        assert_eq!(lists.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["Preconditions"]);
        let (there, back) = (lists[0].0, e.other_lists(1)[0].0);
        assert_eq!(e.act(4, Do::List(there)), "");
        assert_eq!(e.typing(), Some((4, "Changed", 3)));
        assert_eq!(texts(&e)[3], "4 Changed");
        e.act(4, Do::List(back));
        assert_eq!(texts(&e)[3], "1 Changed");
        assert_eq!(e.act(4, Do::Bottom), "");
        assert_eq!(texts(&e)[5], "3 Changed");
    }

    #[test]
    fn a_step_with_the_terminator_stays_on_and_one_that_is_off_cannot_get_it() {
        let mut e = open("1. one --> two\n2. three\n");
        assert!(e.act(1, Do::Off).contains("-->"));
        assert_eq!(e.act(2, Do::Off), "");
        assert_eq!(texts(&e), ["1 one --> two", " three"]);
        e.open(2);
        e.type_text("three -->", 9);
        assert!(e.text().unwrap_err().contains("-->"));
        e.undo();
        assert!(e.text().is_ok());
    }

    fn type_on(e: &mut Editor, more: &str) {
        for c in more.chars() {
            let (_, t, at) = e.typing().unwrap();
            let t = format!("{}{c}{}", cut(t, 0, at), cut(t, at, usize::MAX));
            e.type_text(&t, at + 1);
        }
    }

    #[test]
    fn a_run_of_typing_is_undone_together_up_to_a_pause() {
        let mut e = open("1. a\n");
        e.open(1);
        type_on(&mut e, " bb cc");
        e.type_text("a bb c", 6);
        type_on(&mut e, "c");
        e.pause();
        type_on(&mut e, " dd");
        // Somewhere else in the text: another run.
        e.type_text("xa bb cc dd", 1);
        for want in ["a bb cc dd", "a bb cc", "a"] {
            e.undo();
            assert_eq!(e.typing().unwrap().1, want);
        }
        assert!(!e.can_undo());
        e.redo();
        e.redo();
        assert_eq!(e.typing().unwrap().1, "a bb cc dd");
        // From the list it stays in the list.
        e.leave();
        e.undo();
        assert!(e.typing().is_none());
        assert_eq!(e.text().unwrap(), "1. a bb cc\n");
        undo_all(&mut e);
        assert_eq!(e.text().unwrap(), "1. a\n");
    }

    #[test]
    fn typing_never_pushes_a_deleted_step_out_of_the_history() {
        let mut e = open("1. one\n2. two\n");
        e.depth = 4;
        e.act(2, Do::Delete);
        e.open(1);
        for _ in 0..50 {
            e.pause();
            type_on(&mut e, "x");
        }
        e.leave();
        undo_all(&mut e);
        assert_eq!(texts(&e).len(), 2, "the deleted step cannot be brought back");
    }

    /// Every command this repository ships.
    fn shipped() -> Vec<String> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        // Each folder by its whole path from here: `scripts/ci_scope.py` reads these to know which
        // change has to run these tests.
        let dirs = [
            "../../../../harness-bootstrap/assets/claude/commands",
            "../../../../harness-bootstrap/assets/audit/commands",
            "../../../../harness-bootstrap/commands",
            "../../../../spec-builder/assets/commands",
        ];
        let files = dirs.iter().flat_map(|d| std::fs::read_dir(root.join(d)).unwrap_or_else(|e| panic!("{d}: {e}")));
        files.map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap()).collect()
    }

    #[test]
    fn no_order_of_moves_and_deletes_loses_a_line_of_prose() {
        // Two lists with prose in every place it can stand, beside the real ones.
        let mut files = shipped();
        assert!(files.len() > 30, "{}", files.len());
        files.push("Top.\n\n1. a\n<!-- harness-view:disabled-step\n2. b\n-->\n\nAfter b.\n\n2. c\n\nClosing one.\n\n## Two\n\nIntro.\n\n<!-- harness-view:disabled-step\n1. d\n-->\nAfter d.\n1. e\n<!-- harness-view:disabled-step\n2. f\n-->\n\nAfter f.\n\n## Three\n\n<!-- harness-view:disabled-step\n1. g\n-->\nAfter g.\n<!-- harness-view:disabled-step\n2. h\n-->\nAfter h.\n1. i\n".into());
        // The same numbers on every run.
        let mut seed = 7u32;
        let mut pick = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        let mut done = 0;
        for raw in &files {
            let p = steps::parse(raw);
            // Prose is what is no step's own, line for line.
            let mut prose: Vec<&str> = p.lines.iter().map(String::as_str).filter(|l| !blank(l)).collect();
            for s in p.groups.iter().flat_map(|g| &g.steps) {
                let own = s.raw.iter().take(s.raw.len() - s.tail.len()).map(String::as_str);
                let marks = if s.disabled { vec!["<!-- harness-view:disabled-step", "-->"] } else { Vec::new() };
                for l in own.chain(marks).filter(|l| !blank(l)) {
                    prose.remove(prose.iter().position(|x| *x == l).unwrap());
                }
            }
            for _ in 0..20 {
                let mut e = open(raw);
                for _ in 0..25 {
                    let keys = e.keys();
                    let ids: Vec<i32> = keys.iter().copied().filter(|k| *k > 0).collect();
                    if ids.is_empty() {
                        break;
                    }
                    let id = ids[pick(ids.len())];
                    match pick(4) {
                        0 => drop(e.act(id, Do::Delete)),
                        1 => drop(e.act(id, [Do::Up, Do::Down, Do::Top, Do::Bottom][pick(4)])),
                        _ => e.drop_at(id, keys[pick(keys.len())], pick(2) == 1),
                    }
                    done += 1;
                    let out = e.text().unwrap();
                    let mut left: Vec<&str> = out.split('\n').map(|l| l.trim_end_matches('\r')).collect();
                    for l in &prose {
                        let at = left.iter().position(|x| x == l).unwrap_or_else(|| panic!("lost: {l}\n---\n{out}"));
                        left.remove(at);
                    }
                }
                undo_all(&mut e);
                assert_eq!(e.text().unwrap(), *raw);
            }
        }
        assert!(done > 5000, "{done}");
    }

    #[test]
    fn editing_one_line_leaves_the_bytes_of_the_others() {
        // A wrapped line deeper than the next, a tab, spaces at the end, prose at column zero.
        let raw = "1.  one\n     deep\n   less  \n\nAt the edge.\n\n2. two\n\tx\n\ty\n3. three\n";
        let mut e = open(raw);
        e.open(1);
        let t = e.typing().unwrap().1.replace("less", "more");
        e.type_text(&t, 0);
        assert_eq!(e.text().unwrap(), raw.replace("less", "more"));
        e.open(2);
        let t = e.typing().unwrap().1.replace('y', "z");
        e.type_text(&t, 0);
        assert_eq!(missing(raw, &e.text().unwrap()), ["   less  ", "\ty"]);
        // Typed back: the file again.
        let t = e.typing().unwrap().1.replace('z', "y");
        e.type_text(&t, 0);
        assert_eq!(e.text().unwrap(), raw.replace("less", "more"));
    }

    #[test]
    fn prose_between_steps_is_never_lost() {
        let raw = "1. one\n<!-- harness-view:disabled-step\n2. two\n-->\n\nBetween.\n\n2. three\n";
        for id in 1..=3 {
            let mut e = open(raw);
            assert_eq!(e.text().unwrap(), raw);
            e.act(id, Do::Delete);
            assert_eq!(e.text().unwrap().matches("Between.").count(), 1, "deleting {id}: {}", e.text().unwrap());
            e.act(id % 3 + 1, Do::Delete);
            assert_eq!(e.text().unwrap().matches("Between.").count(), 1, "then the next: {}", e.text().unwrap());
        }
    }

    #[test]
    fn prose_on_both_sides_of_a_step_is_kept_in_its_order() {
        let off = |n: &str| format!("<!-- harness-view:disabled-step\n{n}\n-->\n");
        let raw = format!("{}\nAfter one.\n\n{}\nAfter two.\n\n3. three\n", off("1. one"), off("2. two"));
        let mut e = open(&raw);
        e.act(2, Do::Delete);
        let out = e.text().unwrap();
        assert!(!out.contains("2. two") && out.contains("\nAfter one.\n\n\nAfter two.\n\n1. three\n"), "{out}");
        undo_all(&mut e);
        assert_eq!(e.text().unwrap(), raw);
    }

    #[test]
    fn a_drop_where_it_is_changes_nothing() {
        let mut e = open(DEPLOY);
        for (over, after) in [(2, false), (2, true), (1, true), (3, false)] {
            e.drop_at(2, over, after);
            assert!(!e.can_undo(), "{over} {after}");
        }
        // The title of the file is a list without steps.
        e.drop_at(3, -2, false);
        assert!(!e.can_undo());
        e.drop_at(1, -3, false);
        assert_eq!(texts(&e).last().unwrap(), "4 The change is reviewed, approved, and merged into `main`.");
    }
}
