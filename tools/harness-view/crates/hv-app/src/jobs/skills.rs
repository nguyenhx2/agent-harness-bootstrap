//! The skills job (slice C2): one thread that detects installed skills, fetches the verified skill
//! zip, makes the plan and, once the user confirmed it, installs. Everything it learns goes to the
//! worker as a Skills page message; it never touches Slint.
//!
//! At start it looks at the user-wide places and, when Settings asks for it (off by default),
//! updates every writable copy older than the app, unless the plan finds a local change in it:
//! that copy is left for the user to review on the page.

use crate::worker::Cmd;
use hv_core::skills::{self, Homes, Inventory, Plan, SkillError};
use hv_core::update::{HttpFetch, Updater};
use hv_core::view::skills::Msg;
use hv_core::view::Msg as PageMsg;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

pub enum Job {
    /// Look again, in the given repository (None: user-wide places only).
    Detect(Option<PathBuf>),
    /// Make the plan for an install (`i<n>`) or a target (`t<n>`) of the last inventory.
    Plan(String),
    Apply { replace_local: bool },
    Cancel,
}

pub fn start(worker: Sender<Cmd>, auto_update: bool) -> Option<Sender<Job>> {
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
    worker: Sender<Cmd>,
    homes: Homes,
    root: Option<PathBuf>,
    inventory: Inventory,
    pending: Option<Pending>,
    fetch: HttpFetch,
}

impl Runner {
    fn post(&self, m: Msg) {
        let _ = self.worker.send(Cmd::Page(PageMsg::Skills(m)));
    }

    fn detect(&mut self) {
        self.inventory = skills::detect(&self.homes, self.root.as_deref());
        self.post(Msg::Detected(self.inventory.clone()));
    }

    /// The folder, its skill and its scope's top folder for a row key.
    fn place(&self, key: &str) -> Option<(PathBuf, String)> {
        let (kind, n) = key.split_at(1);
        let n: usize = n.parse().ok()?;
        match kind {
            "i" => self.inventory.installs.get(n).filter(|i| i.read_only.is_none()).map(|i| (i.path.clone(), i.skill.clone())),
            "t" => self.inventory.targets.get(n).map(|t| (t.path.clone(), t.skill.clone())),
            _ => None,
        }
    }

    fn make_plan(&self, dir: &Path, skill: &str) -> Result<Pending, SkillError> {
        let top = skills::scope_top(&self.homes, self.root.as_deref(), dir).ok_or(SkillError::NotWritable)?;
        let up = Updater::for_this_copy(&self.fetch);
        let zip = skills::fetch_skill(&up, skill, &hv_core::paths::data_dir().join("skills").join("download"))?;
        let plan = skills::plan_install(dir, &top, skill, hv_core::VERSION, &zip)?;
        Ok(Pending { plan, top, zip })
    }

    fn plan(&mut self, key: &str) {
        let Some((dir, skill)) = self.place(key) else { return };
        self.post(Msg::Busy(hv_core::i18n::trf("Downloading and verifying {}...", &[&skills::display_name(&skill)])));
        match self.make_plan(&dir, &skill) {
            Ok(p) => {
                self.post(Msg::Planned(Ok(p.plan.clone())));
                self.pending = Some(p);
            }
            Err(e) => self.post(Msg::Planned(Err(e))),
        }
    }

    fn apply(&mut self, replace_local: bool) {
        let Some(mut p) = self.pending.take() else { return };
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
            match self.make_plan(&dir, &skill) {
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

fn run(rx: Receiver<Job>, worker: Sender<Cmd>, auto_update: bool) {
    let mut r = Runner { worker, homes: Homes::of_this_user(), root: None, inventory: Inventory::default(), pending: None, fetch: HttpFetch::new() };
    r.detect();
    if auto_update && !hv_core::update::disabled_by_env() {
        r.auto_update();
    }
    while let Ok(job) = rx.recv() {
        match job {
            Job::Detect(root) => {
                r.root = root;
                r.detect();
            }
            Job::Plan(key) => r.plan(&key),
            Job::Apply { replace_local } => r.apply(replace_local),
            Job::Cancel => r.pending = None,
        }
    }
}
