//! The `serve` web UI, kept in the CLI crate until it is removed in 2.0.0 (ADR 0008). Everything
//! else lives in `hv_core`; it is re-exported here so `serve` keeps its `crate::` paths unchanged.

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub use hv_core::{agentedit, assess, contain, instruction, journal, refs, rubric, scan, toggle, watch, VERSION};

pub mod serve;
