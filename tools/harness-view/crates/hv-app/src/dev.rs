//! Development variables (ADR 0009), read only in debug builds: in a release build every
//! function here returns "nothing set", so they are not an attack surface. A release build made
//! with `--features dev` reads them too: that is the build the numbers of ADR 0016 come from, and
//! it is never shipped.
//!
//! | Variable | Effect |
//! |---|---|
//! | `HV_DEV_PRESET=<page>[:<state>]` | open on that page in that preset (`assess:empty`, `dialog:repo`) |
//! | `HV_DEV_PRESET=gallery[:<part>]` | every shared control in every state (src/gallery.rs) |
//! | `HV_DEV_LANG`, `HV_DEV_THEME`, `HV_DEV_SIZE=<w>x<h>` | language, light or dark, window size |
//! | `HV_DEV_BACKGROUND=1` | draw without showing a window on screen |
//! | `HV_DEV_RENDERER=default` | with `HV_DEV_BACKGROUND`: the renderer a user gets, instead of the software one |
//! | `HV_DEV_SELECT=<node id>` | select that node of the harness graph before the snapshot |
//! | `HV_DEV_ZOOM=<steps>` | turn the wheel over the graph that often first, and print what a frame cost |
//! | `HV_DEV_RESIZE=<idle ms>,<w>x<h>,...` | after the first picture, give the window each of these sizes in turn, in physical pixels, and print what every change cost (`resize_walk`) |
//! | `HV_DEV_SNAPSHOT=<file.png>` | write the window to that file, then exit |
//! | `HV_DEV_OPEN=menu\|lines\|key` | open that menu of the graph toolbar, or the Key, before the snapshot |
//! | `HV_DEV_OPEN=picker:<label>` | open the list of the picker with that label |
//! | `HV_DEV_OPEN=tab:<n>[:open]` | on Assess, Plan, Tools and Activity: that tab, and the first line of its table opened, or `:<key>` for the line with that key |
//! | `HV_DEV_OPEN=context:<x>,<y>:<kind>[:<key>]` | with a real folder: open the menu of that thing there |
//! | `HV_DEV_OPEN=steps:<command id>[:<x>,<y>]` | with a real folder: the step editor of that command, and the menu of its first step there |
//! | `HV_DEV_OPEN=themes:<n>` | open the list of preview themes with that line shown, from 0 |
//! | `HV_DEV_PREVIEW=<id>[,nowrap][,nonumbers]` | the preview theme (hv_core::themes), and lines as they are |
//! | `HV_DEV_OPEN=pages` | open the navigation of a narrow window |
//! | `HV_DEV_TABS=<n>` or `marks` | with a preset: that many folders in the strip, or one of each mark |
//! | `HV_DEV_DATA_DIR=<text>` | show this as the data folder, so a picture names nobody's user folder |
//!
//! A run with any of them never uses the data folder of the person at the machine: without
//! `HV_HOME` it gets an empty one of its own, deleted at the end (`own_data_folder`).
//!
//! A preset fills the page from fixture data and starts no worker, so it never reads the machine.
//! Without one, `harness-view-app <root>` opens that repository as a user would, on the page
//! `last_page` in the config names, and the snapshot waits for it: this is how
//! `scripts/capture/capture_screens.py` takes the shipped screenshots. A repository that cannot be
//! opened then ends the program with exit code 1 instead of a picture of an error.

use crate::convert::{s, txt};
use crate::state::UiState;
use crate::{AppWindow, Dialogs, HarnessState, Nav, Repo, RepoDialogState, Selection, TabsState};
use hv_core::view::PageId;
use hv_core::view::tabs::{Tab, TabId};
use slint::{ComponentHandle, Model};
use std::path::PathBuf;

#[derive(Debug, Default, Clone)]
pub struct Dev {
    pub preset: Option<(String, String)>,
    pub lang: Option<String>,
    pub theme: Option<String>,
    pub size: Option<(u32, u32)>,
    pub background: bool,
    pub snapshot: Option<PathBuf>,
}

