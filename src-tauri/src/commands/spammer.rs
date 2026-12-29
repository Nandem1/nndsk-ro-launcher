use ro_launcher_app::api;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::spammer::SpammerStatusEvent;
use ro_launcher_app::Application;
use tauri::{AppHandle, State};

use crate::host::host;

#[tauri::command]
pub async fn start_spammer(
    app: AppHandle,
    state: State<'_, Application>,
    server: ServerConfig,
) -> Result<(), String> {
    api::start_spammer(host(app), &state, server).await
}

#[tauri::command]
pub async fn stop_spammer(state: State<'_, Application>) -> Result<(), String> {
    api::stop_spammer(&state).await
}

#[tauri::command]
pub async fn update_spammer_config(
    app: AppHandle,
    state: State<'_, Application>,
    config: ro_tools_core::SpammerConfig,
) -> Result<(), String> {
    api::update_spammer_config(host(app), &state, config).await
}

#[tauri::command]
pub fn get_spammer_status(state: State<'_, Application>) -> SpammerStatusEvent {
    api::get_spammer_status(&state)
}
