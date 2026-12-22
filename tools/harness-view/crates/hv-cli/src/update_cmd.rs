//! `harness-view update [--check | --apply | --rollback]` (ADR 0004, ADR 0008 point 2): the same
//! verified path the app uses, from a terminal. `--check` is the default and changes nothing.
//!
//! Exit codes: 0 done (or up to date), 1 refused or failed, 2 usage or turned off.

use hv_core::update::{self, HttpFetch, Phase, State, Updater};

pub fn run(args: &[String]) -> i32 {
    let mode = match args {
        [] => "--check",
        [one] if matches!(one.as_str(), "--check" | "--apply" | "--rollback") => one.as_str(),
        _ => {
            eprintln!("usage: harness-view update [--check | --apply | --rollback]");
            return 2;
        }
    };
    if update::disabled_by_env() {
        eprintln!("harness-view: updates are turned off (HARNESS_VIEW_NO_UPDATE)");
        return 2;
    }
    // Its state, lock and rollback record live in the data folder: without one, say so and stop.
    if let Some(problem) = hv_core::paths::data_problem() {
        eprintln!("harness-view: {problem}");
        return 1;
    }
    let fetch = HttpFetch::new();
    let up = Updater::for_this_copy(&fetch);
    let layout = update::layout_for_this_copy();
    let mut state = layout.as_ref().map(State::load).unwrap_or_default();
    let not_here = || {
        eprintln!(
            "harness-view: this copy cannot replace its own files (a read-only folder, a package or a bundle). \
             Download the new version from {}",
            update::releases_page()
        );
        1
    };
    let code = match mode {
        "--check" => match up.check(&mut state) {
            Phase::UpToDate { latest } => {
                println!("harness-view {} is up to date (latest release {latest})", up.current);
                0
            }
            Phase::Available(o) => {
                if o.running_withdrawn {
                    println!("harness-view {} was withdrawn; update to {}", up.current, o.version);
                }
                println!("harness-view {} is available (running {}). Install it with: harness-view update --apply", o.version, up.current);
                0
            }
            Phase::Failed(p) => {
                eprintln!("harness-view: {}", p.describe());
                1
            }
            _ => 1,
        },
        "--apply" => {
            let Some(layout) = layout.as_ref() else { return not_here() };
            let mut last = 0u64;
            let mut progress = |done: u64, total: u64| {
                let pct = (done * 100).checked_div(total).unwrap_or(100);
                if pct >= last + 10 {
                    last = pct;
                    eprintln!("  {pct}%");
                }
            };
            match up.install(layout, &mut state, &mut progress) {
                Ok(v) => {
                    println!("harness-view {v} is installed; the previous version can be restored with: harness-view update --rollback");
                    0
                }
                Err(p) => {
                    eprintln!("harness-view: {}", p.describe());
                    1
                }
            }
        }
        _ => {
            let Some(layout) = layout.as_ref() else { return not_here() };
            match up.rollback(layout, &mut state) {
                Ok(v) => {
                    println!("harness-view {v} is back in place");
                    0
                }
                Err(p) => {
                    eprintln!("harness-view: {}", p.describe());
                    1
                }
            }
        }
    };
    if let Some(l) = layout.as_ref() {
        state.checked_at = update::now();
        state.save(l);
    }
    code
}
