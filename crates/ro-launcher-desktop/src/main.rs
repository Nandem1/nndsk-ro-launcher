//! GPUI window for the launcher. All behaviour lives in `ro-launcher-app`; this crate draws it.

mod backend;
mod combat;
mod inbox;
mod launcher;
mod saves;
mod theme;
mod ui;

use backend::Backend;
use gpui_kit::{AppContext, component::TitleBar, *};
use launcher::Launcher;

fn main() {
    let data = ro_launcher_app::app_data_dir();
    if let Err(error) = ro_launcher_app::with_desktop_instance(&data, run) {
        eprintln!("[ro-launcher] [instance] {error}");
        std::process::exit(1);
    }
}

fn run() {
    let (backend, inbox) = Backend::start();
    ro_launcher_app::init_diagnostics(&backend.host);
    let for_window = backend.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::apply(cx);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1280.), px(860.)), cx)),
                window_min_size: Some(size(px(940.), px(620.))),
                app_id: Some("ro-launcher".into()),
                titlebar: Some(TitlebarOptions {
                    title: Some("RO-Launcher".into()),
                    ..TitleBar::title_bar_options()
                }),
                window_decorations: Some(WindowDecorations::Client),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                let launcher = cx.new(|cx| Launcher::new(for_window, inbox, cx));
                cx.new(|cx| ui::Shell::new(launcher, window, cx))
            })
            .detach_and_log_err(cx);
        });
    // GPUI gives quit callbacks a fraction of a second; stopping games takes longer. The window is
    // gone by now, so finish here, still holding the instance lock.
    backend.shutdown();
}
