//! Estimated cost per session and agent (slice C3). Adapted from ccsk (MIT), src/costs.rs,
//! without budgets, notifications or the per-hour index: this app shows the estimate of what it
//! read, labelled as one (ADR 0005 point 8).

use crate::activity::{AgentRun, SessionActivity};
use crate::i18n::{tr, trf};
use crate::usage::{self, Cost};

/// A session's estimated cost, agents included; `None` when a model in it has no price.
pub fn session(s: &SessionActivity) -> Option<Cost> {
    usage::cost(&s.all_usage())
}

pub fn agent(a: &AgentRun) -> Option<Cost> {
    usage::cost(&a.usage)
}

/// `$0.42`, `$0.42+` when cache writes were left out, `unknown` when there is no price.
pub fn label(c: Option<Cost>) -> String {
    match c {
        None => tr("unknown"),
        Some(c) => {
            let money = if c.usd < 0.01 && c.usd > 0.0 { "<$0.01".to_string() } else { format!("${:.2}", c.usd) };
            if c.partial { trf("{}+", &[&money]) } else { money }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::Tokens;

    #[test]
    fn an_unknown_model_is_labelled_unknown() {
        let mut s = SessionActivity::default();
        s.usage.insert("not-a-priced-model".into(), Tokens { output: 10, ..Tokens::default() });
        assert_eq!(session(&s), None);
        assert_eq!(label(session(&s)), tr("unknown"));
        assert_eq!(label(Some(Cost { usd: 1.5, partial: false })), "$1.50");
        assert_eq!(label(Some(Cost { usd: 1.5, partial: true })), "$1.50+");
        assert_eq!(label(Some(Cost::default())), "$0.00");
    }
}
