//! `harness-view prompt`: a prompt that has an AI agent fix the findings of a harness
//! (`hv_core::prompt`). Reads the repository and writes nothing to it.

use hv_core::prompt::{self, Options, Pick};
use hv_core::{assess, scan};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// The exit code: 0 with a prompt, or with nothing on standard output when nothing matches; 1 when
/// the folder has no harness. None: the arguments are wrong.
pub fn run(args: &[String]) -> Option<i32> {
    let mut path: Option<PathBuf> = None;
    let mut o = Options { program: prompt::program(), ..Options::default() };
    let (mut rules, mut severities, mut keys) = (Vec::new(), Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--rule" => list(it.next()?, &mut rules, str::to_uppercase),
            "--severity" => list(it.next()?, &mut severities, str::to_lowercase),
            "--key" => keys.push(it.next()?.clone()),
            "--lang" => o.ja = match it.next()?.as_str() {
                "ja" => true,
                "en" => false,
                _ => return None,
            },
            "--max-chars" => {
                o.max_chars = it.next()?.parse().ok()?;
                if o.max_chars < prompt::MIN_CHARS {
                    eprintln!("harness-view: --max-chars is at least {}", prompt::MIN_CHARS);
                    return Some(2);
                }
            }
            a if a.starts_with('-') || path.is_some() => return None,
            a => path = Some(PathBuf::from(a)),
        }
    }
    // A misspelt id would match nothing, and "nothing to fix" would look like good news.
    let wrong = rules.iter().find(|r| !prompt::known_rule(r)).or(severities.iter().find(|s| !prompt::known_severity(s)));
    if let Some(w) = wrong {
        eprintln!("harness-view: `{w}` is not a rule or a severity of the rubric (harness-view rubric)");
        return Some(2);
    }
    let path = path.unwrap_or_else(|| PathBuf::from("."));
    let path = path.canonicalize().unwrap_or(path);
    if !crate::has_harness(&path) {
        return Some(1);
    }
    let assessment = assess::assess(&path, &scan::scan(&path));
    // Every filter given has to hold.
    let takes = |given: &[String], v: &str| given.is_empty() || given.iter().any(|g| g == v);
    let matching: BTreeSet<String> = assessment["findings"]
        .as_array()?
        .iter()
        .map(|f| (f["key"].as_str().unwrap_or(""), f["rubric"].as_str().unwrap_or(""), f["severity"].as_str().unwrap_or("")))
        .filter(|(k, r, s)| takes(&keys, k) && takes(&rules, r) && takes(&severities, s))
        .map(|(k, ..)| k.to_string())
        .collect();
    let p = prompt::build(&assessment, &Pick::Keys(matching), &o);
    if p.total == 0 {
        eprintln!("harness-view: no findings match");
        return Some(0);
    }
    print!("{}", p.text);
    if p.included < p.total {
        eprintln!("harness-view: {} of {} findings are in this prompt; the rest did not fit in {} characters", p.included, p.total, o.max_chars);
    }
    Some(0)
}

fn list(given: &str, into: &mut Vec<String>, case: fn(&str) -> String) {
    into.extend(given.split(',').map(str::trim).filter(|s| !s.is_empty()).map(case));
}
