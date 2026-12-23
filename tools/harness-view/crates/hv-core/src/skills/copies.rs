//! Copies of one skill that compete (#114): which tool loads which copy, what its documentation says
//! happens when there are two, and which copies the clean-up proposes to move away.
//!
//! What a tool loads is taken from its documentation (`RULES`, each with the page and the words it
//! rests on, as in `harness-bootstrap/assets/tools.json`). Where the documentation names no winner,
//! none is named here either.
//!
//! **A copy is proposed for removal only when all of this holds** (`advise`): it is for all folders,
//! the app may write it, nothing in it was changed by the user as far as the app can prove, no other
//! copy is a link to it, and every tool that reads it still reads another copy that stays and is not
//! older. Everything else is listed with the reason why it stays.

use super::{display_name, key, linked_below, load_record, places, sha, version_of, Homes, Install, Inventory, ReadOnly, Scope, Tool};
use crate::i18n::{tr, trf};
use crate::update::manifest::is_newer;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What a tool does with a skill it finds twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Twice {
    /// The copy for all folders is used and the one in the folder is not.
    UserWins,
    /// Both are kept and both can be offered.
    BothStay,
    /// The pages read do not say.
    NotStated,
}

/// What a tool's documentation says, and where.
pub struct Rule {
    pub tool: Tool,
    pub twice: Twice,
    pub source: &'static str,
    pub quote: &'static str,
}

/// Read on 2026-12-23. What Claude Code does was also tried with version 2.1.356 in an empty home,
/// with a plugin that was turned on, turned off, and in no settings file.
pub const RULES: [Rule; 3] = [
    Rule {
        tool: Tool::ClaudeCode,
        twice: Twice::UserWins,
        source: "https://code.claude.com/docs/en/skills",
        quote: "Enterprise over personal, and personal over project.",
    },
    Rule {
        tool: Tool::Codex,
        twice: Twice::BothStay,
        source: "https://learn.chatgpt.com/docs/build-skills",
        quote: "If two skills share the same `name`, Codex doesn't merge them; both can appear in skill selectors.",
    },
    // It says what is read and not which of two is used.
    Rule {
        tool: Tool::Cursor,
        twice: Twice::NotStated,
        source: "https://docs.grok.com/build/agents-window/skills",
        quote: "also loads skills from Claude and Codex directories: `.claude/skills/`, `.codex/skills/`, `~/.claude/skills/`, and `~/.codex/skills/`.",
    },
];

/// A plugin's skill beside any other: "Both load, because plugin skills are namespaced as
/// `/plugin-name:skill-name`" (code.claude.com/docs/en/skills). For Codex no page says it.
const PLUGIN_BESIDE: Tool = Tool::ClaudeCode;

/// A skill folder with a `.claude-plugin/plugin.json` is also a plugin, with the skill's commands.
/// Beside an installed plugin of the same name the skill still loads and that part of it does not:
/// "An installed marketplace plugin. A skills-directory plugin of the same name gets the same `Not
/// loaded` row, naming the installed plugin". The page speaks of enabled plugins; 2.1.356 does the
/// same for one that is turned off, and loads the folder's commands again once it is uninstalled.
pub const NAME_TAKEN: &str = "https://code.claude.com/docs/en/plugins/loading#name-conflicts";

/// A copy in a skills folder whose commands are not loaded, because an installed plugin has its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Taken {
    /// `<plugin>@<marketplace>`.
    pub by: String,
    /// The plugin is on: its own commands are there instead. Off: there are none at all.
    pub on: bool,
    pub command: String,
}

pub fn rule(tool: Tool) -> &'static Rule {
    RULES.iter().find(|r| r.tool == tool).expect("every tool has a rule")
}

/// How sure it is that a tool loads a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loads {
    No,
    /// Through a setting that can be off, from a folder the documentation no longer names, or from a
    /// plugin whose records could not be read.
    Maybe,
    Yes,
}

/// A plugin copy, as the tool's own records have it.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginUse {
    /// `<plugin>@<marketplace>`, empty when no record names it.
    pub id: String,
    /// "user", "project", "local" or "managed".
    pub scope: String,
    pub loads: Loads,
}

/// One copy, with what the disk says of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub install: Install,
    /// Every tool that is on this computer and reads this copy.
    pub readers: Vec<(Tool, Loads)>,
    pub plugin: Option<PluginUse>,
    /// Another copy is a link to this folder, or to one above it.
    pub linked_from: Option<PathBuf>,
    pub taken: Option<Taken>,
}

/// A tool that loads one skill from more than one place.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub tool: Tool,
    pub skill: String,
    /// The folders, in the order of the list.
    pub copies: Vec<PathBuf>,
    /// The newest version of them, unless none is known or all are the same.
    pub newest: Option<String>,
    /// The copy the documentation names as the one that is used. `None` where it names none.
    pub used: Option<PathBuf>,
    /// The used copy, or one that is loaded beside others, is older than the newest.
    pub old: bool,
}

/// Whether a folder holds something the user changed.
#[derive(Debug, Clone, PartialEq)]
pub enum Own {
    /// Every file is as it was published or as the app wrote it.
    No,
    /// These files are not.
    Yes(Vec<String>),
    /// It could not be found out; the text says why.
    Unknown(String),
}

/// What the clean-up says of one copy.
#[derive(Debug, Clone, PartialEq)]
pub struct Advice {
    pub dir: PathBuf,
    pub skill: String,
    pub version: Option<String>,
    pub tool: Tool,
    pub scope: Scope,
    pub reason: String,
    /// The app proposes to move it away.
    pub propose: bool,
    /// The user may choose to move it away.
    pub may_remove: bool,
    /// The tool's own command for a plugin copy, empty for none.
    pub command: String,
    /// The files the user changed.
    pub changed: Vec<String>,
}

fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// The tools that are on this computer: only what one of these loads is a conflict.
fn present(homes: &Homes) -> Vec<Tool> {
    let homes = [(Tool::ClaudeCode, homes.claude.clone()), (Tool::Codex, homes.codex.clone()), (Tool::Cursor, homes.user.join(".cursor"))];
    homes.into_iter().filter(|(_, d)| d.is_dir()).map(|(t, _)| t).collect()
}

/// Which tools read the skills folder `parent`.
fn readers_of(homes: &Homes, root: Option<&Path>, parent: &Path) -> Vec<(Tool, Loads)> {
    let mut out: Vec<(Tool, Loads)> = Vec::new();
    let mut add = |tool, dir: PathBuf, loads| {
        if dir == parent && !out.iter().any(|(t, _)| *t == tool) {
            out.push((tool, loads));
        }
    };
    add(Tool::ClaudeCode, homes.claude.join("skills"), Loads::Yes);
    add(Tool::Codex, homes.user.join(".agents/skills"), Loads::Yes);
    // Codex's page names `$HOME/.agents/skills` and no longer this one.
    add(Tool::Codex, homes.codex.join("skills"), Loads::Maybe);
    for (base, sub, loads) in [(".cursor", "skills", Loads::Yes), (".agents", "skills", Loads::Yes), (".claude", "skills", Loads::Maybe), (".codex", "skills", Loads::Maybe)] {
        // The folders of Claude and Codex only while Cursor's setting for third-party skills is on.
        for top in [Some(homes.user.as_path()), root].into_iter().flatten() {
            add(Tool::Cursor, top.join(base).join(sub), loads);
        }
    }
    if let Some(r) = root {
        add(Tool::ClaudeCode, r.join(".claude/skills"), Loads::Yes);
        add(Tool::Codex, r.join(".agents/skills"), Loads::Yes);
    }
    out
}

/// One install: the id, the scope, the folder, and the project it is for.
type Recorded = (String, String, PathBuf, Option<PathBuf>);

/// Claude Code's records of its plugins. Its page: "`installed_plugins.json` records each install
/// with its `scope`, `installPath`, and `version`" and "Plugins load at session start from
/// `installed_plugins.json` and the cache". A version in the cache that no install names is an old one
/// it has not deleted yet.
struct Records {
    installs: Option<Vec<Recorded>>,
    /// What the settings files say of a plugin, on or off. One that none names is on by the page
    /// ("Defaults to `true`") and was off when it was tried, so nothing is claimed of it.
    on: BTreeMap<String, bool>,
}

/// The name in a plugin's manifest, which is what Claude Code compares.
fn manifest_name(plugin: &Path) -> Option<String> {
    let v = json(&plugin.join(".claude-plugin/plugin.json"))?;
    v.get("name")?.as_str().map(str::to_string)
}

fn json(p: &Path) -> Option<serde_json::Value> {
    crate::store::read_json(p)
}

impl Records {
    fn read(homes: &Homes, root: Option<&Path>) -> Records {
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|s| s.as_str()).map(str::to_string);
        let installs = json(&homes.claude.join("plugins/installed_plugins.json")).and_then(|v| {
            let mut out = Vec::new();
            for (id, entry) in v.get("plugins")?.as_object()? {
                // One install, or a list of one per scope.
                let one = std::slice::from_ref(entry);
                for i in entry.as_array().map_or(one, |a| a.as_slice()) {
                    if let Some(path) = text(i, "installPath") {
                        let scope = text(i, "scope").unwrap_or_else(|| "user".into());
                        out.push((id.clone(), scope, real(Path::new(&path)), text(i, "projectPath").map(PathBuf::from)));
                    }
                }
            }
            Some(out)
        });
        // From the lowest precedence to the highest: the last one that names a plugin decides.
        let mut on: BTreeMap<String, bool> = BTreeMap::new();
        let project = root.map(|r| r.join(".claude"));
        let files = [Some(homes.claude.join("settings.json")), project.as_ref().map(|p| p.join("settings.json")), project.as_ref().map(|p| p.join("settings.local.json"))];
        for v in files.into_iter().flatten().filter_map(|f| json(&f)) {
            for (id, b) in v.get("enabledPlugins").and_then(|e| e.as_object()).into_iter().flatten() {
                if let Some(b) = b.as_bool() {
                    on.insert(id.clone(), b);
                }
            }
        }
        Records { installs, on }
    }

    /// An install counts for the folder that is open: one of a project only in that project.
    fn applies(scope: &str, project: &Option<PathBuf>, root: Option<&Path>) -> bool {
        !matches!(scope, "project" | "local") || root.is_some_and(|r| project.as_ref().is_some_and(|p| real(p) == real(r)))
    }

    /// The installed plugin that keeps the commands of the skill folder `dir` from loading.
    fn taken(&self, dir: &Path, root: Option<&Path>) -> Option<Taken> {
        // A skill that brings nothing else loses nothing.
        if !["commands", "agents", "hooks"].iter().any(|d| dir.join(d).is_dir()) {
            return None;
        }
        let name = manifest_name(dir)?;
        self.installs.iter().flatten().find_map(|(id, scope, path, project)| {
            let on = *self.on.get(id)?;
            let its = manifest_name(path).or_else(|| id.split('@').next().map(str::to_string));
            (its.as_ref() == Some(&name) && Records::applies(scope, project, root)).then(|| Taken {
                by: id.clone(),
                on,
                command: uninstall_command(Tool::ClaudeCode, &PluginUse { id: id.clone(), scope: scope.clone(), loads: Loads::No }),
            })
        })
    }

    fn of(&self, copy: &Path, root: Option<&Path>) -> PluginUse {
        let Some(installs) = &self.installs else { return PluginUse { id: String::new(), scope: String::new(), loads: Loads::Maybe } };
        let copy = real(copy);
        let mut found: Option<PluginUse> = None;
        for (id, scope, _, project) in installs.iter().filter(|(_, _, path, _)| copy.starts_with(path)) {
            let loads = match self.on.get(id) {
                Some(true) if Records::applies(scope, project, root) => Loads::Yes,
                None if Records::applies(scope, project, root) => Loads::Maybe,
                _ => Loads::No,
            };
            if found.as_ref().is_none_or(|f| f.loads < loads) {
                found = Some(PluginUse { id: id.clone(), scope: scope.clone(), loads });
            }
        }
        found.unwrap_or(PluginUse { id: String::new(), scope: String::new(), loads: Loads::No })
    }
}

