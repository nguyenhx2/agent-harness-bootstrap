//! The operations job (slice B3): runs a confirmed plan on its own thread and posts its progress
//! to the worker as `Feed::Op`; ends it on Cancel. Also the two handoff actions, which start a
//! process the user asked for and never a shell command line: copying a command to the clipboard
//! and opening a terminal in the repository. Never calls Slint (IMPLEMENTATION.md section 7).

use crate::worker::{Cmd, Post};
use hv_core::ops::{self, Cancel, Plan};
use hv_core::view::Feed;
use hv_core::view::tabs::TabId;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// How to end the operation of each tab that runs one.
static RUNNING: Mutex<BTreeMap<Option<TabId>, Cancel>> = Mutex::new(BTreeMap::new());

fn running() -> std::sync::MutexGuard<'static, BTreeMap<Option<TabId>, Cancel>> {
    RUNNING.lock().unwrap_or_else(|p| p.into_inner())
}

/// Dropped when the operation's thread ends, whatever ended it, or never began: its tab is free
/// again. The worker hears it first, so it cannot take this for the end of the next one.
pub struct Over(Post);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.send(Cmd::Operation(false));
        running().remove(&self.0.tab);
    }
}

/// Take the place of the one run `post`'s tab may have; `None`: it has one. The run listens to the
/// `Cancel` and drops the `Over` when it is done.
pub fn hold(post: &Post) -> Option<(Cancel, Over)> {
    let cancel = Cancel::default();
    {
        let mut all = running();
        if all.contains_key(&post.tab) {
            return None;
        }
        all.insert(post.tab, cancel.clone());
    }
    // Before the first progress: a tab with a run about to start is not closed unasked.
    post.send(Cmd::Operation(true));
    Some((cancel, Over(post.clone())))
}

/// Run `plan` on a new thread, for the tab of `post`: the plan holds its folder, and its progress
/// goes to that tab whichever is on screen. `typed` is the phrase a hard confirmation asked for.
/// One runs at a time in a tab.
pub fn start(post: Post, plan: Arc<Plan>, typed: String) {
    let Some((cancel, over)) = hold(&post) else { return };
    let spawned = std::thread::Builder::new().name("hv-op".into()).spawn(move || {
        let _over = over;
        ops::apply(&plan, &typed, &cancel, |e| {
            post.send(Cmd::Feed(Feed::Op(e.clone())));
        });
    });
    if let Err(e) = spawned {
        hv_core::log::error(format!("could not start the operation thread: {e}"));
    }
}

/// End the operation running in `tab`, if any, and everything it started.
pub fn cancel(tab: Option<TabId>) {
    if let Some(c) = running().get(&tab) {
        c.cancel();
    }
}

/// End every operation; `any` says when they are over.
pub fn cancel_all() {
    running().values().for_each(Cancel::cancel);
}

/// An operation is under way in some tab, also in a closed one.
pub fn any() -> bool {
    !running().is_empty()
}

/// Put `text` on the clipboard; a failure is in the log.
pub fn copy(text: String) {
    super::clipboard::put(text, |_| {});
}

/// Show the file or folder at `path`, which is there, in the system's file manager. Never opens the
/// file itself: a program among them would run.
pub fn reveal(path: PathBuf) {
    std::thread::spawn(move || {
        let mut c;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Explorer takes its own quoting, and a path here cannot hold a quote.
            c = Command::new("explorer.exe");
            c.raw_arg(format!("/select,\"{}\"", path.display()));
        }
        #[cfg(target_os = "macos")]
        {
            c = Command::new("open");
            c.arg("-R").arg(&path);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            c = Command::new("xdg-open");
            c.arg(if path.is_dir() { path.as_path() } else { path.parent().unwrap_or(&path) });
        }
        if let Err(e) = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            hv_core::log::error(format!("the file manager could not be opened: {e}"));
        }
    });
}

/// Open a terminal whose working folder is `root`. The path is the working folder, never part of
/// a command line, so no character in it can be read as a command.
pub fn terminal(root: PathBuf) {
    std::thread::spawn(move || {
        let tries: Vec<(&str, Vec<String>)> = if cfg!(windows) {
            vec![("wt.exe", vec!["-d".into(), ".".into()]), ("cmd.exe", vec!["/K".into()])]
        } else if cfg!(target_os = "macos") {
            vec![("open", vec!["-a".into(), "Terminal".into(), ".".into()])]
        } else {
            vec![("x-terminal-emulator", vec![]), ("gnome-terminal", vec![]), ("konsole", vec![]), ("xterm", vec![])]
        };
        for (prog, args) in tries {
            let mut c = Command::new(prog);
            c.args(&args).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
                c.creation_flags(CREATE_NEW_CONSOLE);
            }
            if c.spawn().is_ok() {
                return;
            }
        }
        hv_core::log::error("no terminal could be opened");
    });
}
