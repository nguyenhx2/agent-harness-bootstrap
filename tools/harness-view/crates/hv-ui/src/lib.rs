//! The code Slint generates from `../hv-app/ui/app.slint`, in a crate of its own so that a change
//! to the app's Rust code, and its test build, do not compile the window again (ADR 0001).

slint::include_modules!();
