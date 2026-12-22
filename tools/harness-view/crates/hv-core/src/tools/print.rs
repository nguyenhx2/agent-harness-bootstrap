//! A report as `harness-view tools` prints it. Both forms are the same bytes for the same files.

use super::table::{table, Text};
use super::{Cell, CellState, FileState, Reason, Report, ToolReport, ToolState};
use serde_json::{json, Map, Value};

/// English and Japanese.
type Words = [&'static str; 2];

impl ToolState {
    pub fn id(self) -> &'static str {
        match self {
            ToolState::Full => "full",
            ToolState::Partial => "partial",
            ToolState::None => "none",
        }
    }

    pub fn label(self) -> Words {
        match self {
            ToolState::Full => ["Set up", "設定済み"],
            ToolState::Partial => ["Partly set up", "一部設定済み"],
            ToolState::None => ["Not set up", "未設定"],
        }
    }
}

impl CellState {
    pub fn id(self) -> &'static str {
        match self {
            CellState::Absent => "absent",
            CellState::Native => "native",
            CellState::NativeIf => "native_if",
            CellState::Generated => "generated",
            CellState::Stale => "stale",
            CellState::Edited => "edited",
            CellState::Unverified => "unverified",
            CellState::Own => "own",
            CellState::Missing => "missing",
            CellState::NotSet => "not_set",
            CellState::Unsupported => "unsupported",
        }
    }

    pub fn label(self) -> Words {
        match self {
            CellState::Absent => ["not in this harness", "このハーネスにはない"],
            CellState::Native => ["read as it is", "そのまま読まれる"],
            CellState::NativeIf => ["read under a condition", "条件付きで読まれる"],
            CellState::Generated => ["written by the porter, in step", "移植スクリプトが作成、最新"],
            CellState::Stale => ["differs from its source", "元のファイルと異なる"],
            CellState::Edited => ["changed after the porter wrote it", "移植後に変更された"],
            CellState::Unverified => ["written by the porter, not verified", "移植スクリプトが作成、未確認"],
            CellState::Own => ["files of its own, not checked", "ツール専用のファイル、内容は未確認"],
            CellState::Missing => ["not written yet", "まだ作成されていない"],
            CellState::NotSet => ["nothing there", "何もない"],
            CellState::Unsupported => ["no place for it is documented", "置き場所の記載がない"],
        }
    }
}

impl FileState {
    pub fn id(self) -> &'static str {
        match self {
            FileState::Native => "native",
            FileState::Generated => "generated",
            FileState::Stale => "stale",
            FileState::Orphan => "orphan",
            FileState::Edited => "edited",
            FileState::Unverified => "unverified",
            FileState::Own => "own",
            FileState::Missing => "missing",
        }
    }
}

impl Reason {
    pub fn text(&self) -> [String; 2] {
        let n = self.count;
        let (one, s) = (n == 1, if n == 1 { "" } else { "s" });
        let (en, ja) = match self.id {
            "no-contract" => ("no instruction file that it reads".into(), "このツールが読む指示ファイルがありません".into()),
            "no-guard" => ("nothing in the repository stops a call".into(), "リポジトリに呼び出しを止めるものがありません".into()),
            "edited" => (format!("{n} file{s} changed after the porter wrote {}", if one { "it" } else { "them" }), format!("移植後に変更されたファイルが {n} 件あります")),
            "stale" => (format!("{n} cop{} from {} source", if one { "y differs" } else { "ies differ" }, if one { "its" } else { "their" }), format!("元のファイルと異なるコピーが {n} 件あります")),
            "can-add" => (format!("the porter can add {n} file{s}"), format!("移植スクリプトで {n} 件のファイルを追加できます")),
            "unverified" => (format!("{n} file{s} of the porter with no record that {} current", if one { "it is" } else { "they are" }), format!("移植スクリプトが作成し、最新かどうかの記録がないファイルが {n} 件あります")),
            "own-guards" => ("hook files of its own, not checked".into(), "ツール専用のフックファイルがありますが、内容は確認していません".into()),
            "guards-if" => ("guards run only under a condition".into(), "ガードは条件付きでしか動きません".into()),
            "warnings" => (format!("{n} warning{s}"), format!("警告が {n} 件あります")),
            "own-files" => (format!("{n} part{s} with files of its own, not checked"), format!("ツール専用のファイルを使う部分が {n} 件あり、内容は確認していません")),
            "not-set" => (format!("{n} part{s} with nothing in the tool's own place"), format!("ツール専用の置き場所に何もない部分が {n} 件あります")),
            _ => (format!("{n} part{s} read only under a condition"), format!("条件付きでしか読まれない部分が {n} 件あります")),
        };
        [en, ja]
    }
}

