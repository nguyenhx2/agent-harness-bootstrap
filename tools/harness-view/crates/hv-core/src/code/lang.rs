//! Which language a file, or a fenced block, is written in.

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Lang {
    #[default]
    Plain,
    Markdown,
    Json,
    Yaml,
    Toml,
    Shell,
    PowerShell,
    Python,
    /// JavaScript and TypeScript.
    Script,
    Rust,
    Html,
    Css,
}

impl Lang {
    /// From the first word of a fence, or from a file's extension.
    pub fn named(name: &str) -> Lang {
        // `{.rust}`, `rust,ignore`
        let n = name.trim_start_matches(['{', '.']);
        let n = n.split([',', '}', ':']).next().unwrap_or("").to_ascii_lowercase();
        match n.as_str() {
            "md" | "mdc" | "mdx" | "markdown" => Lang::Markdown,
            "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "webmanifest" => Lang::Json,
            "yaml" | "yml" => Lang::Yaml,
            "toml" => Lang::Toml,
            "sh" | "bash" | "zsh" | "ksh" | "shell" | "console" | "shell-session" | "bats" => Lang::Shell,
            "ps1" | "psm1" | "psd1" | "powershell" | "pwsh" | "ps" => Lang::PowerShell,
            "py" | "pyi" | "pyw" | "python" | "python3" => Lang::Python,
            "js" | "mjs" | "cjs" | "jsx" | "javascript" | "node" | "ts" | "mts" | "cts" | "tsx" | "typescript" => Lang::Script,
            "rs" | "rust" => Lang::Rust,
            "html" | "htm" | "xhtml" | "xml" | "svg" | "vue" | "svelte" => Lang::Html,
            "css" | "scss" | "less" => Lang::Css,
            _ => Lang::Plain,
        }
    }

    /// From a file's name, or from the first line of one without an extension.
    pub fn of_file(path: &str, text: &str) -> Lang {
        let name = path.rsplit(['/', '\\']).next().unwrap_or("");
        match name.rsplit_once('.') {
            Some((_, ext)) => Lang::named(ext),
            None => {
                let Some(line) = text.lines().next().and_then(|l| l.strip_prefix("#!")) else { return Lang::Plain };
                let has = |w: &str| line.contains(w);
                match () {
                    _ if has("python") => Lang::Python,
                    _ if has("node") || has("deno") || has("bun") => Lang::Script,
                    _ if has("pwsh") => Lang::PowerShell,
                    _ if has("sh") => Lang::Shell,
                    _ => Lang::Plain,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_or_a_first_line_says_the_language() {
        for (path, text, want) in [
            (".claude/settings.json", "", Lang::Json),
            ("a/b.YML", "", Lang::Yaml),
            ("CLAUDE.md", "", Lang::Markdown),
            (".githooks/pre-commit", "#!/usr/bin/env bash\n", Lang::Shell),
            ("bin/x", "#!/usr/bin/env python3\n", Lang::Python),
            ("LICENSE", "MIT", Lang::Plain),
            ("a.d.ts", "", Lang::Script),
        ] {
            assert_eq!(Lang::of_file(path, text), want, "{path}");
        }
        for (word, want) in [("rust,ignore", Lang::Rust), ("{.python}", Lang::Python), ("", Lang::Plain), ("mermaid", Lang::Plain)] {
            assert_eq!(Lang::named(word), want, "{word}");
        }
    }
}
