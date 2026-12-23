//! `HarnessDigest`: what a comparison needs of one folder, read out of its `Snapshot` plus the
//! files the graph names. The graph carries no file contents, no permission lists and only the
//! first registration of a hook, so those are read from disk here. Read-only.

use super::{score, Domain, Place, Property, Side, Value};
use crate::model::{EdgeType, Node, NodeKind};
use crate::rubric;
use crate::scan::{self, Files, HookReg, TOOL_GATE_EVENTS};
use crate::snapshot::Snapshot;
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One compared thing. Its identity is its key in `HarnessDigest::objects`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Object {
    /// English and Japanese; the same unless it is a finding.
    pub label: [String; 2],
    pub place: Place,
    pub properties: BTreeMap<Property, Value>,
    /// The object is an entry of settings.json, so it is unknown where that cannot be read.
    pub(super) from_settings: bool,
    /// The file its properties come from could not be read: a property it does not have is
    /// unknown, not unset.
    pub(super) unreadable: bool,
    /// A finding's rubric id and category.
    pub(super) rule: Option<(String, String)>,
}

impl Object {
    fn set(&mut self, p: Property, v: Value) {
        self.properties.insert(p, v);
    }
    fn text(&mut self, p: Property, v: Option<String>) {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            self.set(p, Value::Text(v));
        }
    }

    /// One line for the folder that has the object, when the other does not.
    pub(super) fn summary(&self) -> Value {
        let get = |p| self.properties.get(&p);
        let mut facts = Vec::new();
        if get(Property::Enabled) == Some(&Value::Flag(false)) {
            facts.push((Property::Enabled, Value::Flag(false)));
        }
        for p in [Property::Model, Property::Effort, Property::Loads, Property::Events, Property::Command, Property::GatedBy, Property::Severity, Property::Score] {
            facts.extend(get(p).map(|v| (p, v.clone())));
        }
        if let Some(Value::Set(t)) = get(Property::Tools) {
            facts.push((Property::Tools, Value::Number(t.len() as i64)));
        }
        Value::Object(facts)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HarnessDigest {
    /// The folder, `/`-separated.
    pub root: String,
    /// The folder's own name.
    pub name: String,
    /// `Snapshot::generation`, so a page can tell whether the digest is still current.
    pub generation: u64,
    pub overall: Option<i64>,
    pub objects: BTreeMap<(Domain, String), Object>,
    /// settings.json is there and is not readable JSON: registrations and permissions are unknown.
    pub settings_unreadable: bool,
    assessed: bool,
    /// Rubric ids that do not apply to this repository's purposes.
    rules_not_applied: BTreeSet<String>,
    categories_not_applied: BTreeSet<String>,
}

impl Side {
    /// The digest of `snap`. A snapshot whose last rebuild failed describes a build before it, so
    /// it counts as a failed scan.
    pub fn of(snap: &Snapshot) -> Side {
        if snap.generation == 0 {
            return Side::Missing;
        }
        if !snap.diagnostics.is_empty() {
            return Side::Failed(snap.diagnostics.join("; "));
        }
        Side::Ready(HarnessDigest::from_snapshot(snap))
    }

    /// Scan the folder `root`, digest it and drop the scan.
    pub fn scan(root: &Path) -> Side {
        match crate::snapshot::SnapshotService::open(root) {
            Ok(s) => Side::of(&s.current()),
            Err(e) => Side::Failed(e.to_string()),
        }
    }
}

/// `check|node|name|extra` (the `key` of a finding), without what moves when lines do: for these
/// checks `extra` is a line number or a line count, not part of what the finding is about.
const LINE_CHECKS: [&str; 2] = ["table-blank-line", "instruction-length"];

/// The `extra` of this check's findings is a line number or a line count.
pub fn line_check(check: &str) -> bool {
    LINE_CHECKS.contains(&check)
}

/// The identity of a finding in two repositories: its rule and what it is about, never a line.
pub fn finding_identity(key: &str) -> String {
    let check = key.split('|').next().unwrap_or("");
    let id = if line_check(check) { key.rsplit_once('|').map_or(key, |(head, _)| head) } else { key };
    slashes(id)
}

fn slashes(s: &str) -> String {
    s.replace('\\', "/")
}

/// A hook's command line with the path of its script written one way. Only the words that name
/// something under `.claude` are touched: elsewhere a backslash may be an escape.
fn command(s: &str) -> String {
    s.trim()
        .split_inclusive(char::is_whitespace)
        .map(|w| if w.contains(".claude\\") { slashes(w) } else { w.to_string() })
        .collect()
}

/// SHA-256 with CRLF read as LF, so a Windows checkout equals a Unix one.
fn content(path: &Path) -> Value {
    let Ok(bytes) = std::fs::read(path) else { return Value::Unavailable };
    let mut h = Sha256::new();
    let mut from = 0;
    for (i, w) in bytes.windows(2).enumerate() {
        if w == b"\r\n" {
            h.update(&bytes[from..i]);
            from = i + 1;
        }
    }
    h.update(&bytes[from..]);
    Value::Hash(crate::ops::hex(&h.finalize()))
}

fn strings(v: Option<&Json>) -> BTreeSet<String> {
    v.and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_str).map(str::to_string).collect()
}