/// Look at every copy of the list: who reads it, and whether another one is a link to it.
pub fn look(homes: &Homes, root: Option<&Path>, inv: &Inventory) -> Vec<Seen> {
    let here = present(homes);
    let records = Records::read(homes, root);
    let reals: Vec<PathBuf> = inv.installs.iter().map(|i| real(&i.path)).collect();
    let mut out: Vec<Seen> = Vec::new();
    for (n, i) in inv.installs.iter().enumerate() {
        // The user's home opened as a folder lists the same place twice.
        if out.iter().any(|s| s.install.path == i.path) {
            continue;
        }
        let plugin = (i.scope == Scope::Plugin).then(|| match i.tool {
            Tool::ClaudeCode => records.of(&i.path, root),
            _ => PluginUse { id: String::new(), scope: String::new(), loads: Loads::Maybe },
        });
        let mut readers = match &plugin {
            Some(p) => vec![(i.tool, p.loads)],
            None => i.path.parent().map(|d| readers_of(homes, root, d)).unwrap_or_default(),
        };
        readers.retain(|(t, l)| here.contains(t) && *l != Loads::No);
        let linked_from = (0..reals.len())
            .filter(|m| *m != n && inv.installs[*m].path != i.path)
            .find(|m| inv.installs[*m].read_only == Some(ReadOnly::Linked) && reals[*m].starts_with(&reals[n]))
            .map(|m| inv.installs[m].path.clone());
        let claude = readers.iter().any(|(t, _)| *t == Tool::ClaudeCode);
        let taken = if claude && plugin.is_none() { records.taken(&i.path, root) } else { None };
        out.push(Seen { install: i.clone(), readers, plugin, linked_from, taken });
    }
    out
}

fn newer(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => is_newer(a, b),
        _ => false,
    }
}

/// Every tool that loads one skill from more than one place.
pub fn conflicts(seen: &[Seen]) -> Vec<Conflict> {
    let mut out = Vec::new();
    for skill in super::SKILLS {
        for tool in [Tool::ClaudeCode, Tool::Codex, Tool::Cursor] {
            let of: Vec<&Seen> = seen.iter().filter(|s| s.install.skill == skill && s.readers.iter().any(|(t, _)| *t == tool)).collect();
            if of.len() < 2 {
                continue;
            }
            let version = |s: &&Seen| s.install.version.clone();
            let newest = of.iter().filter_map(version).reduce(|a, b| if is_newer(&b, &a) { b } else { a });
            let newest = newest.filter(|n| of.iter().any(|s| s.install.version.as_ref() != Some(n)));
            let folder = |scope| of.iter().find(|s| s.install.scope == scope);
            // Said only where the page says it: with one in the folder and one for all folders.
            let used = match (rule(tool).twice, folder(Scope::User), folder(Scope::Project)) {
                (Twice::UserWins, Some(u), Some(_)) => Some(*u),
                _ => None,
            };
            let old = |s: &Seen| newer(newest.as_deref(), s.install.version.as_deref());
            let any_old = match used {
                // The one in the folder is not used, so its age does no harm.
                Some(u) => old(u) || of.iter().any(|s| s.install.scope == Scope::Plugin && old(s)),
                None => of.iter().any(|s| old(s)),
            };
            out.push(Conflict {
                tool,
                skill: skill.to_string(),
                copies: of.iter().map(|s| s.install.path.clone()).collect(),
                newest,
                used: used.map(|u| u.install.path.clone()),
                old: any_old,
            });
        }
    }
    out
}

/// What the documentation says of this conflict, in words.
pub fn explain(c: &Conflict, seen: &[Seen]) -> String {
    let tool = c.tool.label();
    let at = |p: &PathBuf| seen.iter().find(|s| &s.install.path == p);
    let mut said = Vec::new();
    let plugins = c.copies.iter().filter_map(at).filter(|s| s.install.scope == Scope::Plugin).count();
    let folders = c.copies.len() - plugins;
    if c.used.is_some() {
        said.push(trf("{} uses the copy for all folders, and not the one in this folder.", &[&tool]));
    } else if folders > 1 || (plugins > 0 && c.tool != PLUGIN_BESIDE) {
        said.push(match rule(c.tool).twice {
            Twice::BothStay if plugins == 0 => trf("{} keeps both and can offer both.", &[&tool]),
            _ => trf("The documentation of {} does not say which one it uses.", &[&tool]),
        });
    }
    if plugins > 0 && c.tool == PLUGIN_BESIDE {
        said.push(trf("{} loads the copy of a plugin beside the others, under the plugin's name.", &[&tool]));
    }
    if let Some(t) = c.copies.iter().filter_map(at).find_map(|s| s.taken.as_ref()).filter(|t| c.tool == Tool::ClaudeCode && t.on) {
        said.push(trf("The extra commands of the copy in the skills folder are not loaded: the plugin {} has the same name.", &[&t.by]));
    }
    if let (Some(n), true) = (&c.newest, c.old) {
        said.push(trf("An older copy can be the one that is used. The newest is {}.", &[n]));
    }
    said.join(" ")
}

