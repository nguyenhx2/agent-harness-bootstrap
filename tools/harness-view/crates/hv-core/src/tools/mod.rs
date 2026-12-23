//! Which AI tools a harness works with, from the files of the repository alone (ADR 0013).
//!
//! `table.rs` holds the facts about the tools, `detect.rs` compares them with a repository, and
//! `print.rs` gives the result as `harness-view tools` shows it. A state never claims more than
//! the files prove: what depends on a machine is listed as a condition, a file somebody else
//! wrote is named and not judged, and what a tool cannot take over is counted.
//!
//! `port.rs` adds a tool, brings its files up to date, and takes the last run back.

mod detect;
pub mod port;
mod print;
pub mod table;

pub use detect::detect;
pub use print::{to_json, to_text};
pub use table::{is_input, table, watch_dirs, Table, Tool};

/// How far the repository is set up for one tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    /// The contract is read whole, and every part the tool has a place for is read as it is or
    /// is the porter's current output.
    Full,
    Partial,
    /// Nothing in the repository is there for this tool.
    None,
}

/// How one part of the harness reaches one tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellState {
    /// The harness does not have the part.
    Absent,
    Native,
    /// Read under a condition outside the repository.
    NativeIf,
    Generated,
    /// Older than its source, or a copy of a source that is gone.
    Stale,
    Edited,
    /// The porter's mark is in the file, and nothing proves that the file is current.
    Unverified,
    /// Files of the tool's own. What they do is not judged.
    Own,
    /// The porter can write it and has not.
    Missing,
    /// The tool has a place for it, and nothing is there.
    NotSet,
    /// The pages read name no place for it.
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileState {
    Native,
    Generated,
    Stale,
    /// A copy whose source is gone.
    Orphan,
    Edited,
    Unverified,
    Own,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub path: String,
    pub state: FileState,
    /// The file of the harness it was made from.
    pub from: Option<String>,
    /// More than one tool reads this place, so the file is no sign of this tool.
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// An id into `Table::warnings`.
    pub id: &'static str,
    pub path: String,
    /// The guard, the size or the limit it is about.
    pub detail: Option<String>,
}

#[derive(Debug)]
pub struct Cell {
    pub part: &'static str,
    pub state: CellState,
    /// Every path, never a sample.
    pub evidence: Vec<Evidence>,
    pub warnings: Vec<Warning>,
    /// Set when `state` is `NativeIf`: an id into `Table::machine`.
    pub condition: Option<&'static str>,
    pub rule: &'static table::Rule,
}

impl Cell {
    /// What this tool loses of this part, when the harness has the part.
    pub fn loss(&self) -> Option<&'static str> {
        if self.state == CellState::Absent { None } else { self.rule.loss.as_deref() }
    }
}

/// Why a tool is not `Full`, most important first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    pub id: &'static str,
    pub count: usize,
}

#[derive(Debug)]
pub struct ToolReport {
    pub tool: &'static Tool,
    pub state: ToolState,
    pub reasons: Vec<Reason>,
    /// In the order of `Table::parts`.
    pub cells: Vec<Cell>,
    /// Files the porter can write and has not.
    pub can_add: usize,
    pub stale: usize,
    pub edited: usize,
    /// Parts of this harness the tool does not take over whole.
    pub limits: usize,
    /// Does `docs/context/tool-changelog.md` name the tool as a target? None: no such line.
    pub recorded_target: Option<bool>,
}

/// One part of the harness: how many there are, and the files that hold them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Part {
    pub count: usize,
    pub paths: Vec<String>,
}

#[derive(Debug)]
pub struct Report {
    pub root: String,
    /// In the order of `Table::parts`.
    pub harness: Vec<(&'static str, Part)>,
    pub tools: Vec<ToolReport>,
}
