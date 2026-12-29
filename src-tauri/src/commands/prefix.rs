use ro_launcher_app::api;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::Application;
use tauri::{AppHandle, State};

use crate::host::host;

#[tauri::command]
pub async fn setup_prefix(
    app: AppHandle,
    state: State<'_, Application>,
    server: Option<ServerConfig>,
    runner: Option<String>,
    operation_id: Option<String>,
) -> Result<(), String> {
    api::setup_prefix(host(app), &state, server, runner, operation_id).await
}

#[tauri::command]
pub async fn reset_prefix(
    app: AppHandle,
    state: State<'_, Application>,
    server: Option<ServerConfig>,
    runner: Option<String>,
    operation_id: Option<String>,
) -> Result<(), String> {
    api::reset_prefix(host(app), &state, server, runner, operation_id, None).await
}
