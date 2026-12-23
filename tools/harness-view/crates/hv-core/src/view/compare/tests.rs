use super::*;
use crate::compare::Side;
use crate::config::{Config, TabPrefs};
use crate::testkit::Sandbox;
use std::sync::Arc;

fn env(open: &[&Path], recent: &[&Path]) -> Env {
    let tabs = open.iter().map(|p| TabPrefs { root: p.to_path_buf(), ..TabPrefs::default() }).collect();
    let recent_roots = recent.iter().map(|p| p.to_path_buf()).collect();
    Env::new(Arc::new(Config { open_tabs: Some(tabs), recent_roots, ..Config::default() }))
}

fn digest(root: &Path) -> Box<HarnessDigest> {
    match Side::scan(root) {
        Side::Ready(d) => Box::new(d),
        other => panic!("{other:?}"),
    }
}

/// The page with its tickets answered by the test.
struct Bench {
    s: State,
    env: Env,
    root: PathBuf,
}

impl Bench {
    fn give(&mut self, m: Msg) -> View {
        update(&mut self.s, m, &self.root, &self.env);
        build(&self.s, &self.env)
    }
    fn compared(a: &Path, b: &Path) -> Bench {
        let mut t = Bench { s: State::default(), env: env(&[a, b], &[]), root: a.to_path_buf() };
        let v = t.give(Msg::Start);
        assert_eq!(v.reads.iter().map(|r| r.1.clone()).collect::<Vec<_>>(), [a, b]);
        for (ticket, folder) in v.reads {
            t.give(Msg::Loaded(ticket, digest(&folder)));
        }
        t
    }
    fn view(&self) -> View {
        build(&self.s, &self.env)
    }
}

fn rows(v: &View) -> Vec<&table::Line> {
    v.table.lines.iter().filter(|l| !l.group).collect()
}

#[test]
fn it_starts_with_the_open_folders_and_guesses_the_other_only_when_there_are_two() {
    let (a, b, c) = (Path::new("/w/a"), Path::new("/w/b"), Path::new("/w/c"));
    let start = |open: &[&Path], root: &Path| {
        let mut t = Bench { s: State::default(), env: env(open, &[c]), root: root.into() };
        let wanted = t.view().start;
        let v = t.give(Msg::Start);
        assert_eq!(wanted, v.a.status != SourceStatus::NotChosen, "asked for, and nothing came of it");
        assert!(!v.start, "asked for again and again");
        (v.a.path, v.b.path, v.status)
    };
    assert_eq!(start(&[a, b], b), ("/w/b".into(), "/w/a".into(), Status::Loading));
    assert_eq!(start(&[a, b, c], b), ("/w/b".into(), String::new(), Status::Empty));
    assert_eq!(start(&[a], a), ("/w/a".into(), String::new(), Status::Empty));
    assert_eq!(start(&[], Path::new("")), (String::new(), String::new(), Status::Empty));
    // "Compare with..." on another tab takes that one, whatever was compared before.
    let mut t = Bench { s: State::default(), env: env(&[a, b, c], &[]), root: a.into() };
    t.give(Msg::Choose(Which::A, b.into()));
    t.give(Msg::Choose(Which::B, c.into()));
    t.root = c.into();
    let v = t.give(Msg::With);
    assert_eq!((v.a.path.as_str(), v.b.path.as_str()), ("/w/c", ""));
}

#[test]
fn an_answer_for_a_reading_the_page_gave_up_is_dropped() {
    let sb = Sandbox::new();
    let (a, b) = (sb.repo("fixture"), sb.repo("kit-fixture"));
    let mut t = Bench { s: State::default(), env: env(&[], &[]), root: PathBuf::new() };
    let first = t.give(Msg::Choose(Which::A, a.clone())).reads[0].0;
    let v = t.give(Msg::Choose(Which::A, b.clone()));
    assert_eq!(v.reads.len(), 1, "the folder that was replaced is still read");
    t.give(Msg::Loaded(first, digest(&a)));
    assert_eq!(t.view().a.status, SourceStatus::Reading, "a late folder took the place of the new one");
    // Stopped: nothing is read, and what still comes is not shown.
    let ticket = t.view().reads[0].0;
    let v = t.give(Msg::Cancel(Which::A));
    assert_eq!((v.a.status, v.reads.len(), v.status), (SourceStatus::Stopped, 0, Status::Empty));
    t.give(Msg::Loaded(ticket, digest(&b)));
    assert_eq!((t.view().a.status, t.view().a.score.as_str()), (SourceStatus::Stopped, ""), "a stopped reading was still taken");
    let v = t.give(Msg::Read(Some(Which::A)));
    assert_eq!(v.a.status, SourceStatus::Reading);
    assert_ne!(v.reads[0].0, ticket);
}

