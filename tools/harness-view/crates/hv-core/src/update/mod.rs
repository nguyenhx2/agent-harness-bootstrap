//! The verified self-update (ADR 0004). A stub of the skeleton slice; slice C1 owns this file and fills it in
//! (IMPLEMENTATION.md section 3.2). The types below exist so `view::Env` and `view::Feed` can
//! name them today; C1 may change their insides freely.

/// The result of an update check.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {}
