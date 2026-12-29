use ro_launcher_app::api::{
    self, DetectedNameAddress, LevelScanProgress, MapScanProgress, MemoryScanProgress,
};
use ro_launcher_app::models::autopot::AutopotStatusEvent;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::Application;
use tauri::{AppHandle, State};

use crate::host::host;

#[tauri::command]
pub async fn start_autopot(
    app: AppHandle,
    state: State<'_, Application>,
    server: ServerConfig,
) -> Result<(), String> {
    api::start_autopot(host(app), &state, server).await
}

#[tauri::command]
pub async fn stop_autopot(state: State<'_, Application>) -> Result<(), String> {
    api::stop_autopot(&state).await
}

#[tauri::command]
pub fn update_autopot_config(
    state: State<'_, Application>,
    config: ro_tools_core::AutopotConfig,
) -> Result<(), String> {
    api::update_autopot_config(&state, config)
}

#[tauri::command]
pub fn get_autopot_status(state: State<'_, Application>) -> AutopotStatusEvent {
    api::get_autopot_status(&state)
}

#[tauri::command]
pub fn list_client_profiles() -> Vec<ro_tools_core::ClientProfile> {
    api::list_client_profiles()
}

#[tauri::command]
pub async fn begin_autopot_memory_scan(
    app: AppHandle,
    state: State<'_, Application>,
    current_hp: u32,
) -> Result<MemoryScanProgress, String> {
    api::begin_autopot_memory_scan(host(app), &state, current_hp).await
}

#[tauri::command]
pub async fn refine_autopot_memory_scan(
    app: AppHandle,
    state: State<'_, Application>,
    current_hp: u32,
) -> Result<MemoryScanProgress, String> {
    api::refine_autopot_memory_scan(host(app), &state, current_hp).await
}

#[tauri::command]
pub fn cancel_autopot_memory_scan(state: State<'_, Application>) {
    api::cancel_autopot_memory_scan(&state)
}

#[tauri::command]
pub async fn find_autopot_name_address(
    app: AppHandle,
    state: State<'_, Application>,
    character_name: String,
    hp_base: Option<String>,
) -> Result<DetectedNameAddress, String> {
    api::find_autopot_name_address(host(app), &state, character_name, hp_base).await
}

#[tauri::command]
pub async fn begin_autopot_level_scan(
    app: AppHandle,
    state: State<'_, Application>,
    current_level: u32,
    name_address: Option<String>,
    hp_base: Option<String>,
) -> Result<LevelScanProgress, String> {
    api::begin_autopot_level_scan(host(app), &state, current_level, name_address, hp_base).await
}

#[tauri::command]
pub async fn refine_autopot_level_scan(
    app: AppHandle,
    state: State<'_, Application>,
    current_level: u32,
) -> Result<LevelScanProgress, String> {
    api::refine_autopot_level_scan(host(app), &state, current_level).await
}

#[tauri::command]
pub async fn begin_autopot_map_scan(
    app: AppHandle,
    state: State<'_, Application>,
    map_name: String,
    name_address: Option<String>,
    hp_base: Option<String>,
    level_address: Option<String>,
) -> Result<MapScanProgress, String> {
    api::begin_autopot_map_scan(
        host(app),
        &state,
        map_name,
        name_address,
        hp_base,
        level_address,
    )
    .await
}

#[tauri::command]
pub async fn refine_autopot_map_scan(
    app: AppHandle,
    state: State<'_, Application>,
    map_name: String,
) -> Result<MapScanProgress, String> {
    api::refine_autopot_map_scan(host(app), &state, map_name).await
}
