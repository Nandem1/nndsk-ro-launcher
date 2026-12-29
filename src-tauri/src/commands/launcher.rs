use ro_launcher_app::api;
use ro_launcher_app::models::game_client::GameClientSnapshot;
use ro_launcher_app::models::launch::LaunchValues;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::Application;
use tauri::{AppHandle, State};

use crate::host::host;

#[tauri::command]
pub async fn launch_game(
    app: AppHandle,
    state: State<'_, Application>,
    client_id: String,
    server: ServerConfig,
    runner: Option<String>,
    launch_values: Option<LaunchValues>,
) -> Result<GameClientSnapshot, String> {
    api::launch_game(host(app), &state, client_id, server, runner, launch_values).await
}

#[tauri::command]
pub async fn stop_game(state: State<'_, Application>, client_id: String) -> Result<(), String> {
    api::stop_game(&state, client_id).await
}

#[tauri::command]
pub async fn stop_all_games(state: State<'_, Application>) -> Result<(), String> {
    api::stop_all_games(&state).await
}

#[tauri::command]
pub fn list_game_clients(state: State<'_, Application>) -> Result<Vec<GameClientSnapshot>, String> {
    api::list_game_clients(&state)
}
