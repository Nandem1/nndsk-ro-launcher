use std::path::Path;

use crate::host::AppHost;

use crate::models::server::ServerConfig;
use crate::models::server_tools::{
    DgVoodooStatus, InstallDgVoodooResult, ServerToolsStatus, UninstallDgVoodooResult,
};
use crate::models::tool_kind::ToolKind;
use crate::tools::environment::ensure_selected_runtime;
use crate::tools::runner_sessions::GameProcessHandle;
use crate::tools::runner_sessions::{RunnerOperation, RunnerSessionRegistry};
use crate::tools::runtime::MANAGED_DXVK_COMPONENT;
use crate::tools::runtime::{
    apply_graphics_environment_to_invocation, InvocationPlan, InvocationTarget,
};
use crate::tools::runtime::{resolve_server_wine_context_with_runner, validate_runtime_prefix};
use crate::utils::{emit_log_opt, required_game_dir, OperationGuard};

use super::{dgvoodoo, scan};

pub fn scan_status(app: &AppHost, server: &ServerConfig) -> Result<ServerToolsStatus, String> {
    let game_dir = required_game_dir(&server.executable_path)?;
    let can_auto_install = dgvoodoo::template_dir(app).is_ok();
    let mut status = scan::scan_game_dir(&game_dir, server, can_auto_install)?;
    verify_dgvoodoo_status(app, Path::new(&game_dir), &mut status.dgvoodoo);
    Ok(status)
}

pub(crate) fn scan_dgvoodoo_status(
    app: &AppHost,
    server: &ServerConfig,
) -> Result<DgVoodooStatus, String> {
    let game_dir = required_game_dir(&server.executable_path)?;
    let can_auto_install = dgvoodoo::template_dir(app).is_ok();
    let mut status = scan::detect_dgvoodoo(Path::new(&game_dir), can_auto_install);
    verify_dgvoodoo_status(app, Path::new(&game_dir), &mut status);
    Ok(status)
}

fn verify_dgvoodoo_status(app: &AppHost, game_dir: &Path, status: &mut DgVoodooStatus) {
    let mut validation_issues = dgvoodoo::entry_collision_issues(game_dir);
    if status.d3dimm_dll.found && status.ddraw_dll.found {
        if let Err(issues) = dgvoodoo::verify_wrapper_files(app, game_dir) {
            validation_issues.extend(issues);
        }
    }
    validation_issues.sort();
    validation_issues.dedup();
    if !validation_issues.is_empty() {
        status.configured = false;
        status.needs_install = true;
        status.issues.extend(validation_issues);
    }
}

pub async fn install_dgvoodoo(
    app: &AppHost,
    server: &ServerConfig,
) -> Result<InstallDgVoodooResult, String> {
    let game_dir = required_game_dir(&server.executable_path)?;
    let installed = dgvoodoo::install_files(app, Path::new(&game_dir))?;
    let status = scan_status(app, server)?;
    Ok(InstallDgVoodooResult { installed, status })
}

