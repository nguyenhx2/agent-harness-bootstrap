//! The open folders as tabs (ADR 0012): which one a message is for, and what a tab is called.

use crate::paths::shown;
use std::path::{Component, Path, PathBuf};

/// One opening of a folder. Never used twice in a run: the same folder opened again gets a new
/// one, so nothing meant for a closed tab can reach its successor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TabId(pub u64);

/// What the tab strip shows of one folder.
#[derive(Debug, Clone, Default, PartialEq)]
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
    /// Something typed in it is not saved.
    pub draft: bool,
    /// Why it could not be read, in the UI language; empty when it could.
    pub failed: String,
    /// The folder is not there: the reason in `failed` is that one.
    pub missing: bool,
    pub has_plan: bool,
}

fn parts(p: &Path) -> Vec<String> {
    p.components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            Component::Prefix(_) => Some(shown(Path::new(c.as_os_str()))),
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
            let Some(name) = p.last() else { return shown(&roots[i]) };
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

/// Names that share this many letters read the same once a tab is narrow.
const SAME_START: usize = 6;

/// Where each name is cut when it has to be shortened: what is before the place gives way first,
/// and what is after it, the part that tells the name from the ones that start alike, stays. The
/// whole length for a name that starts like no other.
pub fn cuts(names: &[String]) -> Vec<usize> {
    let shared = |a: &str, b: &str| a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum::<usize>();
    names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let same = names.iter().enumerate().filter(|(j, other)| *j != i && *other != name).map(|(_, other)| shared(name, other)).max().unwrap_or(0);
            if name[..same].chars().count() < SAME_START {
                return name.len();
            }
            // From the start of the word that differs, so "-14" and "-4" are read as they are.
            let sep = |c: char| ['-', '_', ' ', '.', '/'].contains(&c);
            // One name ends where the other goes on with a word of its own.
            if name[same..].starts_with(sep) && name.len() > same + 1 {
                return same + 1;
            }
            let word = name[..same].rfind(['-', '_', ' ', '.', '(', '/']).map(|at| if name[at..].starts_with('(') { at } else { at + 1 });
            match word.filter(|at| *at < name.len()) {
                Some(at) => at,
                None if same < name.len() => same,
                // It is the start of another name, and one word: its last letters say it ends here.
                None => name.char_indices().rev().nth(3).map_or(0, |(at, _)| at),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortened_name_keeps_the_part_that_differs() {
        let tails = |l: &[&str]| {
            let names: Vec<String> = l.iter().map(|n| n.to_string()).collect();
            cuts(&names).iter().zip(&names).map(|(at, n)| n[*at..].to_string()).collect::<Vec<_>>()
        };
        assert_eq!(tails(&["service-with-a-long-name-4", "service-with-a-long-name-14", "docs"]), ["4", "14", ""]);
        assert_eq!(tails(&["payments-api-prod", "payments-web-prod"]), ["api-prod", "web-prod"]);
        assert_eq!(tails(&["example-repo (work)", "example-repo (home)"]), ["(work)", "(home)"]);
        // One name is the start of the other, with and without words.
        assert_eq!(tails(&["harness-view", "harness-view-site"]), ["view", "site"]);
        assert_eq!(tails(&["harnessview", "harnessviewer"]), ["view", "er"]);
        // Nothing alike, and letters of more than one byte.
        assert_eq!(tails(&["api", "app", "site"]), ["", "", ""]);
        assert_eq!(tails(&["請求管理システム開発", "請求管理システム検証"]), ["開発", "検証"]);
    }

    #[test]
    fn equal_names_get_the_shortest_parent_that_tells_them_apart() {
        let n = |l: &[&str]| names(&l.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(n(&["/work/site", "/work/api"]), ["site", "api"]);
        assert_eq!(n(&["/work/site", "/home/site", "/home/api"]), ["site (work)", "site (home)", "api"]);
        assert_eq!(n(&["/a/x/site", "/b/x/site", "/b/y/site"]), ["site (a/x)", "site (b/x)", "site (y)"]);
        assert_eq!(n(&["/x/site", "/b/x/site"]), ["site (x)", "site (b/x)"]);
    }
}
