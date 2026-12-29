use crate::application::Application;
use crate::models::storage::StorageNotice;

pub fn take_storage_notices(state: &Application) -> Result<Vec<StorageNotice>, String> {
    state.notices.take()
}