/// The files of a folder with their SHA-256, and its empty folders (`a/b/`, no hash). An error
/// for anything that is not a plain file or folder, or cannot be read: such a folder is never moved.
pub type Files = BTreeMap<String, String>;

pub fn files_of(dir: &Path) -> Result<Files, String> {
    let mut out = Files::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    let why = |p: &Path, e: std::io::Error| format!("{}: {e}", crate::paths::shown(p));
    while let Some((d, prefix)) = stack.pop() {
        let mut none = true;
        for e in std::fs::read_dir(&d).map_err(|e| why(&d, e))? {
            none = false;
            let e = e.map_err(|e| why(&d, e))?;
            let name = e.file_name().into_string().map_err(|_| trf("{} has a name the app cannot read.", &[&crate::paths::shown(&e.path())]))?;
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            let kind = e.file_type().map_err(|err| why(&e.path(), err))?;
            if kind.is_dir() {
                stack.push((e.path(), rel));
            } else if kind.is_file() {
                out.insert(rel, sha(&std::fs::read(e.path()).map_err(|err| why(&e.path(), err))?));
            } else {
                return Err(trf("{} is a link, and links are not followed.", &[&crate::paths::shown(&e.path())]));
            }
        }
        if none && !prefix.is_empty() {
            out.insert(format!("{prefix}/"), String::new());
        }
    }
    Ok(out)
}

/// Written by Python or the system when a skill is used or looked at, never by a person.
fn left_behind(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    matches!(name, ".DS_Store" | "Thumbs.db" | "desktop.ini") || (name.ends_with(".pyc") && rel.contains("__pycache__/"))
}

/// The bytes without the difference a checkout on Windows makes.
fn lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for (i, b) in bytes.iter().enumerate() {
        if *b != b'\r' || bytes.get(i + 1) != Some(&b'\n') {
            out.push(*b);
        }
    }
    out
}

/// The files of every release until this one was made, by `scripts/skill_hashes.py`: `@<skill>
/// <version>` for each release, then `<skill>/<path>` and the hash of every version of that file.
const RELEASED: &str = include_str!("released.txt");

/// The table knows every file of this version.
pub fn is_released(skill: &str, version: &str) -> bool {
    RELEASED.lines().any(|l| l.strip_prefix('@').and_then(|l| l.split_once(' ')) == Some((skill, version)))
}

/// What a release puts beside the skill's own files.
const ADDED: [&str; 3] = ["LICENSE.md", "NOTICE.md", "VERSION"];

/// Whether `dir` holds changes of the user. A file is not one when the app wrote it like this, when
/// any release had it like this at this path (an older install can hold files of several), or when it
/// is like that in `published`, the files of the copy's own version (`Err` says why there are none).
pub fn own_changes(dir: &Path, skill: &str, published: Result<&BTreeMap<String, Vec<u8>>, String>) -> Own {
    let files = match files_of(dir) {
        Ok(f) => f,
        Err(e) => return Own::Unknown(e),
    };
    let record = load_record();
    let ours = record.folders.get(&key(dir));
    let released: BTreeMap<&str, &str> = RELEASED.lines().filter_map(|l| l.strip_prefix(skill)?.strip_prefix('/')?.split_once('\t')).collect();
    let was_released = |rel: &str| {
        let hashes = released.get(rel)?;
        let have = sha(&lf(&std::fs::read(dir.join(rel)).ok()?));
        hashes.split(' ').any(|h| !h.is_empty() && have.starts_with(h)).then_some(())
    };
    let same = |rel: &str, have: &str| {
        ADDED.contains(&rel) || was_released(rel).is_some() || ours.and_then(|o| o.files.get(rel)).is_some_and(|h| h == have)
            || published.as_ref().is_ok_and(|p| {
                p.get(rel).is_some_and(|want| sha(want) == have || std::fs::read(dir.join(rel)).is_ok_and(|b| lf(&b) == lf(want)))
            })
    };
    let changed: Vec<String> = files.iter().filter(|(rel, have)| !rel.ends_with('/') && !left_behind(rel) && !same(rel, have)).map(|(rel, _)| rel.clone()).collect();
    match published {
        _ if changed.is_empty() => Own::No,
        // Nothing to compare with says nothing about who changed them.
        Err(why) if ours.is_none() && !version_of(dir).is_some_and(|v| is_released(skill, &v)) => Own::Unknown(why),
        _ => Own::Yes(changed),
    }
}

/// A plugin id goes into a command that people paste into a shell: plain names only.
fn plain_id(id: &str) -> bool {
    id.split('@').count() == 2 && id.split('@').all(|p| !p.is_empty() && !p.starts_with('-') && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)))
}

/// The tool's own command that removes a plugin copy; empty when there is none to give.
pub fn uninstall_command(tool: Tool, p: &PluginUse) -> String {
    match tool {
        // Codex removes a plugin in its plugin browser.
        Tool::Codex => "/plugins".into(),
        Tool::ClaudeCode if plain_id(&p.id) && matches!(p.scope.as_str(), "user" | "project" | "local") => {
            format!("claude plugin uninstall {} --scope {}", p.id, p.scope)
        }
        _ => String::new(),
    }
}

