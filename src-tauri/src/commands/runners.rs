use ro_launcher_app::api;
use ro_launcher_app::models::runner::RunnerInfo;

#[tauri::command]
pub async fn list_runners() -> Result<Vec<RunnerInfo>, String> {
    api::list_runners().await
}

#[tauri::command]
pub async fn import_managed_runtime_archive(archive_path: String) -> Result<String, String> {
    api::import_managed_runtime_archive(archive_path).await
}
