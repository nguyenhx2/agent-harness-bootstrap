//! Timeline geometry for the Activity page (slice C3). Adapted from ccsk (MIT), src/timeline.rs,
//! without message marks and with a lane for hook verdicts.
//!
//! Every position is a fraction of the shown span (0 is its start, 1 its end), so the page only
//! multiplies by its width.

use crate::activity::{Millis, RunStatus, Snapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneKind {
    Session,
    Agent,
    Hooks,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub from: f32,
    pub to: f32,
    pub status: RunStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub at: f32,
    /// `block`, `ask` or `allow`.
    pub decision: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lane {
    pub kind: LaneKind,
    pub label: String,
    pub bars: Vec<Bar>,
    pub marks: Vec<Mark>,
}

/// The lanes of the newest session over the last `span` milliseconds up to `snap.now`: the main
/// session, one lane per agent, and the hook verdicts.
pub fn lanes(snap: &Snapshot, span: Millis) -> Vec<Lane> {
    let end = snap.now;
    let start = end.saturating_sub(span.max(1));
    let frac = |t: Millis| ((t.clamp(start, end) - start) as f64 / (end - start).max(1) as f64) as f32;
    let bar = |from: Option<Millis>, to: Option<Millis>, status: RunStatus| -> Option<Bar> {
        let from = from?;
        let to = if status == RunStatus::Running { end } else { to.unwrap_or(from) };
        (to >= start).then(|| Bar { from: frac(from), to: frac(to.max(from)), status })
    };
    let mut out = Vec::new();
    if let Some(s) = snap.sessions.first() {
        let status = if s.live { RunStatus::Running } else { RunStatus::Done };
        out.push(Lane { kind: LaneKind::Session, label: s.session_id.chars().take(8).collect(), bars: bar(s.started, s.last_seen, status).into_iter().collect(), marks: Vec::new() });
        for a in &s.agents {
            if let Some(b) = bar(a.started, a.ended.or(a.last_seen), a.status) {
                out.push(Lane { kind: LaneKind::Agent, label: a.agent_type.clone().unwrap_or_else(|| "agent".into()), bars: vec![b], marks: Vec::new() });
            }
        }
    }
    let marks: Vec<Mark> = snap
        .verdicts
        .iter()
        .filter_map(|v| v.at.filter(|t| *t >= start && *t <= end).map(|t| Mark { at: frac(t), decision: v.decision.clone() }))
        .collect();
    if !marks.is_empty() {
        out.push(Lane { kind: LaneKind::Hooks, label: "hooks".into(), bars: Vec::new(), marks });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{hooklog::Verdict, AgentRun, SessionActivity};

    #[test]
    fn positions_are_fractions_of_the_span() {
        let mut s = SessionActivity { session_id: "abcdefgh-1".into(), started: Some(0), last_seen: Some(1000), live: true, ..SessionActivity::default() };
        s.agents.push(AgentRun { agent_type: Some("reviewer".into()), started: Some(250), ended: Some(500), status: RunStatus::Done, ..AgentRun::default() });
        let snap = Snapshot {
            sessions: vec![s],
            verdicts: vec![Verdict { hook: "h".into(), event: "e".into(), decision: "block".into(), at: Some(750) }],
            now: 1000,
            ..Snapshot::default()
        };
        let l = lanes(&snap, 1000);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].bars[0], Bar { from: 0.0, to: 1.0, status: RunStatus::Running });
        assert_eq!(l[1].bars[0], Bar { from: 0.25, to: 0.5, status: RunStatus::Done });
        assert_eq!(l[2].marks[0], Mark { at: 0.75, decision: "block".into() });
    }
}
