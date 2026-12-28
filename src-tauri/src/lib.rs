mod commands;
mod models;
mod state;
mod tools;
mod utils;

use tauri::{Manager, RunEvent};

use commands::{
    autobuff::{get_autobuff_status, start_autobuff, stop_autobuff, update_autobuff_config},
    autopot::{
        begin_autopot_level_scan, begin_autopot_map_scan, begin_autopot_memory_scan,
        cancel_autopot_memory_scan, find_autopot_name_address, get_autopot_status,
        list_client_profiles, refine_autopot_level_scan, refine_autopot_map_scan,
        refine_autopot_memory_scan, start_autopot, stop_autopot, update_autopot_config,
    },
    benchmarks::{
        begin_runtime_benchmark_capture, compare_runtime_benchmarks, delete_runtime_benchmarks,
        export_runtime_benchmark_comparison, export_runtime_benchmarks,
        finish_runtime_benchmark_capture, import_runtime_benchmark_samples,
        list_runtime_benchmarks, set_runtime_benchmark_visual_check, start_runtime_benchmark_run,
    },
    deps::check_dependencies,
    installations::{
        cancel_installation, confirm_installation, create_installation, list_installations,
        scan_installation_candidates, start_installation,
    },
    launcher::{launch_game, list_game_clients, stop_all_games, stop_game},
    observations::{
        delete_runtime_observations, export_runtime_observations, list_runtime_observations,
    },
    prefix::{reset_prefix, setup_prefix},
    runners::{import_managed_runtime_archive, list_runners},
    server_tools::{install_dgvoodoo, launch_server_tool, scan_server_tools, uninstall_dgvoodoo},
    servers::{list_servers, save_servers},
    settings::{load_settings, save_settings},
    spammer::{get_spammer_status, start_spammer, stop_spammer, update_spammer_config},
    storage::take_storage_notices,
    updater::{
        check_for_update, get_update_snapshot, install_checked_update, relaunch_updated_app,
    },
};
use state::{GameState, ServerRepository, SettingsRepository, StorageNotices};
use tools::{
    autobuff::AutobuffHandle,
    autopot::AutopotHandle,
    input::InputGateway,
    presence::PresenceHandle,
    spammer::SpammerHandle,
    updater::{OfficialUpdaterBackend, UpdateLease},
};
use utils::configure_linux_webview_env;

/// Headless entrypoint for local checksum-pinned runtime deployment.
/// Uses exactly the same transaction and validation as the desktop importer.
pub async fn import_runtime_archive(path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    tools::artifacts::import_managed_runtime_archive(path).await
}

#[tauri::command]
async fn show_main_window(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(error) = utils::with_desktop_instance(&utils::app_data_dir(), run_desktop) {
        // A losing process must not initialize/rotate shared diagnostics or build Tauri.
        eprintln!("[ro-launcher] [instance] {error}");
        std::process::exit(1);
    }
}

fn run_desktop() {
    configure_linux_webview_env();

    let context = tauri::generate_context!();
    // Same source the updater plugin compares against.
    let version = context.package_info().version.to_string();
    let memory = tools::memory_sessions::MemorySessionRegistry::new();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(GameState {
            game: state::GameProcessHandle::new(),
            tool_lifecycle: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            autopot: AutopotHandle::new(memory.clone()),
            autobuff: AutobuffHandle::new(memory.clone()),
            spammer: SpammerHandle::new(),
            input: InputGateway::new(),
            presence: PresenceHandle::new(memory.clone()),
            sessions: tools::runner_sessions::RunnerSessionRegistry::new(),
            memory,
            installations: tools::installations::InstallationManager::default(),
        })
        .manage(ServerRepository::default())
        .manage(SettingsRepository)
        .manage(StorageNotices::default())
        .manage(UpdateLease::new(version))
        .setup(|app| {
            utils::init_diagnostics(app.handle());
            app.manage(OfficialUpdaterBackend::new(app.handle().clone()));
            #[cfg(target_os = "linux")]
            if let Some(window) = app.get_webview_window("main") {
                utils::hide_native_titlebar(&window);
            }
            #[cfg(feature = "updater-e2e")]
            tools::updater::e2e::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            show_main_window,
            list_installations,
            create_installation,
            start_installation,
            cancel_installation,
            scan_installation_candidates,
            confirm_installation,
            check_dependencies,
            launch_game,
            list_game_clients,
            stop_game,
            stop_all_games,
            list_runners,
            import_managed_runtime_archive,
            list_servers,
            load_settings,
            save_servers,
            scan_server_tools,
            install_dgvoodoo,
            uninstall_dgvoodoo,
            launch_server_tool,
            save_settings,
            take_storage_notices,
            setup_prefix,
            reset_prefix,
            start_autopot,
            stop_autopot,
            update_autopot_config,
            get_autopot_status,
            list_client_profiles,
            begin_autopot_memory_scan,
            refine_autopot_memory_scan,
            cancel_autopot_memory_scan,
            find_autopot_name_address,
            begin_autopot_level_scan,
            refine_autopot_level_scan,
            begin_autopot_map_scan,
            refine_autopot_map_scan,
            start_autobuff,
            stop_autobuff,
            update_autobuff_config,
            get_autobuff_status,
            start_spammer,
            stop_spammer,
            update_spammer_config,
            get_spammer_status,
            list_runtime_observations,
            export_runtime_observations,
            delete_runtime_observations,
            start_runtime_benchmark_run,
            begin_runtime_benchmark_capture,
            finish_runtime_benchmark_capture,
            import_runtime_benchmark_samples,
            set_runtime_benchmark_visual_check,
            list_runtime_benchmarks,
            compare_runtime_benchmarks,
            export_runtime_benchmarks,
            export_runtime_benchmark_comparison,
            delete_runtime_benchmarks,
            get_update_snapshot,
            check_for_update,
            install_checked_update,
            relaunch_updated_app,
        ])
        .build(context)
        .expect("error al iniciar la aplicación")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                if let Some(state) = app.try_state::<GameState>() {
                    tauri::async_runtime::block_on(async {
                        tools::updater::shutdown_launcher_services(&state).await;
                    });
                }
                #[cfg(feature = "updater-e2e")]
                tools::updater::e2e::stopped(app);
            }
        });
}
