//! The open folders as tabs (ADR 0012): which one a message is for, and what a tab is called.

use std::path::{Component, Path, PathBuf};

/// One opening of a folder. Never used twice in a run: the same folder opened again gets a new
/// one, so nothing meant for a closed tab can reach its successor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TabId(pub u64);

/// What the tab strip shows of one folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub id: TabId,
    /// The folder's name, with its nearest telling parent when another tab has the same name.
    pub name: String,
    /// The whole path, in the plain form.
    pub path: String,
    /// It changed while it was not on screen.
    pub changed: bool,
    /// It is being read for the first time, or again from nothing.
    pub busy: bool,
    /// An operation runs in it.
    pub running: bool,
    /// Why it could not be read, in the UI language; empty when it could.
    pub failed: String,
    pub has_plan: bool,
}

/// `path` as the user knows it: Windows answers a canonical path with a `\\?\` prefix.
pub fn plain(path: &Path) -> String {
    let p = path.display().to_string();
    match p.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => p.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(p),
    }
}

fn parts(p: &Path) -> Vec<String> {
    p.components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            Component::Prefix(_) => Some(plain(Path::new(c.as_os_str()))),
            _ => None,
        })
        .collect()
}

/// A name for each folder: its own, and for equal names the shortest run of parents that tells
/// them apart, `site (work)` beside `site (home)`.
pub fn names(roots: &[PathBuf]) -> Vec<String> {
    let all: Vec<Vec<String>> = roots.iter().map(|r| parts(r)).collect();
    // The last `n` parents of `p`, without its own name.
    let tail = |p: &[String], n: usize| {
        let up = &p[..p.len().saturating_sub(1)];
        up[up.len().saturating_sub(n)..].join("/")
    };
    all.iter()
        .enumerate()
        .map(|(i, p)| {
            let Some(name) = p.last() else { return plain(&roots[i]) };
            let same: Vec<&Vec<String>> = all.iter().enumerate().filter(|(j, q)| *j != i && q.last() == Some(name)).map(|(_, q)| q).collect();
            if same.is_empty() {
                return name.clone();
            }
            let n = (1..p.len()).find(|n| same.iter().all(|q| tail(q, *n) != tail(p, *n))).unwrap_or(p.len());
            match tail(p, n) {
                t if t.is_empty() => name.clone(),
                t => format!("{name} ({t})"),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_names_get_the_shortest_parent_that_tells_them_apart() {
        let n = |l: &[&str]| names(&l.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(n(&["/work/site", "/work/api"]), ["site", "api"]);
        assert_eq!(n(&["/work/site", "/home/site", "/home/api"]), ["site (work)", "site (home)", "api"]);
        assert_eq!(n(&["/a/x/site", "/b/x/site", "/b/y/site"]), ["site (a/x)", "site (b/x)", "site (y)"]);
        assert_eq!(n(&["/x/site", "/b/x/site"]), ["site (x)", "site (b/x)"]);
    }

    #[test]
    fn a_path_is_shown_in_its_plain_form() {
        assert_eq!(plain(Path::new(r"\\?\C:\work\site")), r"C:\work\site");
        assert_eq!(plain(Path::new(r"\\?\UNC\server\share\site")), r"\\server\share\site");
        assert_eq!(plain(Path::new("/work/site")), "/work/site");
    }
}
