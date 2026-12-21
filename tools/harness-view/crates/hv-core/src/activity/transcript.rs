//! Reading Claude Code transcripts (ADR 0005 point 2.3). Adapted from ccsk (MIT),
//! src/activity.rs (`SessionState::apply` and the subagent listing) and src/agent_tools.rs.
//!
//! The format is undocumented. Every reader here takes what it recognises and counts the rest
//! (`unknown_lines`, `bad_lines`); nothing it reads is text kept for later: a tool call is
//! counted by name, a reply by its model and tokens, and the call that started an agent is
//! remembered as a `TextRef`.

use super::cursor::{self, Cursor, Poll};
use super::{fs, parse_time, AgentRun, Millis, RunStatus, SessionActivity, TextRef};
use crate::usage::Tokens;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

const REPLY_IDS: usize = 512;
const MAX_DEPTH: usize = 3;

/// What is remembered per session between polls: the activity, a cursor per file, and the ids of
/// the latest replies (one reply is written as several lines, all with the same usage).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    pub act: SessionActivity,
    pub cursors: BTreeMap<String, Cursor>,
    reply_ids: VecDeque<String>,
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str).filter(|x| !x.is_empty())
}

fn ts(v: &Value) -> Option<Millis> {
    s(v, "timestamp").and_then(parse_time)
}

fn seen(slot: &mut Option<Millis>, t: Option<Millis>, earliest: bool) {
    if let Some(t) = t {
        *slot = Some(match *slot {
            Some(o) if earliest => o.min(t),
            Some(o) => o.max(t),
            None => t,
        });
    }
}

impl SessionState {
    pub fn new(session_id: &str, transcript: &Path) -> SessionState {
        SessionState {
            act: SessionActivity { session_id: session_id.to_string(), transcript: transcript.to_path_buf(), ..SessionActivity::default() },
            ..SessionState::default()
        }
    }

    fn agent_mut(&mut self, id: &str) -> &mut AgentRun {
        let i = match self.act.agents.iter().position(|a| a.id == id || a.tool_use_id.as_deref() == Some(id)) {
            Some(i) => i,
            None => {
                self.act.agents.push(AgentRun { id: id.to_string(), ..AgentRun::default() });
                self.act.agents.len() - 1
            }
        };
        &mut self.act.agents[i]
    }

    fn new_reply(&mut self, key: String) -> bool {
        if self.reply_ids.contains(&key) {
            return false;
        }
        self.reply_ids.push_back(key);
        if self.reply_ids.len() > REPLY_IDS {
            self.reply_ids.pop_front();
        }
        true
    }

    /// One transcript line; `agent` is set for a subagent's own transcript.
    pub fn apply(&mut self, v: &Value, agent: Option<&str>, at: TextRef) {
        let t = ts(v);
        if agent.is_none() {
            if self.act.cwd.is_none() {
                self.act.cwd = s(v, "cwd").map(str::to_string);
            }
            seen(&mut self.act.started, t, true);
            seen(&mut self.act.last_seen, t, false);
        } else if let Some(a) = agent {
            let run = self.agent_mut(a);
            seen(&mut run.started, t, true);
            seen(&mut run.last_seen, t, false);
        }
        match s(v, "type") {
            Some("assistant") => self.on_assistant(v, agent, at, t),
            Some("user") => self.on_user(v, t),
            Some("system") => {
                if v.get("compactMetadata").is_some() && agent.is_none() {
                    self.act.compactions += 1;
                }
            }
            Some("summary" | "attachment" | "file-history-snapshot" | "custom-title" | "progress") => {}
            _ => self.act.unknown_lines += 1,
        }
    }

    fn on_assistant(&mut self, v: &Value, agent: Option<&str>, at: TextRef, t: Option<Millis>) {
        let Some(msg) = v.get("message") else { return };
        let model = s(msg, "model").filter(|m| *m != "<synthetic>").map(str::to_string);
        let effort = ["perTurnEffort", "effort"].iter().find_map(|k| s(v, k)).map(str::to_string);
        let reply = s(msg, "id").map(|id| format!("{}:{id}", agent.unwrap_or("")));
        let fresh = reply.is_none_or(|k| self.new_reply(k));
        let tokens = msg.get("usage").and_then(Tokens::from_usage).filter(|t| !t.is_empty());
        {
            let (usage, slot_model, slot_effort, context) = match agent {
                None => (&mut self.act.usage, &mut self.act.model, &mut self.act.effort, &mut self.act.context),
                Some(a) => {
                    let run = self.agent_mut(a);
                    (&mut run.usage, &mut run.model, &mut run.effort, &mut run.context)
                }
            };
            if let Some(m) = &model {
                *slot_model = Some(m.clone());
            }
            if effort.is_some() {
                *slot_effort = effort;
            }
            if let (true, Some(tk), Some(m)) = (fresh, tokens, &model) {
                usage.entry(m.clone()).or_default().add(&tk);
                *context = Some(tk.context());
            }
        }
        let Some(blocks) = msg.get("content").and_then(Value::as_array) else { return };
        for b in blocks.iter().filter(|b| s(b, "type") == Some("tool_use")) {
            let (Some(id), Some(name)) = (s(b, "id"), s(b, "name")) else { continue };
            // Each block of a reply is on its own line, so a tool call is counted on every line,
            // even though the reply's tokens are counted once.
            let tools = match agent {
                None => &mut self.act.tools,
                Some(a) => &mut self.agent_mut(a).tools,
            };
            *tools.entry(name.to_string()).or_default() += 1;
            if matches!(name, "Agent" | "Task") {
                let empty = Value::Null;
                let input = b.get("input").unwrap_or(&empty);
                let run = self.agent_mut(id);
                run.tool_use_id = Some(id.to_string());
                run.agent_type = s(input, "subagent_type").map(str::to_string).or(run.agent_type.take());
                if run.model.is_none() {
                    run.model = s(input, "model").map(str::to_string);
                }
                run.background |= input.get("run_in_background").and_then(Value::as_bool) == Some(true);
                seen(&mut run.started, t, true);
                if run.status == RunStatus::Unknown {
                    run.status = RunStatus::Running;
                }
                run.task = Some(at.clone());
            }
        }
    }

