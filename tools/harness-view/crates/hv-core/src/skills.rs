//! Installed skills per tool and scope, install and update (ADR 0004). A stub of the skeleton slice; slice C2 owns this file and fills it in
//! (IMPLEMENTATION.md section 3.2). The types below exist so `view::Env` and `view::Feed` can
//! name them today; C2 may change their insides freely.

/// What is installed where.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inventory;
