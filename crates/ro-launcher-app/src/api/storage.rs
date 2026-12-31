use crate::application::Application;
use crate::models::disk::StoredEnvironment;
use crate::models::storage::StorageNotice;
use crate::tools::prefix_store::stored_prefixes;
pub use crate::tools::prefix_store::DiskMeter;
use crate::tools::prefix_usage::{self, Configured};

pub fn take_storage_notices(state: &Application) -> Result<Vec<StorageNotice>, String> {
    state.notices.take()
}

/// Every environment on this disk and whose it is. It changes nothing and starts no runner.
pub fn list_environments(
    state: &Application,
    default_runner: &str,
) -> Result<Vec<StoredEnvironment>, String> {
    let servers = state.servers.list(&state.notices)?;
    let drafts = state.installations.list()?;
    let games = state.games_on_disk().list()?;
    let configured = Configured {
        servers: &servers,
        drafts: &drafts,
        games: &games,
        default_runner,
    };
    Ok(prefix_usage::describe(&stored_prefixes()?, &configured))
}