pub async fn uninstall_dgvoodoo(
    app: &AppHost,
    server: &ServerConfig,
) -> Result<UninstallDgVoodooResult, String> {
    let game_dir = required_game_dir(&server.executable_path)?;
    let removed = dgvoodoo::uninstall_files(Path::new(&game_dir))?;
    let status = scan_status(app, server)?;
    Ok(UninstallDgVoodooResult { removed, status })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DgvoodooLockMode {
    None,
    Shared,
    Exclusive,
}

fn dgvoodoo_lock_mode(tool: ToolKind) -> DgvoodooLockMode {
    match tool {
        ToolKind::OpenSetup => DgvoodooLockMode::Shared,
        ToolKind::Patcher => DgvoodooLockMode::None,
        ToolKind::DgVoodoo => DgvoodooLockMode::Exclusive,
    }
}

/// OpenSetup debe enumerar el mismo adaptador DirectDraw que usará el juego. El patcher abierto
/// desde Herramientas es sólo de mantenimiento; Jugar mediante patcher usa el entorno del juego.
fn tool_invocation_target(tool: ToolKind) -> InvocationTarget {
    match tool {
        ToolKind::OpenSetup => InvocationTarget::OpenSetup,
        ToolKind::Patcher => InvocationTarget::MaintenancePatcher,
        ToolKind::DgVoodoo => InvocationTarget::GraphicsControlPanel,
    }
}

fn tool_executable_path(status: &ServerToolsStatus, tool: ToolKind) -> Result<String, String> {
    match tool {
        ToolKind::OpenSetup => status
            .open_setup
            .path
            .clone()
            .ok_or_else(|| "OpenSetup no encontrado".to_string()),
        ToolKind::Patcher => status
            .patcher
            .path
            .clone()
            .ok_or_else(|| "Patcher no encontrado".to_string()),
        ToolKind::DgVoodoo => status
            .dgvoodoo
            .cpl
            .path
            .clone()
            .ok_or_else(|| "dgVoodoo Control Panel no encontrado".to_string()),
    }
}

fn graphics_environment_error_message(
    error: crate::tools::runtime::GraphicsEnvironmentError,
) -> String {
    match error {
        crate::tools::runtime::GraphicsEnvironmentError::InvalidDllName => {
            "invalid-dll-name".to_string()
        }
        crate::tools::runtime::GraphicsEnvironmentError::OverrideConflict(conflict) => {
            format!("override-conflict:{}", conflict.dll)
        }
        crate::tools::runtime::GraphicsEnvironmentError::EnvironmentConflict(conflict) => {
            format!("environment-conflict:{}", conflict.key)
        }
    }
}

pub async fn launch_tool(
    app: &AppHost,
    game: &GameProcessHandle,
    sessions: &RunnerSessionRegistry,
    server: &ServerConfig,
    tool: ToolKind,
    runner: Option<String>,
) -> Result<(), String> {
    let default_runner = runner.clone();
    ensure_selected_runtime(app, server.runner.as_deref(), runner.as_deref()).await?;
    let initial_status = scan_status(app, server)?;
    let _initial_exe = tool_executable_path(&initial_status, tool)?;

    let ctx = resolve_server_wine_context_with_runner(Some(server), runner).await?;
    let dgvoodoo_configured = initial_status.dgvoodoo.configured;
    let webview2_required = initial_status.diagnostics.webview2_required;
    let operational_plan = crate::tools::runtime::resolve_operational_plan(
        crate::tools::runtime::OperationalRuntimeInput {
            server_runner: server.runner.as_deref(),
            default_runner: default_runner.as_deref(),
            context: &ctx,
            dgvoodoo: crate::tools::runtime::DgVoodooState::verified(dgvoodoo_configured),
            webview2_required,
        },
    )
    .map_err(|error| error.code().to_string())?;
    let anchor = crate::tools::runtime::operational_session_anchor(&ctx, Some(&operational_plan));
    let op = RunnerOperation::begin(Some(app), sessions, game, &ctx, &anchor).await?;
    let prefix_operation = OperationGuard::acquire("prefix", Path::new(&ctx.prefix))?;
    let prefix_health = validate_runtime_prefix(&ctx)?;

    let preliminary_exe = tool_executable_path(&initial_status, tool)?;
    let preliminary_work_dir = required_game_dir(&preliminary_exe)
        .or_else(|_| required_game_dir(&server.executable_path))?;
    let dgvoodoo_operation = match dgvoodoo_lock_mode(tool) {
        DgvoodooLockMode::None => None,
        DgvoodooLockMode::Shared => Some(OperationGuard::acquire_shared(
            "dgvoodoo",
            Path::new(&preliminary_work_dir),
        )?),
        DgvoodooLockMode::Exclusive => Some(OperationGuard::acquire(
            "dgvoodoo",
            Path::new(&preliminary_work_dir),
        )?),
    };

    let status = scan_status(app, server)?;
    if status.dgvoodoo.configured != dgvoodoo_configured
        || status.diagnostics.webview2_required != webview2_required
    {
        return Err(
            "La configuración del runtime cambió durante la preparación; vuelve a intentar"
                .to_string(),
        );
    }
    let exe_path = tool_executable_path(&status, tool)?;
    let manifest_has_managed_dxvk = prefix_health.manifest.as_ref().is_some_and(|manifest| {
        manifest
            .components()
            .iter()
            .any(|component| component == MANAGED_DXVK_COMPONENT)
    });

    let graphics_target = tool_invocation_target(tool);
    if operational_plan
        .graphics()
        .dxvk_provider()
        .is_managed_prefix()
        && !manifest_has_managed_dxvk
    {
        return Err(
            "El entorno Wine 7.16 no registra DXVK 2.6.2; rearma este entorno antes de abrir herramientas"
                .to_string(),
        );
    }

    let missing_components = super::pe::missing_runtime_components_for_executable(
        Path::new(&exe_path),
        Path::new(&ctx.prefix),
        matches!(tool, ToolKind::Patcher) && server.launch.require_webview2,
    );
    if !missing_components.is_empty() {
        return Err(format!(
            "El entorno requiere reparación: {}",
            missing_components.join(" · ")
        ));
    }

    let work_dir =
        required_game_dir(&exe_path).or_else(|_| required_game_dir(&server.executable_path))?;

    let args: Vec<String> = Vec::new();
    let mut invocation =
        ctx.resolved
            .tool_invocation(&ctx.prefix, &exe_path, args.iter(), &work_dir)?;
    let graphics = InvocationPlan {
        target: graphics_target,
        plan: &operational_plan,
    }
    .environment()
    .map_err(graphics_environment_error_message)?;
    apply_graphics_environment_to_invocation(&mut invocation, &graphics)
        .map_err(graphics_environment_error_message)?;

    let mut spawned = op.spawn(invocation, &[]).await?;

    let app = app.clone();
    let tool_label = match tool {
        ToolKind::OpenSetup => "OpenSetup",
        ToolKind::Patcher => "Patcher",
        ToolKind::DgVoodoo => "dgVoodoo CPL",
    };
    tokio::spawn(async move {
        let _prefix_operation = prefix_operation;
        let _dgvoodoo_operation = dgvoodoo_operation;
        let _operation = op;
        let code = spawned.wait().await.unwrap_or(-1);
        crate::tools::runner_sessions::wait_for_prefix_programs(
            &_operation.ctx().prefix,
            Some(_operation.lease().supervisor_identity()),
        )
        .await;
        emit_log_opt(
            Some(&app),
            format!("[Tool:{tool_label}] finalizó con código {code}"),
        );
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_map_to_the_target_that_owns_their_overlay_policy() {
        for (tool, target) in [
            (ToolKind::OpenSetup, InvocationTarget::OpenSetup),
            (ToolKind::Patcher, InvocationTarget::MaintenancePatcher),
            (ToolKind::DgVoodoo, InvocationTarget::GraphicsControlPanel),
        ] {
            assert_eq!(tool_invocation_target(tool), target);
        }
    }
}
