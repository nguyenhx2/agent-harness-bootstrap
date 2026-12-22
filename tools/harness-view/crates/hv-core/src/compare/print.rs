//! A comparison as `harness-view compare` prints it. Both forms are the same bytes for the same
//! two folders: no time, no order that depends on the machine.

use super::{filter, Comparison, Domain, Filter, Property, Row, Side, State, Value};
use serde_json::{json, Map, Value as Json};
use std::fmt;

/// The value as shown in a cell. A hash is shown by its first 12 characters.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Text(s) => f.write_str(s),
            Value::Number(n) => write!(f, "{n}"),
            Value::Flag(b) => f.write_str(if *b { "yes" } else { "no" }),
            Value::Set(s) if s.is_empty() => f.write_str("none"),
            Value::Set(s) => f.write_str(&s.iter().map(String::as_str).collect::<Vec<_>>().join(", ")),
            Value::Unnamed(l) => f.write_str(&l.join("; ")),
            Value::Hash(h) => f.write_str(h.get(..12).unwrap_or(h)),
            Value::Object(facts) if facts.is_empty() => f.write_str("present"),
            Value::Object(facts) => {
                let one = |(p, v): &(Property, Value)| match (p, v) {
                    (Property::Enabled, _) => "disabled".to_string(),
                    (Property::Tools, n) => format!("{n} tools"),
                    (_, v) => v.to_string(),
                };
                f.write_str(&facts.iter().map(one).collect::<Vec<_>>().join(", "))
            }
            Value::NotAssessed => f.write_str("not assessed"),
            Value::Unavailable => f.write_str("unavailable"),
        }
    }
}

fn value_json(v: &Option<Value>) -> Json {
    match v {
        None => Json::Null,
        Some(Value::Number(n)) => json!(n),
        Some(Value::Flag(b)) => json!(b),
        Some(Value::Set(s)) => json!(s),
        Some(Value::Unnamed(l)) => json!(l),
        Some(Value::Text(s) | Value::Hash(s)) => json!(s),
        Some(o @ Value::Object(_)) => json!(o.to_string()),
        // The row's `state` says which.
        Some(Value::NotAssessed | Value::Unavailable) => Json::Null,
    }
}

fn side_json(s: &Side, score: Option<i64>) -> Json {
    match s {
        Side::Ready(d) => json!({"root": d.root, "score": score, "problem": null}),
        Side::Failed(why) => json!({"root": null, "score": null, "problem": why}),
        Side::Missing => json!({"root": null, "score": null, "problem": "not scanned"}),
    }
}

pub fn to_json(a: &Side, b: &Side, c: &Comparison) -> Json {
    let mut domains = Map::new();
    for (d, n) in &c.summary.domains {
        let counts: Map<String, Json> = State::ALL.iter().map(|s| (s.as_str().to_string(), json!(n.of(*s)))).collect();
        domains.insert(d.as_str().into(), Json::Object(counts));
    }
    let rows: Vec<Json> = c
        .rows
        .iter()
        .map(|r| {
            json!({
                "domain": r.domain.as_str(), "object": r.object, "label": r.label[0],
                "property": r.property.map(|p| p.as_str()), "state": r.state.as_str(),
                "a": value_json(&r.a), "b": value_json(&r.b),
                "added": r.added, "removed": r.removed,
            })
        })
        .collect();
    json!({
        "version": 1,
        "a": side_json(a, c.summary.score_a),
        "b": side_json(b, c.summary.score_b),
        "score_difference": c.summary.score_difference,
        "differences": c.summary.differences(),
        "domains": domains,
        "rows": rows,
    })
}

/// Repository text on one line of a terminal: a control character could move the cursor or
/// start an escape sequence.
fn line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// Everything that is not identical, by domain.
pub fn to_text(a: &Side, b: &Side, c: &Comparison) -> String {
    let mut out = String::from("harness comparison\n");
    for (name, side) in [("A", a), ("B", b)] {
        let what = match side {
            Side::Ready(d) => d.root.clone(),
            Side::Failed(why) => format!("unavailable: {why}"),
            Side::Missing => "not scanned".into(),
        };
        out.push_str(&format!("  {name}: {}\n", line(&what)));
    }
    let score = |s: Option<i64>| s.map_or("not assessed".into(), |s| s.to_string());
    let s = &c.summary;
    out.push_str(&format!("  score: {} -> {}", score(s.score_a), score(s.score_b)));
    if let Some(d) = s.score_difference {
        out.push_str(&format!(" ({d:+})"));
    }
    out.push_str(&format!("\n  differences: {}\n", s.differences()));
    for (domain, n) in &s.domains {
        let counts: Vec<String> =
            State::ALL.iter().filter(|s| n.of(**s) > 0).map(|s| format!("{} {}", n.of(*s), s.as_str())).collect();
        out.push_str(&format!("    {:<18} {}\n", domain.as_str(), counts.join(", ")));
    }
    for domain in Domain::ALL {
        let rows = filter(&c.rows, &Filter { domain: Some(domain), only_differences: true, ..Filter::default() });
        if rows.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{}\n", domain.as_str()));
        let mut last = None;
        for r in rows {
            if last != Some(&r.object) {
                out.push_str(&format!("  {}\n", line(&r.label[0])));
                last = Some(&r.object);
            }
            out.push_str(&format!("    {}\n", line(&row_text(r))));
        }
    }
    out
}

fn row_text(r: &Row) -> String {
    let cell = |v: &Option<Value>| v.as_ref().map_or("not set".into(), |v| v.to_string());
    let what = match r.property {
        None => match (r.state, &r.a, &r.b) {
            (State::OnlyA, Some(v), _) | (State::OnlyB, _, Some(v)) => return format!("{}: {v}", r.state.as_str()),
            _ => String::new(),
        },
        Some(p) => format!("{}: ", p.as_str()),
    };
    let values = if r.added.is_empty() && r.removed.is_empty() {
        format!("{} -> {}", cell(&r.a), cell(&r.b))
    } else {
        let signed = |sign: char, l: &[String]| l.iter().map(|x| format!("{sign} {x}")).collect::<Vec<_>>();
        [signed('-', &r.removed), signed('+', &r.added)].concat().join(", ")
    };
    let note = if r.state == State::Changed { String::new() } else { format!(" [{}]", r.state.as_str()) };
    format!("{what}{values}{note}")
}
