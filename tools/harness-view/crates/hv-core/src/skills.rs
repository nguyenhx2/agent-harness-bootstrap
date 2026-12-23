//! Installed skills per tool and scope, and installing or updating them (ADR 0004 point 8,
//! slice C2).
//!
//! **Detect.** `detect` looks for `harness-bootstrap` and `spec-builder` in every place a client
//! reads skills from (the table in `places`), reads each copy's version, and lists the places
//! where a skill could be installed but is not. Plugin copies are listed but never written: their
//! client owns them, and the page names the client's own update command instead.
//!
//! **Plan, then install.** A skill is only ever installed at the app's own version (repository
//! invariant 6), from the skill zip listed in the signed release manifest: `fetch_skill` goes
//! through the same checks as a self-update (`update::Updater::manifest`, then size and SHA-256).
//! `plan_install` compares the zip with what is on disk and lists every file it would add or
//! replace before anything is written. A file that differs from both the new version and what
//! harness-view last installed there is a local change: the plan names it and leaves it alone
//! unless the plan itself says to replace it (`Plan::replace_local`). `apply_install` writes only
//! the files of the plan, and refuses a file whose contents changed after the plan was made.
//! Nothing is ever deleted: a file the new version no longer has is listed and kept.
//!
//! **Paths.** A zip entry must sit under `<skill>/` and be made of plain names; a skill folder
//! that is a link, or that sits under a linked folder inside its scope, is not written (it would
//! write into whatever the link points at, often a repository's own source).

pub mod copies;
pub mod removed;

use crate::i18n::{tr, trf};
use crate::update::manifest::is_newer;
use crate::update::{self, Problem, Updater};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The skills this repository publishes.
pub const SKILLS: [&str; 2] = ["harness-bootstrap", "spec-builder"];

/// The skill as people see it named. Its id stays what folders, commands and downloads use.
pub fn display_name(skill: &str) -> &str {
    match skill {
        "harness-bootstrap" => "Harness Bootstrap",
        "spec-builder" => "Spec Builder",
        other => other,
    }
}

const MAX_ENTRY: u64 = 16 * 1024 * 1024;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tool {
    ClaudeCode,
    Codex,
    Cursor,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "Claude Code",
            Tool::Codex => "Codex",
            Tool::Cursor => "Cursor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// In the open repository.
    Project,
    /// For every repository of this user.
    User,
    /// Inside a plugin the client installed; the client updates it.
    Plugin,
}

/// The folders the clients are read from. Tests build one inside their sandbox.
#[derive(Debug, Clone)]
pub struct Homes {
    pub claude: PathBuf,
    pub codex: PathBuf,
    /// The user home, for `~/.agents` and `~/.cursor`.
    pub user: PathBuf,
}

impl Homes {
    pub fn of_this_user() -> Homes {
        let user = if cfg!(any(test, feature = "testkit")) {
            // A test build never looks at the real home: the sandbox's data folder stands in.
            crate::paths::data_dir().join("home")
        } else {
            let h = if cfg!(windows) { std::env::var_os("USERPROFILE") } else { std::env::var_os("HOME") };
            h.filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
        };
        let codex = match std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()) {
            Some(p) if !cfg!(any(test, feature = "testkit")) => PathBuf::from(p),
            _ => user.join(".codex"),
        };
        Homes { claude: crate::paths::claude_dir(), codex, user }
    }
}

/// One folder a client reads skills from: `<dir>/<skill>/SKILL.md`.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub tool: Tool,
    pub scope: Scope,
    pub dir: PathBuf,
    /// The folder that must exist for the place to be offered as a target (the client is there).
    pub client: PathBuf,
    /// Offered as a target. Older locations a client still reads are only searched.
    pub offer: bool,
}

