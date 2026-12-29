use ro_launcher_app::api;
use ro_launcher_app::models::storage::StorageNotice;
use ro_launcher_app::state::StorageNotices;
use tauri::State;

#[tauri::command]
pub fn take_storage_notices(
    notices: State<'_, StorageNotices>,
) -> Result<Vec<StorageNotice>, String> {
    api::take_storage_notices(&notices)
}
