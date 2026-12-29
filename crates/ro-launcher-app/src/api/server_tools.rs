use std::path::Path;

use crate::host::AppHost;

use crate::application::Application;
use crate::models::server::ServerConfig;
use crate::models::server_tools::{
    InstallDgVoodooResult, ServerToolsStatus, UninstallDgVoodooResult,
};
use crate::models::tool_kind::ToolKind;
use crate::tools::server_tools;
use crate::utils::{required_game_dir, OperationGuard};

pub async fn scan_server_tools(
    app: AppHost,
    server: ServerConfig,
) -> Result<ServerToolsStatus, String> {
    server.validate_executable_available()?;
    server_tools::scan_status(&app, &server)
}

pub async fn install_dgvoodoo(
    app: AppHost,
    server: ServerConfig,
) -> Result<InstallDgVoodooResult, String> {
    server.validate_executable_available()?;
    let game_dir = required_game_dir(&server.executable_path)?;
    let _operation = OperationGuard::acquire("dgvoodoo", Path::new(&game_dir))?;
    server_tools::install_dgvoodoo(&app, &server).await
}

pub async fn uninstall_dgvoodoo(
    app: AppHost,
    server: ServerConfig,
) -> Result<UninstallDgVoodooResult, String> {
    server.validate_executable_available()?;
    let game_dir = required_game_dir(&server.executable_path)?;
    let _operation = OperationGuard::acquire("dgvoodoo", Path::new(&game_dir))?;
    server_tools::uninstall_dgvoodoo(&app, &server).await
}

pub async fn launch_server_tool(
    app: AppHost,
    state: &Application,
    server: ServerConfig,
    tool: ToolKind,
    runner: Option<String>,
) -> Result<(), String> {
    server.validate_executable_available()?;
    server_tools::launch_tool(&app, &state.game, &state.sessions, &server, tool, runner).await
}