/// Every place, in display order. Plugin caches are searched below `dir`.
pub fn places(homes: &Homes, root: Option<&Path>) -> Vec<Place> {
    let mut v = Vec::new();
    let mut add = |tool, scope, client: PathBuf, sub: &[&str]| {
        let mut dir = client.clone();
        for s in sub {
            dir.push(s);
        }
        v.push(Place { tool, scope, dir, client, offer: scope != Scope::Plugin });
    };
    // Codex reads `~/.agents/skills` now; `$CODEX_HOME/skills` is where older installs went, so
    // it is searched (offer is reset below) but never offered.
    let legacy = homes.codex.join("skills");
    if let Some(r) = root {
        add(Tool::ClaudeCode, Scope::Project, r.join(".claude"), &["skills"]);
        add(Tool::Codex, Scope::Project, r.join(".agents"), &["skills"]);
        add(Tool::Cursor, Scope::Project, r.join(".cursor"), &["skills"]);
    }
    add(Tool::ClaudeCode, Scope::User, homes.claude.clone(), &["skills"]);
    add(Tool::Codex, Scope::User, homes.user.join(".agents"), &["skills"]);
    add(Tool::Codex, Scope::User, homes.codex.clone(), &["skills"]);
    add(Tool::Cursor, Scope::User, homes.user.join(".cursor"), &["skills"]);
    add(Tool::ClaudeCode, Scope::Plugin, homes.claude.clone(), &["plugins", "cache"]);
    add(Tool::Codex, Scope::Plugin, homes.codex.clone(), &["plugins", "cache"]);
    for p in v.iter_mut().filter(|p| p.dir == legacy) {
        p.offer = false;
    }
    v
}

/// One copy of one skill.
#[derive(Debug, Clone, PartialEq)]
pub struct Install {
    pub tool: Tool,
    pub scope: Scope,
    pub skill: String,
    /// The skill's folder (the one holding `SKILL.md`).
    pub path: PathBuf,
    /// `None` when neither `VERSION` nor the `SKILL.md` front matter names one.
    pub version: Option<String>,
    /// Why harness-view will not write it; `None` when it can.
    pub read_only: Option<ReadOnly>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReadOnly {
    /// The client's plugin system owns it.
    Plugin,
    /// The folder, or one above it inside the scope, is a link.
    Linked,
}

/// A place a skill could be installed but is not.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub tool: Tool,
    pub scope: Scope,
    pub skill: String,
    pub path: PathBuf,
}

/// What is installed where.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inventory {
    pub installs: Vec<Install>,
    pub targets: Vec<Target>,
    /// Who reads each copy (`copies::look`), for what competes with what.
    pub seen: Vec<copies::Seen>,
}

fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// True when `path` or a folder between it and `top` is a link (or a Windows junction, which
/// `symlink_metadata` also reports as a link).
fn linked_below(top: &Path, path: &Path) -> bool {
    let mut p = path.to_path_buf();
    loop {
        if is_link(&p) {
            return true;
        }
        if p == top || !p.pop() || !p.starts_with(top) {
            return is_link(top);
        }
    }
}

/// The version a skill folder carries: `VERSION`, else `version:` in `SKILL.md`'s front matter.
pub fn version_of(dir: &Path) -> Option<String> {
    let ok = |v: &str| update::manifest::is_semver(v).then(|| v.to_string());
    if let Ok(s) = std::fs::read_to_string(dir.join("VERSION")) {
        if let Some(v) = s.lines().next().and_then(|l| ok(l.trim())) {
            return Some(v);
        }
    }
    let text = std::fs::read_to_string(dir.join("SKILL.md")).ok()?;
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    for l in lines {
        if l.trim() == "---" {
            break;
        }
        if let Some(v) = l.strip_prefix("version:") {
            return ok(v.trim().trim_matches(|c| c == '"' || c == '\''));
        }
    }
    None
}

/// The skill folders below a plugin cache: `.../skills/<skill>/SKILL.md`, at most six levels down.
fn plugin_copies(cache: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![(cache.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if is_link(&p) || !p.is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "skills" {
                for s in SKILLS {
                    if p.join(s).join("SKILL.md").is_file() {
                        out.push((s.to_string(), p.join(s)));
                    }
                }
            } else if depth < 6 {
                stack.push((p, depth + 1));
            }
        }
    }
    out.sort();
    out
}

