//! Modules from code-graph.json and tasks from docs/tasks/** and the orchestrator-kit board.

use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::Path;

use super::board::{board_dir, board_has_index, board_index_text, task_id, BOARD_STATES};
use super::text::{strip_comment, unquote};
use super::Build;

/// Modules from code-graph.json (best effort, absence is fine).
pub(super) fn collect_modules(b: &mut Build) {
    if let Some(txt) = b.fx.text(&b.claude.join("state").join("code-graph.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&txt) {
            if let Some(mods) = v.get("modules").and_then(|m| m.as_object()) {
                for (name, info) in mods {
                    let mut meta = Map::new();
                    // code-graph.json stores files as a path array; a bare count
                    // is tolerated for forward compatibility
                    let files = info
                        .get("files")
                        .map(|x| x.as_array().map(|a| a.len() as i64).or_else(|| x.as_i64()).unwrap_or(0))
                        .unwrap_or(0);
                    meta.insert("files".into(), json!(files));
                    let owner = info.get("owner").and_then(|x| x.as_str()).unwrap_or("-");
                    meta.insert("owner".into(), json!(owner));
                    if owner != "-" && b.nodes.contains_key(&format!("agent:{owner}")) {
                        b.edges.push((
                            format!("agent:{owner}"),
                            format!("mod:{name}"),
                            "owns".into(),
                            0,
                        ));
                    }
                    b.nodes.insert(
                        format!("mod:{name}"),
                        json!({"id": format!("mod:{name}"), "type": "module",
                               "label": name, "disabled": false,
                               "meta": Value::Object(meta)}),
                    );
                    b.module_names.push(name.clone());
                }
            }
            if let Some(arr) = v.get("edges").and_then(|e| e.as_array()) {
                for e in arr {
                    let (from, to) = if let Some(pair) = e.as_array() {
                        (
                            pair.first().and_then(|x| x.as_str()),
                            pair.get(1).and_then(|x| x.as_str()),
                        )
                    } else {
                        (
                            e.get("from").and_then(|x| x.as_str()),
                            e.get("to").and_then(|x| x.as_str()),
                        )
                    };
                    if let (Some(f), Some(t)) = (from, to) {
                        if b.nodes.contains_key(&format!("mod:{f}"))
                            && b.nodes.contains_key(&format!("mod:{t}"))
                        {
                            let refs = e.get("refs").and_then(|x| x.as_i64()).unwrap_or(1);
                            b.edges.push((
                                format!("mod:{f}"),
                                format!("mod:{t}"),
                                "references".into(),
                                refs,
                            ));
                        }
                    }
                }
            }
        }
    }
}

