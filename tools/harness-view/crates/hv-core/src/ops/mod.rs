//! Operations from the closed list: plan, apply, cancel, log (ADR 0006). A stub of the skeleton slice; slice B3 owns this file and fills it in
//! (IMPLEMENTATION.md section 3.2). The types below exist so `view::Env` and `view::Feed` can
//! name them today; B3 may change their insides freely.

/// Progress of a running operation, posted by its job thread.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {}
