//! The skills job (slice C2): one thread that detects installed skills, fetches the verified skill
//! zip, makes the plan and, once the user confirmed it, installs. Everything it learns goes to the
//! worker as a Skills page message; it never touches Slint.
//!
//! At start it looks at the user-wide places and, when Settings asks for it (off by default),
//! updates every writable copy older than the app, unless the plan finds a local change in it:
//! that copy is left for the user to review on the page.
//!
//! The clean-up (#114) looks at what competes, compares each copy with the published files of its own
//! version, and moves away what the user confirmed: only folders of that review, and only as they
//! were then (`skills::removed` checks each one again).

use crate::worker::{Cmd, Post};
use hv_core::i18n::{tr, trf};
use hv_core::skills::copies::{self, Own};
use hv_core::skills::removed::{self, Confirmed, MoveError};
use hv_core::skills::{self, Homes, Inventory, Plan, Scope, SkillError};
use hv_core::update::{HttpFetch, Updater};
use hv_core::view::skills::cleanup::{bytes_text, Notice};
use hv_core::view::skills::{Applied, Msg, Planned};
use hv_core::view::tabs::TabId;
use hv_core::view::Msg as PageMsg;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

pub enum Job {
    /// Look again, in the given repository (None: user-wide places only), for the tab that has it.
    Detect { tab: Option<TabId>, root: Option<PathBuf> },
    /// Make the plan of one or more rows as the user saw them: the repository they were listed for,
    /// and each skill's folder and the skill. Never a row number, which means another row once
    /// another repository was looked at.
    Plan { root: Option<PathBuf>, copies: Vec<(PathBuf, String)> },
    /// Install the plans for these folders, the ones the user confirmed, and whether each one's
    /// local changes are replaced too.
    Apply(Vec<(PathBuf, bool)>),
    /// Look at the copies that compete in this repository and say what could go.
    LookToClean { root: Option<PathBuf> },
    /// Move these folders away, the ones the user confirmed.
    Clean(Vec<PathBuf>),
    /// Put a copy that was moved away back.
    PutBack(String),
    /// Delete these copies that were moved away, for good.
    Empty(Vec<String>),
    Cancel,
}

pub fn start(worker: Post, auto_update: bool) -> Option<Sender<Job>> {
    let (tx, rx) = mpsc::channel();
    match std::thread::Builder::new().name("hv-skills".into()).spawn(move || run(rx, worker, auto_update)) {
        Ok(_) => Some(tx),
        Err(e) => {
            hv_core::log::error(format!("could not start the skills job: {e}"));
            None
        }
    }
}

struct Pending {
    plan: Plan,
    top: PathBuf,
    zip: PathBuf,
}

struct Runner {
    worker: Post,
    homes: Homes,
    /// Where the last look was, and the tab it was for.
    tab: Option<TabId>,
    root: Option<PathBuf>,
    inventory: Inventory,
    /// The plans under review.
    pending: Vec<Pending>,
    zips: Zips,
    /// The copies of the clean-up under review that may go, as they were when it was made, and the
    /// repository it was made in.
    cleanable: Vec<Confirmed>,
    clean_root: Option<PathBuf>,
    published: Published,
}

/// The published files of a version of a skill, or why there are none.
type Published = Box<dyn Fn(&str, &str) -> Result<BTreeMap<String, Vec<u8>>, String> + Send>;

fn from_its_release() -> Published {
    let fetch = HttpFetch::new();
    Box::new(move |skill, version| {
        let work = hv_core::paths::data_dir().join("skills").join("compare");
        let files = skills::published(&Updater::for_this_copy(&fetch), skill, version, &work).map_err(|e| e.describe());
        let _ = std::fs::remove_dir_all(&work);
        files
    })
}

/// Where the verified zip of a skill comes from.
type Zips = Box<dyn Fn(&str) -> Result<PathBuf, SkillError> + Send>;

