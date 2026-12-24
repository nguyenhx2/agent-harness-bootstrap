//! The orchestrator-kit task board: where it lives, its TASKS.md index and task ids.

use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The state folders of an orchestrator-kit task board, in board order.
pub const BOARD_STATES: &[&str] = &["pending", "active", "completed", "canceled"];

/// Where the task board lives: `env.TASK_BOARD_DIR` in settings.json when it is
/// a relative path inside the repo, else `.agent-base/tasks` - the kit's default
/// - when that directory exists. None when there is no board.
pub fn board_dir(root: &Path, settings: Option<&Value>) -> Option<String> {
    let from_env = settings
        .and_then(|v| v.get("env"))
        .and_then(|e| e.get("TASK_BOARD_DIR"))
        .and_then(|d| d.as_str())
        .map(|d| d.replace('\\', "/").trim_matches('/').to_string())
        .filter(|d| {
            !d.is_empty()
                && !d.contains(':')
                && !d.split('/').any(|s| s == ".." || s.is_empty())
        });
    let pick = from_env.unwrap_or_else(|| ".agent-base/tasks".to_string());
    if root.join(&pick).is_dir() {
        Some(pick)
    } else {
        None
    }
}

/// One row of a board's TASKS.md: | ID | task | agent | state | deps | mission |
pub struct IndexRow {
    pub title: String,
    pub owner: String,
    pub state: String,
    pub deps: String,
}

/// TASKS.md rows keyed by TASK id. Columns are read by position, the layout
/// task.sh writes; a row whose first cell is not a TASK id is not a task.
pub fn board_index(path: &Path) -> BTreeMap<String, IndexRow> {
    board_index_text(&fs::read_to_string(path).unwrap_or_default())
}

/// `board_index` of text already read.
pub fn board_index_text(text: &str) -> BTreeMap<String, IndexRow> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let t = line.trim();
        if !t.starts_with('|') {
            continue;
        }
        let cells: Vec<String> = t.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect();
        let id = cells.first().cloned().unwrap_or_default();
        if !id.starts_with("TASK-") || id.len() < 6 {
            continue;
        }
        let cell = |i: usize| cells.get(i).cloned().filter(|s| s != "-").unwrap_or_default();
        out.insert(
            id,
            IndexRow { title: cell(1), owner: cell(2), state: cell(3), deps: cell(4) },
        );
    }
    out
}

pub(super) fn board_has_index(root: &Path, board: Option<&str>) -> bool {
    board.map(|b| root.join(b).join("TASKS.md").is_file()).unwrap_or(false)
}

/// `TASK-007-fix-login` -> `TASK-007`, the id a board keys its index by. One letter right after the
/// number is of the id: `TASK-048b-fix-login` -> `TASK-048b`.
pub fn task_id(stem: &str) -> String {
    let digits: String = stem
        .strip_prefix("TASK-")
        .unwrap_or("")
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return stem.to_string();
    }
    let short = format!("TASK-{digits}");
    let mut rest = stem.get(short.len()..).unwrap_or_default().chars();
    match (rest.next(), rest.next()) {
        (Some(c), None | Some('-' | '_')) if c.is_ascii_alphabetic() => format!("{short}{c}"),
        _ => short,
    }
}

#[cfg(test)]
mod tests {
    use super::task_id;

    #[test]
    fn a_letter_after_the_number_is_of_the_id() {
        for (stem, id) in [
            ("TASK-007-fix-login", "TASK-007"),
            ("TASK-048b-fix-login", "TASK-048b"),
            ("TASK-048b", "TASK-048b"),
            ("TASK-048bis-x", "TASK-048"),
            ("notes", "notes"),
        ] {
            assert_eq!(task_id(stem), id, "{stem}");
        }
    }
}
