//! The skills job (slice C2): one thread that detects installed skills, fetches the verified skill
//! zip, makes the plan and, once the user confirmed it, installs. Everything it learns goes to the
//! worker as a Skills page message; it never touches Slint.
//!
//! At start it looks at the user-wide places and, when Settings asks for it (off by default),
//! updates every writable copy older than the app, unless the plan finds a local change in it:
//! that copy is left for the user to review on the page.

use crate::worker::{Cmd, Post};
use hv_core::skills::{self, Homes, Inventory, Plan, SkillError};
use hv_core::update::{HttpFetch, Updater};
use hv_core::view::skills::Msg;
use hv_core::view::tabs::TabId;
use hv_core::view::Msg as PageMsg;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

pub enum Job {
    /// Look again, in the given repository (None: user-wide places only), for the tab that has it.
    Detect { tab: Option<TabId>, root: Option<PathBuf> },
    /// Make the plan for a row as the user saw it: the repository it was listed for, the skill's
    /// folder and the skill. Never a row number, which means another row once another repository
    /// was looked at.
    Plan { root: Option<PathBuf>, dir: PathBuf, skill: String },
    /// Install the plan for this folder, the one the user confirmed.
    Apply { dir: PathBuf, replace_local: bool },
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
    pending: Option<Pending>,
    fetch: HttpFetch,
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

    /// Whether an app may write this skill there, looked up again in the repository it was listed for.
    fn may_write(&self, root: Option<&Path>, dir: &Path, skill: &str) -> bool {
        let now;
        let found = if root == self.root.as_deref() {
            &self.inventory
        } else {
            now = skills::detect(&self.homes, root);
            &now
        };
        found.installs.iter().any(|i| i.read_only.is_none() && i.path == dir && i.skill == skill)
            || found.targets.iter().any(|t| t.path == dir && t.skill == skill)
    }

    fn make_plan(&self, root: Option<&Path>, dir: &Path, skill: &str) -> Result<Pending, SkillError> {
        let top = skills::scope_top(&self.homes, root, dir).ok_or(SkillError::NotWritable)?;
        let up = Updater::for_this_copy(&self.fetch);
        let zip = skills::fetch_skill(&up, skill, &hv_core::paths::data_dir().join("skills").join("download"))?;
        let plan = skills::plan_install(dir, &top, skill, hv_core::VERSION, &zip)?;
        Ok(Pending { plan, top, zip })
    }

    fn plan(&mut self, root: Option<&Path>, dir: &Path, skill: &str) {
        if !self.may_write(root, dir, skill) {
            return self.post(Msg::Planned(Err(SkillError::NotWritable)));
        }
        self.post(Msg::Busy(hv_core::i18n::trf("Downloading and verifying {}...", &[&skills::display_name(skill)])));
        match self.make_plan(root, dir, skill) {
            Ok(p) => {
                self.post(Msg::Planned(Ok(p.plan.clone())));
                self.pending = Some(p);
            }
            Err(e) => self.post(Msg::Planned(Err(e))),
        }
    }

    fn apply(&mut self, dir: &Path, replace_local: bool) {
        // Any other plan is not the one that was confirmed.
        let Some(mut p) = self.pending.take_if(|p| p.plan.dir == dir) else { return };
        p.plan.replace_local = replace_local;
        let r = skills::apply_install(&p.plan, &p.top, &p.zip);
        match &r {
            Ok(n) => hv_core::log::log(format!("skills: installed {} {} in {} ({n} files)", p.plan.skill, p.plan.version, hv_core::paths::shown(&p.plan.dir))),
            Err(e) => hv_core::log::warn(format!("skills: {} not installed: {e:?}", hv_core::paths::shown(&p.plan.dir))),
        }
        self.post(Msg::Done(r));
        self.detect();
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
            match self.make_plan(None, &dir, &skill) {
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
    let mut r = Runner { worker, homes: Homes::of_this_user(), tab: None, root: None, inventory: Inventory::default(), pending: None, fetch: HttpFetch::new() };
    r.detect();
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
            Job::Plan { root, dir, skill } => r.plan(root.as_deref(), &dir, &skill),
            Job::Apply { dir, replace_local } => r.apply(&dir, replace_local),
            Job::Cancel => r.pending = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hv_core::testkit::Sandbox;

    /// The plan is made in one folder; by the time it is confirmed the job looked in another.
    #[test]
    fn only_the_confirmed_folder_is_installed_whatever_was_looked_at_since() {
        let sb = Sandbox::new();
        let [ra, rb] = ["alpha", "beta"].map(|n| {
            let root = sb.dir.join(n);
            std::fs::create_dir_all(root.join(".claude/skills")).unwrap();
            root
        });
        let (tx, rx) = mpsc::channel();
        let homes = Homes::of_this_user();
        let mut r = Runner {
            worker: Post { tx, tab: None },
            homes: homes.clone(),
            tab: Some(TabId(1)),
            root: Some(ra.clone()),
            inventory: skills::detect(&homes, Some(&ra)),
            pending: None,
            fetch: HttpFetch::new(),
        };
        let place = |root: &PathBuf| {
            let found = skills::detect(&homes, Some(root));
            let t = found.targets.iter().find(|t| t.path.starts_with(root)).expect("a place in the repository");
            (t.path.clone(), t.skill.clone())
        };
        let ((da, skill), (db, _)) = (place(&ra), place(&rb));
        // The row was listed in alpha; the job looked in beta meanwhile.
        r.root = Some(rb.clone());
        r.inventory = skills::detect(&homes, Some(&rb));
        assert!(r.may_write(Some(&ra), &da, &skill) && r.may_write(Some(&rb), &db, &skill));
        assert!(!r.may_write(Some(&rb), &da, &skill), "a folder outside the repository it was listed for");

        let plan = Plan { skill, dir: da.clone(), version: "1".into(), files: Vec::new(), kept: Vec::new(), replace_local: false };
        r.pending = Some(Pending { plan, top: ra.clone(), zip: sb.dir.join("none.zip") });
        r.apply(&db, false);
        assert!(r.pending.is_some() && rx.try_recv().is_err(), "a plan was installed that was not the confirmed one");
        r.apply(&da, false);
        assert!(r.pending.is_none());
        // What it finds after that is for the tab it was asked to look for, not for the one on screen.
        let detected = rx.try_iter().find(|m| matches!(m.cmd, Cmd::Page(PageMsg::Skills(Msg::Detected(_)))));
        assert_eq!(detected.expect("it looks again").tab, Some(TabId(1)));
    }
}
