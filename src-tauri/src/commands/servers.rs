use ro_launcher_app::api;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::Application;
use tauri::State;

#[tauri::command]
pub fn list_servers(state: State<'_, Application>) -> Result<Vec<ServerConfig>, String> {
    api::list_servers(&state)
}

#[tauri::command]
pub fn save_servers(
    state: State<'_, Application>,
    servers: Vec<ServerConfig>,
) -> Result<(), String> {
    api::save_servers(&state, servers)
}
