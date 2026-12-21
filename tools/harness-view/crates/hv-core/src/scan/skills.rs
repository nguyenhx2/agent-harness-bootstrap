//! Skills: .claude/skills/<slug>/SKILL.md. A skill may ship its own agents and scripts, but
//! those are internal to the skill and are not roster seats, so they are meta rather than
//! harness nodes.

use serde_json::{json, Map, Value};
use std::path::Path;

use super::text::{description, skill_decl_value, slug_tokens};
use super::{rel, Build};

/// `dir.join(name).is_file()`, from the cached listing of `dir`. A name that differs only in
/// case (a case-insensitive disk answers yes for it) is left to the disk.
fn has_file(b: &Build, dir: &Path, name: &str) -> bool {
    let Some(listing) = b.fx.list(dir) else { return false };
    if listing.iter().any(|e| e.name.as_deref() == Some(name) && e.is_file) {
        return true;
    }
    if listing.iter().any(|e| e.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(name))) {
        return dir.join(name).is_file();
    }
    false
}

pub(super) fn collect(b: &mut Build) {
    let root = b.root;
    let skills_dir = b.claude.join("skills");
    if let Some(listing) = b.fx.list(&skills_dir) {
        let mut dirs: Vec<&super::files::Entry> = listing.iter().collect();
        dirs.sort_by(|x, y| x.path.cmp(&y.path));
        for e in dirs {
            let sd = &e.path;
            let sm = sd.join("SKILL.md");
            if !e.is_dir || !has_file(b, sd, "SKILL.md") {
                continue;
            }
            let name = match sd.file_name().and_then(|x| x.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            let mut meta = Map::new();
            if let Some(d) = description(&b.frontmatter(&sm).1) {
                meta.insert("description".into(), Value::String(d));
            }
            for extra in ["agents", "scripts"] {
                let n = b.fx.list(&sd.join(extra)).map(|l| l.len()).unwrap_or(0);
                if n > 0 {
                    meta.insert(format!("own_{extra}"), json!(n as i64));
                }
            }
            b.nodes.insert(
                format!("skill:{name}"),
                json!({
                    "id": format!("skill:{name}"),
                    "type": "skill",
                    "label": name,
                    "file": rel(root, &format!(".claude/skills/{name}/SKILL.md")),
                    "disabled": false,
                    "meta": Value::Object(meta),
                }),
            );
            b.skill_names.insert(name);
        }
    }
    // Only installed skills get an edge; a wire to a node that does not exist
    // would dangle in every viewer. The assessment reports a seat that declares
    // an uninstalled skill, reading the seat files directly.
    for (dir_tail, _dis) in [(".claude/agents", false), (".claude/disabled/agents", true)] {
        for name in b.md_stems(&root.join(dir_tail)) {
            let text = b.text(&root.join(dir_tail).join(format!("{name}.md")));
            for line in text.lines() {
                if let Some(val) = skill_decl_value(line) {
                    for tok in slug_tokens(val) {
                        if b.skill_names.contains(&tok) {
                            b.edges.push((
                                format!("agent:{name}"),
                                format!("skill:{tok}"),
                                "uses".into(),
                                0,
                            ));
                        }
                    }
                }
            }
        }
    }
}
