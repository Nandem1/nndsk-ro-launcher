use ro_launcher_app::api;
use ro_launcher_app::models::settings::AppSettings;
use ro_launcher_app::Application;
use tauri::State;

#[tauri::command]
pub async fn load_settings(state: State<'_, Application>) -> Result<AppSettings, String> {
    api::load_settings(&state).await
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, Application>,
    settings: AppSettings,
) -> Result<(), String> {
    api::save_settings(&state, settings).await
}
