use ro_launcher_app::api;
use ro_launcher_app::models::autobuff::AutobuffStatusEvent;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::Application;
use tauri::{AppHandle, State};

use crate::host::host;

#[tauri::command]
pub async fn start_autobuff(
    app: AppHandle,
    state: State<'_, Application>,
    server: ServerConfig,
) -> Result<(), String> {
    api::start_autobuff(host(app), &state, server).await
}

#[tauri::command]
pub async fn stop_autobuff(state: State<'_, Application>) -> Result<(), String> {
    api::stop_autobuff(&state).await
}

#[tauri::command]
pub fn update_autobuff_config(
    state: State<'_, Application>,
    config: ro_tools_core::AutobuffConfig,
) -> Result<(), String> {
    api::update_autobuff_config(&state, config)
}

#[tauri::command]
pub fn get_autobuff_status(state: State<'_, Application>) -> AutobuffStatusEvent {
    api::get_autobuff_status(&state)
}