/// Find every copy of both skills, and where else each could go.
pub fn detect(homes: &Homes, root: Option<&Path>) -> Inventory {
    let mut inv = Inventory::default();
    for place in places(homes, root) {
        if place.scope == Scope::Plugin {
            for (skill, path) in plugin_copies(&place.dir) {
                let version = version_of(&path);
                inv.installs.push(Install { tool: place.tool, scope: place.scope, skill, path, version, read_only: Some(ReadOnly::Plugin) });
            }
            continue;
        }
        for skill in SKILLS {
            let path = place.dir.join(skill);
            if path.join("SKILL.md").is_file() {
                let read_only = linked_below(&place.client, &path).then_some(ReadOnly::Linked);
                let version = version_of(&path);
                inv.installs.push(Install { tool: place.tool, scope: place.scope, skill: skill.to_string(), path, version, read_only });
            } else if place.offer && place.client.is_dir() && !path.exists() {
                inv.targets.push(Target { tool: place.tool, scope: place.scope, skill: skill.to_string(), path });
            }
        }
    }
    inv.seen = copies::look(homes, root, &inv);
    inv
}

// ---------------------------------------------------------------------------------------------
// Plan and install

#[derive(Debug, Clone, PartialEq)]
pub enum SkillError {
    /// The skill folder is a link or under one, or is a plugin copy.
    NotWritable,
    /// Only the app's own version is installed, never an older one over a newer copy.
    Downgrade { have: String, want: String },
    /// The release could not be fetched or did not pass a check.
    Fetch(Problem),
    /// The zip is not a skill archive this code accepts; the entry name is given.
    Archive(String),
    /// A file changed after the plan was made.
    Changed(String),
    Io(String),
}

impl SkillError {
    pub fn describe(&self) -> String {
        match self {
            SkillError::NotWritable => tr("This copy is a link or belongs to a plugin, so Harness View does not write it."),
            SkillError::Downgrade { have, want } => {
                trf("Version {} is installed there, newer than this app's {}. It is left as it is.", &[have, want])
            }
            SkillError::Fetch(p) => p.describe(),
            SkillError::Archive(e) => trf("The skill archive holds an entry Harness View does not accept: {}", &[e]),
            SkillError::Changed(f) => trf("{} changed after the plan was made. Nothing more was written; plan again.", &[f]),
            SkillError::Io(e) => trf("Could not write the skill: {}", &[e]),
        }
    }
}

impl From<Problem> for SkillError {
    fn from(p: Problem) -> SkillError {
        SkillError::Fetch(p)
    }
}

/// The published files of one version of a skill, from that version's own signed release: what a copy
/// is compared with to see whether its user changed it.
pub fn published(up: &Updater, skill: &str, version: &str, work: &Path) -> Result<BTreeMap<String, Vec<u8>>, SkillError> {
    // It becomes part of a URL and of a path.
    if !update::manifest::is_semver(version) {
        return Err(SkillError::Archive(version.to_string()));
    }
    let of = Updater { fetch: up.fetch, keys: up.keys.clone(), current: version.to_string(), target: up.target.clone() };
    read_archive(&fetch_skill(&of, skill, &work.join(version))?, skill)
}

/// The verified skill zip of the app's own version, downloaded into `work`.
pub fn fetch_skill(up: &Updater, skill: &str, work: &Path) -> Result<PathBuf, SkillError> {
    let m = up.manifest(&up.current)?;
    let asset = format!("{skill}.zip");
    let art = m
        .artifacts
        .iter()
        .find(|a| a.kind == "skill" && a.asset == asset)
        .ok_or(SkillError::Fetch(Problem::Refused(update::Refusal::NoArtifact)))?
        .clone();
    std::fs::create_dir_all(work).map_err(|e| SkillError::Io(e.to_string()))?;
    let dest = work.join(&art.asset);
    let _ = std::fs::remove_file(&dest);
    update::download(up.fetch, &update::download_url(&up.current, &art.asset), &art, &dest, &mut |_, _| {})?;
    Ok(dest)
}

/// A relative path made of plain names only, joined with `/`.
fn safe_rel(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains('\\')
        && !rel.contains(':')
        && rel.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && !c.chars().any(char::is_control))
}