fn text(map: &'static std::collections::BTreeMap<String, Text>, id: &str) -> Words {
    map.get(id).map_or(["", ""], |t| [&t.en, &t.ja])
}

fn put(o: &mut Map<String, Value>, key: &str, [en, ja]: [&str; 2]) {
    o.insert(key.into(), json!(en));
    o.insert(format!("{key}_ja"), json!(ja));
}

fn sentence(kind: &'static std::collections::BTreeMap<String, Text>, id: &str) -> Map<String, Value> {
    let mut o = Map::new();
    o.insert("id".into(), json!(id));
    put(&mut o, "text", text(kind, id));
    o
}

pub fn to_json(r: &Report) -> Value {
    let t = table();
    let harness: Map<String, Value> =
        r.harness.iter().map(|(p, x)| (p.to_string(), json!({"count": x.count, "paths": x.paths}))).collect();
    json!({
        "version": 1,
        "table_version": t.version,
        "root": r.root,
        "harness": harness,
        "parts": t.parts,
        "tools": r.tools.iter().map(tool_json).collect::<Vec<_>>(),
    })
}

fn tool_json(r: &ToolReport) -> Value {
    let reasons: Vec<Value> = r
        .reasons
        .iter()
        .map(|x| {
            let [en, ja] = x.text();
            json!({"id": x.id, "count": x.count, "text": en, "text_ja": ja})
        })
        .collect();
    let mut o = Map::new();
    o.insert("id".into(), json!(r.tool.id));
    o.insert("name".into(), json!(r.tool.name));
    o.insert("state".into(), json!(r.state.id()));
    put(&mut o, "state_label", r.state.label());
    o.insert("reasons".into(), json!(reasons));
    o.insert("counts".into(), json!({"can_add": r.can_add, "stale": r.stale, "edited": r.edited, "limits": r.limits}));
    o.insert("recorded_target".into(), json!(r.recorded_target));
    o.insert("docs".into(), json!({"url": r.tool.docs, "read": r.tool.read, "version": r.tool.version}));
    o.insert("machine".into(), json!(r.tool.machine.iter().map(|m| sentence(&table().machine, m)).collect::<Vec<_>>()));
    o.insert("parts".into(), json!(r.cells.iter().map(cell_json).collect::<Vec<_>>()));
    Value::Object(o)
}

fn cell_json(c: &Cell) -> Value {
    let evidence: Vec<Value> = c
        .evidence
        .iter()
        .map(|e| json!({"path": e.path, "state": e.state.id(), "from": e.from, "shared": e.shared}))
        .collect();
    let warnings: Vec<Value> = c
        .warnings
        .iter()
        .map(|w| {
            let mut o = sentence(&table().warnings, w.id);
            o.insert("path".into(), json!(w.path));
            o.insert("detail".into(), json!(w.detail));
            Value::Object(o)
        })
        .collect();
    let mut o = Map::new();
    o.insert("part".into(), json!(c.part));
    o.insert("state".into(), json!(c.state.id()));
    put(&mut o, "state_label", c.state.label());
    o.insert("evidence".into(), json!(evidence));
    o.insert("warnings".into(), json!(warnings));
    o.insert("loss".into(), c.loss().map_or(Value::Null, |l| Value::Object(sentence(&table().losses, l))));
    o.insert("condition".into(), c.condition.map_or(Value::Null, |m| Value::Object(sentence(&table().machine, m))));
    // The page behind the state on show: the second way has a page of its own.
    let also = c.rule.also.as_ref().filter(|a| c.condition == Some(a.condition.as_str()));
    let (source, quote) = also.map_or((&c.rule.source, c.rule.quote.as_ref()), |a| (&a.source, Some(&a.quote)));
    o.insert("source".into(), json!({"url": source, "quote": quote, "stated": quote.is_some()}));
    Value::Object(o)
}

