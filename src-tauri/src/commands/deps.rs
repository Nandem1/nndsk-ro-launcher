use ro_launcher_app::api;
use ro_launcher_app::models::dependency::DependencyStatus;
use ro_launcher_app::models::server::ServerConfig;
use tauri::AppHandle;

use crate::host::host;

#[tauri::command]
pub async fn check_dependencies(
    app: AppHandle,
    server: Option<ServerConfig>,
    runner: Option<String>,
) -> Result<DependencyStatus, String> {
    api::check_dependencies(host(app), server, runner).await
}