/// Whether this build reads the development variables.
const LIVE: bool = cfg!(any(debug_assertions, feature = "dev"));

thread_local! {
    /// What a change of the window's size set off, counted on the UI thread for `resize_walk` and
    /// for the tests: the viewports sent to the worker and the answers of the worker put on screen.
    pub static VIEWPORTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    pub static APPLIED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// How long the window waited for the worker's answer to a change of size, in microseconds.
    pub static WAITED_US: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn var(name: &str) -> Option<String> {
    if !LIVE {
        return None;
    }
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn read() -> Dev {
    Dev {
        preset: var("HV_DEV_PRESET").map(|p| match p.split_once(':') {
            Some((page, state)) => (page.to_string(), state.to_string()),
            None => (p, "normal".to_string()),
        }),
        lang: var("HV_DEV_LANG"),
        theme: var("HV_DEV_THEME"),
        size: var("HV_DEV_SIZE").and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
        }),
        background: var("HV_DEV_BACKGROUND").is_some(),
        snapshot: var("HV_DEV_SNAPSHOT").map(PathBuf::from),
    }
}

/// The data folder made for this run; deleted with it.
pub struct OwnData(Option<PathBuf>);

impl Drop for OwnData {
    fn drop(&mut self) {
        if let Some(d) = &self.0 {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

/// Keep a development run out of the real data folder (issue #113: picture scripts that forgot
/// `HV_HOME` left hundreds of "app start" lines in the owner's log, and drew with the owner's
/// settings). First thing in `main`, before the log and the config. A caller that names the folder,
/// or moved the per-user one into the temp folder, keeps its choice.
pub fn own_data_folder() -> OwnData {
    let ours = LIVE && std::env::vars_os().any(|(k, v)| !v.is_empty() && k.to_string_lossy().starts_with("HV_DEV_"));
    if !ours || !hv_core::paths::is_the_users_own() {
        return OwnData(None);
    }
    let dir = std::env::temp_dir().join(format!("harness-view-dev-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // SAFETY: no other thread runs yet.
    unsafe { std::env::set_var("HV_HOME", &dir) };
    eprintln!("harness-view-app: a development run without HV_HOME uses {}", dir.display());
    OwnData(Some(dir))
}

/// A background run draws with the renderer a user gets, still off screen.
pub fn default_renderer() -> bool {
    var("HV_DEV_RENDERER").is_some_and(|v| v == "default")
}

/// The previews of this run instead of the ones the config names.
pub fn preview(config: &mut hv_core::config::Config) {
    let Some(v) = var("HV_DEV_PREVIEW") else { return };
    for part in v.split(',') {
        match part {
            "nowrap" => config.preview_wrap = false,
            "nonumbers" => config.preview_numbers = false,
            id => (config.preview_light, config.preview_dark) = (id.into(), id.into()),
        }
    }
}

/// What the Settings page shows as the data folder instead of the real one.
pub fn shown_data_dir() -> Option<String> {
    var("HV_DEV_DATA_DIR")
}

/// Show `page` in its preset `state`. Returns false when there is no such preset.
///
/// Besides the page presets of hv-core:
/// - `detail:<state>` opens that detail view in the pane beside the harness graph, with its node
///   selected;
/// - `harness:toggle` / `harness:toggle-hard` open the disable confirmation over a selected node;
/// - `dialog:<name>` opens a dialog filled as a user would see it: `repo` (recent repositories),
///   `confirm` (a hard toggle with its typed phrase), `op-plan` (a planned operation), `op-run`
///   (a finished run's output) and `update` (an offered update).
pub fn apply_preset(ui: &AppWindow, st: &mut UiState, page: &str, state: &str) -> bool {
    if page == "dialog" {
        let (page, state, open) = match state {
            "confirm" => ("harness", "toggle-hard", None),
            "op-plan" => ("operations", "plan", None),
            "op-run" => ("operations", "done", Some("op-run")),
            "update" => ("about", "available", Some("update")),
            _ => {
                if state == "repo" {
                    let recent = ["/home/user/work/example-repo", "/home/user/work/docs-site"];
                    st.recent.sync(recent.iter().map(s).collect());
                    ui.global::<RepoDialogState>().set_recent(st.recent.model());
                    let shown: Vec<_> = recent.iter().map(txt).collect();
                    ui.global::<RepoDialogState>().set_recent_shown(slint::ModelRc::new(slint::VecModel::from(shown)));
                }
                ui.global::<Dialogs>().set_open(s(state));
                return true;
            }
        };
        let ok = apply_preset(ui, st, page, state);
        if let Some(open) = open {
            ui.global::<Dialogs>().set_open(s(open));
        }
        return ok;
    }
    if page == "toast" {
        return apply_preset(ui, st, "assess", "findings") && crate::toasts::preset(state);
    }
    let toggle = match (page, state) {
        ("harness", "toggle") => Some("toggle-soft"),
        ("harness", "toggle-hard") => Some("toggle-hard"),
        _ => None,
    };
    let graph = if toggle.is_some() { "selected" } else { state };
    let Some(mut views) = (if page == "detail" {
        // The pane beside the graph: the harness in its normal preset, the detail state over it.
        let mut v = hv_core::view::preset("harness", "normal").unwrap_or_default();
        hv_core::view::preset("detail", state).map(|d| {
            v.extend(d);
            v
        })
    } else {
        hv_core::view::preset(page, graph)
    }) else {
        return false;
    };
    // `harness:selected`: the graph with a node selected and the detail pane open beside it;
    // `harness:toggle`: the same with the disable confirmation open over it.
    let mut detail_label: Option<String> = None;
    let mut selected = (page == "harness" && (state == "selected" || toggle.is_some())).then(|| "agent:app-dev".to_string());
    if selected.is_some() {
        views.extend(hv_core::view::preset("detail", "normal").unwrap_or_default());
    }
    if page == "detail" {
        // The detail view's node; a state without one (loading, error, unselected) is shown in
        // the pane beside the fixture's agent, as it would be while that node loads or fails.
        let (id, label) = views
            .iter()
            .find_map(|b| match b {
                hv_core::view::Built::Detail(d) if !d.id.is_empty() => Some((d.id.clone(), d.label.clone())),
                _ => None,
            })
            .unzip();
        detail_label = Some(label.unwrap_or_else(|| "app-dev".to_string()));
        selected = Some(id.unwrap_or_else(|| "agent:app-dev".to_string()));
    }
    if let Some(t) = toggle {
        views.extend(hv_core::view::preset("editors", t).unwrap_or_default());
    }
    let id = match page {
        "detail" | "editors" => PageId::Harness,
        other => PageId::parse(other).unwrap_or(PageId::Assess),
    };
    ui.global::<Nav>().set_page(id.index());
    // The fixture repository has a master plan, so the Plan entry shows as it would for it; with
    // no repository open only the Plan page's own presets keep it.
    let open = !matches!(state, "empty" | "loading");
    ui.global::<Nav>().set_has_plan(open || id == PageId::Plan);
    if open {
        crate::tabs::list(ui, st, &tabs(), Some(TabId(1)));
    }
    let config = hv_core::config::Config { theme: ui.get_theme().to_string(), ..Default::default() };
    let env = hv_core::view::Env::new(std::sync::Arc::new(config));
    crate::statusbar::apply(ui, &hv_core::view::status::preset(id, open, &env));
    crate::pages::apply(ui, st, u64::MAX, views);
    if let Some(id) = selected {
        ui.global::<Selection>().set_node(s(&id));
        // The graph's own selection: the pane shows only beside a selected node, under its label.
        ui.global::<HarnessState>().set_selected(s(&id));
        if let Some(l) = &detail_label {
            ui.global::<HarnessState>().set_selected_label(txt(l));
        }
    }
    if selected_pane(page, state, toggle) {
        ui.global::<HarnessState>().set_pane_open(true);
    }
    true
}

/// The open folders of a preset: one, or what `HV_DEV_TABS` asks for.
fn tabs() -> Vec<Tab> {
    let tab = |id: u64, name: &str| Tab { id: TabId(id), name: name.into(), path: format!("/home/user/work/{name}"), has_plan: true, ..Tab::default() };
    let mut out = vec![tab(1, "example-repo")];
    match var("HV_DEV_TABS").as_deref() {
        Some("marks") => {
            out.push(Tab { changed: true, ..tab(2, "docs-site") });
            out.push(Tab { running: true, changed: true, ..tab(3, "payments-api") });
            out.push(Tab { draft: true, ..tab(4, "site (work)") });
            out.push(Tab { busy: true, ..tab(5, "site (home)") });
            out.push(Tab { missing: true, failed: "/home/user/work/old-notes does not exist or cannot be read.".into(), ..tab(6, "old-notes") });
        }
        Some(n) => out.extend((2..=n.parse().unwrap_or(1)).map(|i| tab(i, &format!("service-with-a-long-name-{i}")))),
        None => {}
    }
    out
}

/// Whether the preset shows the detail pane.
fn selected_pane(page: &str, state: &str, toggle: Option<&str>) -> bool {
    page == "detail" || (page == "harness" && (state == "selected" || toggle.is_some()))
}

/// `snapshot_later`, once the repository is open and its page has been built. Exits with 1 when it
/// cannot be opened, or is still not open after a minute.
pub fn snapshot_when_open(ui: &AppWindow, out: PathBuf) {
    let (weak, timer) = (ui.as_weak(), std::rc::Rc::new(slint::Timer::default()));
    let (kept, start) = (timer.clone(), std::time::Instant::now());
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(100), move || {
        let Some(ui) = weak.upgrade() else { return };
        // The folder asked for: no tab for it, or a tab that says why it cannot be read.
        let problem = [ui.global::<RepoDialogState>().get_problem(), ui.global::<TabsState>().get_problem()].concat();
        if !problem.is_empty() || start.elapsed().as_secs() >= 60 {
            eprintln!("harness-view-app: no snapshot, the repository did not open: {problem}");
            std::process::exit(1);
        }
        if ui.global::<Repo>().get_open() && !ui.global::<Repo>().get_busy() {
            kept.stop();
            snapshot_later(&ui, out.clone());
        }
    });
}

/// `<n>` or `<n>:open` on the page on screen, asked for the way a click does.
fn show_tab(ui: &AppWindow, tab: &str) {
    let (n, open) = tab.split_once(':').map_or((tab, None), |(n, k)| (n, Some(k)));
    let n: i32 = n.parse().unwrap_or(0);
    let first = |t: crate::TableData| t.lines.iter().find(|l| !l.group && open.is_some_and(|k| k == "open" || l.key == k)).map(|l| l.key);
    match PageId::from_index(ui.global::<Nav>().get_page()) {
        Some(PageId::Assess) => {
            let g = ui.global::<crate::AssessState>();
            g.invoke_show_tab(n);
            if let Some(k) = first(g.get_findings()) {
                g.invoke_open(k);
            }
        }
        Some(PageId::Plan) => {
            let g = ui.global::<crate::PlanState>();
            g.invoke_show_tab(n);
            let row = g.get_rows().iter().find(|r| r.kind == 1 && open.is_some_and(|k| k == "open" || r.name == k)).map(|r| r.go);
            // One in a closed group is asked for by its key.
            if let Some(go) = row.or_else(|| open.filter(|k| *k != "open").map(|k| s(hv_core::view::links::Go::Task(k.into()).href()))) {
                g.invoke_open(go, s(""));
            }
        }
        Some(PageId::Tools) => {
            let g = ui.global::<crate::ToolsState>();
            if let Some(k) = first(g.get_table()) {
                g.invoke_open(k);
            }
        }
        Some(PageId::Operations) => ui.global::<crate::OperationsState>().invoke_show_tab(n),
        Some(PageId::Activity) => ui.global::<crate::ActivityState>().invoke_show_tab(n),
        _ => {}
    }
}

fn snapshot_again(ui: &AppWindow, out: PathBuf) {
    let weak = ui.as_weak();
    let start = std::time::Instant::now();
    let timer = std::rc::Rc::new(slint::Timer::default());
    let kept = timer.clone();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(100), move || {
        let Some(ui) = weak.upgrade() else { return };
        if ui.global::<crate::Menus>().get_opened() > 0 {
            eprintln!("harness-view-app: the menu came {} ms late", start.elapsed().as_millis());
            kept.stop();
            snapshot_later(&ui, out.clone());
        } else if start.elapsed().as_secs() >= 30 {
            eprintln!("harness-view-app: no snapshot, no menu opened");
            std::process::exit(1);
        }
    });
}

/// Write the window to `out` once it has been drawn, then quit.
pub fn snapshot_later(ui: &AppWindow, out: PathBuf) {
    if let Some(open) = var("HV_DEV_OPEN") {
        let weak = ui.as_weak();
        // After the first layout: a menu opens beside a button that has its place.
        slint::Timer::single_shot(std::time::Duration::from_millis(700), move || {
            let Some(ui) = weak.upgrade() else { return };
            let g = ui.global::<HarnessState>();
            g.set_key_open(open == "key");
            g.set_open_now(s(&open));
            if open == "pages" {
                let n = ui.global::<Nav>();
                n.set_menus(n.get_menus() + 1);
            }
            if let Some((at, of)) = open.strip_prefix("context:").and_then(|o| o.split_once(':')) {
                let (kind, key) = of.split_once(':').unwrap_or((of, ""));
                let at: Vec<f32> = at.split(',').filter_map(|n| n.parse().ok()).collect();
                if let [x, y] = at[..] {
                    ui.global::<crate::Menus>().invoke_open(s(kind), s(key), x, y);
                }
            }
            if let Some(of) = open.strip_prefix("steps:") {
                // The id has a colon of its own: `cmd:deploy`.
                let (id, at) = of.rsplit_once(':').filter(|(_, at)| at.contains(',')).unwrap_or((of, ""));
                crate::actions::run(&ui, &hv_core::view::actions::Entry::new(hv_core::view::actions::Act::EditSteps, id));
                let at: Vec<f32> = at.split(',').filter_map(|n| n.parse().ok()).collect();
                let weak = ui.as_weak();
                slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
                    if let (Some(ui), [x, y]) = (weak.upgrade(), &at[..]) {
                        ui.global::<crate::Menus>().invoke_open(s("step"), s("1"), *x, *y);
                    }
                });
            }
            if let Some(n) = open.strip_prefix("themes:") {
                let g = ui.global::<crate::Code>();
                g.invoke_pick(ui.global::<crate::Theme>().get_dark());
                g.invoke_try(n.parse().unwrap_or(0));
            }
            if let Some(label) = open.strip_prefix("picker:") {
                ui.global::<crate::Pick>().set_open_now(s(label));
            }
            if let Some(tab) = open.strip_prefix("tab:") {
                show_tab(&ui, tab);
            }
        });
    }
    if let Some(id) = var("HV_DEV_SELECT") {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.global::<HarnessState>().invoke_select(s(&id));
            ui.global::<HarnessState>().set_pane_open(true);
        });
    }
    if let Some(plan) = var("HV_DEV_RESIZE") {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
            if let Some(ui) = weak.upgrade() {
                resize_walk(&ui, &plan, out);
            }
        });
        return;
    }
    if let Some(steps) = var("HV_DEV_ZOOM").and_then(|v| v.parse().ok()) {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
            if let Some(ui) = weak.upgrade() {
                zoom_walk(&ui, steps, out);
            }
        });
        return;
    }
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
        let Some(ui) = weak.upgrade() else { return };
        // The worker answers with the menu, after what it was doing.
        if var("HV_DEV_OPEN").is_some_and(|o| o.starts_with("context:")) && ui.global::<crate::Menus>().get_opened() == 0 {
            return snapshot_again(&ui, out);
        }
        write_snapshot(ui.window(), &out);
        let _ = slint::quit_event_loop();
    });
}

