//! A file of the repository, read for the detail pane and the Plan page (IMPLEMENTATION.md
//! section 3.2, slice B1), inside the access boundary and under a size cap.
//!
//! The boundary is the 1.x web preview's, moved here when `serve` went (ADR 0008), so the app
//! keeps it:
//!
//! - only `.claude/`, `docs/`, `.agent-base/` and the known instruction files are readable - an
//!   allow-list, because it stays right when the graph gains a node type, where widening it to the
//!   root would make the whole repository readable;
//! - an instruction file is admitted by its table entry (`instruction::from_rel`) and its path is
//!   rebuilt from that entry, never from the string that matched;
//! - containment is decided after canonicalising both sides, so `..`, an absolute path and a
//!   symlink or junction that leaves the root all fail the same prefix check;
//! - a file over `CAP` is not read at all (`Preview::TooLarge`), so a huge file costs one
//!   `metadata` call.
//!
//! JSON and YAML become an indented line model the UI draws as a tree; Markdown becomes blocks
//! (`markdown`); a file with a NUL byte or invalid UTF-8 is `Binary`.

use crate::markdown::{self, Block};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The largest file the preview reads, in bytes.
pub const CAP: u64 = 256 * 1024;

/// Subtrees the preview may read (see the module comment).
const READABLE: [&str; 3] = [".claude", "docs", ".agent-base"];

#[derive(Debug, Clone, PartialEq)]
pub enum Preview {
    /// `frontmatter` holds the `key: value` lines of a leading `---` block, as written.
    Markdown { frontmatter: Vec<(String, String)>, blocks: Vec<Block>, source: String },
    Json { lines: Vec<Line>, source: String },
    Yaml { lines: Vec<Line>, source: String },
    Text { source: String },
    Binary { bytes: u64 },
    TooLarge { bytes: u64 },
    /// Outside the boundary; the reason, in English for the log (the view words it for people).
    Refused(String),
    /// Not there, or not a file.
    Missing(String),
}

impl Preview {
    /// The text behind a rendered preview, for the raw view.
    pub fn source(&self) -> Option<&str> {
        match self {
            Preview::Markdown { source, .. }
            | Preview::Json { source, .. }
            | Preview::Yaml { source, .. }
            | Preview::Text { source } => Some(source),
            _ => None,
        }
    }
}

/// What a line of the JSON or YAML tree holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// `{` or `[` (or a YAML key with nothing after it): children follow, one level deeper.
    Open,
    /// `}` or `]`.
    Close,
    String,
    Number,
    Bool,
    Null,
    /// A YAML comment.
    Comment,
    /// Anything else (a YAML scalar this model does not type).
    Other,
}

/// One line of the tree: `key` (or "" in a list) and its `value` as it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub depth: usize,
    pub key: String,
    pub value: String,
    pub kind: LineKind,
}

/// Resolve `rel` for reading: inside the root and the readable subtrees, a file.
pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf, Preview> {
    let cleaned = rel.trim().replace('\\', "/");
    let refuse = |why: String| Err(Preview::Refused(why));
    if cleaned.is_empty() {
        return refuse("no path given".into());
    }
    if cleaned.starts_with('/') || cleaned.contains("://") || cleaned.split('/').any(|s| s == "..") {
        return refuse(format!("{rel} leaves the repository"));
    }
    if cleaned.chars().any(char::is_control) || cleaned.as_bytes().get(1) == Some(&b':') {
        return refuse(format!("{rel} is not a repository path"));
    }
    let first = cleaned.split('/').next().unwrap_or("");
    let instr = crate::instruction::from_rel(&cleaned).or_else(|| nested_instruction(&cleaned));
    if !READABLE.contains(&first) && instr.is_none() {
        return refuse(format!(
            "only .claude/, docs/, .agent-base/ and the known instruction files are readable, not {first}"
        ));
    }
    let root_c = root.canonicalize().map_err(|e| Preview::Refused(format!("the root cannot be resolved ({e})")))?;
    let target = match &instr {
        Some((sp, name)) => crate::instruction::build(&root_c, sp.key, name).map_err(Preview::Refused)?,
        None => {
            let mut p = root_c.clone();
            for part in cleaned.split('/').filter(|p| !p.is_empty() && *p != ".") {
                p.push(part);
            }
            p
        }
    };
    let target_c = target.canonicalize().map_err(|_| Preview::Missing(cleaned.clone()))?;
    // The decisive check: a link that left the root fails here although its text looked contained.
    if !target_c.starts_with(&root_c) {
        return refuse(format!("{rel} resolves outside the repository (through a link)"));
    }
    if !target_c.is_file() {
        return Err(Preview::Missing(cleaned));
    }
    Ok(target_c)
}

