use crate::application::Application;
use crate::host::AppHost;
use crate::models::server::ServerConfig;
use crate::tools::autobuff::start_session;
/// The caller holds `tool_lifecycle`.
pub(super) async fn start_autobuff(
    app: AppHost,
    state: &Application,
    server: ServerConfig,
) -> Result<(), String> {
    server.validate_executable_available()?;
    state.game.sole_running_pid_for(&server.id)?;
    start_session(
        app,
        &state.combat.autobuff,
        state.input.clone(),
        &state.game,
        &state.memory,
        server,
    )
    .await
}
pub(super) fn update_autobuff_config(
    state: &Application,
    config: ro_tools_core::AutobuffConfig,
) -> Result<(), String> {
    config.validate().map_err(|e| e.to_string())?;
    state.combat.autobuff.update_config(config)
}
