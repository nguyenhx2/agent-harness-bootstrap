// select_renderer is adapted from ccsk (MIT), src/bin/ccsk-app.rs.
//! Build the window, wire every page, start the worker and the on-screen timer
//! (IMPLEMENTATION.md sections 5 and 7).

use crate::convert::{s, txt};
use crate::dev::{self, Dev};
use crate::on_screen::OnScreen;
use crate::pages::{self, Ctx};
use crate::worker::{Cmd, Out, Worker};
use crate::{AppWindow, DataFolder, Dialogs, Nav, RepoDialogState, TipHost, actions, tabs};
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
    let software = config.software_renderer();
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
    // Its words are asked for again.
    let g = ui.global::<crate::Actions>();
    g.set_version(g.get_version() + 1);
    crate::pages::harness::set_key(ui);
}

pub fn run(path: Option<PathBuf>) -> Result<(), slint::PlatformError> {
    let mut config = Config::load();
    let dev = dev::read();
    dev::preview(&mut config);
    let used = i18n::set_language(dev.lang.as_deref().unwrap_or(&config.language));
    select_renderer(&config, &dev);
    #[cfg(debug_assertions)]
    if let Some((_, part)) = dev.preset.as_ref().filter(|(page, _)| page == "gallery") {
        return crate::gallery::run(&dev, part);
    }

    let ui = AppWindow::new()?;
    #[cfg(windows)]
    sharp_window_icon(&ui);
    apply_language(&ui, used);
    ui.set_theme(s(dev.theme.as_deref().unwrap_or(&config.theme)));
    crate::code::start(&ui, &config);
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
        // A change of the canvas's size waits for the graph made for it (src/viewport.rs).
        let answers = std::sync::Arc::new(crate::viewport::Answers::default());
        crate::viewport::answers(Some(answers.clone()));
        let worker = Worker::spawn(config.clone(), true, move |out| {
            let Some(out) = answers.offer(out) else { return };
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
        if path.is_none() && config.session().0.is_empty() {
            ui.global::<Dialogs>().set_open(s("repo"));
        }
        ctx.send(Cmd::Restore { open: path });
        _on_screen = Some(OnScreen::start(&ui, ctx.app()));
        _worker = Some(worker);
    }

    crate::restart::tell_ready();
    if let Some(out) = dev.snapshot.clone() {
        if dev.preset.is_some() {
            dev::snapshot_later(&ui, out);
        } else {
            dev::snapshot_when_open(&ui, out);
        }
    }
    ui.run()
}

/// The callbacks of the shell: navigation, the repository dialog, confirmations.
pub(crate) fn wire_shell(ui: &AppWindow, ctx: &Ctx, live: bool) {
    let weak = ui.as_weak();
    let c = ctx.clone();
    ui.global::<Nav>().on_navigate(move |i| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<TipHost>().set_shown(false);
        if ui.global::<Nav>().get_page() != i {
            // The canvas of another page asks for itself: Harness and Maps each have one.
            crate::viewport::forget();
        }
        ui.global::<Nav>().set_page(i);
        if let (true, Some(p)) = (live, PageId::from_index(i)) {
            c.send(Cmd::SetPage(p));
        }
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    ui.global::<RepoDialogState>().on_browse(move || {
        let picked = rfd::FileDialog::new().set_title(i18n::tr("Open a folder")).pick_folder();
        if let (Some(dir), Some(ui)) = (picked, w.upgrade()) {
            tabs::ask(&ui, &c, Cmd::Open(dir));
        }
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    ui.global::<RepoDialogState>().on_open(move |p| {
        if let Some(ui) = w.upgrade() {
            tabs::ask(&ui, &c, Cmd::Open(PathBuf::from(p.as_str())));
        }
    });
    // Routed to the page that asked (src/confirm.rs).
    crate::confirm::wire(ui);
    crate::toasts::wire(ui);
}

/// One message from the worker, on the UI thread.
pub(crate) fn handle(ui: &AppWindow, out: Out) {
    match out {
        // Built for a tab that is not on screen any more: that one is built again when it is.
        Out::Built { tab, .. } if tab != crate::state::shown() => {}
        Out::Built { generation, views, .. } => {
            crate::dev::APPLIED.set(crate::dev::APPLIED.get() + 1);
            crate::state::with(|st| pages::apply(ui, st, generation, views))
        }
        Out::Activated(a) => crate::state::with(|st| tabs::activated(ui, st, *a)),
        Out::Tabs { tabs, active } => crate::state::with(|st| tabs::list(ui, st, &tabs, active)),
        Out::AskClose { tab, name, running, draft } => tabs::ask_close(ui, tab, &name, running.as_deref(), draft),
        // For a folder that left the screen since: nothing.
        Out::Menu { tab, .. } | Out::Act { tab, .. } if tab != crate::state::shown() => {}
        Out::Menu { entries, at, .. } => actions::show(ui, entries, at),
        Out::Act { entry, .. } => actions::answered(ui, &entry),
        Out::Refused(why) => tabs::refused(ui, &why),
        Out::Opening => ui.global::<RepoDialogState>().set_busy(true),
        Out::Opened => {
            let dlg = ui.global::<RepoDialogState>();
            dlg.set_busy(false);
            dlg.set_problem(s(""));
            if ui.global::<Dialogs>().get_open() == "repo" {
                ui.global::<Dialogs>().set_open(s(""));
            }
        }
        Out::OpenFailed { message } => {
            let dlg = ui.global::<RepoDialogState>();
            dlg.set_busy(false);
            dlg.set_problem(txt(&message));
            if ["", "repo"].contains(&ui.global::<Dialogs>().get_open().as_str()) {
                ui.global::<Dialogs>().set_open(s("repo"));
            }
        }
        Out::Language(used) => {
            apply_language(ui, used);
            ui.global::<DataFolder>().set_problem(txt(hv_core::paths::data_problem().unwrap_or_default()));
        }
        Out::Status(v) => crate::statusbar::apply(ui, &v),
        Out::Saved(done) => crate::restart::saved(ui, done),
        Out::Prompt(p) => crate::toasts::copy_prompt(ui, *p),
        Out::Recent(list) => crate::state::with(|st| {
            st.recent.sync(list.iter().map(|p| s(hv_core::paths::shown(p))).collect());
            ui.global::<RepoDialogState>().set_recent(st.recent.model());
            let shown: Vec<_> = list.iter().map(|p| txt(hv_core::paths::shown(p))).collect();
            ui.global::<RepoDialogState>().set_recent_shown(slint::ModelRc::new(slint::VecModel::from(shown)));
        }),
    }
}