fn from_the_release() -> Zips {
    let fetch = HttpFetch::new();
    Box::new(move |skill| skills::fetch_skill(&Updater::for_this_copy(&fetch), skill, &hv_core::paths::data_dir().join("skills").join("download")))
}

impl Runner {
    fn post(&self, m: Msg) {
        self.worker.send(Cmd::Page(PageMsg::Skills(m)));
    }

    fn detect(&mut self) {
        self.inventory = skills::detect(&self.homes, self.root.as_deref());
        let post = Post { tab: self.tab, ..self.worker.clone() };
        post.send(Cmd::Page(PageMsg::Skills(Msg::Detected(self.inventory.clone()))));
    }

    fn make_plan(&self, root: Option<&Path>, dir: &Path, skill: &str, zip: PathBuf) -> Result<Pending, SkillError> {
        let top = skills::scope_top(&self.homes, root, dir).ok_or(SkillError::NotWritable)?;
        let plan = skills::plan_install(dir, &top, skill, hv_core::VERSION, &zip)?;
        Ok(Pending { plan, top, zip })
    }

    /// One plan per copy. A copy that cannot be planned says why and does not stop the others.
    fn plan(&mut self, root: Option<&Path>, copies: Vec<(PathBuf, String)>) {
        self.pending.clear();
        // Which copies the app may write, looked up again in the repository they were listed for.
        let found = if root == self.root.as_deref() { self.inventory.clone() } else { skills::detect(&self.homes, root) };
        let may_write = |dir: &Path, skill: &str| {
            found.installs.iter().any(|i| i.read_only.is_none() && i.path == dir && i.skill == skill)
                || found.targets.iter().any(|t| t.path == dir && t.skill == skill)
        };
        let mut zips: BTreeMap<String, Result<PathBuf, SkillError>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut planned = Vec::new();
        for (dir, skill) in copies {
            if !seen.insert(dir.clone()) {
                continue;
            }
            let plan = if may_write(&dir, &skill) {
                // Each skill is downloaded once, also when that failed.
                let zip = zips.entry(skill.clone()).or_insert_with(|| {
                    self.post(Msg::Busy(trf("Downloading and verifying {}...", &[&skills::display_name(&skill)])));
                    (self.zips)(&skill)
                });
                zip.clone().and_then(|zip| self.make_plan(root, &dir, &skill, zip))
            } else {
                Err(SkillError::NotWritable)
            };
            let plan = plan.map(|p| {
                self.pending.push(p);
                self.pending[self.pending.len() - 1].plan.clone()
            });
            planned.push(Planned { dir, skill, plan });
        }
        self.post(Msg::Planned(planned));
    }

