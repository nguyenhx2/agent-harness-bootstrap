//! The About page and the Updates section of Settings (ADR 0004, IMPLEMENTATION.md section 6):
//! version, the update status and its notes, the withdrawn notice, install and rollback, and the
//! licences and credits. Built from `Env.update` (posted by the app's update job) and the config;
//! it reads nothing itself.
//!
//! The page decides what may be done; the app only shows it. Installing needs a verified offer, a
//! copy that can replace its own files, and no running operation (ADR 0004 point 5).

use super::{Env, PageView, Placeholder};
use crate::config::Config;
use crate::i18n::{tr, trf};
use crate::snapshot::Snapshot;
use crate::update::{self, Offer, Phase, Problem, Status};

pub enum Msg {
    /// Settings: check for updates automatically.
    SetEnabled(bool),
    /// Stay quiet about this version (a newer one is still announced).
    Skip(String),
}

#[derive(Debug, Default)]
pub struct State;

/// Where an update stands, for the page's layout.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Kind {
    /// Checks are off by `HARNESS_VIEW_NO_UPDATE`.
    Off,
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Installing,
    Installed,
    RolledBack,
    Failed,
}

/// A block of release notes: its heading (empty for text before the first one) and its text.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub heading: String,
    pub text: String,
}

/// Whether a line starts a block of its own in Markdown: a list item, a quote, a table row or a
/// code fence. Any other line after text continues the paragraph or item above it.
fn starts_block(line: &str) -> bool {
    let l = line.trim_start();
    let digits = l.bytes().take_while(u8::is_ascii_digit).count();
    ["- ", "* ", "+ ", "> ", "|", "```"].iter().any(|m| l.starts_with(m))
        || digits > 0 && l.get(digits..).is_some_and(|r| r.starts_with(". ") || r.starts_with(") "))
}

/// The text of one block as it reads: the CHANGELOG's own line breaks inside a paragraph are not
/// breaks (the window wraps to its width), and blank lines in a row are one.
fn reflow(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    for line in text.trim().lines().map(str::trim_end) {
        let fence = line.trim_start().starts_with("```");
        match out.last_mut() {
            Some(last) if !fenced && !fence && !line.is_empty() && !last.is_empty() && !starts_block(line) && !last.trim_start().starts_with("```") => {
                last.push(' ');
                last.push_str(line.trim_start());
            }
            Some(last) if !fenced && line.is_empty() && last.is_empty() => {}
            _ => out.push(line.to_string()),
        }
        fenced ^= fence;
    }
    out.join("\n")
}

/// The line that ends the release notes in a release body (scripts/release_notes.py writes it; the
/// page hides it). Below it are the table of downloads and links, which are for the page only.
pub const NOTES_END: &str = "<!-- end of notes -->";

