//! The words of a comparison in the UI language. `crate::compare` names everything in English for
//! the command line; the page says the same things here.

use crate::compare::{Domain, Property, State, Value};
use crate::i18n::{tr, trf};

pub fn domain(d: Domain) -> String {
    match d {
        Domain::Score => tr("Score"),
        Domain::Seats => tr("Agents"),
        Domain::Rules => tr("Rules"),
        Domain::Hooks => tr("Hooks"),
        Domain::Gates => tr("Gates"),
        Domain::Commands => tr("Commands"),
        Domain::Skills => tr("Skills"),
        Domain::Settings => tr("Permissions and settings"),
        Domain::Instructions => tr("Instruction files"),
        Domain::Reviews => tr("Review checklists"),
        Domain::Scripts => tr("Scripts"),
        Domain::Findings => tr("Findings"),
    }
}

pub fn state(s: State) -> String {
    match s {
        State::Identical => tr("Identical"),
        State::Changed => tr("Changed"),
        State::OnlyA => tr("Only in A"),
        State::OnlyB => tr("Only in B"),
        State::NotAssessed => tr("Not assessed"),
        State::Unavailable => tr("Unavailable"),
        State::Ambiguous => tr("Ambiguous"),
    }
}

/// What a state says, in one sentence.
pub fn means(s: State) -> String {
    match s {
        State::Identical => tr("Both folders have the same."),
        State::Changed => tr("Both folders have it, with different values."),
        State::OnlyA => tr("B was read and does not have it."),
        State::OnlyB => tr("A was read and does not have it."),
        State::NotAssessed => tr("This rule or category does not apply to one of the folders, so there is nothing to compare."),
        State::Unavailable => tr("A file it comes from could not be read, so whether it differs is not known."),
        State::Ambiguous => tr("Several unnamed entries differ, and which became which cannot be told."),
    }
}

/// A key of `Theme.status-color`.
pub fn tone(s: State) -> &'static str {
    match s {
        State::Identical => "success",
        State::Changed => "attention",
        State::OnlyA | State::OnlyB | State::Ambiguous => "caution",
        State::Unavailable => "critical",
        State::NotAssessed => "neutral",
    }
}

pub fn property(p: Property) -> String {
    match p {
        Property::Enabled => tr("Enabled"),
        Property::DispatchName => tr("Dispatch name"),
        Property::Model => tr("Model"),
        Property::Effort => tr("Effort"),
        Property::MaxTurns => tr("Most turns"),
        Property::Tools => tr("Tools"),
        Property::DisallowedTools => tr("Forbidden tools"),
        Property::Spawns => tr("May start"),
        Property::PermissionMode => tr("Permission mode"),
        Property::Tier => tr("Tier"),
        Property::Skills => tr("Skills"),
        Property::McpServers => tr("MCP servers"),
        Property::SeatHooks => tr("Its own hooks"),
        Property::Memory => tr("Memory"),
        Property::Isolation => tr("Isolation"),
        Property::Background => tr("In the background"),
        Property::OmitClaudeMd => tr("Leaves out CLAUDE.md"),
        Property::CacheTtl => tr("Cache lifetime"),
        Property::Loads => tr("Loaded"),
        Property::Paths => tr("Paths"),
        Property::Registration => tr("Registration"),
        Property::BlocksCalls => tr("Can block a call"),
        Property::Events => tr("Events"),
        Property::Command => tr("Command"),
        Property::GatedBy => tr("Guarded by"),
        Property::Reviewers => tr("Reviewers"),
        Property::EscalatesTo => tr("Escalates to"),
        Property::Deny => tr("Denied"),
        Property::Ask => tr("Asked for"),
        Property::Allow => tr("Allowed"),
        Property::DefaultMode => tr("Default mode"),
        Property::BypassMode => tr("Bypass mode"),
        Property::AllHooksOff => tr("All hooks off"),
        Property::Sandbox => tr("Sandbox"),
        Property::ProjectMcp => tr("All project MCP servers"),
        Property::ExtraFolders => tr("Additional folders"),
        Property::OwnAgents => tr("Its own agents"),
        Property::OwnScripts => tr("Its own scripts"),
        Property::Score => tr("Score"),
        Property::CappedBySafety => tr("Capped by safety"),
        Property::Purposes => tr("Purposes"),
        Property::Severity => tr("Severity"),
        Property::Occurrences => tr("Occurrences"),
        Property::Description => tr("Description"),
        Property::Content => tr("Content"),
        Property::ContentPs1 => tr("Content (.ps1)"),
    }
}

/// A value of `p` as shown. The words the scan itself puts there are translated; the text of a
/// repository stays as it is.
pub fn value(p: Option<Property>, v: &Value) -> String {
    match v {
        Value::Flag(true) => tr("Yes"),
        Value::Flag(false) => tr("No"),
        Value::Set(s) if s.is_empty() => tr("None"),
        Value::NotAssessed => tr("Not assessed"),
        Value::Unavailable => tr("Could not be read"),
        Value::Text(t) => match (p, t.as_str()) {
            (Some(Property::Loads), "always") => tr("always"),
            (Some(Property::Loads), "by path") => tr("by path"),
            (Some(Property::Registration), "registered") => tr("registered"),
            (Some(Property::Registration), "library") => tr("in the library"),
            (Some(Property::Registration), "not registered") => tr("not registered"),
            (Some(Property::Severity), "high") => tr("high"),
            (Some(Property::Severity), "medium") => tr("medium"),
            (Some(Property::Severity), "low") => tr("low"),
            (Some(Property::Severity), "info") => tr("info"),
            _ => t.clone(),
        },
        Value::Object(facts) if facts.is_empty() => tr("Present"),
        Value::Object(facts) => {
            let one = |(p, v): &(Property, Value)| match (p, v) {
                (Property::Enabled, _) => tr("disabled"),
                (Property::Tools, n) => trf("{} tools", &[n]),
                (p, v) => value(Some(*p), v),
            };
            facts.iter().map(one).collect::<Vec<_>>().join(", ")
        }
        Value::Number(_) | Value::Set(_) | Value::Unnamed(_) | Value::Hash(_) => v.to_string(),
    }
}