fn scalar(v: Option<&Json>) -> Option<String> {
    match v? {
        Json::String(s) => Some(scan::unquote(&scan::strip_comment(s))),
        Json::Bool(b) => Some(b.to_string()),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

impl HarnessDigest {
    pub fn from_snapshot(snap: &Snapshot) -> HarnessDigest {
        let root = snap.root.as_path();
        let mut d = HarnessDigest {
            root: slashes(&crate::paths::shown(root)),
            name: root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            generation: snap.generation,
            ..HarnessDigest::default()
        };
        let fx = Files::new(root);
        let settings = d.settings(snap, &fx);
        let mut regs = scan::hook_regs("settings", settings.get("hooks").unwrap_or(&Json::Null));
        regs.extend(scan::agent_hook_regs_with(&fx));
        for n in &snap.model.nodes {
            let domain = match n.kind {
                NodeKind::Agent => Domain::Seats,
                NodeKind::Rule => Domain::Rules,
                NodeKind::Hook => Domain::Hooks,
                NodeKind::Command => Domain::Commands,
                NodeKind::Skill => Domain::Skills,
                NodeKind::Instruction => Domain::Instructions,
                NodeKind::Review => Domain::Reviews,
                NodeKind::Script => Domain::Scripts,
                NodeKind::Gate => Domain::Gates,
                // Settings are read above. Tasks and modules are the project's work, not its
                // harness, and the human is in every graph.
                _ => continue,
            };
            let mut o = of_node(n);
            if domain != Domain::Gates {
                o.set(Property::Enabled, Value::Flag(!n.disabled));
            }
            let text = match (&n.file, domain) {
                (Some(f), Domain::Seats | Domain::Rules | Domain::Commands | Domain::Skills | Domain::Reviews) => {
                    let text = fx.text(&root.join(f));
                    o.unreadable = text.is_none();
                    text.unwrap_or_default()
                }
                _ => Default::default(),
            };
            let fm = scan::frontmatter(&text);
            if let (Some(f), true) = (&n.file, domain != Domain::Hooks) {
                o.set(Property::Content, content(&root.join(f)));
            }
            // From the file, because the graph keeps the first 300 characters.
            o.text(Property::Description, fm.get("description").and_then(Json::as_str).map(scan::unquote));
            match domain {
                Domain::Seats => seat(&mut o, n, &fm),
                Domain::Rules if o.unreadable => {}
                Domain::Rules => rule(&mut o, &fm),
                Domain::Hooks => d.hook(&mut o, n, &regs, root),
                Domain::Skills => {
                    for (key, p) in [("own_agents", Property::OwnAgents), ("own_scripts", Property::OwnScripts)] {
                        if let Some(k) = n.meta.get(key).and_then(Json::as_i64) {
                            o.set(p, Value::Number(k));
                        }
                    }
                }
                Domain::Gates => {
                    let ends = |ty: EdgeType, incoming: bool| {
                        let hits = snap.model.edges.iter().filter(|e| e.ty == ty);
                        hits.filter(|e| if incoming { e.to == n.id } else { e.from == n.id })
                            .map(|e| if incoming { e.from.clone() } else { e.to.clone() })
                            .collect()
                    };
                    o.set(Property::Reviewers, Value::Set(ends(EdgeType::Reviews, true)));
                    o.set(Property::EscalatesTo, Value::Set(ends(EdgeType::Escalates, false)));
                }
                _ => {}
            }
            d.objects.insert((domain, slashes(&n.id)), o);
        }
        d.registrations(snap, &regs, settings.get("disableAllHooks") == Some(&Json::Bool(true)));
        d.assessment(&snap.assessment);
        d
    }

    /// Whether this repository was held to the rule of finding `o`.
    pub(super) fn assesses(&self, o: &Object) -> bool {
        self.assessed
            && o.rule.as_ref().is_none_or(|(id, category)| {
                !self.rules_not_applied.contains(id) && !self.categories_not_applied.contains(category)
            })
    }

    /// The settings that guard, and the parsed file. `env` is not among them: its values may be
    /// secrets, so a change there shows only as different content.
    fn settings(&mut self, snap: &Snapshot, fx: &Files) -> Json {
        use Property as P;
        let Some(n) = snap.model.nodes.iter().find(|n| n.kind == NodeKind::Settings) else { return Json::Null };
        let path = snap.root.join(n.file.as_deref().unwrap_or(".claude/settings.json"));
        let parsed = fx.text(&path).and_then(|t| serde_json::from_str::<Json>(&t).ok());
        self.settings_unreadable = parsed.is_none();
        let mut o = of_node(n);
        o.unreadable = self.settings_unreadable;
        o.set(P::Content, content(&path));
        let v = parsed.unwrap_or(Json::Null);
        let perms = v.get("permissions");
        for (key, p) in [("deny", P::Deny), ("ask", P::Ask), ("allow", P::Allow), ("additionalDirectories", P::ExtraFolders)] {
            if let Some(list) = perms.and_then(|x| x.get(key)) {
                let list = strings(Some(list));
                o.set(p, Value::Set(if p == P::ExtraFolders { list.iter().map(|s| slashes(s)).collect() } else { list }));
            }
        }
        for (value, p) in [
            (perms.and_then(|x| x.get("defaultMode")), P::DefaultMode),
            (perms.and_then(|x| x.get("disableBypassPermissionsMode")), P::BypassMode),
            (v.get("disableAllHooks"), P::AllHooksOff),
            (v.get("enableAllProjectMcpServers"), P::ProjectMcp),
            (v.get("sandbox").and_then(|x| x.get("enabled")), P::Sandbox),
        ] {
            match value {
                Some(Json::Bool(b)) => o.set(p, Value::Flag(*b)),
                other => o.text(p, scalar(other)),
            }
        }
        self.objects.insert((Domain::Settings, "settings".into()), o);
        v
    }

    fn hook(&self, o: &mut Object, n: &Node, regs: &[HookReg], root: &Path) {
        use Property as P;
        let meta = |k: &str| n.meta.get(k).and_then(Json::as_bool).unwrap_or(false);
        if self.settings_unreadable {
            o.unreadable = true;
        } else {
            let state = if meta("registered") { "registered" } else if meta("library") { "library" } else { "not registered" };
            o.text(P::Registration, Some(state.into()));
            o.set(P::BlocksCalls, Value::Flag(meta("blocking")));
            let mine: Vec<&HookReg> = regs.iter().filter(|r| r.hook.as_deref() == Some(n.label.as_str())).collect();
            if !mine.is_empty() {
                o.set(P::Events, Value::Set(mine.iter().map(|r| event(r)).collect()));
                o.set(P::Command, Value::Set(mine.iter().map(|r| command(&r.command)).collect()));
            }
        }
        // A hook may come as .sh and .ps1; the node names one of them.
        for (ext, p) in [("sh", P::Content), ("ps1", P::ContentPs1)] {
            let found = [".claude/hooks", ".claude/disabled/hooks"]
                .iter()
                .map(|dir| root.join(dir).join(format!("{}.{ext}", n.label)))
                .find(|f| f.is_file());
            if let Some(f) = found {
                o.set(p, content(&f));
            }
        }
    }

    /// Registrations that run no hook file, and what stands in front of a tool call.
    fn registrations(&mut self, snap: &Snapshot, regs: &[HookReg], all_off: bool) {
        let node = |r: &HookReg| r.hook.as_ref().and_then(|h| snap.model.node(&format!("hook:{h}")));
        let mut inline: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for r in regs.iter().filter(|r| node(r).is_none()) {
            inline.entry((r.source.clone(), event(r))).or_default().push(command(&r.command));
        }
        for ((source, event), mut commands) in inline {
            commands.sort();
            let mut o = Object { label: [event.clone(), event.clone()], from_settings: source == "settings", ..Object::default() };
            o.place.node = Some(source.clone());
            o.set(Property::Command, Value::Unnamed(commands));
            self.objects.insert((Domain::Hooks, format!("inline:{source}:{event}")), o);
        }
        for gate in TOOL_GATE_EVENTS {
            let by: BTreeSet<String> = regs
                .iter()
                .filter(|r| r.event == *gate && !node(r).is_some_and(|n| n.disabled))
                .map(|r| format!("{} -> {}", event(r), r.hook.clone().unwrap_or_else(|| command(&r.command))))
                .collect();
            if by.is_empty() {
                continue;
            }
            let mut o = Object { label: [gate.to_string(), gate.to_string()], from_settings: true, ..Object::default() };
            o.set(Property::Enabled, Value::Flag(!all_off));
            o.set(Property::GatedBy, if self.settings_unreadable { Value::Unavailable } else { Value::Set(by) });
            self.objects.insert((Domain::Gates, format!("tool:{gate}")), o);
        }
    }

    fn assessment(&mut self, report: &Json) {
        let categories = report.get("scores").and_then(|s| s.get("categories"));
        self.assessed = categories.is_some();
        self.overall = score(report, None).as_i64();
        let purposes = report.get("purposes");
        self.rules_not_applied = strings(purposes.and_then(|p| p.get("rules_not_applied")));
        let value = |v: Json| v.as_i64().map_or(Value::NotAssessed, Value::Number);
        let plain = |s: &str| Object { label: [s.to_string(), s.to_string()], ..Object::default() };

        let mut o = plain("Overall");
        o.label[1] = "総合".into();
        o.set(Property::Score, value(score(report, None)));
        if self.assessed {
            let capped = report.get("scores").and_then(|s| s.get("capped_by_safety")).and_then(Json::as_bool);
            o.set(Property::CappedBySafety, Value::Flag(capped.unwrap_or(false)));
            o.set(Property::Purposes, Value::Set(strings(purposes.and_then(|p| p.get("list")))));
        }
        self.objects.insert((Domain::Score, "overall".into()), o);
        for (category, ja) in rubric::CATEGORIES {
            let mut o = plain(category);
            o.label[1] = ja.to_string();
            let applies = categories.and_then(|c| c.get(category)).and_then(|c| c.get("applies")).and_then(Json::as_bool);
            if applies != Some(true) {
                self.categories_not_applied.insert(category.to_string());
            }
            o.set(Property::Score, if applies == Some(true) { value(score(report, Some(category))) } else { Value::NotAssessed });
            self.objects.insert((Domain::Score, format!("category:{category}")), o);
        }

        for f in report.get("findings").and_then(Json::as_array).into_iter().flatten() {
            let s = |k: &str| f.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
            let id = finding_identity(&s("key"));
            // The same finding twice in one repository (a skill named on two lines) is one object.
            if let Some(Value::Number(n)) = self.objects.get_mut(&(Domain::Findings, id.clone())).and_then(|o| o.properties.get_mut(&Property::Occurrences)) {
                *n += 1;
                continue;
            }
            let mut o = Object {
                label: [s("title"), s("title_ja")],
                place: Place { node: f.get("node").and_then(Json::as_str).map(slashes), file: f.get("evidence").and_then(Json::as_str).map(slashes) },
                rule: Some((s("rubric"), s("category"))),
                ..Object::default()
            };
            if let (true, Some(r)) = (line_check(&s("check")), rubric::RULES.iter().find(|r| r.check == s("check"))) {
                // The title carries the number that is not part of the identity.
                let name = id.rsplit('|').next().unwrap_or_default();
                o.label = r.title.map(|t| rubric::render(t, name, "..."));
            }
            o.set(Property::Severity, Value::Text(s("severity")));
            o.set(Property::Occurrences, Value::Number(1));
            self.objects.insert((Domain::Findings, id), o);
        }
    }
}

fn of_node(n: &Node) -> Object {
    let label = slashes(&n.label);
    Object {
        label: [label.clone(), label],
        place: Place { node: Some(n.id.clone()), file: n.file.as_deref().map(slashes) },
        ..Object::default()
    }
}

/// `PreToolUse Edit|Write`, with the seat when only that seat runs it. No matcher, an empty one
/// and `*` all mean every tool.
fn event(r: &HookReg) -> String {
    let mut s = r.event.clone();
    if !matches!(r.matcher.as_str(), "" | "*") {
        s = format!("{s} {}", r.matcher);
    }
    match r.source.strip_prefix("agent:") {
        Some(seat) => format!("{s} (in {seat})"),
        None => s,
    }
}

fn seat(o: &mut Object, n: &Node, fm: &BTreeMap<String, Json>) {
    use Property as P;
    // From the frontmatter: the graph keeps a trailing YAML comment in these two.
    for (key, p) in [("model", P::Model), ("effort", P::Effort)] {
        o.text(p, scalar(fm.get(key)));
    }
    for (key, p) in [
        ("name", P::DispatchName),
        ("maxTurns", P::MaxTurns),
        ("permissionMode", P::PermissionMode),
        ("tier", P::Tier),
        ("memory", P::Memory),
        ("isolation", P::Isolation),
        ("background", P::Background),
        ("omitClaudeMd", P::OmitClaudeMd),
        ("cacheTtl", P::CacheTtl),
    ] {
        match n.meta.get(key) {
            Some(Json::Bool(b)) => o.set(p, Value::Flag(*b)),
            Some(Json::Number(k)) if k.is_i64() => o.set(p, Value::Number(k.as_i64().unwrap_or_default())),
            other => o.text(p, scalar(other)),
        }
    }
    for (key, p) in [
        ("tools", P::Tools),
        ("disallowedTools", P::DisallowedTools),
        ("spawns", P::Spawns),
        ("skills", P::Skills),
        ("mcpServers", P::McpServers),
        ("hooks", P::SeatHooks),
    ] {
        if n.meta.get(key).is_some() {
            let mut list = strings(n.meta.get(key));
            if p == P::Tools {
                // `Agent(a, b)`: the names are compared as `Spawns`, in any order.
                list = list.into_iter().map(|t| if scan::spawn_targets(std::slice::from_ref(&t)).is_some() { "Agent".into() } else { t }).collect();
            }
            o.set(p, Value::Set(list));
        }
    }
}

fn rule(o: &mut Object, fm: &BTreeMap<String, Json>) {
    // From the frontmatter: the graph keeps the first eight paths.
    let paths: BTreeSet<String> = fm.get("paths").map(scan::as_list).unwrap_or_default().iter().map(|p| slashes(p)).collect();
    o.text(Property::Loads, Some(if paths.is_empty() { "always" } else { "by path" }.into()));
    if !paths.is_empty() {
        o.set(Property::Paths, Value::Set(paths));
    }
}