/// What to do with each copy that takes part in a conflict. `own` answers for a folder whether it
/// holds changes of the user.
pub fn advise(seen: &[Seen], own: &dyn Fn(&Path) -> Own) -> Vec<Advice> {
    let conflicts = conflicts(seen);
    let mut of: Vec<&Seen> = seen.iter().filter(|s| conflicts.iter().any(|c| c.copies.contains(&s.install.path))).collect();
    let mut stays: Vec<PathBuf> = seen.iter().map(|s| s.install.path.clone()).collect();
    let mut out: BTreeMap<PathBuf, Advice> = BTreeMap::new();
    // The oldest first, then the one that fewer tools read: what goes makes the next one stay.
    let order = |a: &&Seen, b: &&Seen| {
        let (va, vb) = (a.install.version.as_deref(), b.install.version.as_deref());
        let age = if newer(vb, va) { std::cmp::Ordering::Less } else if newer(va, vb) { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal };
        let sure = |s: &Seen| s.readers.iter().filter(|(_, l)| *l == Loads::Yes).count();
        age.then(sure(a).cmp(&sure(b))).then(a.readers.len().cmp(&b.readers.len()))
    };
    let shown = of.iter().map(|s| s.install.path.clone()).collect::<Vec<_>>();
    of.sort_by(order);
    for s in of {
        let i = &s.install;
        // The copy that stays for one of its tools, newer or as new, for the same folders.
        let cover = |tool: Tool| {
            seen.iter().find(|o| {
                o.install.path != i.path
                    && o.install.skill == i.skill
                    && stays.contains(&o.install.path)
                    && o.install.read_only != Some(ReadOnly::Linked)
                    && match o.install.scope {
                        Scope::User => true,
                        Scope::Plugin => o.plugin.as_ref().is_some_and(|p| matches!(p.scope.as_str(), "user" | "managed")),
                        Scope::Project => false,
                    }
                    && o.readers.contains(&(tool, Loads::Yes))
                    && i.version.is_some()
                    && (o.install.version == i.version || newer(o.install.version.as_deref(), i.version.as_deref()))
            })
        };
        let covers: Vec<Option<&Seen>> = s.readers.iter().map(|(t, _)| cover(*t)).collect();
        let newest = seen
            .iter()
            .filter(|o| o.install.skill == i.skill && o.install.scope != Scope::Project && o.readers.iter().any(|(t, _)| s.readers.iter().any(|(u, _)| t == u)))
            .find(|o| newer(o.install.version.as_deref(), i.version.as_deref()));
        let mut a = Advice {
            dir: i.path.clone(),
            skill: i.skill.clone(),
            version: i.version.clone(),
            tool: i.tool,
            scope: i.scope,
            reason: String::new(),
            propose: false,
            may_remove: false,
            command: String::new(),
            changed: Vec::new(),
        };
        if let Some(p) = &s.plugin {
            a.command = uninstall_command(i.tool, p);
            a.reason = match newest {
                Some(n) => trf("Older than the copy in {}. Only {} removes it, with everything else the plugin brings, its commands too.", &[&crate::paths::shown(&n.install.path), &i.tool.label()]),
                None => trf("It belongs to a plugin of {}, which updates and removes it.", &[&i.tool.label()]),
            };
        } else if i.read_only == Some(ReadOnly::Linked) {
            a.reason = tr("It is a link, or lies in a linked folder. Links are never followed, so it stays.");
        } else if let Some(from) = &s.linked_from {
            a.reason = trf("{} is a link to this folder and would lead nowhere without it.", &[&crate::paths::shown(from)]);
        } else {
            match own(&i.path) {
                Own::Yes(files) => {
                    a.reason = tr("It holds changes of your own, so it stays.");
                    a.changed = files;
                }
                Own::Unknown(why) => {
                    a.may_remove = files_of(&i.path).is_ok();
                    a.reason = trf("It may hold changes of your own: that could not be checked. {}", &[&why]);
                }
                Own::No => {
                    a.may_remove = true;
                    a.reason = if i.scope == Scope::Project {
                        tr("It goes with this folder, for everyone who works in it.")
                    } else if let (false, true) = (covers.is_empty(), covers.iter().all(Option::is_some)) {
                        a.propose = true;
                        stays.retain(|p| p != &i.path);
                        let by = covers[0].expect("covered");
                        let place = crate::paths::shown(&by.install.path);
                        if by.install.version == i.version {
                            trf("The same version stays in {}.", &[&place])
                        } else {
                            trf("Older than the copy that stays in {}.", &[&place])
                        }
                    } else if let Some(n) = newest {
                        let without: Vec<&str> = s.readers.iter().zip(&covers).filter(|(_, c)| c.is_none()).map(|((t, _), _)| t.label()).collect();
                        trf("There is a newer copy in {}, but {} may read only this one. Update it instead.", &[&crate::paths::shown(&n.install.path), &without.join(", ")])
                    } else {
                        trf("The copy to keep: no newer one of {} is loaded.", &[&display_name(&i.skill)])
                    };
                }
            }
        }
        out.insert(i.path.clone(), a);
    }
    shown.into_iter().filter_map(|p| out.remove(&p)).collect()
}

/// The place `dir` is the copy of `skill` in: one of the known skill folders and nothing else.
pub fn known_place(homes: &Homes, root: Option<&Path>, dir: &Path, skill: &str) -> Option<PathBuf> {
    let known = super::SKILLS.contains(&skill);
    places(homes, root).into_iter().filter(|p| known && p.scope != Scope::Plugin).find(|p| p.dir.join(skill) == dir).map(|p| p.client)
}

