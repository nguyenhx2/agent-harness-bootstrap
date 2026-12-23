//! `harness-bootstrap/assets/tools.json`: which AI tool reads which file, with the page each fact
//! was read from. `scripts/check_tools_table.py` holds its shape and its agreement with the
//! porter, so the code here only reads it.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const TABLE: &str = include_str!("../../../../../../harness-bootstrap/assets/tools.json");

#[derive(Debug, Deserialize)]
pub struct Table {
    pub version: u32,
    /// The parts of a harness, in the order they are shown.
    pub parts: Vec<String>,
    pub tools: Vec<Tool>,
    pub losses: BTreeMap<String, Text>,
    pub machine: BTreeMap<String, Text>,
    pub warnings: BTreeMap<String, Text>,
}

#[derive(Debug, Deserialize)]
pub struct Text {
    pub en: String,
    pub ja: String,
}

#[derive(Debug, Deserialize)]
pub struct Tool {
    pub id: String,
    pub name: String,
    /// What a repository may call it, in lower case.
    pub called: Vec<String>,
    pub docs: String,
    /// The day the pages were read.
    pub read: String,
    /// The tool's version on that day; None when its pages name none.
    pub version: Option<String>,
    /// What each machine needs besides the files: ids into `Table::machine`.
    pub machine: Vec<String>,
    pub parts: BTreeMap<String, Rule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The tool reads the harness's own file.
    Native,
    /// It does under a condition outside the repository.
    NativeIf,
    /// `port.py` writes it.
    Generated,
    /// The tool has a place of its own, and nothing here writes it.
    Own,
    /// The pages read name no place.
    None,
}

/// How one tool gets one part. A path may hold `*` inside a name, `**` for any folders, and
/// `#key` for a key inside a JSON or TOML file.
#[derive(Debug, Deserialize)]
pub struct Rule {
    pub kind: Kind,
    pub source: String,
    /// False: the page does not say.
    pub stated: bool,
    pub quote: Option<String>,
    pub loss: Option<String>,
    pub condition: Option<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    /// Read only when none of `paths` exists.
    #[serde(default)]
    pub fallback: Vec<String>,
    /// The file may take another one in with `@path`.
    #[serde(default)]
    pub imports: bool,
    /// Read in place of `paths` when it exists.
    pub overridden_by: Option<String>,
    /// A setting that replaces `paths`.
    pub names_from: Option<String>,
    pub max_bytes: Option<u64>,
    /// A setting that replaces `max_bytes`.
    pub max_bytes_key: Option<String>,
    /// The values of `trigger:` without which the tool drops a rule.
    #[serde(default)]
    pub triggers: Vec<String>,
    pub each_max_bytes: Option<u64>,
    /// What `port.py` writes: these files, and one `to` per file that matches `each`.
    #[serde(default)]
    pub files: Vec<String>,
    pub each: Option<String>,
    pub to: Option<String>,
    /// The guards of which the harness has to have one before the porter writes `files`.
    #[serde(default)]
    pub needs: Vec<String>,
    /// A second way to get the part, under a condition.
    pub also: Option<Also>,
    pub off: Option<Off>,
}

#[derive(Debug, Deserialize)]
pub struct Also {
    pub paths: Vec<String>,
    pub condition: String,
    pub source: String,
    pub quote: String,
    pub off: Option<Off>,
}

/// A setting in the repository that, when false, switches the way off.
#[derive(Debug, Deserialize)]
pub struct Off {
    pub file: String,
    pub key: String,
}

impl Rule {
    /// Every path of the repository this rule looks at, without `#key`.
    fn all_paths(&self) -> impl Iterator<Item = &str> {
        let lists = self.paths.iter().chain(&self.fallback).chain(&self.files).chain(self.also.iter().flat_map(|a| &a.paths));
        let ones = [&self.overridden_by, &self.names_from, &self.max_bytes_key, &self.each].into_iter().flatten();
        let off = self.off.iter().chain(self.also.iter().filter_map(|a| a.off.as_ref())).map(|o| &o.file);
        lists.chain(ones).chain(off).map(|p| split_key(p).0)
    }
}

pub fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    // The file is compiled in, and the first test of this module parses it.
    T.get_or_init(|| serde_json::from_str(TABLE).expect("tools.json is part of the program"))
}

/// The files the detection reads apart from `.claude/`, `docs/` and the root contract, which the
/// scanner reads as well.
fn watched() -> &'static [&'static str] {
    static W: OnceLock<Vec<&'static str>> = OnceLock::new();
    W.get_or_init(|| {
        let all = table().tools.iter().flat_map(|t| t.parts.values()).flat_map(Rule::all_paths);
        let mut v: Vec<&str> = all.filter(|p| !p.starts_with(".claude/")).collect();
        v.sort_unstable();
        v.dedup();
        v
    })
}

