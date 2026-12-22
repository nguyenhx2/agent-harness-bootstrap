//! Rules and commands (the active tree plus the disabled/ quarantine tree), review checklists
//! and scripts.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

use super::text::{as_list, description};
use super::{rel, Build};

/// Rules and commands. `gating_rules`: unconditional rules in the ACTIVE tree - only these emit
/// gates edges (`!disabled && !scoped`). Same for `active_commands` and
/// their invokes edges.
pub(super) fn collect(b: &mut Build) {
    for (kind, sub, prefix) in [("rule", "rules", "rule"), ("command", "commands", "cmd")] {
        for (dir_tail, dir_disabled) in [(format!(".claude/{sub}"), false), (format!(".claude/disabled/{sub}"), true)] {
            for name in b.md_stems(&b.root.join(&dir_tail)) {
                let file = format!("{dir_tail}/{name}.md");
                let id = format!("{prefix}:{name}");
                let label = if kind == "command" { format!("/{name}") } else { name.clone() };
                // disabled.json ORs into the flag for rules (and hooks); commands follow the
                // directory only
                let disabled = dir_disabled || (kind == "rule" && b.listed.contains(&format!("rule/{name}")));
                let mut node = Map::new();
                node.insert("id".into(), json!(id));
                node.insert("type".into(), json!(kind));
                node.insert("label".into(), json!(label));
                node.insert("file".into(), json!(rel(b.root, &file)));
                node.insert("disabled".into(), json!(disabled));
                let (_, fm_any) = b.frontmatter(&b.root.join(&file));
                if kind == "rule" {
                    let fm = fm_any;
                    let mut meta = Map::new();
                    let mut scoped = false;
                    match fm.get("paths") {
                        Some(v) => {
                            let mut paths = as_list(v);
                            paths.truncate(8);
                            scoped = !paths.is_empty();
                            meta.insert("scoped".into(), json!(scoped));
                            if scoped {
                                meta.insert("paths".into(), Value::Array(paths.into_iter().map(Value::String).collect()));
                            }
                        }
                        None => {
                            meta.insert("scoped".into(), json!(false));
                        }
                    }
                    if let Some(d) = description(&fm) {
                        meta.insert("description".into(), Value::String(d));
                    }
                    node.insert("meta".into(), Value::Object(meta));
                    if !dir_disabled && !scoped {
                        b.gating_rules.push(id.clone());
                    }
                } else {
                    if let Some(d) = description(&fm_any) {
                        let mut meta = Map::new();
                        meta.insert("description".into(), Value::String(d));
                        node.insert("meta".into(), Value::Object(meta));
                    }
                    if !dir_disabled {
                        b.active_commands.push(id.clone());
                    }
                }
                b.nodes.insert(id, Value::Object(node));
            }
        }
    }
}

/// Every checklist under .claude/review/. Not a rule: Claude Code loads none of them into a
/// session, they have no `paths:` and constrain no seat, so they carry no `scoped`, emit no
/// `gates` edge and stay out of the rule counts. A seat that reads one names its path, which is
/// where its edges come from. The toggle has no kind for them, so `disabled` is always false.
pub(super) fn collect_reviews(b: &mut Build) {
    for name in b.md_stems(&b.claude.join("review")) {
        let file = format!(".claude/review/{name}.md");
        let id = format!("review:{name}");
        let mut node = json!({"id": id, "type": "review", "label": name, "disabled": false,
                              "file": rel(b.root, &file)});
        if let Some(d) = description(&b.frontmatter(&b.root.join(&file)).1) {
            node["meta"] = json!({"description": d});
        }
        b.nodes.insert(id, node);
    }
}

/// Every .py, .sh and .ps1 under .claude/scripts/. One node per name; when two flavors share a
/// name the .py wins, then the .sh.
pub(super) fn collect_scripts(b: &mut Build) {
    let Some(listing) = b.fx.list(&b.claude.join("scripts")) else { return };
    let mut files: Vec<String> = listing.iter().filter(|e| e.is_file).filter_map(|e| e.name.clone()).collect();
    files.sort();
    let mut by_stem: BTreeMap<String, String> = BTreeMap::new();
    for ext in ["py", "sh", "ps1"] {
        for f in &files {
            if let Some(stem) = f.strip_suffix(&format!(".{ext}")) {
                if !stem.is_empty() {
                    by_stem.entry(stem.to_string()).or_insert_with(|| f.clone());
                }
            }
        }
    }
    for (name, fname) in by_stem {
        b.nodes.insert(
            format!("script:{name}"),
            json!({"id": format!("script:{name}"), "type": "script",
                   "label": fname, "disabled": false,
                   "file": rel(b.root, &format!(".claude/scripts/{fname}"))}),
        );
    }
}
