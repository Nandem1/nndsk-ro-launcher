use ro_launcher_app::api;
use ro_launcher_app::models::installation::{CreateInstallation, InstallationDraft};
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::state::{GameState, ServerRepository, StorageNotices};
use tauri::{AppHandle, State};

use crate::host::host;

#[tauri::command]
pub fn list_installations(state: State<'_, GameState>) -> Result<Vec<InstallationDraft>, String> {
    api::list_installations(&state)
}

#[tauri::command]
pub fn create_installation(
    state: State<'_, GameState>,
    input: CreateInstallation,
) -> Result<InstallationDraft, String> {
    api::create_installation(&state, input)
}

#[tauri::command]
pub fn start_installation(
    app: AppHandle,
    state: State<'_, GameState>,
    id: String,
) -> Result<InstallationDraft, String> {
    api::start_installation(host(app), &state, id)
}

#[tauri::command]
pub fn cancel_installation(
    state: State<'_, GameState>,
    id: String,
) -> Result<InstallationDraft, String> {
    api::cancel_installation(&state, id)
}

#[tauri::command]
pub fn scan_installation_candidates(
    state: State<'_, GameState>,
    id: String,
) -> Result<Vec<String>, String> {
    api::scan_installation_candidates(&state, id)
}

#[tauri::command]
pub async fn confirm_installation(
    state: State<'_, GameState>,
    servers: State<'_, ServerRepository>,
    notices: State<'_, StorageNotices>,
    id: String,
    executable_path: String,
    patcher_path: Option<String>,
) -> Result<ServerConfig, String> {
    api::confirm_installation(
        &state,
        &servers,
        &notices,
        id,
        executable_path,
        patcher_path,
    )
    .await
}