/// Can a change of `rel` change a report? True for a file of the table and for a folder on the
/// way to one.
pub fn is_input(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    watched().iter().any(|p| on_the_way(&p.split('/').collect::<Vec<_>>(), &parts))
}

/// The folders to watch, and whether with everything below them. The root is watched anyway.
pub fn watch_dirs() -> Vec<(String, bool)> {
    let mut out: BTreeMap<String, bool> = BTreeMap::new();
    for p in watched() {
        let base: Vec<&str> = p.split('/').take_while(|s| !s.contains('*')).collect();
        let glob = p.contains('*');
        let dir = if glob { &base[..] } else { &base[..base.len() - 1] };
        if !dir.is_empty() {
            *out.entry(dir.join("/")).or_default() |= glob;
        }
    }
    out.into_iter().collect()
}

pub(super) fn split_key(p: &str) -> (&str, Option<&str>) {
    p.split_once('#').map_or((p, None), |(f, k)| (f, Some(k)))
}

/// Does the porter write `path` for `tool`, by the table?
pub(super) fn writes(tool: &Tool, path: &str) -> bool {
    tool.parts.values().filter(|r| r.kind == Kind::Generated).any(|r| {
        let to = r.to.as_ref().map(|t| t.replace("{stem}", "*"));
        let same = |p: &str| p.split('/').count() == path.split('/').count() && p.split('/').zip(path.split('/')).all(|(a, b)| segment(a, b));
        r.files.iter().any(|f| f == path) || to.is_some_and(|t| same(&t))
    })
}

/// One segment against a pattern with any number of `*`.
pub(super) fn segment(pattern: &str, name: &str) -> bool {
    let Some((head, rest)) = pattern.split_once('*') else { return pattern == name };
    let Some(name) = name.strip_prefix(head) else { return false };
    (0..=name.len()).filter(|i| name.is_char_boundary(*i)).any(|i| segment(rest, &name[i..]))
}

fn on_the_way(pattern: &[&str], path: &[&str]) -> bool {
    match (pattern.first(), path.first()) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(&"**"), Some(_)) => on_the_way(&pattern[1..], path) || on_the_way(pattern, &path[1..]),
        (Some(p), Some(n)) => segment(p, n) && on_the_way(&pattern[1..], &path[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_parses_and_every_id_in_it_resolves() {
        let t = table();
        assert_eq!(t.parts.len(), 7);
        for tool in &t.tools {
            assert_eq!(tool.parts.len(), t.parts.len(), "{}", tool.id);
            for m in &tool.machine {
                assert!(t.machine.contains_key(m), "{m}");
            }
            for r in tool.parts.values() {
                assert!(r.loss.iter().all(|l| t.losses.contains_key(l)), "{:?}", r.loss);
                let conditions = r.condition.iter().chain(r.also.iter().map(|a| &a.condition));
                assert!(conditions.into_iter().all(|c| t.machine.contains_key(c)));
            }
        }
    }

    #[test]
    fn a_path_of_the_table_and_the_folders_on_its_way_are_inputs() {
        for p in [
            ".codex", ".codex/hooks.json", ".codex/config.toml", ".codex/agents", ".codex/agents/dev.toml", "opencode.json",
            ".agents/skills/notes", ".agents/skills/notes/SKILL.md", ".agents/hooks.json", "AGENTS.override.md",
            ".opencode/agents/team/reviewer.md", ".github", ".github/instructions/web/a.instructions.md", ".cursor/hooks/cursor-adapter.py",
        ] {
            assert!(is_input(p), "{p}");
        }
        for p in [
            ".codex/log.txt", ".github/workflows", ".github/workflows/ci.yml", ".agents/plugins", ".agents/skills/notes/data.csv",
            "src/main.rs", "README.md", ".opencode/node_modules", ".codex/agents/dev.md", "package.json",
        ] {
            assert!(!is_input(p), "{p}");
        }
        let dirs = watch_dirs();
        assert!(dirs.contains(&(".codex".into(), false)) && dirs.contains(&(".codex/agents".into(), true)), "{dirs:?}");
        // Neither the whole of .github nor .opencode, where packages are installed.
        assert!(!dirs.contains(&(".github".into(), true)) && !dirs.contains(&(".opencode".into(), true)), "{dirs:?}");
    }

    #[test]
    fn a_star_stays_inside_one_name() {
        assert!(segment("*.instructions.md", "web.instructions.md") && segment("a*b*c", "axxbyyc") && segment("*", ""));
        assert!(!segment("*.md", "a.mdc") && !segment("SKILL.md", "skill.md") && !segment("a*b", "ab2"));
        assert!(segment("*.md", "\u{8a2d}\u{8a08}.md"));
    }
}
