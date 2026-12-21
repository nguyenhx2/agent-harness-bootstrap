//! harness-view-app: the desktop app (ADR 0001). `harness-view-app [path]` opens that repository;
//! with no path it reopens the last one, or shows the repository picker.

// A GUI program on Windows: no console window on a double-click. Debug builds keep the console
// for the log and the dev variables.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

/// The code Slint generates from ui/app.slint. It unwraps internally, so the crate's lint
/// against `unwrap` is lifted for it alone.
mod ui {
    #![allow(clippy::unwrap_used)]
    slint::include_modules!();
}
pub use ui::*;

mod app;
mod confirm;
mod convert;
mod dev;
mod jobs;
mod on_screen;
mod pages;
mod state;
#[cfg(test)]
mod ui_tests;
mod worker;

/// A GUI-subsystem program has no console; `--version` attaches to the one it was started from
/// so the line is printed where the user typed the command.
fn attach_console() {
    #[cfg(windows)]
    // SAFETY: AttachConsole has no preconditions; failure (no parent console) is harmless.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

fn main() {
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
    hv_core::log::log(format!("app start {}", hv_core::VERSION));
    if let Err(e) = app::run(path) {
        hv_core::log::error(format!("the window could not start: {e}"));
        eprintln!("harness-view-app: the window could not start: {e}");
        std::process::exit(1);
    }
}