/// `dir` is a copy the app may move: in a known place, there, and not through a link.
pub fn movable(homes: &Homes, root: Option<&Path>, dir: &Path, skill: &str) -> bool {
    known_place(homes, root, dir, skill).is_some_and(|top| !linked_below(&top, dir)) && dir.join("SKILL.md").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::detect;
    use crate::testkit::Sandbox;

    fn homes(sb: &Sandbox) -> Homes {
        Homes { claude: sb.dir.join("user/.claude"), codex: sb.dir.join("user/.codex"), user: sb.dir.join("user") }
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    const HB: &str = "harness-bootstrap";

    fn skill(dir: PathBuf, v: &str) -> PathBuf {
        put(&dir.join("SKILL.md"), &format!("---\nname: x\nversion: {v}\n---\n"));
        dir
    }

    fn plugin(h: &Homes, v: &str) -> PathBuf {
        skill(h.claude.join(format!("plugins/cache/agent-harness-bootstrap/{HB}/{v}/skills/{HB}")), v)
    }

    fn installed(h: &Homes, v: &str, scope: &str, project: Option<&Path>) {
        let path = h.claude.join(format!("plugins/cache/agent-harness-bootstrap/{HB}/{v}"));
        let mut one = serde_json::json!({ "scope": scope, "installPath": path, "version": v });
        if let Some(p) = project {
            one["projectPath"] = serde_json::json!(p);
        }
        let all = serde_json::json!({ "version": 2, "plugins": { format!("{HB}@agent-harness-bootstrap"): [one] } });
        put(&h.claude.join("plugins/installed_plugins.json"), &all.to_string());
        turned(h, true);
    }

    fn turned(h: &Homes, on: bool) {
        put(&h.claude.join("settings.json"), &serde_json::json!({ "enabledPlugins": { format!("{HB}@agent-harness-bootstrap"): on } }).to_string());
    }

    fn clean(_: &Path) -> Own {
        Own::No
    }

    fn of<'a>(a: &'a [Advice], dir: &Path) -> &'a Advice {
        a.iter().find(|a| a.dir == dir).unwrap_or_else(|| panic!("nothing is said of {}", dir.display()))
    }

    /// The case the feature was asked for with: a plugin at 1.19.0, a folder copy at 2.0.0, a
    /// marketplace checkout that is only a source, and a third copy that is Codex's.
    #[test]
    fn the_case_it_was_built_for() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let folder = skill(h.claude.join("skills").join(HB), "2.0.0");
        let old = plugin(&h, "1.19.0");
        installed(&h, "1.19.0", "user", None);
        let source = skill(h.claude.join(format!("plugins/marketplaces/agent-harness-bootstrap/plugins/{HB}/skills/{HB}")), "1.22.1");
        let codex = skill(h.user.join(".agents/skills").join(HB), "1.22.0");
        std::fs::create_dir_all(&h.codex).unwrap();
        let inv = detect(&h, None);
        assert!(inv.installs.iter().all(|i| i.path != source), "the marketplace's source counts as a copy");
        let c = conflicts(&inv.seen);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!((c[0].tool, c[0].copies.clone(), c[0].newest.as_deref(), c[0].old), (Tool::ClaudeCode, vec![folder.clone(), old.clone()], Some("2.0.0"), true));
        // Both load, so no winner is named.
        assert_eq!(c[0].used, None);
        assert!(explain(&c[0], &inv.seen).contains("under the plugin's name"));
        let a = advise(&inv.seen, &clean);
        assert!(a.iter().all(|a| a.dir != codex), "the copy of Codex is called a duplicate");
        assert!(!of(&a, &folder).propose, "the newest copy is proposed for removal");
        let p = of(&a, &old);
        assert!(!p.propose && !p.may_remove, "the app would touch a plugin's files");
        assert_eq!(p.command, "claude plugin uninstall harness-bootstrap@agent-harness-bootstrap --scope user");
        // Cursor is here too: it reads both folders, and its documentation names no winner.
        std::fs::create_dir_all(h.user.join(".cursor")).unwrap();
        let inv = detect(&h, None);
        let c = conflicts(&inv.seen);
        let cursor = c.iter().find(|c| c.tool == Tool::Cursor).expect("Cursor reads two");
        assert_eq!((cursor.copies.len(), cursor.used.as_ref()), (2, None));
        assert!(explain(cursor, &inv.seen).contains("does not say"));
        // The one of Codex is the only one Codex reads: it stays, although it is older.
        assert!(advise(&inv.seen, &clean).iter().all(|a| !a.propose));
    }

    #[test]
    fn a_plugin_counts_only_when_its_records_say_it_is_loaded() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let root = sb.dir.join("repo");
        std::fs::create_dir_all(&root).unwrap();
        skill(h.claude.join("skills").join(HB), "2.0.0");
        plugin(&h, "1.18.0");
        plugin(&h, "1.19.0");
        let loaded = |root: Option<&Path>| {
            let seen = detect(&h, root).seen;
            let c = conflicts(&seen);
            c.first().map_or(Vec::new(), |c| c.copies.iter().filter(|p| p.starts_with(h.claude.join("plugins"))).filter_map(|p| version_of(p)).collect())
        };
        // No record can be read: both may be loaded, and it is not claimed that they are.
        assert_eq!(loaded(None), ["1.18.0", "1.19.0"]);
        assert!(detect(&h, None).seen.iter().filter_map(|s| s.plugin.as_ref()).all(|p| p.loads == Loads::Maybe));
        installed(&h, "1.19.0", "user", None);
        assert_eq!(loaded(None), ["1.19.0"], "an old version in the cache counts");
        std::fs::remove_file(h.claude.join("settings.json")).unwrap();
        assert!(detect(&h, None).seen.iter().any(|s| s.plugin.as_ref().is_some_and(|p| p.loads == Loads::Maybe)), "one that no settings file names is claimed to load");
        turned(&h, false);
        assert!(loaded(None).is_empty(), "a plugin that is turned off counts");
        put(&root.join(".claude/settings.json"), r#"{"enabledPlugins": {"harness-bootstrap@agent-harness-bootstrap": true}}"#);
        assert_eq!((loaded(None).len(), loaded(Some(&root)).len()), (0, 1));
        // Installed for one repository: not in another.
        installed(&h, "1.19.0", "project", Some(&root));
        assert_eq!((loaded(None).len(), loaded(Some(&sb.dir)).len(), loaded(Some(&root)).len()), (0, 0, 1));
    }

    #[test]
    fn a_copy_in_the_folder_beside_one_for_all_folders_is_explained_and_never_proposed() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let root = sb.dir.join("repo");
        let mine = skill(h.claude.join("skills").join(HB), "2.0.0");
        let team = skill(root.join(".claude/skills").join(HB), "1.0.0");
        let inv = detect(&h, Some(&root));
        let c = conflicts(&inv.seen);
        assert_eq!((c.len(), c[0].used.as_ref(), c[0].old), (1, Some(&mine), false), "the older one is not used, so it does no harm");
        assert!(explain(&c[0], &inv.seen).contains("copy for all folders"));
        let a = advise(&inv.seen, &clean);
        assert!(a.iter().all(|a| !a.propose), "{a:?}");
        assert!(of(&a, &team).may_remove && of(&a, &team).reason.contains("everyone"));
        // The other way round the old one is the one that is used.
        skill(mine.clone(), "1.0.0");
        skill(team.clone(), "2.0.0");
        let inv = detect(&h, Some(&root));
        assert!(conflicts(&inv.seen)[0].old);
        assert!(advise(&inv.seen, &clean).iter().all(|a| !a.propose), "the only copy for all other folders is proposed");
        // The user's home opened as a folder is one place, not two.
        assert!(conflicts(&detect(&h, Some(&h.user)).seen).is_empty());
    }

    #[test]
    fn a_copy_is_proposed_only_when_every_tool_that_reads_it_keeps_one() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let folder = skill(h.claude.join("skills").join(HB), "1.19.0");
        let by = plugin(&h, "2.0.0");
        installed(&h, "2.0.0", "user", None);
        let ask = |own: &dyn Fn(&Path) -> Own| advise(&detect(&h, None).seen, own);
        let a = ask(&clean);
        assert!(of(&a, &folder).propose && of(&a, &folder).reason.contains("Older"), "{a:?}");
        // The user's own changes, or what may be some: never proposed.
        let a = ask(&|_| Own::Yes(vec!["a.md".into()]));
        assert!(!of(&a, &folder).propose && !of(&a, &folder).may_remove && of(&a, &folder).changed == ["a.md"]);
        let a = ask(&|_| Own::Unknown("offline".into()));
        assert!(!of(&a, &folder).propose && of(&a, &folder).may_remove && of(&a, &folder).reason.contains("offline"));
        // Cursor reads the folder too, and would have nothing left.
        std::fs::create_dir_all(h.user.join(".cursor")).unwrap();
        assert!(!of(&ask(&clean), &folder).propose, "Cursor loses its only copy");
        let cursor = skill(h.user.join(".cursor/skills").join(HB), "2.0.0");
        let a = ask(&clean);
        assert!(of(&a, &folder).propose && !of(&a, &cursor).propose);
        // A plugin of one repository is no replacement for a copy for all of them.
        let root = sb.dir.join("repo");
        std::fs::create_dir_all(&root).unwrap();
        installed(&h, "2.0.0", "project", Some(&root));
        assert!(!of(&advise(&detect(&h, Some(&root)).seen, &clean), &folder).propose);
        // A version that is not known is not known to be older.
        installed(&h, "2.0.0", "user", None);
        put(&folder.join("SKILL.md"), "no version");
        assert!(!of(&ask(&clean), &folder).propose);
        assert!(by.is_dir());
    }

    /// Two folders of Codex with the same version: one goes, never both.
    #[test]
    fn one_of_several_equal_copies_stays() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let now = skill(h.user.join(".agents/skills").join(HB), "2.0.0");
        let before = skill(h.codex.join("skills").join(HB), "2.0.0");
        let a = advise(&detect(&h, None).seen, &clean);
        assert!(of(&a, &before).propose && !of(&a, &now).propose, "{a:?}");
        // A link to the one that would go keeps it.
        let linked = h.claude.join("skills").join(HB);
        crate::skills::removed::tests::link(&before, &linked);
        let a = advise(&detect(&h, None).seen, &clean);
        assert!(!of(&a, &before).propose && !of(&a, &before).may_remove, "{a:?}");
        // Two that are read for sure and are the same: one goes, not both.
        drop(sb);
        let sb = Sandbox::new();
        let h = homes(&sb);
        std::fs::create_dir_all(h.user.join(".cursor")).unwrap();
        skill(h.user.join(".agents/skills").join(HB), "2.0.0");
        skill(h.user.join(".cursor/skills").join(HB), "2.0.0");
        let a = advise(&detect(&h, None).seen, &clean);
        assert_eq!((a.len(), a.iter().filter(|a| a.propose).count()), (2, 1), "{a:?}");
    }

    #[test]
    fn a_change_of_the_user_is_found_and_a_doubt_is_said() {
        let sb = Sandbox::new();
        let dir = sb.dir.join("copy");
        put(&dir.join("SKILL.md"), "a\r\nb\r\n");
        put(&dir.join("x/y.md"), "y");
        put(&dir.join("x/__pycache__/y.pyc"), "made by python");
        let published = BTreeMap::from([("SKILL.md".to_string(), b"a\nb\n".to_vec()), ("x/y.md".to_string(), b"y".to_vec()), ("z.md".to_string(), b"z".to_vec())]);
        assert_eq!(own_changes(&dir, HB, Ok(&published)), Own::No, "a checkout's line endings are no change");
        put(&dir.join("x/y.md"), "mine");
        put(&dir.join("notes.md"), "mine");
        assert_eq!(own_changes(&dir, HB, Ok(&published)), Own::Yes(vec!["notes.md".into(), "x/y.md".into()]));
        assert_eq!(own_changes(&dir, HB, Err("offline".into())), Own::Unknown("offline".into()));
        assert!(matches!(own_changes(&sb.dir.join("none"), HB, Ok(&published)), Own::Unknown(_)));
    }

    #[test]
    fn a_command_is_made_of_plain_names_only() {
        let p = |id: &str, scope: &str| PluginUse { id: id.into(), scope: scope.into(), loads: Loads::Yes };
        assert_eq!(uninstall_command(Tool::ClaudeCode, &p("a@b", "project")), "claude plugin uninstall a@b --scope project");
        for (id, scope) in [("a@b; rm -rf ~", "user"), ("a@$(x)", "user"), ("--all@b", "user"), ("a", "user"), ("", "user"), ("a@b", "managed"), ("a@b", "user; x")] {
            assert_eq!(uninstall_command(Tool::ClaudeCode, &p(id, scope)), "", "{id} {scope}");
        }
    }

    #[test]
    fn every_rule_names_its_page() {
        for tool in [Tool::ClaudeCode, Tool::Codex, Tool::Cursor] {
            let r = rule(tool);
            assert!(r.source.starts_with("https://") && r.quote.len() > 20);
        }
    }

    /// As seen with Claude Code 2.1.356: an installed plugin takes the name of a skill folder that is
    /// a plugin too, turned on or off. The skill of the folder still loads, its commands do not.
    #[test]
    fn a_plugin_that_takes_the_name_is_said_also_when_it_is_off() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let folder = skill(h.claude.join("skills").join(HB), "2.0.0");
        plugin(&h, "1.19.0");
        installed(&h, "1.19.0", "user", None);
        let of_folder = || detect(&h, None).seen.into_iter().find(|s| s.install.path == folder).unwrap();
        assert_eq!(of_folder().taken, None, "a folder that is no plugin has no commands to lose");
        put(&folder.join(".claude-plugin/plugin.json"), r#"{"name": "harness-bootstrap"}"#);
        assert_eq!(of_folder().taken, None, "nor has one without commands");
        put(&folder.join("commands/harness-tune.md"), "x");
        let command = "claude plugin uninstall harness-bootstrap@agent-harness-bootstrap --scope user".to_string();
        let by = "harness-bootstrap@agent-harness-bootstrap".to_string();
        assert_eq!(of_folder().taken, Some(Taken { by: by.clone(), on: true, command: command.clone() }));
        let seen = detect(&h, None).seen;
        assert!(explain(&conflicts(&seen)[0], &seen).contains("extra commands"));
        turned(&h, false);
        let s = of_folder();
        assert_eq!(s.taken, Some(Taken { by, on: false, command }));
        assert_eq!(s.readers, [(Tool::ClaudeCode, Loads::Yes)], "the skill itself still loads");
        std::fs::remove_file(h.claude.join("settings.json")).unwrap();
        assert_eq!(of_folder().taken, None, "seen: with no entry the folder loads whole");
    }

    /// A newer plugin that is turned off is no reason to remove the folder that loads.
    #[test]
    fn a_plugin_that_is_off_replaces_nothing() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let folder = skill(h.claude.join("skills").join(HB), "1.19.0");
        plugin(&h, "2.0.0");
        installed(&h, "2.0.0", "user", None);
        let proposed = || advise(&detect(&h, None).seen, &clean).iter().any(|a| a.dir == folder && a.propose);
        assert!(proposed());
        turned(&h, false);
        assert!(!proposed(), "the only copy that loads is proposed");
        std::fs::remove_file(h.claude.join("settings.json")).unwrap();
        assert!(!proposed(), "it is not known whether the plugin is on");
        turned(&h, true);
        std::fs::remove_file(h.claude.join("plugins/installed_plugins.json")).unwrap();
        assert!(!proposed(), "it is not known whether the plugin is installed");
    }

    #[test]
    fn a_file_of_any_release_is_not_a_change_of_the_user() {
        assert!(is_released(HB, "1.19.0") && is_released("spec-builder", "2.0.2") && !is_released(HB, "99.0.0") && !is_released(HB, "1.19"));
        let sb = Sandbox::new();
        let dir = skill(sb.dir.join("copy"), "1.19.0");
        // A real file of 1.19.0, with the line ends of a checkout on Windows.
        let text = "{{HISTORY_LEVEL}}\r\n{{HISTORY_KEEP}}\r\n";
        put(&dir.join("assets/claude/state/history-level"), text);
        for f in ADDED {
            put(&dir.join(f), "from the release");
        }
        // The SKILL.md of the fixture is no release's: the table knows 1.19.0, so that is an answer.
        assert_eq!(own_changes(&dir, HB, Err("offline".into())), Own::Yes(vec!["SKILL.md".into()]));
        // The same bytes at another path, or of the other skill, are.
        put(&dir.join("assets/copy.json"), text);
        put(&dir.join("assets/LICENSE.md"), "mine");
        let Own::Yes(files) = own_changes(&dir, HB, Err("offline".into())) else { panic!() };
        assert_eq!(files, ["SKILL.md", "assets/LICENSE.md", "assets/copy.json"]);
        let Own::Yes(files) = own_changes(&dir, "spec-builder", Err("offline".into())) else { panic!() };
        assert!(files.contains(&"assets/claude/state/history-level".to_string()));
        // Of a version the table does not have, nothing is claimed.
        put(&dir.join("SKILL.md"), "---\nversion: 99.0.0\n---\n");
        assert_eq!(own_changes(&dir, HB, Err("offline".into())), Own::Unknown("offline".into()));
    }
}
