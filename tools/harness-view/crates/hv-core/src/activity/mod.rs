//! Opt-in activity from hook logs, harness state and transcripts (ADR 0005). A stub of the skeleton slice; slice C3 owns this file and fills it in
//! (IMPLEMENTATION.md section 3.2). The types below exist so `view::Env` and `view::Feed` can
//! name them today; C3 may change their insides freely.

/// What the activity tracker saw last.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot;