    /// Write the confirmed plans, one copy after the other. A copy that fails is reported and the
    /// next one is still written.
    fn apply(&mut self, confirmed: Vec<(PathBuf, bool)>) {
        // Any other plan is not the one that was confirmed.
        let same = self.pending.iter().map(|p| &p.plan.dir).eq(confirmed.iter().map(|(dir, _)| dir));
        if self.pending.is_empty() || !same {
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        let several = pending.len();
        let mut applied = Vec::new();
        for (n, (mut p, (_, replace_local))) in pending.into_iter().zip(confirmed).enumerate() {
            self.post(Msg::Busy(match several {
                1 => tr("Writing the files..."),
                _ => trf("Writing copy {} of {}...", &[&(n + 1), &several]),
            }));
            p.plan.replace_local = replace_local;
            let result = skills::apply_install(&p.plan, &p.top, &p.zip);
            match &result {
                Ok(n) => hv_core::log::log(format!("skills: installed {} {} in {} ({n} files)", p.plan.skill, p.plan.version, hv_core::paths::shown(&p.plan.dir))),
                Err(e) => hv_core::log::warn(format!("skills: {} not installed: {e:?}", hv_core::paths::shown(&p.plan.dir))),
            }
            let a = Applied { dir: p.plan.dir, result };
            self.post(Msg::Wrote(a.clone()));
            applied.push(a);
        }
        self.post(Msg::Done(applied));
        self.detect();
    }

    fn post_kept(&self) {
        self.post(Msg::Kept(removed::list()));
    }

    fn look_to_clean(&mut self, root: Option<PathBuf>) {
        self.pending.clear();
        self.cleanable.clear();
        self.post(Msg::Busy(tr("Comparing the copies with their published versions...")));
        let found = skills::detect(&self.homes, root.as_deref());
        let competing: BTreeSet<PathBuf> = copies::conflicts(&found.seen).into_iter().flat_map(|c| c.copies).collect();
        let mut published: BTreeMap<(String, String), Result<BTreeMap<String, Vec<u8>>, String>> = BTreeMap::new();
        let mut own: BTreeMap<PathBuf, Own> = BTreeMap::new();
        for i in found.installs.iter().filter(|i| competing.contains(&i.path) && i.scope != Scope::Plugin && i.read_only.is_none()) {
            // The files first: what is written from here on is a change since the user looked.
            let Ok(files) = copies::files_of(&i.path) else { continue };
            // The releases built into the app answer for most copies; a download only for the rest.
            let mut answer = copies::own_changes(&i.path, &i.skill, Err(String::new()));
            let theirs = match &i.version {
                _ if answer == Own::No => Err(String::new()),
                Some(v) if copies::is_released(&i.skill, v) => Err(String::new()),
                Some(v) => published.entry((i.skill.clone(), v.clone())).or_insert_with(|| (self.published)(&i.skill, v)).as_ref().map_err(|e| e.clone()),
                None => Err(tr("Its version is not known.")),
            };
            if answer != Own::No {
                answer = copies::own_changes(&i.path, &i.skill, theirs);
            }
            own.insert(i.path.clone(), answer);
            self.cleanable.push(Confirmed { dir: i.path.clone(), skill: i.skill.clone(), files });
        }
        let advice = copies::advise(&found.seen, &|p| own.get(p).cloned().unwrap_or_else(|| match copies::files_of(p) {
            Err(why) => Own::Unknown(why),
            Ok(_) => Own::Unknown(tr("Look again.")),
        }));
        self.cleanable.retain(|c| advice.iter().any(|a| a.dir == c.dir && a.may_remove));
        self.clean_root = root;
        self.post(Msg::CleanUp(advice));
    }

    /// Move the confirmed copies away, one after the other. One that fails stops no other.
    fn clean(&mut self, confirmed: Vec<PathBuf>) {
        let cleanable = std::mem::take(&mut self.cleanable);
        let several = confirmed.len();
        // One folder that was not in the review means it is not the review that was confirmed.
        let known = confirmed.iter().all(|d| cleanable.iter().any(|c| &c.dir == d));
        for (n, dir) in confirmed.into_iter().enumerate() {
            self.post(Msg::Busy(trf("Moving copy {} of {}...", &[&(n + 1), &several])));
            let result = match cleanable.iter().find(|c| known && c.dir == dir) {
                Some(c) => removed::remove(&self.homes, self.clean_root.as_deref(), c),
                None => Err(MoveError::NotAllowed),
            };
            match &result {
                Ok(()) => hv_core::log::log(format!("skills: moved {} away", hv_core::paths::shown(&dir))),
                Err(e) => hv_core::log::warn(format!("skills: {} not moved: {e:?}", hv_core::paths::shown(&dir))),
            }
            self.post(Msg::Moved(dir, result));
        }
        self.post_kept();
        self.post(Msg::Cleaned);
        self.detect();
    }

    fn put_back(&mut self, id: &str) {
        self.post(Msg::Said(match removed::put_back(&self.homes, id) {
            Ok(p) => Notice { good: true, title: tr("Put back"), text: hv_core::paths::shown(&p) },
            Err(e) => Notice { good: false, title: tr("Not put back"), text: e.describe() },
        }));
        self.post_kept();
        self.detect();
    }

    fn empty(&mut self, ids: &[String]) {
        let (freed, problems) = removed::empty(ids);
        self.post(Msg::Said(if problems.is_empty() {
            Notice { good: true, title: tr("Deleted"), text: trf("{} are free again.", &[&bytes_text(freed)]) }
        } else {
            Notice { good: false, title: tr("Not everything was deleted"), text: problems.join("\n") }
        }));
        self.post_kept();
    }

    /// Update every writable copy older than the app that has no local change.
    fn auto_update(&mut self) {
        let older: Vec<(PathBuf, String)> = self
            .inventory
            .installs
            .iter()
            .filter(|i| i.read_only.is_none() && i.version.as_deref().is_some_and(|v| hv_core::update::manifest::is_newer(hv_core::VERSION, v)))
            .map(|i| (i.path.clone(), i.skill.clone()))
            .collect();
        let mut changed = false;
        for (dir, skill) in older {
            match (self.zips)(&skill).and_then(|zip| self.make_plan(None, &dir, &skill, zip)) {
                Ok(p) if p.plan.local_changes() == 0 => match skills::apply_install(&p.plan, &p.top, &p.zip) {
                    Ok(n) => {
                        changed = true;
                        hv_core::log::log(format!("skills: updated {} to {} ({n} files)", hv_core::paths::shown(&dir), hv_core::VERSION));
                    }
                    Err(e) => hv_core::log::warn(format!("skills: auto-update of {}: {e:?}", hv_core::paths::shown(&dir))),
                },
                Ok(_) => hv_core::log::log(format!("skills: {} has local changes; left for review", hv_core::paths::shown(&dir))),
                Err(e) => hv_core::log::warn(format!("skills: auto-update of {}: {e:?}", hv_core::paths::shown(&dir))),
            }
        }
        if changed {
            self.detect();
        }
    }
}

fn run(rx: Receiver<Job>, worker: Post, auto_update: bool) {
    let mut r = Runner { worker, homes: Homes::of_this_user(), tab: None, root: None, inventory: Inventory::default(), pending: Vec::new(), zips: from_the_release(), cleanable: Vec::new(), clean_root: None, published: from_its_release() };
    // What an interrupted move left comes first: the list below is of whole folders.
    removed::recover();
    r.detect();
    r.post_kept();
    if auto_update && !hv_core::update::disabled_by_env() {
        r.auto_update();
    }
    while let Ok(job) = rx.recv() {
        match job {
            Job::Detect { tab, root } => {
                r.tab = tab;
                r.root = root;
                r.detect();
            }
            Job::Plan { root, copies } => r.plan(root.as_deref(), copies),
            Job::Apply(confirmed) => r.apply(confirmed),
            Job::LookToClean { root } => r.look_to_clean(root),
            Job::Clean(confirmed) => r.clean(confirmed),
            Job::PutBack(id) => r.put_back(&id),
            Job::Empty(ids) => r.empty(&ids),
            Job::Cancel => {
                r.pending.clear();
                r.cleanable.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hv_core::testkit::Sandbox;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A zip of one skill at the app's version, in the stored form (no compression).
    fn zip_of(path: &Path, skill: &str) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, text) in [("SKILL.md", "new skill\n"), ("VERSION", hv_core::VERSION), ("assets/a.md", "new a\n")] {
            z.start_file(format!("{skill}/{name}"), o).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    struct Bench {
        r: Runner,
        rx: Receiver<crate::worker::Mail>,
        root: PathBuf,
        downloads: Arc<AtomicUsize>,
        _sb: Sandbox,
    }

    /// A job that looked in a repository with these copies, all written by hand and old.
    fn bench(copies: &[&str]) -> Bench {
        let sb = Sandbox::new();
        let root = sb.dir.join("alpha");
        std::fs::create_dir_all(&root).unwrap();
        for c in copies {
            let dir = root.join(c);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("SKILL.md"), "---\nversion: 1.0.0\n---\nold\n").unwrap();
        }
        let root = root.canonicalize().unwrap();
        let (tx, rx) = mpsc::channel();
        let homes = Homes::of_this_user();
        let downloads = Arc::new(AtomicUsize::new(0));
        let (count, dir) = (downloads.clone(), sb.dir.clone());
        let zips: Zips = Box::new(move |skill| {
            count.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!("{skill}.zip"));
            zip_of(&path, skill);
            Ok(path)
        });
        let inventory = skills::detect(&homes, Some(&root));
        let r = Runner { worker: Post { tx, tab: None }, homes, tab: Some(TabId(1)), root: Some(root.clone()), inventory, pending: Vec::new(), zips, cleanable: Vec::new(), clean_root: None, published: Box::new(|_, _| Err("offline".into())) };
        Bench { r, rx, root, downloads, _sb: sb }
    }

    impl Bench {
        fn copies(&self) -> Vec<(PathBuf, String)> {
            self.r.inventory.installs.iter().map(|i| (i.path.clone(), i.skill.clone())).collect()
        }

        fn plan(&mut self, copies: Vec<(PathBuf, String)>) -> Vec<Planned> {
            let root = self.root.clone();
            self.r.plan(Some(&root), copies);
            self.messages().into_iter().find_map(|m| if let Msg::Planned(p) = m { Some(p) } else { None }).expect("the plans")
        }

        fn apply(&mut self, confirmed: Vec<(PathBuf, bool)>) -> Option<Vec<Applied>> {
            self.r.apply(confirmed);
            self.messages().into_iter().find_map(|m| if let Msg::Done(a) = m { Some(a) } else { None })
        }

        fn messages(&self) -> Vec<Msg> {
            self.rx.try_iter().filter_map(|m| if let Cmd::Page(PageMsg::Skills(m)) = m.cmd { Some(m) } else { None }).collect()
        }
    }

    const FOUR: [&str; 4] =
        [".claude/skills/harness-bootstrap", ".claude/skills/spec-builder", ".cursor/skills/harness-bootstrap", ".agents/skills/harness-bootstrap"];

    fn text(dir: &Path, rel: &str) -> String {
        std::fs::read_to_string(dir.join(rel)).unwrap_or_default()
    }

    #[test]
    fn several_copies_are_updated_in_one_go_and_a_failed_one_stops_no_other() {
        let mut b = bench(&FOUR);
        let copies = b.copies();
        assert_eq!(copies.len(), 4);
        // Ticked twice (two tools read one folder) is written once; each skill is downloaded once.
        let planned = b.plan(copies.iter().chain(&copies[..1]).cloned().collect());
        assert_eq!((planned.len(), b.downloads.load(Ordering::Relaxed)), (4, 2));
        assert!(planned.iter().all(|p| p.plan.is_ok()));
        assert!(copies.iter().all(|(d, _)| !d.join("assets").exists()), "a file was written before the confirmation");
        // The second copy changes between the review and the write; the first and the last keep the
        // user's SKILL.md, the third gives it up.
        let dirs: Vec<PathBuf> = planned.iter().map(|p| p.dir.clone()).collect();
        std::fs::create_dir_all(dirs[1].join("assets")).unwrap();
        std::fs::write(dirs[1].join("assets/a.md"), "just written").unwrap();
        let applied = b.apply(dirs.iter().zip([false, false, true, false]).map(|(d, r)| (d.clone(), r)).collect()).expect("the results");
        assert_eq!(applied.iter().map(|a| a.dir.clone()).collect::<Vec<_>>(), dirs, "a copy has no result");
        assert_eq!(applied[1].result, Err(SkillError::Changed("assets/a.md".into())));
        assert_eq!([0, 2, 3].map(|n| applied[n].result.clone()), [Ok(2), Ok(3), Ok(2)]);
        assert_eq!(text(&dirs[1], "assets/a.md"), "just written");
        assert!(!dirs[1].join("VERSION").exists());
        for n in [0, 2, 3] {
            assert_eq!(text(&dirs[n], "assets/a.md"), "new a\n");
            let kept = text(&dirs[n], "SKILL.md").contains("old");
            assert_eq!(kept, n != 2, "a local change was not treated as it was confirmed for {}", dirs[n].display());
        }
    }

    #[test]
    fn a_copy_that_cannot_be_planned_is_reported_beside_the_others() {
        let mut b = bench(&FOUR);
        let mut copies = b.copies();
        // Newer than the app since it was listed, and a skill of the user's own beside the others.
        std::fs::write(copies[0].0.join("VERSION"), "999.0.0").unwrap();
        let own = b.root.join(".claude/skills/my-own");
        std::fs::create_dir_all(&own).unwrap();
        copies.push((own.clone(), "harness-bootstrap".into()));
        let planned = b.plan(copies.clone());
        assert!(matches!(planned[0].plan, Err(SkillError::Downgrade { .. })), "{:?}", planned[0].plan);
        assert_eq!(planned[4].plan, Err(SkillError::NotWritable));
        assert!(planned[1..4].iter().all(|p| p.plan.is_ok()));
        let applied = b.apply(copies[1..4].iter().map(|(d, _)| (d.clone(), false)).collect()).unwrap();
        assert!(applied.len() == 3 && applied.iter().all(|a| a.result == Ok(2)));
        assert!(std::fs::read_dir(&own).unwrap().next().is_none() && !copies[0].0.join("assets").exists());
        // One skill cannot be fetched: only its copies say so. (One sandbox at a time.)
        drop(b);
        let mut b = bench(&FOUR);
        let good = std::mem::replace(&mut b.r.zips, Box::new(|_| Err(SkillError::NotWritable)));
        b.r.zips = Box::new(move |s| if s == "spec-builder" { Err(SkillError::Archive("bad".into())) } else { good(s) });
        let copies = b.copies();
        let planned = b.plan(copies);
        assert!(planned.iter().all(|p| p.plan.is_ok() == (p.skill != "spec-builder")));
    }

    /// The plan is made in one folder; by the time it is confirmed the job looked in another.
    #[test]
    fn only_the_confirmed_folders_are_installed_whatever_was_looked_at_since() {
        let mut b = bench(&FOUR[..2]);
        let copies = b.copies();
        // The rows were listed in alpha; the job looked in beta meanwhile.
        let beta = b.root.with_file_name("beta");
        std::fs::create_dir_all(beta.join(".claude/skills/harness-bootstrap")).unwrap();
        std::fs::write(beta.join(".claude/skills/harness-bootstrap/SKILL.md"), "x").unwrap();
        b.r.root = Some(beta.clone());
        b.r.detect();
        b.r.plan(Some(&beta), copies.clone());
        let refused = b.messages().into_iter().find_map(|m| if let Msg::Planned(p) = m { Some(p) } else { None }).unwrap();
        assert!(refused.iter().all(|p| p.plan == Err(SkillError::NotWritable)), "a folder outside the repository it was listed for");
        assert!(b.plan(copies.clone()).iter().all(|p| p.plan.is_ok()));
        // Not what was planned: another folder, only one of the two, or one more.
        let yes = |c: &[(PathBuf, String)]| c.iter().map(|(d, _)| (d.clone(), false)).collect::<Vec<_>>();
        let other = vec![(beta.join(".claude/skills/harness-bootstrap"), false)];
        for wrong in [other.clone(), yes(&copies[..1]), [yes(&copies), other].concat()] {
            assert!(b.apply(wrong).is_none(), "a plan was installed that was not the confirmed one");
        }
        assert!(!copies[0].0.join("assets").exists());
        b.r.apply(yes(&copies));
        assert!(copies[0].0.join("assets/a.md").exists());
        // What it finds after that is for the tab it was asked to look for, not for the one on screen.
        let detected = b.rx.try_iter().find(|m| matches!(m.cmd, Cmd::Page(PageMsg::Skills(Msg::Detected(_)))));
        assert_eq!(detected.expect("it looks again").tab, Some(TabId(1)));
    }

    /// Two folders of Codex, the older one untouched, and one of Claude Code beside them.
    #[test]
    fn a_clean_up_moves_what_was_confirmed_as_it_was_then_and_puts_it_back() {
        let mut b = bench(&[]);
        let h = b.r.homes.clone();
        let copy = |base: &Path, v: &str| {
            let dir = base.join("skills/harness-bootstrap");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("SKILL.md"), format!("---\nversion: {v}\n---\n")).unwrap();
            dir
        };
        let (old, now) = (copy(&h.codex, "90.0.0"), copy(&h.user.join(".agents"), "91.0.0"));
        let claude = copy(&h.claude, "91.0.0");
        b.r.published = Box::new(|_, v| Ok(BTreeMap::from([("SKILL.md".to_string(), format!("---\nversion: {v}\n---\n").into_bytes())])));
        let look = |b: &mut Bench| {
            b.r.look_to_clean(None);
            b.messages().into_iter().find_map(|m| if let Msg::CleanUp(a) = m { Some(a) } else { None }).expect("the review")
        };
        let clean = |b: &mut Bench, dirs: Vec<PathBuf>| {
            b.r.clean(dirs);
            b.messages().into_iter().filter_map(|m| if let Msg::Moved(d, r) = m { Some((d, r)) } else { None }).collect::<Vec<_>>()
        };
        let advice = look(&mut b);
        assert_eq!(advice.iter().filter(|a| a.propose).map(|a| &a.dir).collect::<Vec<_>>(), [&old]);
        assert!(advice.iter().all(|a| a.dir != claude), "a copy that competes with none is under review");
        assert!(old.is_dir(), "something was moved before the confirmation");
        // One folder that was not under review: nothing at all is moved.
        let got = clean(&mut b, vec![old.clone(), claude.clone()]);
        assert!(got.len() == 2 && got.iter().all(|(_, r)| *r == Err(MoveError::NotAllowed)), "{got:?}");
        assert!(old.is_dir() && claude.is_dir());
        // Nor without a review, or after it was left.
        assert_eq!(clean(&mut b, vec![old.clone()]), [(old.clone(), Err(MoveError::NotAllowed))]);
        // It changes after the review.
        look(&mut b);
        std::fs::write(old.join("mine.md"), "just written").unwrap();
        assert_eq!(clean(&mut b, vec![old.clone()]), [(old.clone(), Err(MoveError::Changed))]);
        // That is the user's own now: it is shown, and cannot be moved whatever is confirmed.
        let advice = look(&mut b);
        let a = advice.iter().find(|a| a.dir == old).unwrap();
        assert!(!a.propose && !a.may_remove && a.changed == ["mine.md"]);
        assert_eq!(clean(&mut b, vec![old.clone()]), [(old.clone(), Err(MoveError::NotAllowed))]);
        std::fs::remove_file(old.join("mine.md")).unwrap();
        // Offline: not proposed, but the user may decide.
        let online = std::mem::replace(&mut b.r.published, Box::new(|_, _| Err("offline".into())));
        let advice = look(&mut b);
        assert!(advice.iter().all(|a| !a.propose) && advice.iter().any(|a| a.dir == old && a.may_remove && a.reason.contains("offline")));
        b.r.published = online;
        look(&mut b);
        assert_eq!(clean(&mut b, vec![old.clone()]), [(old.clone(), Ok(()))]);
        assert!(!old.exists() && now.is_dir() && claude.is_dir());
        assert!(b.r.inventory.installs.iter().all(|i| i.path != old), "the list still has it");
        let id = removed::list()[0].id.clone();
        b.r.put_back(&id);
        assert!(old.join("SKILL.md").is_file() && removed::list().is_empty());
        assert!(b.messages().iter().any(|m| matches!(m, Msg::Said(n) if n.good)));
    }
}
