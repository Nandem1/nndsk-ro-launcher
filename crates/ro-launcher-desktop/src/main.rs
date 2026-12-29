//! GPUI window for the launcher. All behaviour lives in `ro-launcher-app`; this crate draws it.

mod backend;
mod inbox;
mod installations;
mod launcher;
mod package;
mod saves;
mod theme;
mod ui;

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

use backend::Backend;
use gpui_kit::{AppContext, component::TitleBar, *};
use launcher::Launcher;
use ro_launcher_app::api;

fn main() {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    match package::runtime_to_import(&arguments) {
        Ok(None) => open(),
        Ok(Some(archive)) => import_runtime(archive),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    }
}

fn open() {
    let data = ro_launcher_app::app_data_dir();
    match ro_launcher_app::with_desktop_instance(&data, run) {
        Ok(None) => {}
        Ok(Some(next)) => {
            // Same process, so whoever started the launcher keeps following it.
            let error = ro_launcher_app::updater::relaunch_command(&next).exec();
            eprintln!("[ro-launcher] no se pudo abrir {}: {error}", next.display());
            std::process::exit(1);
        }
        Err(error) => {
            eprintln!("[ro-launcher] [instance] {error}");
            std::process::exit(1);
        }
    }
}

/// Needs neither a display nor the single instance.
fn import_runtime(archive: &Path) {
    let result = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("No se pudo iniciar la importación: {error}"))
        .and_then(|runtime| runtime.block_on(api::import_runtime_archive(archive)));
    match result {
        Ok(entrypoint) => println!("Runtime verificado: {}", entrypoint.display()),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

/// Returns the version to open next, after an update.
fn run() -> Option<PathBuf> {
    let (backend, inbox) = Backend::start();
    ro_launcher_app::init_diagnostics(&backend.host);
    let for_window = backend.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::apply(cx);
            ui::install_questions(cx);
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
            let window = gpui_kit::open_window(options, cx, move |window, cx| {
                let launcher = cx.new(|cx| Launcher::new(for_window, inbox, cx));
                cx.new(|cx| ui::Shell::new(launcher, window, cx))
            });
            // Without a window nothing would ever close, and the instance lock would stay taken.
            cx.spawn(async move |cx| {
                if let Err(error) = window.await {
                    eprintln!("[ro-launcher] no se pudo abrir la ventana: {error}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    // GPUI gives quit callbacks a fraction of a second; stopping games takes longer. The window is
    // gone by now, so finish here, still holding the instance lock.
    backend.shutdown();
    backend.next_version().map(Path::to_path_buf)
}