/// Repository text on one line of a terminal: a control character could move the cursor or
/// start an escape sequence.
fn line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// The paths of a cell: each one, or `folder/* (18 files)` for many of a kind in one folder.
/// `--json` always has every path.
fn paths(c: &Cell, ja: bool) -> String {
    let mut groups: Vec<(FileState, &str, Vec<&str>)> = Vec::new();
    for e in &c.evidence {
        let folder = e.path.rsplit_once('/').map_or("", |(d, _)| d);
        // A skill is a folder: many of them are one kind of file in the folder above.
        let folder = if e.path.ends_with("/SKILL.md") { folder.rsplit_once('/').map_or(folder, |(d, _)| d) } else { folder };
        match groups.iter_mut().find(|g| g.0 == e.state && g.1 == folder) {
            Some(g) => g.2.push(&e.path),
            None => groups.push((e.state, folder, vec![&e.path])),
        }
    }
    let mixed = groups.iter().any(|g| g.0 != groups[0].0);
    let word = |s: FileState| match s {
        FileState::Native => ["read as it is", "そのまま読まれる"],
        FileState::Generated => ["in step", "最新"],
        FileState::Stale => ["differs from its source", "元と異なる"],
        FileState::Orphan => ["its source is gone", "元のファイルがない"],
        FileState::Edited => ["changed", "変更あり"],
        FileState::Unverified => ["not verified", "未確認"],
        FileState::Own => ["its own", "ツール専用"],
        FileState::Missing => ["not there", "ない"],
    }[usize::from(ja)];
    let show = |(state, folder, all): &(FileState, &str, Vec<&str>)| {
        let what = match all.len() {
            0..=3 => all.iter().map(|p| line(p)).collect::<Vec<_>>().join(", "),
            n if ja => format!("{}/ ({n} 件)", line(folder)),
            n => format!("{}/ ({n} files)", line(folder)),
        };
        if mixed { format!("{what} [{}]", word(*state)) } else { what }
    };
    groups.iter().map(show).collect::<Vec<_>>().join(", ")
}

pub fn to_text(r: &Report, ja: bool) -> String {
    let (t, l) = (table(), usize::from(ja));
    let part = |p: &str| -> &'static str {
        let words: Words = match p {
            "contract" => ["instructions", "指示ファイル"],
            "rules" => ["rules", "ルール"],
            "seats" => ["agents", "エージェント"],
            "skills" => ["skills", "スキル"],
            "commands" => ["commands", "コマンド"],
            "guards" => ["guards", "ガード"],
            _ => ["deny list", "拒否リスト"],
        };
        words[l]
    };
    let mut out = format!("{}: {}\n", ["harness tools", "ハーネスのツール対応"][l], line(&r.root));
    let has: Vec<String> = r.harness.iter().map(|(p, x)| format!("{} {}", part(p), x.count)).collect();
    out.push_str(&format!("  {}\n", has.join(", ")));
    for x in &r.tools {
        let mut head: Vec<String> = x.reasons.first().map(|y| y.text()[l].clone()).into_iter().collect();
        if x.state != ToolState::None {
            let n = x.limits;
            head.push(if ja { format!("制限 {n} 件") } else { format!("{n} limit{}", if n == 1 { "" } else { "s" }) });
        }
        out.push_str(&format!("\n{}: {} - {}\n", x.tool.name, x.state.label()[l], head.join(["; ", "、"][l])));
        if x.state == ToolState::None {
            continue;
        }
        for y in x.reasons.iter().skip(1) {
            out.push_str(&format!("  {}: {}\n", ["also", "その他"][l], y.text()[l]));
        }
        for c in x.cells.iter().filter(|c| c.state != CellState::Absent) {
            let files = paths(c, ja);
            out.push_str(&format!("  {}: {}{}{files}\n", part(c.part), c.state.label()[l], if files.is_empty() { "" } else { " - " }));
            for w in &c.warnings {
                let detail = w.detail.as_ref().map(|d| format!(" ({})", line(d))).unwrap_or_default();
                out.push_str(&format!("    {}: {}{detail}: {}\n", ["warning", "警告"][l], line(&w.path), text(&t.warnings, w.id)[l]));
            }
            if let Some(m) = c.condition {
                out.push_str(&format!("    {}: {}\n", ["condition", "条件"][l], text(&t.machine, m)[l]));
            }
            if let Some(id) = c.loss() {
                out.push_str(&format!("    {}: {}\n", ["limit", "制限"][l], text(&t.losses, id)[l]));
            }
        }
        for m in &x.tool.machine {
            out.push_str(&format!("  {}: {}\n", ["on each machine", "各マシンで必要"][l], text(&t.machine, m)[l]));
        }
        let target = match x.recorded_target {
            Some(true) => ["yes", "はい"],
            Some(false) => ["no", "いいえ"],
            None => ["not recorded", "記録なし"],
        }[l];
        out.push_str(&format!("  {}: {target}\n", ["named as a target of this harness", "このハーネスの対象として記録"][l]));
        let version = x.tool.version.as_ref().map(|v| format!(" ({v})")).unwrap_or_default();
        out.push_str(&format!("  {}: {}{version}, {}\n", ["documentation read", "ドキュメントの確認日"][l], x.tool.read, x.tool.docs));
    }
    out
}
