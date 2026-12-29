use ro_launcher_app::api;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::state::{GameState, ServerRepository, StorageNotices};
use tauri::State;

#[tauri::command]
pub fn list_servers(
    repository: State<'_, ServerRepository>,
    notices: State<'_, StorageNotices>,
) -> Result<Vec<ServerConfig>, String> {
    api::list_servers(&repository, &notices)
}

#[tauri::command]
pub fn save_servers(
    repository: State<'_, ServerRepository>,
    state: State<'_, GameState>,
    servers: Vec<ServerConfig>,
) -> Result<(), String> {
    api::save_servers(&repository, &state, servers)
}
