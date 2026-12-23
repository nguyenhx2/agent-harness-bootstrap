//! The operations job (slice B3): runs a confirmed plan on its own thread and posts its progress
//! to the worker as `Feed::Op`; ends it on Cancel. Also the two handoff actions, which start a
//! process the user asked for and never a shell command line: copying a command to the clipboard
//! and opening a terminal in the repository. Never calls Slint (IMPLEMENTATION.md section 7).

use crate::worker::{Cmd, Post};
use hv_core::ops::{self, Cancel, Plan};
use hv_core::view::Feed;
use hv_core::view::tabs::TabId;
use std::collections::BTreeMap;
use std::io::Write;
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
struct Over(Post);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.send(Cmd::Operation(false));
        running().remove(&self.0.tab);
    }
}

/// Run `plan` on a new thread, for the tab of `post`: the plan holds its folder, and its progress
/// goes to that tab whichever is on screen. `typed` is the phrase a hard confirmation asked for.
/// One runs at a time in a tab.
pub fn start(post: Post, plan: Arc<Plan>, typed: String) {
    let tab = post.tab;
    let cancel = Cancel::default();
    {
        let mut all = running();
        if all.contains_key(&tab) {
            return;
        }
        all.insert(tab, cancel.clone());
    }
    // Before the first progress: a tab with a run about to start is not closed unasked.
    post.send(Cmd::Operation(true));
    let over = Over(post.clone());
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

fn quiet(mut c: Command) -> Command {
    c.stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Put `text` on the clipboard through the system's own tool, the text on its standard input.
pub fn copy(text: String) {
    std::thread::spawn(move || {
        let tools: &[(&str, &[&str])] = if cfg!(windows) {
            &[("clip.exe", &[])]
        } else if cfg!(target_os = "macos") {
            &[("pbcopy", &[])]
        } else {
            &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"]), ("xsel", &["--clipboard", "--input"])]
        };
        for (prog, args) in tools {
            let mut c = Command::new(prog);
            c.args(*args).stdin(Stdio::piped());
            let Ok(mut child) = quiet(c).spawn() else { continue };
            if let Some(mut input) = child.stdin.take() {
                // clip.exe reads the console code page unless it is given UTF-16 with a BOM.
                let bytes: Vec<u8> = if cfg!(windows) {
                    [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(|u| u.to_le_bytes())).collect()
                } else {
                    text.clone().into_bytes()
                };
                let _ = input.write_all(&bytes);
            }
            if child.wait().is_ok_and(|s| s.success()) {
                return;
            }
        }
        hv_core::log::error("no clipboard tool was found to copy the command");
    });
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
