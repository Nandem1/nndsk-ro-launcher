use crate::application::Application;
use crate::models::server::ServerConfig;
use crate::tools::presence::overrides_from_autopot;

pub fn list_servers(state: &Application) -> Result<Vec<ServerConfig>, String> {
    state.servers.list(&state.notices)
}

pub fn save_servers(state: &Application, servers: Vec<ServerConfig>) -> Result<(), String> {
    state.servers.save(&servers)?;
    for server in &servers {
        state
            .presence
            .apply_overrides(&server.id, overrides_from_autopot(&server.autopot));
    }
    Ok(())
}