#[test]
fn a_swap_keeps_both_readings_and_mirrors_the_list() {
    let sb = Sandbox::new();
    let mut t = Bench::compared(&sb.repo("fixture"), &sb.repo("kit-fixture"));
    let v = t.give(Msg::Table(table::Msg::Filter("only in A".into())));
    let before: Vec<String> = rows(&v).iter().map(|l| l.key.clone()).collect();
    assert!(!before.is_empty());
    assert_eq!(v.score_difference, "B scores 2 higher");
    let w = t.give(Msg::Swap);
    assert_eq!(rows(&w).iter().map(|l| l.key.clone()).collect::<Vec<_>>(), before);
    assert_eq!(w.table.filter, "only in B");
    assert_eq!(w.score_difference, "B scores 2 lower");
    assert_eq!(w.reads.iter().map(|r| r.0).collect::<BTreeSet<_>>(), v.reads.iter().map(|r| r.0).collect(), "a swap read a folder again");
}

#[test]
fn a_folder_that_changes_or_goes_away_leaves_what_was_read_and_says_so() {
    let sb = Sandbox::new();
    let mut t = Bench::compared(&sb.repo("fixture"), &sb.repo("kit-fixture"));
    let listed = t.view().table.total;
    let ticket = t.view().reads[1].0;
    let v = t.give(Msg::Changed(ticket));
    assert_eq!((v.notices.len(), v.notices[0].refresh), (1, true));
    assert!(v.notices[0].title.starts_with("B (") && v.table.total == listed);
    let v = t.give(Msg::Read(None));
    assert_eq!((v.status, v.notices.len()), (Status::Normal, 1), "old rows without the word that they are old");
    let (again, other) = (v.reads[1].0, v.reads[0].0);
    let v = t.give(Msg::Failed(again, "gone".into()));
    assert!(v.notices[0].title.contains("cannot be read any more") && v.notices[0].message.starts_with("gone"));
    assert_eq!((v.status, v.b.status, v.table.total), (Status::Normal, SourceStatus::Failed, listed));
    let a = t.s.a.folder.clone().unwrap();
    assert!(t.give(Msg::Loaded(other, digest(&a))).notices.len() == 1);
    // With nothing from before, there is nothing to list.
    let v = t.give(Msg::Choose(Which::B, "/nowhere".into()));
    let v = t.give(Msg::Failed(v.reads[1].0, "gone".into()));
    assert_eq!((v.status, v.table.total), (Status::Error, 0));
}

#[test]
fn the_list_hides_what_is_identical_until_asked_and_narrows_by_kind_and_state() {
    let sb = Sandbox::new();
    let mut t = Bench::compared(&sb.repo("fixture"), &sb.repo("kit-fixture"));
    let all = t.s.result.as_ref().unwrap().rows.len();
    let v = t.view();
    let same = v.chips.iter().find(|c| c.key == "identical").unwrap().count;
    assert!(same > 0 && v.table.total == all - same);
    assert_eq!(v.chips.iter().map(|c| c.count).sum::<usize>(), all);
    assert_eq!(t.give(Msg::Everything(true)).table.total, all);
    t.give(Msg::Everything(false));
    // The chip of what is hidden still lists it.
    let v = t.give(Msg::Table(table::Msg::Filter("identical".into())));
    assert_eq!((v.table.matched, v.means.as_str()), (same, "Both folders have the same."));
    t.give(Msg::Table(table::Msg::Clear));
    let v = t.give(Msg::Domain("seats".into()));
    assert!(rows(&v).iter().all(|l| l.key.starts_with("seats\u{1f}")) && v.table.total > 0);
    let differ = v.domains.iter().find(|d| d.value == "seats").unwrap().detail.clone();
    assert!(differ.ends_with("differ") || differ.ends_with("differs"), "{differ}");
}

#[test]
fn a_line_of_the_summary_lists_exactly_what_it_counts() {
    let v = preset::view(preset::Kind::Normal);
    let texts: Vec<&str> = v.highlights.iter().map(|h| h.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "1 high finding only in A",
            "Permissions differ: Denied, Default mode",
            "1 gate differs",
            "2 hooks differ",
            "1 agent only in A",
            "1 agent only in B",
            "1 agent with another model or effort",
            "1 agent with other tools",
            "1 thing could not be read",
        ]
    );
    let sb = Sandbox::new();
    let mut t = Bench::compared(&sb.repo("fixture"), &sb.repo("kit-fixture"));
    t.give(Msg::Table(table::Msg::Search("nothing like it".into())));
    let v = t.view();
    let n = v.highlights.iter().position(|h| h.state == Some(RowState::OnlyA) && h.domain == Some(Domain::Seats)).expect("a seat only in A");
    let v = t.give(Msg::Look(n));
    let listed: BTreeSet<&str> = rows(&v).iter().map(|l| l.key.as_str()).collect();
    assert!(!listed.is_empty() && listed.iter().all(|k| k.starts_with("seats\u{1f}")));
    assert!(v.highlights[n].text.starts_with(&listed.len().to_string()), "{} lists {}", v.highlights[n].text, listed.len());
}