/// A per-folder `CLAUDE.md` or `AGENTS.md` (`src/api/CLAUDE.md`): admitted by the same table,
/// through its nested rule.
fn nested_instruction(rel: &str) -> Option<(&'static crate::instruction::Spec, String)> {
    let file = rel.rsplit('/').next()?;
    let spec = crate::instruction::FILES.iter().find(|s| s.nested && s.path == file)?;
    crate::instruction::nested_rel_ok(rel, spec.path).then(|| (spec, rel.to_string()))
}

/// Read `rel` of `root` for display.
pub fn read(root: &Path, rel: &str) -> Preview {
    let path = match resolve(root, rel) {
        Ok(p) => p,
        Err(p) => return p,
    };
    let bytes = match fs::metadata(&path) {
        Ok(m) => m.len(),
        Err(_) => return Preview::Missing(rel.to_string()),
    };
    if bytes > CAP {
        return Preview::TooLarge { bytes };
    }
    let mut buf = Vec::with_capacity(bytes as usize);
    // `take`: the file may have grown since `metadata`; the cap bounds memory either way.
    match fs::File::open(&path).and_then(|f| f.take(CAP + 1).read_to_end(&mut buf)) {
        Ok(_) if buf.len() as u64 > CAP => return Preview::TooLarge { bytes: buf.len() as u64 },
        Ok(_) => {}
        Err(_) => return Preview::Missing(rel.to_string()),
    }
    from_bytes(rel, buf)
}

/// The preview of `buf`, the contents of `rel`. Public so the presets can build one from fixture
/// text without a disk.
pub fn from_bytes(rel: &str, buf: Vec<u8>) -> Preview {
    let len = buf.len() as u64;
    if buf.iter().take(8192).any(|b| *b == 0) {
        return Preview::Binary { bytes: len };
    }
    let Ok(source) = String::from_utf8(buf) else {
        return Preview::Binary { bytes: len };
    };
    let lower = rel.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "md" | "mdc" | "markdown" => {
            let (fm, body) = markdown::split_frontmatter(&source);
            let frontmatter = fm.map(frontmatter_pairs).unwrap_or_default();
            let blocks = markdown::parse_at(rel, body);
            Preview::Markdown { frontmatter, blocks, source }
        }
        "json" => match serde_json::from_str::<Value>(&source) {
            Ok(v) => Preview::Json { lines: json_lines(&v), source },
            Err(_) => Preview::Text { source },
        },
        "yaml" | "yml" => Preview::Yaml { lines: yaml_lines(&source), source },
        _ => Preview::Text { source },
    }
}

/// The top-level `key: value` lines of a frontmatter block, in order. A nested value keeps its
/// raw text on the key's line, so nothing is hidden.
fn frontmatter_pairs(fm: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in fm.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t') || line.starts_with('-');
        match (indented, line.split_once(':')) {
            (false, Some((k, v))) => out.push((k.trim().to_string(), unquote(v.trim()))),
            _ => {
                if let Some(last) = out.last_mut() {
                    if !last.1.is_empty() {
                        last.1.push(' ');
                    }
                    last.1.push_str(line.trim());
                } else {
                    out.push((String::new(), line.trim().to_string()));
                }
            }
        }
    }
    out
}

fn unquote(v: &str) -> String {
    let b = v.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        return v.get(1..v.len() - 1).unwrap_or(v).to_string();
    }
    v.to_string()
}

/// A JSON value as indented lines, keys in file order (`preserve_order`).
pub fn json_lines(v: &Value) -> Vec<Line> {
    let mut out = Vec::new();
    json_into(&mut out, 0, String::new(), v);
    out
}

