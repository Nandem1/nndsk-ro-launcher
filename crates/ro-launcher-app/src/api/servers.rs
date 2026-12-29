use crate::models::server::ServerConfig;
use crate::state::{GameState, ServerRepository, StorageNotices};
use crate::tools::presence::overrides_from_autopot;

pub fn list_servers(
    repository: &ServerRepository,
    notices: &StorageNotices,
) -> Result<Vec<ServerConfig>, String> {
    repository.list(notices)
}

pub fn save_servers(
    repository: &ServerRepository,
    state: &GameState,
    servers: Vec<ServerConfig>,
) -> Result<(), String> {
    repository.save(&servers)?;
    for server in &servers {
        state
            .presence
            .apply_overrides(&server.id, overrides_from_autopot(&server.autopot));
    }
    Ok(())
}