/// The files of `skill` in a skill zip, as (path below the skill folder, contents).
pub fn read_archive(zip_path: &Path, skill: &str) -> Result<BTreeMap<String, Vec<u8>>, SkillError> {
    let bad = |e: &str| SkillError::Archive(e.to_string());
    let f = std::fs::File::open(zip_path).map_err(|e| SkillError::Io(e.to_string()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| bad(&e.to_string()))?;
    if z.len() > MAX_ENTRIES {
        return Err(bad(&format!("{} entries", z.len())));
    }
    let prefix = format!("{skill}/");
    let mut out = BTreeMap::new();
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| bad(&e.to_string()))?;
        let name = String::from_utf8_lossy(e.name_raw()).into_owned();
        if e.is_dir() && (name == prefix || name.strip_prefix(&prefix).is_some_and(|r| safe_rel(r.trim_end_matches('/')))) {
            continue;
        }
        let rel = name.strip_prefix(&prefix).filter(|r| safe_rel(r)).ok_or_else(|| bad(&name))?.to_string();
        if !e.is_file() || e.is_symlink() || e.size() > MAX_ENTRY {
            return Err(bad(&name));
        }
        total += e.size();
        if total > MAX_TOTAL {
            return Err(bad(&name));
        }
        let mut buf = Vec::with_capacity(e.size() as usize);
        (&mut e).take(MAX_ENTRY + 1).read_to_end(&mut buf).map_err(|err| bad(&format!("{name}: {err}")))?;
        if buf.len() as u64 != e.size() || out.insert(rel, buf).is_some() {
            return Err(bad(&name));
        }
    }
    if !out.contains_key("SKILL.md") {
        return Err(bad(&format!("{skill}/SKILL.md missing")));
    }
    Ok(out)
}

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sha_of(path: &Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| sha(&b))
}

/// What happens to one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Not there yet.
    Add,
    /// There, and unchanged since harness-view installed it.
    Replace,
    /// There, and differs from both the new version and what harness-view installed: a local
    /// change. Written only when the plan says `replace_local`.
    LocalChange,
    /// Already the new contents.
    Same,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    pub rel: String,
    pub change: Change,
    /// SHA-256 of the file on disk when the plan was made.
    pub have: Option<String>,
    /// SHA-256 of the new contents.
    pub want: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub skill: String,
    pub dir: PathBuf,
    pub version: String,
    pub files: Vec<FileChange>,
    /// Files in the folder that the new version does not have. They are kept.
    pub kept: Vec<String>,
    /// Replace local changes as well. False unless the user chose it on the plan.
    pub replace_local: bool,
}

impl Plan {
    /// The files `apply_install` would write.
    pub fn writes(&self) -> impl Iterator<Item = &FileChange> {
        self.files.iter().filter(|f| match f.change {
            Change::Add | Change::Replace => true,
            Change::LocalChange => self.replace_local,
            Change::Same => false,
        })
    }

    pub fn local_changes(&self) -> usize {
        self.files.iter().filter(|f| f.change == Change::LocalChange).count()
    }
}

/// What harness-view installed, per skill folder: `<data>/skills/installed.json`.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Record {
    folders: BTreeMap<String, Installed>,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Installed {
    version: String,
    files: BTreeMap<String, String>,
}

fn record_file() -> PathBuf {
    crate::paths::data_dir().join("skills").join("installed.json")
}

fn key(dir: &Path) -> String {
    dir.to_string_lossy().into_owned()
}

