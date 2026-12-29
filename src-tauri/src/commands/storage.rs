use ro_launcher_app::api;
use ro_launcher_app::models::storage::StorageNotice;
use ro_launcher_app::Application;
use tauri::State;

#[tauri::command]
pub fn take_storage_notices(state: State<'_, Application>) -> Result<Vec<StorageNotice>, String> {
    api::take_storage_notices(&state)
}
