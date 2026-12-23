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
//! Markdown becomes blocks (`markdown`) and the fields of its head (`frontmatter`); every text is
//! marked for its colours here, off the UI thread (`code`); a file with a NUL byte or invalid UTF-8
//! is `Binary`.

use crate::code::{Code, Lang};
use crate::frontmatter::{self, Field};
use crate::markdown::{self, Block};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The largest file the preview reads, in bytes.
pub const CAP: u64 = 256 * 1024;

/// Subtrees the preview may read (see the module comment).
const READABLE: [&str; 3] = [".claude", "docs", ".agent-base"];

#[derive(Debug, Clone, PartialEq)]
pub enum Preview {
    /// `frontmatter` holds the fields of a leading `---` block.
    Markdown { frontmatter: Vec<Field>, blocks: Vec<Block>, code: Arc<Code> },
    /// `tidy` is the same JSON printed with two spaces.
    Json { tidy: Arc<Code>, code: Arc<Code> },
    /// Any other text, and JSON that cannot be read as such.
    Text { code: Arc<Code> },
    Binary { bytes: u64 },
    TooLarge { bytes: u64 },
    /// Outside the boundary; the reason, in English for the log (the view words it for people).
    Refused(String),
    /// Not there, or not a file.
    Missing(String),
}

impl Preview {
    /// The text of the file as it is on disk.
    pub fn code(&self) -> Option<&Arc<Code>> {
        match self {
            Preview::Markdown { code, .. } | Preview::Json { code, .. } | Preview::Text { code } => Some(code),
            _ => None,
        }
    }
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
    let code = Arc::new(Code::of_file(rel, source));
    let source = code.text();
    match code.lang() {
        Lang::Markdown => {
            let (fm, body) = markdown::split_frontmatter(source);
            let frontmatter = fm.map(frontmatter::fields).unwrap_or_default();
            let blocks = markdown::parse_at(rel, body);
            Preview::Markdown { frontmatter, blocks, code }
        }
        Lang::Json if serde_json::from_str::<serde::de::IgnoredAny>(source).is_ok() => {
            let tidy = Arc::new(Code::new(Lang::Json, tidy_json(source)));
            Preview::Json { tidy, code }
        }
        _ => Preview::Text { code },
    }
}

/// `source`, which is valid JSON, one entry on each line with two spaces for each level. Only the
/// blanks between the parts change: names, numbers and doubled keys stay as the file has them.
fn tidy_json(source: &str) -> String {
    let mut out = String::with_capacity(source.len() * 2);
    let mut depth = 0usize;
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    let (mut quoted, mut escaped) = (false, false);
    let mut it = source.chars().peekable();
    while let Some(c) = it.next() {
        if quoted {
            out.push(c);
            quoted = escaped || c != '"';
            escaped = c == '\\' && !escaped;
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                out.push(c);
            }
            '{' | '[' => {
                out.push(c);
                while it.next_if(|c| c.is_ascii_whitespace()).is_some() {}
                if let Some(close) = it.next_if(|c| matches!(c, '}' | ']')) {
                    out.push(close);
                } else {
                    depth += 1;
                    line(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                line(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                line(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_ascii_whitespace() => {}
            c => out.push(c),
        }
    }
    out.push('\n');
    out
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
            Preview::Markdown { frontmatter, blocks, code } => {
                assert!(frontmatter.iter().any(|f| f.key == "name"), "{frontmatter:?}");
                assert!(!blocks.is_empty());
                assert!(code.text().starts_with("---"));
            }
            other => panic!("{other:?}"),
        }
        match read(&root, ".claude/settings.json") {
            Preview::Json { tidy, code } => {
                assert_eq!(code.text(), fs::read_to_string(root.join(".claude/settings.json")).unwrap());
                assert!(tidy.text().starts_with("{\n  \"") && tidy.text().ends_with("}\n"));
            }
            other => panic!("{other:?}"),
        }
        fs::write(root.join("docs/x.yaml"), "a: 1\n").unwrap();
        fs::write(root.join("docs/x.json"), "{ not json\n").unwrap();
        for (file, lang) in [("docs/x.yaml", Lang::Yaml), ("docs/x.json", Lang::Json)] {
            assert!(matches!(read(&root, file), Preview::Text { code } if code.lang() == lang), "{file}");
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
    fn tidy_json_changes_only_the_blanks() {
        let src = r#"{"z":1.50,"a":[true,null,"s, {\" :"],"e":{ },"z":[ ],"n":{"k":[1,{"x":"\\"}]}}"#;
        let want = "{\n  \"z\": 1.50,\n  \"a\": [\n    true,\n    null,\n    \"s, {\\\" :\"\n  ],\n  \"e\": {},\n  \"z\": [],\n  \"n\": {\n    \"k\": [\n      1,\n      {\n        \"x\": \"\\\\\"\n      }\n    ]\n  }\n}\n";
        assert_eq!(tidy_json(src), want);
        assert_eq!(tidy_json(want), want);
    }
}
