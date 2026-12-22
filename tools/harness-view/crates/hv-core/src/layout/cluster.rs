//! Clusters for a graph too large to read node by node (ADR 0007, point 7): every node folds into
//! one node for its group (a top-level folder), except the groups the user expanded. Edges between
//! groups are kept once per direction; edges inside a folded group disappear into it.

use super::{GraphInput, InEdge, InNode, LABEL_MAX_COLS, fit_label};
use std::collections::{BTreeMap, BTreeSet};

/// A graph with more nodes than this opens clustered.
pub const CLUSTER_ABOVE: usize = 150;

/// The prefix of a cluster node's id; the rest is the group.
pub const CLUSTER_PREFIX: &str = "cluster:";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Clustered {
    pub input: GraphInput,
    /// For each node of `input`: the group it stands for when it is a cluster node.
    pub cluster_of: Vec<Option<String>>,
    /// How many original nodes each output node stands for (1 for a plain node).
    pub members: Vec<usize>,
}

/// Fold `input` by `InNode::group`, keeping the groups in `expanded` open.
pub fn cluster(input: &GraphInput, expanded: &BTreeSet<String>) -> Clustered {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let mut min_col: BTreeMap<&str, Option<u32>> = BTreeMap::new();
    for n in &input.nodes {
        *count.entry(n.group.as_str()).or_default() += 1;
        let c = min_col.entry(n.group.as_str()).or_insert(n.column);
        *c = match (*c, n.column) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
    let mut out = Clustered::default();
    let mut map = vec![0usize; input.nodes.len()];
    let mut cluster_at: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, n) in input.nodes.iter().enumerate() {
        if expanded.contains(&n.group) {
            map[i] = out.input.nodes.len();
            out.input.nodes.push(n.clone());
            out.cluster_of.push(None);
            out.members.push(1);
            continue;
        }
        if let Some(&at) = cluster_at.get(n.group.as_str()) {
            map[i] = at;
            continue;
        }
        let at = out.input.nodes.len();
        cluster_at.insert(n.group.as_str(), at);
        map[i] = at;
        let size = count.get(n.group.as_str()).copied().unwrap_or(1);
        let name = if n.group.is_empty() { "(root)".to_string() } else { n.group.clone() };
        let (label, cut) = fit_label(&name, LABEL_MAX_COLS);
        out.input.nodes.push(InNode {
            id: format!("{CLUSTER_PREFIX}{}", n.group),
            kind: "cluster".into(),
            full: if cut { name.clone() } else { String::new() },
            tone: "cluster".into(),
            disabled: false,
            label,
            badge: size.to_string(),
            column: min_col.get(n.group.as_str()).copied().flatten(),
            order: n.group.clone(),
            fixed_order: false,
            group: n.group.clone(),
        });
        out.cluster_of.push(Some(n.group.clone()));
        out.members.push(size);
    }
    let mut seen: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for e in &input.edges {
        let (Some(&from), Some(&to)) = (map.get(e.from), map.get(e.to)) else { continue };
        if from == to && (out.cluster_of[from].is_some() || e.from != e.to) {
            continue;
        }
        match seen.get(&(from, to)) {
            Some(&k) => {
                out.input.edges[k].off |= e.off;
                // Edges of several kinds in one: no single name would be true of it.
                if out.input.edges[k].kind != e.kind {
                    out.input.edges[k].kind.clear();
                }
                if out.input.edges[k].word != e.word {
                    out.input.edges[k].word.clear();
                }
            }
            None => {
                seen.insert((from, to), out.input.edges.len());
                out.input.edges.push(InEdge { from, to, kind: e.kind.clone(), word: e.word.clone(), off: e.off });
            }
        }
    }
    out
}
