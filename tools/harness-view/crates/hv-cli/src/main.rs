//! harness-view: deterministic analyzer for a repo bootstrapped with the
//! harness-bootstrap skill. Subcommands: scan, watch, assess, prompt, compare, tools, rubric, update. No AI involved;
//! it only reads files and reports relationships.

// No `unwrap()` outside tests: repository text reaches almost every function
// here, and a panic on it takes the whole viewer down. A remaining `expect` has
// a comment saying which invariant makes it unreachable. Tests may unwrap.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
// Edition 2024 turns clippy's collapsible_if into "use a let chain", which would rewrite forty
// `if let` blocks across the scanner and the write paths. That is a style change with no
// behaviour, kept out of the edition commit so pending fixes to those files merge cleanly.
#![allow(clippy::collapsible_if)]

use hv_core::{assess, rubric, scan, watch, VERSION};
use std::path::PathBuf;
use std::process::exit;

mod compare_cmd;
mod prompt_cmd;
mod tools_cmd;
mod update_cmd;

fn usage() -> ! {
    eprintln!(
        "harness-view {VERSION}\n\
         usage:\n  \
         harness-view scan  [path] [-o out.json]   write .claude/state/harness-graph.json\n  \
         harness-view watch [path]                 rebuild the graph when a scanner input changes\n  \
         harness-view assess [path] [--json] [--lang ja] [--since prev.json] [--purpose code,docs]\n  \
                                                   score the harness; exit 1 on a high finding\n  \
         harness-view prompt [path] [--rule ID[,ID...]] [--severity high,medium,low,info] [--key KEY]...\n  \
                             [--lang ja] [--max-chars N]\n  \
                                                   print a prompt that has an AI agent fix the findings\n  \
         harness-view compare <folder A> <folder B> [--json]\n  \
                                                   show what differs between two harnesses\n  \
         harness-view tools [path] [--json] [--lang ja]\n  \
                                                   show which AI tools the harness works with\n  \
         harness-view rubric [--lang ja]           print the rubric every score comes from\n  \
         harness-view update [--check | --apply | --rollback]\n  \
                                                   check for, install or undo a verified update\n  \
         harness-view --version                    print the version\n\
         \n\
         The window is harness-view-app; `serve` was removed in 2.0.0."
    );
    exit(2)
}

/// Whether `path` has a harness; says so on standard error when it has none.
fn has_harness(path: &std::path::Path) -> bool {
    let has = path.join(".claude").is_dir();
    if !has {
        eprintln!(
            "harness-view: {} has no .claude/ directory - point it at a repo that ran harness-bootstrap",
            hv_core::paths::shown(path)
        );
    }
    has
}

/// Start the desktop app that sits beside this program. When it cannot be started, say so and
/// hold the console open until the person has read it.
fn open_app() -> i32 {
    let app = hv_core::paths::exe_dir().unwrap_or_default().join(format!("harness-view-app{}", std::env::consts::EXE_SUFFIX));
    let Err(e) = std::process::Command::new(&app).spawn() else { return 0 };
    eprintln!("harness-view: this is the command line program. The window is harness-view-app, which could not be started: {}: {e}", hv_core::paths::shown(&app));
    eprintln!("Press Enter to close.");
    let _ = std::io::stdin().read_line(&mut String::new());
    2
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("harness-view {}", hv_core::version());
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        usage();
    }

    // ADR 0004: the verified self-update; its own arguments, its own exit codes.
    if args.first().map(String::as_str) == Some("update") {
        exit(update_cmd::run(&args[1..]));
    }

    // Two folders and flags of its own.
    if args.first().map(String::as_str) == Some("compare") {
        exit(compare_cmd::run(&args[1..]).unwrap_or_else(|| usage()));
    }

    // Flags of its own; nothing is printed on standard output when there is nothing to fix.
    if args.first().map(String::as_str) == Some("prompt") {
        exit(prompt_cmd::run(&args[1..]).unwrap_or_else(|| usage()));
    }

    // A report with exit codes of its own: it is never a gate.
    if args.first().map(String::as_str) == Some("tools") {
        exit(tools_cmd::run(&args[1..]).unwrap_or_else(|| usage()));
    }

    // ADR 0008: `serve` and a bare launch used to start a web server. Neither starts anything
    // now, and a removed command that fell through to the generic usage text would read as a
    // broken install, so both say what happened and where to go instead.
    //
    // One exception: double-clicked on Windows, the notice would flash by in a console that closes
    // with it, and the person wanted the window anyway.
    if args.is_empty() && hv_core::console::own_console() {
        exit(open_app());
    }
    if args.is_empty() || args[0] == "serve" {
        eprintln!("harness-view: `serve` was removed in 2.0.0 - start harness-view-app instead");
        exit(2);
    }
    let cmd = &args[0];
    let mut path = PathBuf::from(".");
    let mut out: Option<PathBuf> = None;
        let mut json_out = false;
    let mut ja = false;
    let mut since: Option<PathBuf> = None;
    let mut purpose: Option<Vec<String>> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" => {
                i += 1;
                out = args.get(i).map(PathBuf::from);
            }
            "--json" => json_out = true,
            "--lang" => {
                i += 1;
                ja = args.get(i).map(|l| l == "ja").unwrap_or_else(|| usage());
            }
            "--since" => {
                i += 1;
                since = Some(args.get(i).map(PathBuf::from).unwrap_or_else(|| usage()));
            }
            "--purpose" => {
                i += 1;
                purpose = Some(
                    args.get(i)
                        .unwrap_or_else(|| usage())
                        .split(',')
                        .map(|p| p.trim().trim_start_matches("purpose_").to_string())
                        .filter(|p| !p.is_empty())
                        .collect(),
                );
            }
            a if !a.starts_with('-') => path = PathBuf::from(a),
            _ => usage(),
        }
        i += 1;
    }
    // The rubric is a document about this binary, not about a repository.
    if cmd == "rubric" {
        print!("{}", rubric::markdown(if ja { "ja" } else { "en" }));
        return;
    }
    let path = path.canonicalize().unwrap_or(path);
    // The .claude/ precondition belongs to the commands that ACT on one named path.
    //
    // scan writes a graph file, assess prints a score, watch rebuilds on change:
    // each answers a question about the path it was given, and the honest answer
    // to "analyse this directory that has no harness" is a refusal. A graph file
    // full of nothing, or a score computed from nothing, is worse than an error
    // because it looks like a result.
    let needs_harness = matches!(cmd.as_str(), "scan" | "assess" | "watch");
    if needs_harness && !has_harness(&path) {
        exit(1);
    }
    match cmd.as_str() {
        "scan" => match scan::scan_to_file(&path, out.as_deref()) {
            Ok((n, m, dest)) => println!("harness-view: {n} nodes, {m} edges -> {dest}"),
            Err(e) => {
                eprintln!("harness-view: scan failed: {e}");
                exit(1);
            }
        },
        "assess" => match assess::assess_cli(&path, &assess::CliOpts { json: json_out, ja, since, purposes: purpose }) {
            Ok(code) => std::process::exit(code),
            Err(e) => { eprintln!("harness-view: {e}"); std::process::exit(2); }
        },
        "watch" => {
            if let Err(e) = watch::watch(path) {
                eprintln!("harness-view: watch failed: {e}");
                exit(1);
            }
        }
        _ => usage(),
    }
}
