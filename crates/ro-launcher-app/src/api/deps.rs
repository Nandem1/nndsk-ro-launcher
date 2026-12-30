use crate::host::AppHost;
use crate::models::dependency::{DependencyStatus, InputAccess};
use crate::models::server::ServerConfig;
use crate::tools::deps;

pub async fn check_dependencies(
    app: AppHost,
    server: Option<ServerConfig>,
    runner: Option<String>,
) -> Result<DependencyStatus, String> {
    if let Some(server) = &server {
        server.validate()?;
    }
    deps::check_dependencies(&app, server, runner).await
}

/// Only the combat tools' permissions, so looking again does not hold up the game.
pub fn check_input_access() -> InputAccess {
    ro_tools_linux::detect_input_access()
}