/// Every TASK-*.md under docs/tasks/** is a node by contract, and so is every task on the
/// orchestrator-kit board.
pub(super) fn collect(b: &mut Build) {
    let mut task_files: Vec<(String, String)> = Vec::new();
    fn walk_tasks(fx: &super::Files, dir: &Path, out: &mut Vec<(String, String)>, root: &Path) {
        if let Some(listing) = fx.list(dir) {
            let mut entries: Vec<&super::files::Entry> = listing.iter().collect();
            entries.sort_by(|x, y| x.path.cmp(&y.path));
            for e in entries {
                let p = &e.path;
                if e.is_dir {
                    walk_tasks(fx, p, out, root);
                } else if let Some(name) = p.file_name().and_then(|x| x.to_str()) {
                    if name.starts_with("TASK-") && name.ends_with(".md") {
                        let stem = name.trim_end_matches(".md").to_string();
                        let relpath = p
                            .strip_prefix(root)
                            .map(|q| q.to_string_lossy().replace('\\', "/"))
                            .unwrap_or_default();
                        out.push((stem, relpath));
                    }
                }
            }
        }
    }
    let root = b.root;
    walk_tasks(b.fx, &root.join("docs").join("tasks"), &mut task_files, root);
    task_files.sort();
    // The orchestrator-kit board: <board>/{pending,active,completed,canceled}/
    // TASK-NNN[-slug].md plus a TASKS.md index, kept in step by task.sh. The
    // folder IS the state, so it stands in for a missing `status:`.
    let board = board_dir(root, b.settings.as_ref());
    let mut board_files: Vec<(String, String)> = Vec::new();
    if let Some(bd) = &board {
        if !bd.starts_with("docs/tasks") {
            walk_tasks(b.fx, &root.join(bd), &mut board_files, root);
            board_files.sort();
        }
    }
    let index = board.as_deref().map(|bd| board_index_text(&b.text(&root.join(bd).join("TASKS.md")))).unwrap_or_default();
    let mut indexed_seen: BTreeSet<String> = BTreeSet::new();
    let all_tasks: Vec<(String, String, bool)> = task_files
        .iter()
        .map(|(s, r)| (s.clone(), r.clone(), false))
        .chain(board_files.iter().map(|(s, r)| (s.clone(), r.clone(), true)))
        .collect();
    for (stem, relpath, on_board) in &all_tasks {
        let (body, fm) = b.frontmatter(&root.join(relpath));
        let mut fm = (*fm).clone();
        // task.sh writes `agent:` and `depends_on:` where the docs/tasks
        // templates write `owner:` and `deps:`; same fields, other spelling.
        for (canon, alias) in [("owner", "agent"), ("deps", "depends_on")] {
            if !fm.contains_key(canon) {
                if let Some(v) = fm.get(alias).cloned() {
                    fm.insert(canon.into(), v);
                }
            }
        }
        // The board fields, in the order the templates declare them. Everything
        // here is what makes a task row readable without opening the file.
        let mut meta = Map::new();
        for key in ["title", "status", "fr", "owner", "deps", "priority", "phase"] {
            if let Some(Value::String(v)) = fm.get(key) {
                let v = unquote(&strip_comment(v));
                // task.sh writes `-` for "none"; on its board that is no value at all
                if !v.is_empty() && (!*on_board || v != "-") {
                    meta.insert(key.to_string(), Value::String(v));
                }
            }
        }
        if *on_board {
            let folder = Path::new(relpath)
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_string();
            if BOARD_STATES.contains(&folder.as_str()) {
                if !meta.contains_key("status") {
                    meta.insert("status".into(), json!(folder));
                }
                // task.sh check, restated: folder, `status:` and the index row
                // must agree. Record what disagrees rather than pick a winner.
                let mut drift: Vec<String> = Vec::new();
                if let Some(s) = meta.get("status").and_then(|v| v.as_str()) {
                    if s != folder {
                        drift.push(format!("status: {s} but the file is in {folder}/"));
                    }
                }
                let id = task_id(stem);
                match index.get(&id) {
                    Some(row) if row.state != folder => {
                        drift.push(format!("TASKS.md says {} but the file is in {folder}/", row.state))
                    }
                    Some(_) => {}
                    None if board_has_index(root, board.as_deref()) => {
                        drift.push("no row in TASKS.md".into())
                    }
                    None => {}
                }
                indexed_seen.insert(id);
                if !drift.is_empty() {
                    meta.insert("drift".into(), json!(drift));
                }
            }
            for key in ["mission", "attempts"] {
                if let Some(Value::String(v)) = fm.get(key) {
                    let v = unquote(&strip_comment(v));
                    if !v.is_empty() && v != "-" {
                        meta.insert(key.to_string(), Value::String(v));
                    }
                }
            }
            if let Some(bd) = &board {
                meta.insert("board".into(), json!(bd));
            }
        }
        let mut node = Map::new();
        node.insert("id".into(), json!(format!("task:{stem}")));
        node.insert("type".into(), json!("task"));
        node.insert("label".into(), json!(stem));
        node.insert("disabled".into(), json!(false));
        node.insert("file".into(), json!(relpath));
        if !meta.is_empty() {
            node.insert("meta".into(), Value::Object(meta));
        }
        b.nodes.insert(format!("task:{stem}"), Value::Object(node));
        // agent -owns-> task, the same edge type an agent uses for a module.
        // Emitted only when the named seat exists: a task owned by a retired
        // agent would otherwise anchor to nothing. (Contrast `runs`, which is
        // deliberately allowed to dangle because a command naming a missing
        // script is itself the finding.)
        if let Some(Value::String(owner)) = fm.get("owner") {
            let owner = unquote(&strip_comment(owner));
            // Real boards co-own a task as "frontend-ui-dev+platform-dev", so
            // each named seat gets its own edge. Dropping the pair entirely
            // would leave a task that HAS owners looking unowned.
            for one in owner.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                if b.agent_names.iter().any(|a| a == one) {
                    b.edges.push((
                        format!("agent:{one}"),
                        format!("task:{stem}"),
                        "owns".into(),
                        0,
                    ));
                }
            }
        }
        if !b.module_names.is_empty() {
            for m in &b.module_names {
                if body.contains(m.as_str()) {
                    b.edges.push((format!("task:{stem}"), format!("mod:{m}"), "references".into(), 0));
                }
            }
        }
    }
    // A TASKS.md row whose file is in no state folder: the index promises work
    // the board cannot show. It still gets a node, so the gap is visible.
    for (id, row) in &index {
        if indexed_seen.contains(id) || b.nodes.contains_key(&format!("task:{id}")) {
            continue;
        }
        let mut meta = Map::new();
        for (k, v) in [("title", &row.title), ("owner", &row.owner), ("status", &row.state), ("deps", &row.deps)] {
            if !v.is_empty() {
                meta.insert(k.into(), json!(v));
            }
        }
        if let Some(bd) = &board {
            meta.insert("board".into(), json!(bd));
        }
        meta.insert("drift".into(), json!(["in TASKS.md but no file in any state folder"]));
        b.nodes.insert(
            format!("task:{id}"),
            json!({"id": format!("task:{id}"), "type": "task", "label": id,
                   "disabled": false, "meta": Value::Object(meta)}),
        );
        for one in row.owner.split('+').map(str::trim).filter(|s| !s.is_empty()) {
            if b.agent_names.iter().any(|a| a == one) {
                b.edges.push((format!("agent:{one}"), format!("task:{id}"), "owns".into(), 0));
            }
        }
    }
}