fn load_record() -> Record {
    std::fs::read(record_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Files below `dir`, as relative `/` paths; links are not followed.
fn files_below(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push((e.path(), rel)),
                Ok(t) if t.is_file() => out.push(rel),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// Compare the zip with `dir` (the skill folder) and say what an install would do.
pub fn plan_install(dir: &Path, scope_top: &Path, skill: &str, version: &str, zip: &Path) -> Result<Plan, SkillError> {
    if linked_below(scope_top, dir) {
        return Err(SkillError::NotWritable);
    }
    if let Some(have) = version_of(dir) {
        if is_newer(&have, version) {
            return Err(SkillError::Downgrade { have, want: version.to_string() });
        }
    }
    let new = read_archive(zip, skill)?;
    let record = load_record();
    let ours = record.folders.get(&key(dir));
    let mut files = Vec::new();
    for (rel, bytes) in &new {
        let want = sha(bytes);
        let have = sha_of(&dir.join(rel));
        let change = match &have {
            None => Change::Add,
            Some(h) if *h == want => Change::Same,
            Some(h) if ours.and_then(|o| o.files.get(rel)) == Some(h) => Change::Replace,
            Some(_) => Change::LocalChange,
        };
        files.push(FileChange { rel: rel.clone(), change, have, want });
    }
    let kept = files_below(dir).into_iter().filter(|r| !new.contains_key(r)).collect();
    Ok(Plan { skill: skill.to_string(), dir: dir.to_path_buf(), version: version.to_string(), files, kept, replace_local: false })
}

/// Write the files of the plan, and only those. Each file is written to a temporary name beside
/// it and renamed over; a file whose contents are not what the plan saw stops the install.
pub fn apply_install(plan: &Plan, scope_top: &Path, zip: &Path) -> Result<usize, SkillError> {
    if linked_below(scope_top, &plan.dir) {
        return Err(SkillError::NotWritable);
    }
    let new = read_archive(zip, &plan.skill)?;
    // Every check first, so a refusal writes nothing.
    for f in plan.writes() {
        if sha_of(&plan.dir.join(&f.rel)) != f.have {
            return Err(SkillError::Changed(f.rel.clone()));
        }
        let bytes = new.get(&f.rel).ok_or_else(|| SkillError::Changed(f.rel.clone()))?;
        if sha(bytes) != f.want {
            return Err(SkillError::Changed(f.rel.clone()));
        }
    }
    let io = |e: std::io::Error| SkillError::Io(e.to_string());
    let mut written = 0;
    for f in plan.writes() {
        let dest = plan.dir.join(&f.rel);
        let parent = dest.parent().unwrap_or(&plan.dir);
        std::fs::create_dir_all(parent).map_err(io)?;
        if linked_below(scope_top, parent) {
            return Err(SkillError::NotWritable);
        }
        let tmp = parent.join(format!(".{}.hv-new", dest.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
        std::fs::write(&tmp, &new[&f.rel]).map_err(io)?;
        if let Err(e) = std::fs::rename(&tmp, &dest) {
            let _ = std::fs::remove_file(&tmp);
            return Err(io(e));
        }
        written += 1;
    }
    // Remember what is now there, so the next plan can tell an update from a local change.
    let mut record = load_record();
    let entry = record.folders.entry(key(&plan.dir)).or_default();
    entry.version = plan.version.clone();
    for f in &plan.files {
        if f.change != Change::LocalChange || plan.replace_local {
            entry.files.insert(f.rel.clone(), f.want.clone());
        }
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&record) {
        let _ = std::fs::create_dir_all(record_file().parent().unwrap_or(Path::new(".")));
        if let Err(e) = crate::store::write_atomic(&record_file(), &bytes) {
            crate::log::warn(format!("skills record: {e}"));
        }
    }
    Ok(written)
}

/// The top folder of the scope an install path belongs to (for the link check).
pub fn scope_top(homes: &Homes, root: Option<&Path>, path: &Path) -> Option<PathBuf> {
    places(homes, root).into_iter().filter(|p| p.scope != Scope::Plugin && path.starts_with(&p.dir)).map(|p| p.client).next()
}

/// The command that updates a plugin copy, for the page to show.
pub fn plugin_command(tool: Tool, skill: &str) -> String {
    match tool {
        Tool::Codex => "/plugins".to_string(),
        _ => format!("/plugin update {skill}@agent-harness-bootstrap"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Sandbox;
    use std::io::Write;

    fn homes(sb: &Sandbox) -> Homes {
        Homes { claude: sb.claude.clone(), codex: sb.dir.join("codex"), user: sb.dir.join("user") }
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn skill_md(v: &str) -> String {
        format!("---\nname: x\nversion: {v}\n---\n# x\n")
    }

    fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (n, b) in entries {
            if n.ends_with('/') {
                z.add_directory(n.trim_end_matches('/'), o).unwrap();
            } else {
                z.start_file(*n, o).unwrap();
                z.write_all(b).unwrap();
            }
        }
        z.finish().unwrap();
    }

    #[test]
    fn finds_each_tool_and_scope_and_offers_the_rest() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let root = sb.dir.join("repo");
        put(&root.join(".claude/skills/harness-bootstrap/SKILL.md"), &skill_md("1.20.0"));
        put(&root.join(".claude/skills/harness-bootstrap/VERSION"), "1.21.0\n");
        put(&h.claude.join("skills/spec-builder/SKILL.md"), &skill_md("1.19.0"));
        put(&h.user.join(".agents/skills/spec-builder/SKILL.md"), "no front matter");
        put(&h.claude.join("plugins/cache/agent-harness-bootstrap/harness-bootstrap/1.23.0/skills/harness-bootstrap/SKILL.md"), &skill_md("1.23.0"));
        put(&h.codex.join("plugins/cache/m/spec-builder/x/skills/spec-builder/SKILL.md"), &skill_md("1.22.0"));
        let inv = detect(&h, Some(&root));
        let got: Vec<_> = inv
            .installs
            .iter()
            .map(|i| (i.tool, i.scope, i.skill.as_str(), i.version.as_deref(), i.read_only))
            .collect();
        assert_eq!(
            got,
            vec![
                (Tool::ClaudeCode, Scope::Project, "harness-bootstrap", Some("1.21.0"), None),
                (Tool::ClaudeCode, Scope::User, "spec-builder", Some("1.19.0"), None),
                (Tool::Codex, Scope::User, "spec-builder", None, None),
                (Tool::ClaudeCode, Scope::Plugin, "harness-bootstrap", Some("1.23.0"), Some(ReadOnly::Plugin)),
                (Tool::Codex, Scope::Plugin, "spec-builder", Some("1.22.0"), Some(ReadOnly::Plugin)),
            ]
        );
        let targets: Vec<_> = inv.targets.iter().map(|t| (t.tool, t.scope, t.skill.as_str())).collect();
        // Claude Code's project and user folders and Codex's ~/.agents exist; Cursor's do not.
        assert_eq!(
            targets,
            vec![
                (Tool::ClaudeCode, Scope::Project, "spec-builder"),
                (Tool::ClaudeCode, Scope::User, "harness-bootstrap"),
                (Tool::Codex, Scope::User, "harness-bootstrap"),
            ]
        );
        // No repository: no project scope.
        assert!(detect(&h, None).installs.iter().all(|i| i.scope != Scope::Project));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_skill_folder_is_read_only() {
        let sb = Sandbox::new();
        let h = homes(&sb);
        let src = sb.dir.join("src/harness-bootstrap");
        put(&src.join("SKILL.md"), &skill_md("1.0.0"));
        std::fs::create_dir_all(h.claude.join("skills")).unwrap();
        std::os::unix::fs::symlink(&src, h.claude.join("skills/harness-bootstrap")).unwrap();
        let inv = detect(&h, None);
        assert_eq!(inv.installs[0].read_only, Some(ReadOnly::Linked));
        let zip = sb.dir.join("s.zip");
        zip_of(&zip, &[("harness-bootstrap/SKILL.md", b"new")]);
        let err = plan_install(&h.claude.join("skills/harness-bootstrap"), &h.claude, "harness-bootstrap", "2.0.0", &zip);
        assert_eq!(err, Err(SkillError::NotWritable));
    }

    #[test]
    fn the_archive_accepts_only_plain_names_under_the_skill() {
        let sb = Sandbox::new();
        let zip = sb.dir.join("s.zip");
        zip_of(&zip, &[("harness-bootstrap/", b""), ("harness-bootstrap/SKILL.md", b"x"), ("harness-bootstrap/a/b.md", b"y")]);
        let files = read_archive(&zip, "harness-bootstrap").unwrap();
        assert_eq!(files.keys().cloned().collect::<Vec<_>>(), vec!["SKILL.md", "a/b.md"]);
        for bad in ["harness-bootstrap/../x.md", "other/SKILL.md", "harness-bootstrap/a\\b.md", "/etc/x", "harness-bootstrap/./x", "README.md"] {
            zip_of(&zip, &[("harness-bootstrap/SKILL.md", b"x"), (bad, b"y")]);
            assert!(matches!(read_archive(&zip, "harness-bootstrap"), Err(SkillError::Archive(_))), "{bad}");
        }
        zip_of(&zip, &[("harness-bootstrap/notes.md", b"x")]);
        assert!(read_archive(&zip, "harness-bootstrap").is_err(), "no SKILL.md");
    }

    #[test]
    fn an_install_writes_only_the_listed_files_and_keeps_local_changes() {
        let sb = Sandbox::new();
        let top = sb.dir.join("repo/.claude");
        let dir = top.join("skills/harness-bootstrap");
        put(&dir.join("SKILL.md"), &skill_md("1.0.0"));
        put(&dir.join("mine.md"), "my own notes");
        put(&dir.join("refs/a.md"), "edited by hand");
        let zip = sb.dir.join("s.zip");
        let new_md = skill_md("2.0.0");
        zip_of(&zip, &[("harness-bootstrap/SKILL.md", new_md.as_bytes()), ("harness-bootstrap/refs/a.md", b"A2"), ("harness-bootstrap/refs/b.md", b"B2")]);

        let plan = plan_install(&dir, &top, "harness-bootstrap", "2.0.0", &zip).unwrap();
        let kinds: Vec<_> = plan.files.iter().map(|f| (f.rel.as_str(), f.change)).collect();
        // Nothing was installed by harness-view here, so both differing files count as local.
        assert_eq!(kinds, vec![("SKILL.md", Change::LocalChange), ("refs/a.md", Change::LocalChange), ("refs/b.md", Change::Add)]);
        assert_eq!(plan.kept, vec!["mine.md"]);
        assert_eq!(apply_install(&plan, &top, &zip), Ok(1));
        assert_eq!(std::fs::read_to_string(dir.join("refs/a.md")).unwrap(), "edited by hand");
        assert_eq!(std::fs::read_to_string(dir.join("refs/b.md")).unwrap(), "B2");
        assert_eq!(std::fs::read_to_string(dir.join("mine.md")).unwrap(), "my own notes");

        // The plan says so: now the local changes are replaced, and recorded as installed.
        let mut plan = plan_install(&dir, &top, "harness-bootstrap", "2.0.0", &zip).unwrap();
        assert_eq!(plan.local_changes(), 2);
        plan.replace_local = true;
        assert_eq!(apply_install(&plan, &top, &zip), Ok(2));
        assert_eq!(std::fs::read_to_string(dir.join("refs/a.md")).unwrap(), "A2");
        assert_eq!(version_of(&dir).as_deref(), Some("2.0.0"));

        // A later version: files harness-view wrote and nobody touched are plain replacements.
        zip_of(&zip, &[("harness-bootstrap/SKILL.md", skill_md("2.1.0").as_bytes()), ("harness-bootstrap/refs/a.md", b"A3"), ("harness-bootstrap/refs/b.md", b"B2")]);
        put(&dir.join("refs/a.md"), "edited again");
        let plan = plan_install(&dir, &top, "harness-bootstrap", "2.1.0", &zip).unwrap();
        let kinds: Vec<_> = plan.files.iter().map(|f| (f.rel.as_str(), f.change)).collect();
        assert_eq!(kinds, vec![("SKILL.md", Change::Replace), ("refs/a.md", Change::LocalChange), ("refs/b.md", Change::Same)]);
    }

    #[test]
    fn a_file_changed_after_the_plan_stops_the_install_before_any_write() {
        let sb = Sandbox::new();
        let top = sb.dir.join("c");
        let dir = top.join("skills/spec-builder");
        put(&dir.join("SKILL.md"), &skill_md("1.0.0"));
        let zip = sb.dir.join("s.zip");
        zip_of(&zip, &[("spec-builder/SKILL.md", skill_md("2.0.0").as_bytes()), ("spec-builder/new.md", b"n")]);
        let mut plan = plan_install(&dir, &top, "spec-builder", "2.0.0", &zip).unwrap();
        plan.replace_local = true;
        put(&dir.join("SKILL.md"), "changed meanwhile");
        assert_eq!(apply_install(&plan, &top, &zip), Err(SkillError::Changed("SKILL.md".into())));
        assert!(!dir.join("new.md").exists(), "nothing was written");
    }

    #[test]
    fn a_newer_copy_is_never_replaced_by_an_older_one() {
        let sb = Sandbox::new();
        let top = sb.dir.join("c");
        let dir = top.join("skills/spec-builder");
        put(&dir.join("SKILL.md"), &skill_md("9.0.0"));
        let zip = sb.dir.join("s.zip");
        zip_of(&zip, &[("spec-builder/SKILL.md", b"x")]);
        assert!(matches!(plan_install(&dir, &top, "spec-builder", "2.0.0", &zip), Err(SkillError::Downgrade { .. })));
    }
}
