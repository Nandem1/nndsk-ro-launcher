use crate::host::AppHost;

use crate::application::Application;
use crate::models::server::ServerConfig;
use crate::tools::spammer::start_session;

/// The caller holds `tool_lifecycle`.
pub(super) async fn start_spammer(
    app: AppHost,
    state: &Application,
    server: ServerConfig,
) -> Result<(), String> {
    server.validate()?;
    state.game.sole_running_pid_for(&server.id)?;

    start_session(
        app,
        &state.combat.spammer,
        state.input.clone(),
        server.spammer.clone(),
    )
    .await
}
