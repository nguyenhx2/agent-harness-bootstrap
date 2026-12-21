//! Token counts and list prices (slice C3, ADR 0005 point 8). Adapted from ccsk (MIT),
//! src/usage.rs.
//!
//! The prices are this repository's one pricing data file,
//! `harness-bootstrap/assets/references/pricing.json`, compiled in with `include_str!`: no price
//! is typed here. A model the file does not name has no price, so its cost is unknown, never zero.
//! The file carries no cache-write price; tokens written to the cache are counted but not priced,
//! and a cost that leaves them out says so (`Cost::partial`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const PRICING: &str = include_str!("../../../../../harness-bootstrap/assets/references/pricing.json");

/// The tokens of one reply, or a sum of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Tokens {
    /// `message.usage` of a transcript reply.
    pub fn from_usage(u: &Value) -> Option<Tokens> {
        let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
        u.is_object().then(|| Tokens {
            input: n("input_tokens"),
            output: n("output_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
        })
    }

    pub fn is_empty(&self) -> bool {
        *self == Tokens::default()
    }

    pub fn add(&mut self, o: &Tokens) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_write += o.cache_write;
    }

    /// What the context held at this reply: everything that went in.
    pub fn context(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }

    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

/// Tokens per model.
pub type Usage = BTreeMap<String, Tokens>;

/// USD per million tokens, from the pricing file.
#[derive(Debug, Clone, PartialEq)]
pub struct Price {
    pub id: String,
    pub label: String,
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    /// Not in the pricing file today; read when it appears.
    pub cache_write: Option<f64>,
}

pub fn prices() -> &'static [Price] {
    static P: OnceLock<Vec<Price>> = OnceLock::new();
    P.get_or_init(|| parse_prices(PRICING))
}

fn parse_prices(text: &str) -> Vec<Price> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let Some(models) = v.get("models").and_then(Value::as_object) else { return Vec::new() };
    let mut out: Vec<Price> = models
        .values()
        .filter_map(|m| {
            Some(Price {
                id: m.get("id")?.as_str()?.to_string(),
                label: m.get("label").and_then(Value::as_str).unwrap_or_default().to_string(),
                input: m.get("input")?.as_f64()?,
                output: m.get("output")?.as_f64()?,
                cache_read: m.get("cache_read")?.as_f64()?,
                cache_write: m.get("cache_write").and_then(Value::as_f64),
            })
        })
        .collect();
    // Longest id first, so a prefix never shadows a longer id.
    out.sort_by_key(|p| std::cmp::Reverse(p.id.len()));
    out
}

/// The price of a model as a transcript names it: the exact id, or the id with a date or a
/// context suffix (`claude-opus-5-6-20261101`, `claude-opus-5-6[1m]`).
pub fn price_of(model: &str) -> Option<&'static Price> {
    prices().iter().find(|p| {
        model == p.id || model.strip_prefix(p.id.as_str()).is_some_and(|rest| rest.starts_with('-') || rest.starts_with('['))
    })
}

/// An estimated cost at list prices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Cost {
    pub usd: f64,
    /// Tokens written to the cache were left out: there is no price for them.
    pub partial: bool,
}

/// The cost of `t` tokens of `model`; `None` when the model has no price.
pub fn cost_of(model: &str, t: &Tokens) -> Option<Cost> {
    let p = price_of(model)?;
    let m = 1_000_000.0;
    let mut usd = t.input as f64 * p.input / m + t.output as f64 * p.output / m + t.cache_read as f64 * p.cache_read / m;
    let mut partial = false;
    match p.cache_write {
        Some(w) => usd += t.cache_write as f64 * w / m,
        None => partial = t.cache_write > 0,
    }
    Some(Cost { usd, partial })
}

/// The cost of a whole usage map; `None` as soon as one model with tokens has no price.
pub fn cost(usage: &Usage) -> Option<Cost> {
    let mut total = Cost::default();
    for (model, t) in usage.iter().filter(|(_, t)| !t.is_empty()) {
        let c = cost_of(model, t)?;
        total.usd += c.usd;
        total.partial |= c.partial;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_come_from_the_pricing_file() {
        let file: Value = serde_json::from_str(PRICING).unwrap();
        let n = file["models"].as_object().unwrap().len();
        assert!(n > 0);
        assert_eq!(prices().len(), n, "every model of the pricing file is read");
        for (_, m) in file["models"].as_object().unwrap() {
            let p = price_of(m["id"].as_str().unwrap()).unwrap();
            assert_eq!(p.output, m["output"].as_f64().unwrap());
        }
    }

    #[test]
    fn an_unknown_model_costs_unknown_never_zero() {
        let t = Tokens { input: 1000, output: 1000, ..Tokens::default() };
        assert_eq!(cost_of("claude-unknown-9-9", &t), None);
        let mut u = Usage::new();
        let known = &prices()[0].id;
        u.insert(known.clone(), t);
        assert!(cost(&u).is_some_and(|c| c.usd > 0.0));
        u.insert("some-other-model".into(), t);
        assert_eq!(cost(&u), None, "one unpriced model makes the total unknown");
    }

    #[test]
    fn suffixed_ids_match_and_cache_writes_are_flagged() {
        let p = &prices()[0];
        assert_eq!(price_of(&format!("{}-20261101", p.id)), Some(p));
        assert_eq!(price_of(&format!("{}[1m]", p.id)), Some(p));
        assert_eq!(price_of(&format!("{}x", p.id)), None);
        let c = cost_of(&p.id, &Tokens { cache_write: 10, ..Tokens::default() }).unwrap();
        assert_eq!(c.partial, p.cache_write.is_none());
    }
}