fn json_into(out: &mut Vec<Line>, depth: usize, key: String, v: &Value) {
    let leaf = |value: String, kind| Line { depth, key: key.clone(), value, kind };
    match v {
        Value::Object(m) if m.is_empty() => out.push(leaf("{}".into(), LineKind::Open)),
        Value::Array(a) if a.is_empty() => out.push(leaf("[]".into(), LineKind::Open)),
        Value::Object(m) => {
            out.push(leaf("{".into(), LineKind::Open));
            for (k, child) in m {
                json_into(out, depth + 1, k.clone(), child);
            }
            out.push(Line { depth, key: String::new(), value: "}".into(), kind: LineKind::Close });
        }
        Value::Array(a) => {
            out.push(leaf("[".into(), LineKind::Open));
            for child in a {
                json_into(out, depth + 1, String::new(), child);
            }
            out.push(Line { depth, key: String::new(), value: "]".into(), kind: LineKind::Close });
        }
        Value::String(s) => out.push(leaf(serde_json::to_string(s).unwrap_or_default(), LineKind::String)),
        Value::Number(n) => out.push(leaf(n.to_string(), LineKind::Number)),
        Value::Bool(b) => out.push(leaf(b.to_string(), LineKind::Bool)),
        Value::Null => out.push(leaf("null".into(), LineKind::Null)),
    }
}

/// YAML as indented lines. No YAML parser: each line keeps its own text, split at the first
/// `: ` into key and value, with its depth from the indentation. That is enough to draw a tree
/// and cannot misread a document, because nothing is interpreted.
pub fn yaml_lines(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    // The indentation step: the smallest non-zero indent in the file (2 by convention).
    let step = text
        .lines()
        .map(|l| l.len() - l.trim_start_matches(' ').len())
        .filter(|n| *n > 0)
        .min()
        .unwrap_or(2)
        .max(1);
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        let depth = indent / step;
        let body = line.trim_start();
        if body.starts_with('#') {
            out.push(Line { depth, key: String::new(), value: body.to_string(), kind: LineKind::Comment });
            continue;
        }
        let (key, value) = match yaml_split(body) {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (String::new(), body.to_string()),
        };
        let kind = if value.is_empty() && !key.is_empty() {
            LineKind::Open
        } else {
            scalar_kind(value.trim_start_matches("- "))
        };
        out.push(Line { depth, key, value, kind });
    }
    out
}

/// `key: value` or `key:` at the top of `body`, outside quotes; `- item` stays whole.
fn yaml_split(body: &str) -> Option<(&str, &str)> {
    let mut quote: Option<char> = None;
    for (i, c) in body.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if i == 0 || body.get(..i).is_some_and(|s| s.ends_with(' ')) => quote = Some(c),
            (None, ':') => {
                let rest = body.get(i + 1..)?;
                if rest.is_empty() || rest.starts_with(' ') {
                    let key = body.get(..i)?;
                    if key.starts_with("- ") {
                        return None;
                    }
                    return Some((key, rest.trim()));
                }
            }
            _ => {}
        }
    }
    None
}