    fn on_user(&mut self, v: &Value, t: Option<Millis>) {
        let Some(blocks) = v.get("message").and_then(|m| m.get("content")).and_then(Value::as_array) else { return };
        let results: Vec<&Value> = blocks.iter().filter(|b| s(b, "type") == Some("tool_result")).collect();
        for b in &results {
            let Some(id) = s(b, "tool_use_id") else { continue };
            let Some(i) = self.act.agents.iter().position(|a| a.tool_use_id.as_deref() == Some(id)) else { continue };
            let tur = if results.len() == 1 { v.get("toolUseResult") } else { None };
            let agent_id = tur.and_then(|r| s(r, "agentId")).map(str::to_string);
            let launched = tur.and_then(|r| s(r, "status")) == Some("async_launched");
            let failed = b.get("is_error").and_then(Value::as_bool) == Some(true);
            // Two records may exist for one agent: the call's and its own transcript's.
            if let Some(aid) = &agent_id {
                if let Some(j) = self.act.agents.iter().position(|a| a.id == *aid) {
                    if j != i {
                        let other = self.act.agents.remove(j);
                        let i = if j < i { i - 1 } else { i };
                        merge(&mut self.act.agents[i], other);
                    }
                }
            }
            let i = self.act.agents.iter().position(|a| a.tool_use_id.as_deref() == Some(id)).unwrap_or(0);
            let run = &mut self.act.agents[i];
            if let Some(aid) = agent_id {
                run.id = aid;
            }
            if launched {
                run.background = true;
                continue;
            }
            run.status = if failed { RunStatus::Failed } else { RunStatus::Done };
            seen(&mut run.ended, t, false);
            seen(&mut run.last_seen, t, false);
        }
    }
}

fn merge(into: &mut AgentRun, from: AgentRun) {
    for (m, t) in from.usage {
        into.usage.entry(m).or_default().add(&t);
    }
    for (n, c) in from.tools {
        *into.tools.entry(n).or_default() += c;
    }
    into.model = into.model.take().or(from.model);
    into.effort = into.effort.take().or(from.effort);
    into.context = from.context.or(into.context);
    seen(&mut into.started, from.started, true);
    seen(&mut into.last_seen, from.last_seen, false);
}

/// The subagent transcripts of a session: `<transcript without .jsonl>/subagents/**/agent-<id>.jsonl`
/// with the size and time of the listing.
pub fn subagent_files(transcript: &Path) -> Vec<(String, PathBuf, (u64, Millis))> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf, (u64, Millis))>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() && depth < MAX_DEPTH {
                walk(&e.path(), depth + 1, out);
            } else if ft.is_file() {
                if let Some(id) = name.strip_prefix("agent-").and_then(|n| n.strip_suffix(".jsonl")) {
                    let stamp = e.metadata().map(|m| (m.len(), fs::mtime_ms(&m))).unwrap_or_default();
                    out.push((id.to_string(), e.path(), stamp));
                }
            }
        }
    }
    let mut out = Vec::new();
    let dir = transcript.with_extension("").join("subagents");
    if dir.is_dir() {
        walk(&dir, 0, &mut out);
    }
    out.sort();
    out
}

/// Read what is new in one file of the session. Returns false when the file was reset, so the
/// caller rebuilds the whole session.
fn poll_one(st: &mut SessionState, path: &Path, agent: Option<&str>, listed: Option<(u64, Millis)>, budget: &mut u64) -> bool {
    let key = path.to_string_lossy().into_owned();
    let mut cur = st.cursors.get(&key).cloned().unwrap_or_default();
    let polled = cursor::poll(path, &mut cur, listed, budget);
    st.cursors.insert(key, cur);
    match polled {
        Ok(Poll::Unchanged) | Err(_) => true,
        Ok(Poll::Reset) => false,
        Ok(Poll::Lines(lines)) => {
            for (offset, raw) in lines {
                match std::str::from_utf8(&raw).ok().and_then(|l| serde_json::from_str::<Value>(l).ok()) {
                    Some(v) => st.apply(&v, agent, TextRef { file: path.to_path_buf(), offset, len: raw.len() as u64 }),
                    None => st.act.bad_lines += 1,
                }
            }
            true
        }
    }
}

/// Read what is new in a session's transcript and its agents' transcripts.
pub fn poll_session(st: &mut SessionState, listed: Option<(u64, Millis)>, budget: &mut u64) {
    let transcript = st.act.transcript.clone();
    if !poll_one(st, &transcript, None, listed, budget) {
        *st = SessionState::new(&st.act.session_id.clone(), &transcript);
        poll_one(st, &transcript, None, None, budget);
    }
    for (id, path, stamp) in subagent_files(&transcript) {
        if !poll_one(st, &path, Some(&id), Some(stamp), budget) {
            // An agent transcript was replaced: read the whole session again next time.
            let id = st.act.session_id.clone();
            *st = SessionState::new(&id, &transcript);
            return;
        }
    }
}
