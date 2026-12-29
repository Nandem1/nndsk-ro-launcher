use ro_launcher_app::api;
use ro_launcher_app::models::observation::{
    RuntimeObservationExportResultIpc, RuntimeObservationSummaryIpc,
};

#[tauri::command]
pub fn list_runtime_observations() -> Result<Vec<RuntimeObservationSummaryIpc>, String> {
    api::list_runtime_observations()
}

#[tauri::command]
pub fn export_runtime_observations(
    dest_path: String,
) -> Result<RuntimeObservationExportResultIpc, String> {
    api::export_runtime_observations(dest_path)
}

#[tauri::command]
pub fn delete_runtime_observations() -> Result<(), String> {
    api::delete_runtime_observations()
}
