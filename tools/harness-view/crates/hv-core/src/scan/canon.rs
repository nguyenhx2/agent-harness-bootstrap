//! The canonical serialisation of the graph and the `scan` command's file write.

use serde_json::{Map, Value};
use std::fs;
use std::path::Path;

/// Recursively rebuild a Value with object keys in sorted order. serde_json is
/// compiled with preserve_order (settings.json needs its key order kept), so
/// canonical outputs must sort explicitly.
pub fn sort_keys_deep(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for k in keys {
                out.insert(k.clone(), sort_keys_deep(&m[k]));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(sort_keys_deep).collect()),
        _ => v.clone(),
    }
}

/// Canonical serialization: sorted keys at every depth, two-space indent,
/// trailing newline, no timestamps.
pub fn to_canonical_json(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(&Sorted(v)).unwrap_or_else(|_| "{}".into());
    s.push('\n');
    s
}

/// A value serialised with the keys of every object in sorted order: the bytes of
/// `sort_keys_deep(v)` printed, without building that copy.
struct Sorted<'a>(&'a Value);

impl serde::Serialize for Sorted<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self.0 {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                let mut out = s.serialize_map(Some(keys.len()))?;
                for k in keys {
                    out.serialize_entry(k, &Sorted(&m[k]))?;
                }
                out.end()
            }
            Value::Array(a) => {
                let mut out = s.serialize_seq(Some(a.len()))?;
                for x in a {
                    out.serialize_element(&Sorted(x))?;
                }
                out.end()
            }
            other => serde::Serialize::serialize(other, s),
        }
    }
}

pub fn scan_to_file(root: &Path, out: Option<&Path>) -> std::io::Result<(usize, usize, String)> {
    let graph = super::scan(root);
    let n = graph["nodes"].as_array().map(|a| a.len()).unwrap_or(0);
    let m = graph["edges"].as_array().map(|a| a.len()).unwrap_or(0);
    let out_path = match out {
        // An explicit --out is the caller's own choice of place.
        Some(p) => {
            if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
                fs::create_dir_all(parent)?;
            }
            p.to_path_buf()
        }
        // The default sits inside the scanned repository, whose own links must
        // not carry the write anywhere else (watch mode rewrites it unattended).
        None => {
            let default_out = root.join(".claude").join("state").join("harness-graph.json");
            crate::contain::replaceable_file(root, &default_out)
                .map_err(|m| std::io::Error::new(std::io::ErrorKind::PermissionDenied, m))?
        }
    };
    // Atomic: a reader (the page, a hook) never sees half a graph, and a link
    // at the destination is replaced, not written through.
    crate::toggle::atomic_write(&out_path, &to_canonical_json(&graph))?;
    Ok((n, m, out_path.to_string_lossy().to_string()))
}
