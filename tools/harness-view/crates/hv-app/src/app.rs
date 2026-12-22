// select_renderer is adapted from ccsk (MIT), src/bin/ccsk-app.rs.
//! Build the window, wire every page, start the worker and the on-screen timer
//! (IMPLEMENTATION.md sections 5 and 7).

use crate::convert::{s, txt};
use crate::dev::{self, Dev};
use crate::on_screen::OnScreen;
use crate::pages::{self, Ctx};
use crate::worker::{Cmd, Out, Worker};
use crate::{AppWindow, DataFolder, Dialogs, Nav, Repo, RepoDialogState, StatusBarState, TipHost};
use hv_core::config::Config;
use hv_core::i18n;
use hv_core::view::PageId;
use slint::ComponentHandle;
use std::path::PathBuf;

static SOFTWARE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The software renderer was chosen for this run.
pub fn software_renderer() -> bool {
    SOFTWARE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Pick the renderer before the first window: the software renderer when the settings or
/// `HV_RENDERER=software` ask for it, and always for a background dev run, which also keeps the
/// window off screen and out of the task bar.
pub fn select_renderer(config: &Config, dev: &Dev) {
    if dev.background {
        use slint::winit_030::winit;
        let mut backend = slint::BackendSelector::new().backend_name("winit".into());
        if !dev::default_renderer() {
            backend = backend.renderer_name("software".into());
            SOFTWARE.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let picked = backend
            .with_winit_window_attributes_hook(|a| {
                let a = a.with_active(false).with_position(winit::dpi::PhysicalPosition::new(-20000, -20000));
                #[cfg(windows)]
                let a = {
                    use winit::platform::windows::WindowAttributesExtWindows;
                    a.with_skip_taskbar(true)
                };
                a
            })
            .select();
        if let Err(e) = picked {
            hv_core::log::warn(format!("background renderer unavailable: {e}"));
        }
        return;
    }
    let software = std::env::var("HV_RENDERER").map(|v| v == "software").unwrap_or(false)
        || config.renderer == "software";
    SOFTWARE.store(software, std::sync::atomic::Ordering::Relaxed);
    if software && let Err(e) = slint::BackendSelector::new().renderer_name("software".into()).select() {
        hv_core::log::warn(format!("software renderer unavailable, using the default: {e}"));
    }
}

/// Give the title bar and the taskbar the icon drawn for exactly their size. Slint hands Windows
/// one 64 px picture for both, and Windows shrinks it. The sizes are those of the monitor the
/// window opens on. What cannot be loaded keeps Slint's icon.
#[cfg(windows)]
fn sharp_window_icon(ui: &AppWindow) {
    use slint::winit_030::{WinitWindowAccessor, winit};
    use winit::platform::windows::{IconExtWindows, WindowExtWindows};
    use winit::{dpi::PhysicalSize, window::Icon};
    /// The id winresource gives the icon in build.rs.
    const ICON: u16 = 1;
    let weak = ui.as_weak();
    let shown = slint::spawn_local(async move {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(window) = ui.window().winit_window().await else { return };
        let load = |at_100: f64| {
            let px = (at_100 * window.scale_factor()).round() as u32;
            Icon::from_resource(ICON, Some(PhysicalSize::new(px, px)))
        };
        match (load(16.0), load(24.0)) {
            (Ok(title), Ok(taskbar)) => {
                window.set_window_icon(Some(title));
                window.set_taskbar_icon(Some(taskbar));
            }
            (Err(e), _) | (_, Err(e)) => hv_core::log::warn(format!("window icon: {e}")),
        }
    });
    if let Err(e) = shown {
        hv_core::log::warn(format!("window icon: {e}"));
    }
}

fn apply_language(ui: &AppWindow, used: &str) {
    if let Err(e) = slint::select_bundled_translation(if used == "en" { "" } else { used }) {
        hv_core::log::warn(format!("translation {used}: {e}"));
    }
    ui.set_ui_font(s(i18n::ui_font(used)));
    crate::pages::harness::set_key(ui);
}

pub fn run(path: Option<PathBuf>) -> Result<(), slint::PlatformError> {
    let config = Config::load();
    let dev = dev::read();
    let used = i18n::set_language(dev.lang.as_deref().unwrap_or(&config.language));
    select_renderer(&config, &dev);

    let ui = AppWindow::new()?;
    #[cfg(windows)]
    sharp_window_icon(&ui);
    apply_language(&ui, used);
    ui.set_theme(s(dev.theme.as_deref().unwrap_or(&config.theme)));
    ui.global::<StatusBarState>().set_version(s(hv_core::VERSION));
    // A portable copy that cannot save says so on every page, from the first frame (ADR 0010).
    ui.global::<DataFolder>().set_problem(txt(hv_core::paths::data_problem().unwrap_or_default()));
    let (w, h) = dev.size.or(config.window.map(|g| (g.w, g.h))).unwrap_or((1280, 800));
    ui.window().set_size(slint::LogicalSize::new(w as f32, h as f32));

    // Kept alive until the event loop ends.
    let mut _worker: Option<Worker> = None;
    let mut _on_screen: Option<OnScreen> = None;

    if let Some((page, state)) = dev.preset.clone() {
        // A preset fills the page from fixture data; nothing reads the machine.
        let (tx, _rx) = std::sync::mpsc::channel();
        let ctx = Ctx { tx };
        pages::wire(&ui, &ctx);
        wire_shell(&ui, &ctx, false);
        let found = crate::state::with(|st| dev::apply_preset(&ui, st, &page, &state));
        if !found {
            eprintln!("harness-view-app: no preset {page}:{state}");
            hv_core::log::warn(format!("no preset {page}:{state}"));
        }
    } else {
        let weak = ui.as_weak();
        let worker = Worker::spawn(config.clone(), true, move |out| {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    handle(&ui, out);
                }
            });
        });
        let ctx = Ctx { tx: worker.tx.clone() };
        pages::wire(&ui, &ctx);
        wire_shell(&ui, &ctx, true);
        let page = PageId::parse(&config.last_page).unwrap_or(PageId::Assess);
        ui.global::<Nav>().set_page(page.index());
        let start = path.or_else(|| config.last_root.clone().filter(|p| p.is_dir()));
        match start {
            Some(root) => ctx.send(Cmd::Open(root)),
            None => ui.global::<Dialogs>().set_open(s("repo")),
        }
        _on_screen = Some(OnScreen::start(&ui, worker.tx.clone()));
        _worker = Some(worker);
    }

    if let Some(out) = dev.snapshot.clone() {
        if dev.preset.is_some() {
            dev::snapshot_later(&ui, out);
        } else {
            dev::snapshot_when_open(&ui, out);
        }
    }
    ui.run()
}

