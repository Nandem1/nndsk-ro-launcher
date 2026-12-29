use crate::application::Application;
use crate::models::server::ServerConfig;
pub use crate::storage::ServerChanges;
use crate::tools::presence::overrides_from_autopot;

pub fn list_servers(state: &Application) -> Result<Vec<ServerConfig>, String> {
    state.servers.list(&state.notices)
}

pub fn save_servers(state: &Application, servers: Vec<ServerConfig>) -> Result<(), String> {
    state.servers.save(&servers)?;
    refresh_presence(state, &servers);
    Ok(())
}

pub fn change_servers(state: &Application, changes: ServerChanges) -> Result<(), String> {
    state.servers.change(&changes, &state.notices)?;
    refresh_presence(state, &changes.put);
    Ok(())
}

fn refresh_presence(state: &Application, servers: &[ServerConfig]) {
    for server in servers {
        state
            .presence
            .apply_overrides(&server.id, overrides_from_autopot(&server.autopot));
    }
}
