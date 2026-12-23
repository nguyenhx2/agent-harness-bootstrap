//! Background threads that post a `Feed` to the worker and never call Slint (IMPLEMENTATION.md
//! section 7). Stubs of the skeleton slice: `activity` (C3), `ops` (B3), `update` (C1); `skills` (C2).

pub mod activity;
pub mod clipboard;
pub mod compare;
pub mod ops;
pub mod skills;
pub mod tools;
pub mod update;