/// The callbacks of the shell: navigation, the title row, the repository dialog, confirmations.
fn wire_shell(ui: &AppWindow, ctx: &Ctx, live: bool) {
    let weak = ui.as_weak();
    let c = ctx.clone();
    ui.global::<Nav>().on_navigate(move |i| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<TipHost>().set_shown(false);
        ui.global::<Nav>().set_page(i);
        if let (true, Some(p)) = (live, PageId::from_index(i)) {
            c.send(Cmd::SetPage(p));
        }
    });
    let c = ctx.clone();
    ui.global::<Repo>().on_reload(move || c.send(Cmd::Reload));
    let c = ctx.clone();
    ui.global::<RepoDialogState>().on_browse(move || {
        if let Some(dir) = rfd::FileDialog::new().set_title(i18n::tr("Open a repository")).pick_folder() {
            c.send(Cmd::Open(dir));
        }
    });
    let c = ctx.clone();
    ui.global::<RepoDialogState>().on_open(move |p| c.send(Cmd::Open(PathBuf::from(p.as_str()))));
    // Routed to the page that asked (src/confirm.rs).
    crate::confirm::wire(ui);
}

/// One message from the worker, on the UI thread.
pub(crate) fn handle(ui: &AppWindow, out: Out) {
    match out {
        Out::Built { generation, views } => crate::state::with(|st| pages::apply(ui, st, generation, views)),
        Out::Opening(_) => {
            ui.global::<Repo>().set_busy(true);
            ui.global::<RepoDialogState>().set_busy(true);
        }
        Out::Opened { root, name, has_plan } => {
            let repo = ui.global::<Repo>();
            repo.set_open(true);
            repo.set_name(txt(&name));
            repo.set_root(txt(hv_core::paths::shown(&root)));
            repo.set_busy(false);
            ui.global::<Nav>().set_has_plan(has_plan);
            let dlg = ui.global::<RepoDialogState>();
            dlg.set_busy(false);
            dlg.set_problem(s(""));
            if ui.global::<Dialogs>().get_open() == "repo" {
                ui.global::<Dialogs>().set_open(s(""));
            }
        }
        Out::OpenFailed { message, .. } => {
            ui.global::<Repo>().set_busy(false);
            let dlg = ui.global::<RepoDialogState>();
            dlg.set_busy(false);
            dlg.set_problem(txt(&message));
            ui.global::<Dialogs>().set_open(s("repo"));
        }
        Out::Language(used) => {
            apply_language(ui, used);
            ui.global::<DataFolder>().set_problem(txt(hv_core::paths::data_problem().unwrap_or_default()));
        }
        Out::Recent(list) => crate::state::with(|st| {
            st.recent.sync(list.iter().map(|p| s(hv_core::paths::shown(p))).collect());
            ui.global::<RepoDialogState>().set_recent(st.recent.model());
            let shown: Vec<_> = list.iter().map(|p| txt(hv_core::paths::shown(p))).collect();
            ui.global::<RepoDialogState>().set_recent_shown(slint::ModelRc::new(slint::VecModel::from(shown)));
        }),
    }
}