/// Release notes are Markdown written by the release script. They are shown as plain text; only
/// `#` headings are lifted out so the blocks read as sections, and hard-wrapped lines are joined.
pub fn split_notes(notes: &str) -> Vec<Note> {
    let mut out: Vec<Note> = Vec::new();
    let mut cur = Note { heading: String::new(), text: String::new() };
    for line in notes.lines().take_while(|l| l.trim() != NOTES_END) {
        if let Some(h) = line.trim_start().strip_prefix('#') {
            if !cur.heading.is_empty() || !cur.text.trim().is_empty() {
                out.push(cur);
            }
            cur = Note { heading: h.trim_start_matches('#').trim().to_string(), text: String::new() };
        } else {
            cur.text.push_str(line);
            cur.text.push('\n');
        }
    }
    if !cur.heading.is_empty() || !cur.text.trim().is_empty() {
        out.push(cur);
    }
    for n in &mut out {
        n.text = reflow(&n.text);
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Credit {
    pub name: String,
    pub licence: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub version: String,
    pub target: String,
    pub kind: Kind,
    /// One line: what the status is.
    pub headline: String,
    /// What it means or what went wrong; empty for nothing more.
    pub detail: String,
    /// The offered version; empty without an offer.
    pub offer: String,
    /// The offer's release notes as plain text, one block per `## ` heading.
    pub notes: Vec<Note>,
    /// 0 to 1 while downloading.
    pub progress: f32,
    /// The running version was withdrawn (shown even when the offer was skipped).
    pub withdrawn: bool,
    /// The user skipped this offer; it is not marked on the navigation.
    pub skipped: bool,
    pub can_install: bool,
    /// Why there is no Install button although there is an offer; empty when there is one.
    pub install_blocked: String,
    /// The files an install replaces, for the confirmation dialog.
    pub replaces: Vec<String>,
    /// The kept previous version; empty when there is nothing to roll back to.
    pub previous: String,
    /// Going back would install a withdrawn version: one sentence saying so, else empty.
    pub previous_note: String,
    /// The version on disk when it is not the running one: it waits for a restart. Else empty.
    pub installed: String,
    /// "2.0.2 is installed. Restart to use it.", or empty.
    pub restart: String,
    /// What to know before restarting into it (it was withdrawn); empty for nothing.
    pub restart_note: String,
    /// Not while files are being replaced.
    pub can_restart: bool,
    /// The version an install replaces: the one on disk.
    pub on_disk: String,
    /// The withdrawn version `withdrawn` is about.
    pub over: String,
    pub can_check: bool,
    pub download_page: String,
    /// Settings: automatic checks.
    pub enabled: bool,
    /// Why the switch above does nothing; empty when it works.
    pub enabled_note: String,
    /// The mark on About in the navigation: "available", "downloading", "installing", "restart"
    /// (the installed version waits for one) or "". Something newer wins over a restart.
    pub status_bar: String,
    pub credits: Vec<Credit>,
}

pub struct Page;

fn credits() -> Vec<Credit> {
    vec![
        Credit {
            name: "Harness View".into(),
            licence: "AGPL-3.0-only".into(),
            text: tr("Part of agent-harness-bootstrap. The third-party notices in every download list the work of others it contains."),
        },
        Credit {
            name: "ccsk".into(),
            licence: "MIT".into(),
            text: tr("Claude Session Keeper, by the same owner: the update, activity and interface parts are adapted from it."),
        },
        Credit { name: "Slint".into(), licence: "GPL-3.0-only".into(), text: tr("The toolkit the window is drawn with.") },
        Credit { name: "Heroicons".into(), licence: "MIT".into(), text: tr("The interface icons, by Tailwind Labs.") },
        Credit {
            name: tr("Tool logos"),
            licence: "CC0-1.0, PD-textlogo".into(),
            text: tr("The logos of the AI tools, from gilbarbara/logos and Wikimedia Commons, drawn as published."),
        },
        Credit {
            name: tr("Preview themes"),
            licence: "MIT".into(),
            text: tr("Light+, Dark+ and Monokai by Microsoft and Colorsublime, GitHub by Primer, Solarized by Ethan Schoonover, Dracula by Dracula Theme, Nord by Sven Greb, One Dark by Binaryify. Their colours, as published."),
        },
        Credit {
            name: "lobe-icons".into(),
            licence: "MIT".into(),
            text: tr("The provider icons, by LobeHub. The marks are trademarks of their owners, who do not endorse this app."),
        },
    ]
}

/// Whether an operation is running, which blocks an install (ADR 0004 point 5). Only a run
/// still in progress counts: a finished, cancelled or refused one has released the repository.
fn operation_running(env: &Env) -> bool {
    env.operations_running
}

fn offer_view(v: &mut View, o: &Offer, config: &Config) {
    v.offer = o.version.clone();
    v.notes = split_notes(&o.notes);
    v.withdrawn = o.over_withdrawn;
    v.over = o.over.clone();
    v.skipped = !o.over_withdrawn && update::is_skipped(&o.version, &config.update.skipped);
    v.headline = trf("Version {} is available.", &[&o.version]);
    if o.over_withdrawn {
        v.detail = trf("Version {} was withdrawn because of a problem. Update to {}.", &[&o.over, &o.version]);
    }
}

pub fn build_view(status: Option<&Status>, config: &Config, operation_running: bool) -> View {
    let mut v = View {
        version: crate::VERSION.to_string(),
        target: update::this_target().unwrap_or("").to_string(),
        enabled: config.update.enabled,
        download_page: update::releases_page(),
        credits: credits(),
        can_check: true,
        ..View::default()
    };
    if update::disabled_by_env() {
        v.enabled_note = tr("HARNESS_VIEW_NO_UPDATE is set, so this copy never checks.");
    }
    let Some(st) = status else {
        v.kind = if update::disabled_by_env() { Kind::Off } else { Kind::Idle };
        v.can_check = v.kind == Kind::Idle;
        v.headline = if v.kind == Kind::Off { tr("Update checks are off.") } else { tr("Not checked yet.") };
        return v;
    };
    if st.can_self_update {
        v.previous = st.previous.clone();
        if st.previous_withdrawn && !v.previous.is_empty() {
            v.previous_note = trf("Version {} was withdrawn because of a problem.", &[&v.previous]);
        }
    }
    v.on_disk = if st.installed.is_empty() { v.version.clone() } else { st.installed.clone() };
    if v.on_disk != v.version {
        v.installed = v.on_disk.clone();
        v.restart = trf("{} is installed. Restart to use it.", &[&v.installed]);
        v.can_restart = !matches!(st.phase, Phase::Downloading { .. } | Phase::Installing { .. });
        v.status_bar = "restart".into();
        if st.installed_withdrawn {
            v.restart_note = trf("Version {} was withdrawn because of a problem.", &[&v.installed]);
        }
    }
    match &st.phase {
        Phase::Off => {
            v.kind = Kind::Off;
            v.can_check = false;
            v.headline = tr("Update checks are off.");
            v.detail = v.enabled_note.clone();
        }
        Phase::Idle => {
            v.kind = Kind::Idle;
            v.headline = tr("Not checked yet.");
        }
        Phase::Checking => {
            v.kind = Kind::Checking;
            v.can_check = false;
            v.headline = tr("Checking for updates...");
        }
        Phase::UpToDate { latest } => {
            v.kind = Kind::UpToDate;
            v.headline = tr("Harness View is up to date.");
            if latest != &v.version {
                v.detail = trf("The latest release is {}.", &[latest]);
            }
        }
        Phase::Available(o) => {
            v.kind = Kind::Available;
            offer_view(&mut v, o, config);
            v.replaces = crate::update::archive::allowed_names();
            if !st.can_self_update {
                v.install_blocked = tr("This copy cannot replace its own files (a read-only folder, a package or an app bundle). Download the new version instead.");
            } else if operation_running {
                v.install_blocked = tr("An operation is running. Install when it has finished.");
            } else {
                v.can_install = true;
            }
            if !v.skipped {
                v.status_bar = "available".into();
            }
        }
        Phase::Downloading { version, done, total } => {
            v.kind = Kind::Downloading;
            v.can_check = false;
            v.offer = version.clone();
            v.progress = if *total == 0 { 0.0 } else { (*done as f64 / *total as f64).clamp(0.0, 1.0) as f32 };
            v.headline = trf("Downloading version {}...", &[version]);
            v.status_bar = "downloading".into();
        }
        Phase::Installing { version } => {
            v.kind = Kind::Installing;
            v.can_check = false;
            v.offer = version.clone();
            v.headline = trf("Verifying and installing version {}...", &[version]);
            v.status_bar = "installing".into();
        }
        Phase::Installed { version } => {
            v.kind = Kind::Installed;
            v.offer = version.clone();
            v.headline = trf("Version {} is installed.", &[version]);
            if !v.previous.is_empty() {
                v.detail = tr("The version it replaced is kept for a rollback.");
            }
        }
        Phase::RolledBack { version } => {
            v.kind = Kind::RolledBack;
            v.headline = trf("Version {} is back in place.", &[version]);
        }
        Phase::Failed(p) => {
            v.kind = Kind::Failed;
            v.headline = match p {
                Problem::Refused(_) => tr("The update was refused. Nothing was changed."),
                _ => tr("The update check did not get through."),
            };
            v.detail = p.describe();
        }
    }
    v
}

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;
    const NEEDS_REPOSITORY: bool = false;

    fn update(_state: &mut State, msg: Msg, _snap: &Snapshot, _env: &Env) {
        let r = match msg {
            Msg::SetEnabled(on) => Config::update(|c| c.update.enabled = on),
            Msg::Skip(version) if update::manifest::is_semver(&version) => Config::update(|c| c.update.skipped = version),
            Msg::Skip(_) => return,
        };
        if let Err(e) = r {
            crate::log::error(format!("about: could not save: {e:#}"));
        }
    }

    fn build(_snap: &Snapshot, _state: &State, env: &Env) -> View {
        build_view(env.update.as_ref(), &env.config, operation_running(env))
    }

    fn placeholder(_p: Placeholder) -> View {
        build_view(None, &Config::default(), false)
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[
            ("loading", || preset(Phase::Checking, true, "")),
            ("empty", || preset(Phase::Idle, true, "")),
            ("normal", || preset(Phase::UpToDate { latest: crate::VERSION.into() }, true, "")),
            ("error", || preset(Phase::Failed(Problem::Refused(update::Refusal::BadSignature)), true, "")),
            ("available", || preset(Phase::Available(sample_offer(false)), true, "")),
            ("withdrawn", || preset(Phase::Available(sample_offer(true)), true, "")),
            ("not-here", || preset(Phase::Available(sample_offer(false)), false, "")),
            ("downloading", || preset(Phase::Downloading { version: SAMPLE.into(), done: 13_000_000, total: 31_457_280 }, true, "")),
            ("installed", || preset(Phase::Installed { version: SAMPLE.into() }, true, crate::VERSION)),
            ("installed-newer", || preset_on(SAMPLE, Phase::Available(Offer { version: "99.2.0".into(), over: SAMPLE.into(), ..sample_offer(false) }), true, crate::VERSION)),
            ("rolled-back", || preset(Phase::RolledBack { version: "1.9.0".into() }, true, crate::VERSION)),
            ("offline", || preset(Phase::Failed(Problem::Offline("dns error: no such host".into())), true, "")),
        ]
    }
}

/// The new version of the presets: newer than this one, whichever this is.
const SAMPLE: &str = "99.1.0";

fn sample_offer(withdrawn: bool) -> Offer {
    Offer {
        version: SAMPLE.into(),
        notes: "## harness-view\n\n- The Activity page shows hook verdicts as they happen.\n- Maps open large code graphs clustered.\n\n## Fixes\n\n- A Japanese label on the Skills page no longer wraps inside a word.".into(),
        artifact: update::Artifact {
            asset: "harness-view-windows-x64-portable.zip".into(),
            kind: "app".into(),
            sha256: "0".repeat(64),
            size: 31_457_280,
            target: "x86_64-pc-windows-msvc".into(),
        },
        over: crate::VERSION.into(),
        over_withdrawn: withdrawn,
    }
}

fn preset(phase: Phase, can_self_update: bool, previous: &str) -> View {
    let installed = match &phase {
        Phase::Installed { version } | Phase::RolledBack { version } => version.clone(),
        _ => crate::VERSION.into(),
    };
    preset_on(&installed, phase, can_self_update, previous)
}

fn preset_on(installed: &str, phase: Phase, can_self_update: bool, previous: &str) -> View {
    let st = Status { phase, previous: previous.into(), previous_withdrawn: false, can_self_update, installed: installed.into(), installed_withdrawn: false };
    let mut v = build_view(Some(&st), &Config::default(), false);
    // Presets never depend on the machine they are drawn on.
    v.target = "x86_64-pc-windows-msvc".into();
    v.enabled_note.clear();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(phase: Phase, can: bool) -> Status {
        Status { phase, previous: "1.0.0".into(), previous_withdrawn: false, can_self_update: can, installed: crate::VERSION.into(), installed_withdrawn: false }
    }

    /// Issue #113: whatever a check finds, the page and the navigation go on saying that the
    /// installed version waits for a restart, and a newer one is told apart from it.
    #[test]
    fn an_installed_version_waits_for_a_restart_in_every_phase() {
        let c = Config::default();
        let on = |phase, installed: &str| build_view(Some(&Status { installed: installed.into(), ..status(phase, true) }), &c, false);
        let failed = Phase::Failed(Problem::Offline("no network".into()));
        for phase in [Phase::Idle, Phase::Checking, Phase::Installed { version: SAMPLE.into() }, failed] {
            let v = on(phase, SAMPLE);
            assert_eq!((v.restart.as_str(), v.status_bar.as_str()), ("99.1.0 is installed. Restart to use it.", "restart"));
            assert!(v.can_restart && !v.can_install, "{v:?}");
        }
        let v = on(Phase::RolledBack { version: "1.0.0".into() }, "1.0.0");
        assert!(v.restart.starts_with("1.0.0 ") && v.status_bar == "restart");
        let newer = Offer { version: "99.2.0".into(), over: SAMPLE.into(), ..sample_offer(false) };
        let v = on(Phase::Available(newer), SAMPLE);
        assert!(v.can_install && !v.restart.is_empty() && v.status_bar == "available" && v.on_disk == SAMPLE, "{v:?}");
        // Files under replacement are not started; the version that runs waits for nothing.
        assert!(!on(Phase::Installing { version: "99.2.0".into() }, SAMPLE).can_restart);
        let v = on(Phase::RolledBack { version: crate::VERSION.into() }, crate::VERSION);
        assert!(v.restart.is_empty() && v.status_bar.is_empty() && !v.can_restart, "{v:?}");
        let mut st = Status { installed: SAMPLE.into(), ..status(Phase::Idle, true) };
        st.installed_withdrawn = true;
        assert!(build_view(Some(&st), &c, false).restart_note.contains(SAMPLE));
    }

    #[test]
    fn install_is_offered_only_for_a_verified_offer_a_copy_can_take_and_no_running_operation() {
        let c = Config::default();
        let v = build_view(Some(&status(Phase::Available(sample_offer(false)), true)), &c, false);
        assert!(v.can_install && v.install_blocked.is_empty() && v.status_bar == "available");
        let v = build_view(Some(&status(Phase::Available(sample_offer(false)), false)), &c, false);
        assert!(!v.can_install && !v.install_blocked.is_empty());
        assert!(v.previous.is_empty(), "a copy that cannot replace itself offers no rollback");
        let v = build_view(Some(&status(Phase::Available(sample_offer(false)), true)), &c, true);
        assert!(!v.can_install && !v.install_blocked.is_empty());
        let v = build_view(Some(&status(Phase::UpToDate { latest: "1.0.0".into() }, true)), &c, false);
        assert!(!v.can_install && v.status_bar.is_empty());
    }

    #[test]
    fn a_rollback_is_promised_only_when_a_version_is_kept_and_a_withdrawn_one_says_so() {
        let c = Config::default();
        let mut st = status(Phase::Installed { version: SAMPLE.into() }, true);
        let v = build_view(Some(&st), &c, false);
        assert!(v.detail.contains("kept for a rollback") && v.previous_note.is_empty(), "{v:?}");
        st.previous_withdrawn = true;
        assert!(build_view(Some(&st), &c, false).previous_note.contains("1.0.0"));
        st.previous.clear();
        let v = build_view(Some(&st), &c, false);
        assert!(!v.detail.contains("rollback") && v.previous_note.is_empty(), "{v:?}");
    }

    #[test]
    fn a_skipped_version_is_quiet_unless_the_running_one_was_withdrawn() {
        let mut c = Config::default();
        c.update.skipped = SAMPLE.into();
        let v = build_view(Some(&status(Phase::Available(sample_offer(false)), true)), &c, false);
        assert!(v.skipped && v.status_bar.is_empty());
        let v = build_view(Some(&status(Phase::Available(sample_offer(true)), true)), &c, false);
        assert!(!v.skipped && v.withdrawn && v.status_bar == "available" && !v.detail.is_empty());
    }

    #[test]
    fn hard_wrapped_notes_are_joined_and_lists_and_code_are_not() {
        let n = split_notes("- **A long item**, wrapped in the\n  CHANGELOG at 100 columns\n- two\n\n\n\nA paragraph\nover two lines.\n\n```\nas is\nhere\n```\nafter\n1. one\n2. two\n");
        assert_eq!(
            n[0].text,
            "- **A long item**, wrapped in the CHANGELOG at 100 columns\n- two\n\nA paragraph over two lines.\n\n```\nas is\nhere\n```\nafter\n1. one\n2. two"
        );
    }

    #[test]
    fn what_is_below_the_end_of_the_notes_is_not_shown() {
        let n = split_notes(&format!("One sentence.\r\n\r\n### Added\r\n- A page\r\n\r\n{NOTES_END}\r\n\r\n## Which file do I need?\r\n| a | b |\r\n"));
        assert_eq!(n.len(), 2, "{n:?}");
        assert_eq!((n[1].heading.as_str(), n[1].text.as_str()), ("Added", "- A page"));
        // Only a line of its own ends them.
        assert_eq!(split_notes(&format!("- shows `{NOTES_END}`\n- two"))[0].text, format!("- shows `{NOTES_END}`\n- two"));
    }

    #[test]
    fn notes_split_at_headings_and_stay_plain_text() {
        let n = split_notes("Intro\n\n## A\n- one\n### B\n<b>x</b>\n");
        assert_eq!(n.len(), 3);
        assert_eq!((n[0].heading.as_str(), n[0].text.as_str()), ("", "Intro"));
        assert_eq!((n[1].heading.as_str(), n[1].text.as_str()), ("A", "- one"));
        assert_eq!((n[2].heading.as_str(), n[2].text.as_str()), ("B", "<b>x</b>"));
    }
}
