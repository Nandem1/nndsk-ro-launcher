use crate::models::storage::StorageNotice;
use crate::state::StorageNotices;

pub fn take_storage_notices(notices: &StorageNotices) -> Result<Vec<StorageNotice>, String> {
    notices.take()
}
