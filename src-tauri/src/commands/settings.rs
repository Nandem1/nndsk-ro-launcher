use ro_launcher_app::api;
use ro_launcher_app::models::settings::AppSettings;
use ro_launcher_app::state::{GameState, SettingsRepository, StorageNotices};
use tauri::State;

#[tauri::command]
pub async fn load_settings(
    repository: State<'_, SettingsRepository>,
    notices: State<'_, StorageNotices>,
    state: State<'_, GameState>,
) -> Result<AppSettings, String> {
    api::load_settings(&repository, &notices, &state).await
}

#[tauri::command]
pub async fn save_settings(
    repository: State<'_, SettingsRepository>,
    state: State<'_, GameState>,
    settings: AppSettings,
) -> Result<(), String> {
    api::save_settings(&repository, &state, settings).await
}