pub fn write_snapshot(window: &slint::Window, out: &std::path::Path) {
    match window.take_snapshot() {
        Ok(shot) => {
            if let Err(e) = write_png(out, shot.width(), shot.height(), shot.as_bytes()) {
                hv_core::log::error(format!("dev snapshot {}: {e}", out.display()));
                eprintln!("harness-view-app: snapshot failed: {e}");
            }
        }
        Err(e) => eprintln!("harness-view-app: snapshot failed: {e}"),
    }
}

/// Zoom in to the end and out to the end, one wheel notch a frame about the middle of the window,
/// `steps` notches in all; then fit again and take the snapshot. Prints when it starts and ends, so
/// a script can read the memory of the process at both, and the median and the longest frame.
fn zoom_walk(ui: &AppWindow, steps: u32, out: PathBuf) {
    eprintln!("zoom-walk begin");
    let (weak, timer) = (ui.as_weak(), std::rc::Rc::new(slint::Timer::default()));
    let kept = timer.clone();
    let (mut left, mut notch) = (steps, 1.1f32);
    let frames: std::rc::Rc<std::cell::RefCell<Vec<u128>>> = std::rc::Rc::default();
    // The renderer a user gets says when it drew; a snapshot would measure the copy out of the GPU
    // as well. The software renderer says nothing, so there each frame is a snapshot.
    let (began, drew) = (std::cell::Cell::new(std::time::Instant::now()), frames.clone());
    let told = ui.window().set_rendering_notifier(move |state, _| match state {
        slint::RenderingState::BeforeRendering => began.set(std::time::Instant::now()),
        slint::RenderingState::AfterRendering => drew.borrow_mut().push(began.get().elapsed().as_millis()),
        _ => {}
    });
    let told = told.is_ok();
    // The first ticks only let the measuring script read the memory.
    let mut wait = 10;
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(40), move || {
        let Some(ui) = weak.upgrade() else { return };
        if wait > 0 {
            wait -= 1;
            frames.borrow_mut().clear();
            return;
        }
        if left == 0 {
            kept.stop();
            let mut frames = frames.take();
            frames.sort_unstable();
            let at = |i: usize| frames.get(i).copied().unwrap_or(0);
            eprintln!("zoom-walk end frames={} median={}ms longest={}ms", frames.len(), at(frames.len() / 2), at(frames.len().saturating_sub(1)));
            let g = ui.global::<HarnessState>();
            g.set_fit_key(g.get_fit_key().wrapping_add(1));
            snapshot_now(&ui, out.clone());
            return;
        }
        left -= 1;
        let g = ui.global::<HarnessState>();
        let z = g.get_zoom();
        let next = (z * notch).clamp(0.15, 3.0);
        if next == z {
            notch = 1.0 / notch;
        }
        let size = ui.window().size().to_logical(ui.window().scale_factor());
        let about = |pan: f32, middle: f32| middle - (middle - pan) * next / z;
        g.set_pan_x(about(g.get_pan_x(), size.width / 2.0));
        g.set_pan_y(about(g.get_pan_y(), size.height / 2.0));
        g.set_zoom(next);
        if !told {
            let t = std::time::Instant::now();
            let _ = ui.window().take_snapshot();
            frames.borrow_mut().push(t.elapsed().as_millis());
        }
    });
}