fn scalar_kind(v: &str) -> LineKind {
    let t = v.trim();
    if t.starts_with('"') || t.starts_with('\'') {
        LineKind::String
    } else if matches!(t, "true" | "false" | "yes" | "no") {
        LineKind::Bool
    } else if matches!(t, "null" | "~" | "") {
        LineKind::Null
    } else if t.parse::<f64>().is_ok() {
        LineKind::Number
    } else {
        LineKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Sandbox;

    fn repo(sb: &Sandbox) -> PathBuf {
        sb.repo("fixture")
    }

    #[test]
    fn markdown_json_yaml_and_text_render() {
        let sb = Sandbox::new();
        let root = repo(&sb);
        match read(&root, ".claude/agents/app-dev.md") {
            Preview::Markdown { frontmatter, blocks, source } => {
                assert!(frontmatter.iter().any(|(k, _)| k == "name"), "{frontmatter:?}");
                assert!(!blocks.is_empty());
                assert!(source.starts_with("---"));
            }
            other => panic!("{other:?}"),
        }
        match read(&root, ".claude/settings.json") {
            Preview::Json { lines, .. } => {
                assert_eq!(lines[0].value, "{");
                assert!(lines.iter().any(|l| l.key == "hooks" && l.kind == LineKind::Open));
                assert_eq!(lines.last().map(|l| l.value.as_str()), Some("}"));
            }
            other => panic!("{other:?}"),
        }
        fs::write(root.join("docs/x.yaml"), "a: 1\nb:\n  - \"two\"\n  c: true # x\n# note\n").unwrap();
        match read(&root, "docs/x.yaml") {
            Preview::Yaml { lines, .. } => {
                assert_eq!(lines[0], Line { depth: 0, key: "a".into(), value: "1".into(), kind: LineKind::Number });
                assert_eq!(lines[1].kind, LineKind::Open);
                assert_eq!(lines[2], Line { depth: 1, key: String::new(), value: "- \"two\"".into(), kind: LineKind::String });
                assert_eq!(lines[3].key, "c");
                assert_eq!(lines[4].kind, LineKind::Comment);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(read(&root, ".claude/hooks/graph-stale.sh"), Preview::Text { .. }));
        assert!(matches!(read(&root, "AGENTS.md"), Preview::Markdown { .. }), "a root instruction file is readable");
        assert!(matches!(read(&root, "src/CLAUDE.md"), Preview::Markdown { .. }), "a nested CLAUDE.md is readable");
    }

    /// The acceptance cases of slice B1: a path outside the root, a symlink out and an oversized
    /// file are refused.
    #[test]
    fn the_boundary_refuses_escapes_links_out_and_large_files() {
        let sb = Sandbox::new();
        let root = repo(&sb);
        for bad in ["../outside.md", ".claude/../../x", "/etc/passwd", "C:/Windows/win.ini", "src/app/main.ts", "README.md", "", "docs/\u{0}x"] {
            assert!(matches!(read(&root, bad), Preview::Refused(_)), "{bad} was not refused: {:?}", read(&root, bad));
        }
        assert!(matches!(read(&root, "docs/none.md"), Preview::Missing(_)));
        assert!(matches!(read(&root, "docs"), Preview::Missing(_)), "a folder is not a file");

        fs::write(root.join("docs/big.md"), vec![b'a'; CAP as usize + 1]).unwrap();
        assert_eq!(read(&root, "docs/big.md"), Preview::TooLarge { bytes: CAP + 1 });
        fs::write(root.join("docs/bin.md"), b"a\0b").unwrap();
        assert!(matches!(read(&root, "docs/bin.md"), Preview::Binary { .. }));

        let outside = sb.dir.join("secret.md");
        fs::write(&outside, "secret").unwrap();
        let link = root.join("docs/leak.md");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&outside, &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&outside, &link).is_ok();
        if made {
            assert!(matches!(read(&root, "docs/leak.md"), Preview::Refused(_)), "a link out was followed");
        } else {
            eprintln!("SKIP: this machine refused to create a symlink");
        }
        // A junction or directory link out, the Windows way that needs no privilege.
        let dir_link = root.join("docs").join("out");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&sb.dir, &dir_link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(&sb.dir, &dir_link).is_ok()
            || std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&dir_link)
                .arg(&sb.dir)
                .output()
                .is_ok_and(|o| o.status.success());
        if made {
            assert!(matches!(read(&root, "docs/out/secret.md"), Preview::Refused(_)), "a junction out was followed");
        } else {
            eprintln!("SKIP: this machine refused to create a directory link");
        }
    }

    #[test]
    fn json_lines_keep_order_and_types() {
        let v: Value = serde_json::from_str(r#"{"z": 1, "a": [true, null, "s"], "e": {}}"#).unwrap();
        let l = json_lines(&v);
        let keys: Vec<&str> = l.iter().map(|x| x.key.as_str()).collect();
        assert_eq!(keys, ["", "z", "a", "", "", "", "", "e", ""]);
        assert_eq!(l[3].kind, LineKind::Bool);
        assert_eq!(l[4].kind, LineKind::Null);
        assert_eq!(l[5].value, "\"s\"");
        assert_eq!(l[7].value, "{}");
    }
}
