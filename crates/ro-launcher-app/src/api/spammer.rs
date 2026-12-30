use crate::host::AppHost;
use ro_tools_linux::verify_process_identity;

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
    // A game that just closed is still listed while its replacement is looked for.
    if !verify_process_identity(&state.game.sole_running_identity()?) {
        return Err("El juego se está cerrando o reiniciando; vuelve a intentarlo".into());
    }

    start_session(
        app,
        &state.combat.spammer,
        state.input.clone(),
        server.spammer.clone(),
    )
    .await
}
