//! harness-view-app: the desktop app (ADR 0001). `harness-view-app [path]` opens that repository;
//! with no path it reopens the folders of the last run, or shows the repository picker.

// A GUI program on Windows: no console window on a double-click. Debug builds keep the console
// for the log and the dev variables.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

/// The code Slint generates from ui/app.slint.
pub use hv_ui::*;

mod actions;
mod app;
mod code;
mod confirm;
mod convert;
mod dev;
#[cfg(debug_assertions)]
mod gallery;
mod jobs;
mod on_screen;
mod pages;
mod restart;
mod state;
mod statusbar;
mod table;
mod tabs;
mod toasts;
mod viewport;
#[cfg(test)]
mod ui_tests;
#[cfg(test)]
mod steps_tests;
mod worker;
mod workspace;

/// A GUI-subsystem program has no console; `--version` attaches to the one it was started from
/// so the line is printed where the user typed the command. Whether anything printed can be read:
/// there is such a console, or the output already goes somewhere (a file, a pipe).
fn attach_console() -> bool {
    #[cfg(windows)]
    // SAFETY: neither call has preconditions; failure (no parent console) is harmless.
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE};
        let piped = !GetStdHandle(STD_ERROR_HANDLE).is_null();
        AttachConsole(ATTACH_PARENT_PROCESS) != 0 || piped
    }
    #[cfg(not(windows))]
    true
}

/// What to say when no window can be opened: the reason, and what still works.
fn no_window(e: &dyn std::fmt::Display) -> String {
    use hv_core::i18n::{tr, trf};
    format!("{}\n{}", trf("The window could not open: {}", &[&e]), tr("harness-view scan and harness-view assess work without a window."))
}

fn main() {
    restart::note_asked();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        attach_console();
        println!("harness-view-app {}", hv_core::VERSION);
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        attach_console();
        println!("harness-view-app {}\nusage: harness-view-app [path]   open the repository at path", hv_core::VERSION);
        return;
    }
    let path = args.iter().find(|a| !a.starts_with('-')).map(std::path::PathBuf::from);
    let _data = dev::own_data_folder();
    hv_core::log::log(format!("app start {}", hv_core::VERSION));
    if let Err(e) = app::run(path) {
        hv_core::log::error(format!("the window could not start: {e}"));
        let said = no_window(&e);
        if attach_console() {
            eprintln!("harness-view-app: {said}");
        } else {
            // Double-clicked: there is nowhere to print, and exiting without a word looks broken.
            #[cfg(windows)]
            rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Harness View").set_description(said).show();
        }
        std::process::exit(1);
    }
}