#[test]
fn the_detail_says_what_only_each_side_has_and_waits_for_the_files_of_its_own_row() {
    let sb = Sandbox::new();
    let a = sb.repo("fixture");
    let b = sb.dir.join("edited");
    crate::testkit::copy_as_committed(&a, &b);
    let seat = b.join(".claude/agents/app-dev.md");
    let old = std::fs::read_to_string(&seat).unwrap();
    std::fs::write(&seat, format!("{}\nOne more line.\n", old.replacen("tools: ", "tools: WebFetch, ", 1))).unwrap();
    let mut t = Bench::compared(&a, &b);
    let find = |v: &View, property: &str| rows(v).iter().find(|l| l.key == format!("seats\u{1f}agent:app-dev\u{1f}{property}")).map(|l| l.key.clone()).unwrap();
    let v = t.view();
    let (tools, content) = (find(&v, "tools"), find(&v, "content"));
    let d = t.give(Msg::Select(tools)).detail.unwrap();
    assert_eq!((d.a.parts[0].text.as_str(), d.b.parts[0].text.as_str()), ("None", "WebFetch"));
    assert_eq!(d.a.parts[1], d.b.parts[1], "what both have is the same on both sides");
    assert!(d.files.is_none() && d.a.node == "agent:app-dev" && d.a.root == a);

    let d = t.give(Msg::Select(content.clone())).detail.unwrap();
    let (fa, fb) = d.files.expect("the files are asked for");
    // A place outside the folder is not read, whatever names it.
    std::fs::write(sb.dir.join("secret.md"), "x").unwrap();
    let mut row = t.s.result.as_ref().unwrap().rows.iter().find(|r| key(r) == content).unwrap().clone();
    row.place_b.as_mut().unwrap().file = Some("../secret.md".into());
    assert_eq!(files(&row, &t.s), None);
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let texts = (read(&fa), read(&fb));
    let v = t.give(Msg::Texts { key: "another row".into(), texts: Ok(("x".into(), "y".into())) });
    assert!(v.detail.unwrap().lines.is_empty(), "the text of another row is shown");
    let d = t.give(Msg::Texts { key: content, texts: Ok(texts) }).detail.unwrap();
    assert!(d.files.is_none());
    assert!((0..d.lines.len()).any(|i| d.lines.mark(i) == Mark::Added && d.lines.line(i) == "One more line."));
}

#[test]
fn the_text_of_the_settings_is_never_asked_for() {
    let sb = Sandbox::new();
    let a = sb.repo("fixture");
    let b = sb.dir.join("edited");
    crate::testkit::copy_as_committed(&a, &b);
    let file = b.join(".claude/settings.json");
    let old = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, old.replacen('{', "{\n  \"env\": { \"TOKEN\": \"hunter2\" },", 1)).unwrap();
    let mut t = Bench::compared(&a, &b);
    let d = t.give(Msg::Select("settings\u{1f}settings\u{1f}content".into())).detail.expect("the content differs");
    assert!(d.files.is_none() && !d.lines_note.is_empty());
    assert!(!format!("{:?}", t.view()).contains("hunter2"));
}

#[test]
fn folders_of_the_same_name_are_told_apart_and_listed_once() {
    let (a, b, c) = (Path::new("/work/site"), Path::new("/home/site"), Path::new("/work/api"));
    let mut t = Bench { s: State::default(), env: env(&[a], &[a, b]), root: a.into() };
    let v = t.give(Msg::Choose(Which::B, c.into()));
    let listed: Vec<(&str, &str)> = v.choices.iter().map(|c| (c.label.as_str(), c.detail.as_str())).collect();
    assert_eq!(listed, [("site (work)", "open: /work/site"), ("api", "/work/api"), ("site (home)", "/home/site")]);
    assert_eq!(v.b.value, "/work/api");
    // The same folder on both sides is said, not hidden.
    t.give(Msg::Choose(Which::A, c.into()));
    assert!(t.view().notices.iter().any(|n| n.title == "A and B are the same folder"));
}

#[test]
fn a_large_comparison_keeps_every_text_on_one_line_and_every_state_in_words() {
    let v = preset::view(preset::Kind::Large);
    assert!(v.table.pages > 1 && rows(&v).len() <= table::PAGE_SIZE);
    assert_eq!(v.chips.len(), RowState::ALL.len());
    assert!(v.chips.iter().all(|c| !c.label.is_empty() && c.means.ends_with('.')));
    assert!(v.table.widest.iter().chain(rows(&v).iter().flat_map(|l| &l.cells)).all(|c| !c.contains('\n')));
    assert_eq!(v.domains.len(), Domain::ALL.len() + 1);
}