/// Give the window each size of `plan` (`<idle ms>,<w>x<h>,...`, physical pixels) in turn, wait
/// `idle` ms after each, and print what the change set off until the window stood still again:
/// how long after the request the first frame was on screen, how many frames were drawn and the
/// longest of them, how often the worker was asked for a view and how many answers were shown.
/// One frame and no question is a change that cannot be seen twice. Then the snapshot.
fn resize_walk(ui: &AppWindow, plan: &str, out: PathBuf) {
    use std::time::Instant;
    let mut it = plan.split(',');
    let idle: u64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(600);
    let sizes: Vec<(u32, u32)> = it.filter_map(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))).collect();
    // When each frame began and ended, since the renderer was told to say so.
    let frames: std::rc::Rc<std::cell::RefCell<Vec<(Instant, Instant)>>> = std::rc::Rc::default();
    let (began, drew) = (std::cell::Cell::new(Instant::now()), frames.clone());
    let told = ui
        .window()
        .set_rendering_notifier(move |state, _| match state {
            slint::RenderingState::BeforeRendering => began.set(Instant::now()),
            slint::RenderingState::AfterRendering => drew.borrow_mut().push((began.get(), Instant::now())),
            _ => {}
        })
        .is_ok();
    eprintln!("resize-walk begin{}", if told { "" } else { " (this renderer does not say when it draws: no frame times)" });
    let (weak, timer) = (ui.as_weak(), std::rc::Rc::new(slint::Timer::default()));
    let kept = timer.clone();
    let mut at = 0;
    let mut asked: Option<(Instant, (u32, u32))> = None;
    // The longest time the event loop did not come round, and how long the window took to accept a
    // size: a late first frame with a long gap is this program, one with a short gap is the system.
    let gap: std::rc::Rc<std::cell::Cell<f64>> = std::rc::Rc::default();
    let (beat, widest, pulse) = (std::cell::Cell::new(Instant::now()), gap.clone(), std::rc::Rc::new(slint::Timer::default()));
    let beating = pulse.clone();
    pulse.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(5), move || {
        let _ = &beating;
        widest.set(widest.get().max(beat.replace(Instant::now()).elapsed().as_secs_f64() * 1e3));
    });
    let mut set = 0.0;
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(idle), move || {
        let Some(ui) = weak.upgrade() else { return };
        if let Some((t, (w, h))) = asked.take() {
            let drawn = frames.take();
            let ms = |a: Instant, b: Instant| b.duration_since(a).as_secs_f64() * 1e3;
            let first = drawn.first().map_or(-1.0, |f| ms(t, f.1));
            let last = drawn.last().map_or(-1.0, |f| ms(t, f.1));
            let longest = drawn.iter().map(|f| ms(f.0, f.1)).fold(0.0, f64::max);
            let each: Vec<String> = drawn.iter().map(|f| format!("{:.0}+{:.1}", ms(t, f.0), ms(f.0, f.1))).collect();
            eprintln!(
                "resize {w}x{h} first={first:.1}ms last={last:.1}ms frames={} longest={longest:.1}ms viewports={} applied={} waited={:.1}ms set={set:.1}ms gap={:.0}ms [{}]",
                drawn.len(),
                VIEWPORTS.take(),
                APPLIED.take(),
                WAITED_US.take() as f64 / 1e3,
                gap.get(),
                each.join(" ")
            );
        }
        let Some(&(w, h)) = sizes.get(at) else {
            kept.stop();
            eprintln!("resize-walk end");
            snapshot_now(&ui, out.clone());
            return;
        };
        at += 1;
        frames.borrow_mut().clear();
        VIEWPORTS.set(0);
        APPLIED.set(0);
        WAITED_US.set(0);
        gap.set(0.0);
        let now = Instant::now();
        asked = Some((now, (w, h)));
        ui.window().set_size(slint::PhysicalSize::new(w, h));
        set = now.elapsed().as_secs_f64() * 1e3;
    });
}

/// The snapshot after a pause long enough for a script to read the memory.
fn snapshot_now(ui: &AppWindow, out: PathBuf) {
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
        if let Some(ui) = weak.upgrade()
            && let Ok(shot) = ui.window().take_snapshot()
            && let Err(e) = write_png(&out, shot.width(), shot.height(), shot.as_bytes())
        {
            eprintln!("harness-view-app: snapshot failed: {e}");
        }
        let _ = slint::quit_event_loop();
    });
}

fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}
