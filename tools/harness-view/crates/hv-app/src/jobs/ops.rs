//! The operations job (slice B3): runs a confirmed plan on its own thread and posts its progress
//! to the worker as `Feed::Op`; ends it on Cancel. Also the two handoff actions, which start a
//! process the user asked for and never a shell command line: copying a command to the clipboard
//! and opening a terminal in the repository. Never calls Slint (IMPLEMENTATION.md section 7).

use crate::worker::Cmd;
use hv_core::ops::{self, Cancel, Plan};
use hv_core::view::Feed;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

static RUNNING: Mutex<Option<Cancel>> = Mutex::new(None);

/// Run `plan` on a new thread. `typed` is the phrase a hard confirmation asked for.
pub fn start(tx: Sender<Cmd>, plan: Arc<Plan>, typed: String) {
    let cancel = Cancel::default();
    *RUNNING.lock().unwrap_or_else(|p| p.into_inner()) = Some(cancel.clone());
    let spawned = std::thread::Builder::new().name("hv-op".into()).spawn(move || {
        ops::apply(&plan, &typed, &cancel, |e| {
            let _ = tx.send(Cmd::Feed(Feed::Op(e.clone())));
        });
        *RUNNING.lock().unwrap_or_else(|p| p.into_inner()) = None;
    });
    if let Err(e) = spawned {
        hv_core::log::error(format!("could not start the operation thread: {e}"));
    }
}

/// End the running operation, if any, and everything it started.
pub fn cancel() {
    if let Some(c) = RUNNING.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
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
