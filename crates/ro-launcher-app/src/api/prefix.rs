use std::path::Path;

use crate::host::AppHost;

use crate::application::{Application, GamesOnDisk};
use crate::models::server::ServerConfig;
use crate::tools::environment::ensure_selected_runtime_for_preparation;
use crate::tools::prefix;
use crate::tools::prefix_store::recover_interrupted_prefix;
use crate::tools::prefix_store::{
    ensure_custom_setup_allowed, ensure_managed_path_safe, ensure_rebuild_keeps_game,
    ensure_rebuild_keeps_others, inspect_prefix, manifest_matches_stored_location,
    proton_runner_vkd3d_companions_available, stored_manifest_matches_runner, PREFIX_SCHEMA_V3,
    PREFIX_SCHEMA_VERSION,
};
use crate::tools::runner_sessions::GameProcessHandle;
use crate::tools::runner_sessions::RunnerSessionRegistry;
use crate::tools::runtime::{desired_identity, DxvkProvision};
use crate::tools::runtime::{resolve_operational_plan, DgVoodooState, OperationalRuntimeInput};
use crate::tools::runtime::{
    resolve_server_wine_context_with_runner, resolve_wine_context, WineContext,
};
use crate::tools::server_tools;

pub(super) async fn setup_prefix(
    app: AppHost,
    state: &Application,
    server: Option<ServerConfig>,
    runner: Option<String>,
    operation_id: Option<String>,
) -> Result<(), String> {
    let game = state.game.clone();
    let sessions = state.sessions.clone();
    let games = state.games_on_disk();
    prefix::run_prefix_operation(
        operation_id,
        setup_prefix_owned(app, game, sessions, games, server, runner),
    )
    .await
}

async fn setup_prefix_owned(
    app: AppHost,
    game: GameProcessHandle,
    sessions: RunnerSessionRegistry,
    games: GamesOnDisk,
    server: Option<ServerConfig>,
    runner: Option<String>,
) -> Result<(), String> {
    ensure_selected_runtime_for_preparation(
        &app,
        server.as_ref().and_then(|server| server.runner.as_deref()),
        runner.as_deref(),
    )
    .await?;
    let ctx = resolve_recovered_context(server.as_ref(), runner.clone()).await?;
    let requirements = runtime_requirements(server.as_ref(), &ctx, runner.as_deref())?;
    validate_requirement_support(&ctx, requirements)?;
    ensure_managed_path_safe(&ctx.location)?;
    ensure_custom_setup_allowed(&ctx.location)?;
    let health = inspect_prefix(&ctx.prefix);
    let root = Path::new(&ctx.prefix);
    let nonempty = root.is_dir()
        && root
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_some());
    if ctx.location.managed && nonempty && health.manifest.is_none() && !health.legacy_marker {
        return Err(
            "El directorio administrado contiene datos pero no tiene un manifiesto válido; no se adoptará ni modificará"
                .to_string(),
        );
    }
    let runner_unknown = health
        .manifest
        .as_ref()
        .is_some_and(|manifest| manifest.runner_kind() == "unknown");
    let mut rebuild_managed = ctx.location.managed && (health.legacy_marker || runner_unknown);
    if let Some(manifest) = &health.manifest {
        let schema = manifest.schema_version();
        if schema > PREFIX_SCHEMA_V3 {
            return Err(
                "El manifiesto usa un schema no soportado; no se adoptará ni rearmará".to_string(),
            );
        }
        if schema == PREFIX_SCHEMA_V3 {
            // La identidad v3 se valida en el binding; no promover ni rearmar por mismatch aquí.
        } else if schema == PREFIX_SCHEMA_VERSION {
            if !manifest_matches_stored_location(manifest, &ctx.location) {
                if ctx.location.managed {
                    rebuild_managed = true;
                } else {
                    return Err(
                        "El manifiesto del entorno no coincide con esta ruta o servidor; no se modificará"
                            .to_string(),
                    );
                }
            }
            let runner_path = ctx.resolved.runner_path().to_string_lossy();
            if manifest.runner_kind() != "unknown"
                && !stored_manifest_matches_runner(
                    manifest,
                    ctx.resolved.kind_label(),
                    runner_path.as_ref(),
                )
            {
                if ctx.location.managed {
                    rebuild_managed = true;
                } else {
                    return Err(
                        "El entorno personalizado pertenece a otro runner y no se modificará"
                            .to_string(),
                    );
                }
            }
            let required_graphics = requirements.dxvk.manifest_component();
            if ctx.location.managed
                && !manifest
                    .components()
                    .iter()
                    .any(|component| component == required_graphics)
            {
                rebuild_managed = true;
            }
        }
    }
    if rebuild_managed {
        ensure_rebuild_keeps_game(&ctx.location, server.as_ref())?;
        ensure_rebuild_keeps_others(&ctx.location, &games.list()?)?;
        return prefix::reset_runtime_prefix(&app, &game, &sessions, &ctx, requirements).await;
    }
    prefix::setup_runtime_prefix(&app, &game, &sessions, &ctx, requirements).await
}

/// `confirmed_path` is the directory the player agreed to delete, when the host asked.
pub(super) async fn reset_prefix(
    app: AppHost,
    state: &Application,
    server: Option<ServerConfig>,
    runner: Option<String>,
    operation_id: Option<String>,
    confirmed_path: Option<String>,
) -> Result<(), String> {
    let game = state.game.clone();
    let sessions = state.sessions.clone();
    let games = state.games_on_disk();
    prefix::run_prefix_operation(
        operation_id,
        reset_prefix_owned(app, game, sessions, games, server, runner, confirmed_path),
    )
    .await
}

async fn reset_prefix_owned(
    app: AppHost,
    game: GameProcessHandle,
    sessions: RunnerSessionRegistry,
    games: GamesOnDisk,
    server: Option<ServerConfig>,
    runner: Option<String>,
    confirmed_path: Option<String>,
) -> Result<(), String> {
    ensure_selected_runtime_for_preparation(
        &app,
        server.as_ref().and_then(|server| server.runner.as_deref()),
        runner.as_deref(),
    )
    .await?;
    let ctx = resolve_recovered_context(server.as_ref(), runner.clone()).await?;
    // Recovery may have moved the binding since the player was shown what would be deleted.
    if confirmed_path.is_some_and(|path| path != ctx.prefix) {
        return Err(format!(
            "El entorno del servidor ahora está en {}. No se borró nada; revisa y vuelve a confirmar",
            ctx.prefix
        ));
    }
    let requirements = runtime_requirements(server.as_ref(), &ctx, runner.as_deref())?;
    validate_requirement_support(&ctx, requirements)?;
    ensure_rebuild_keeps_game(&ctx.location, server.as_ref())?;
    ensure_rebuild_keeps_others(&ctx.location, &games.list()?)?;
    prefix::reset_runtime_prefix(&app, &game, &sessions, &ctx, requirements).await
}

fn runtime_requirements(
    server: Option<&ServerConfig>,
    ctx: &WineContext,
    default_runner: Option<&str>,
) -> Result<prefix::RuntimeRequirements, String> {
    let webview2 = server.is_some_and(server_tools::requires_webview2);
    let plan = resolve_operational_plan(OperationalRuntimeInput {
        server_runner: server.and_then(|server| server.runner.as_deref()),
        default_runner,
        context: ctx,
        dgvoodoo: DgVoodooState::verified(false),
        webview2_required: webview2,
    })
    .map_err(|error| error.code().to_string())?;
    let dxvk = plan.graphics().dxvk_provider().provision_kind();
    Ok(prefix::RuntimeRequirements { webview2, dxvk })
}

fn validate_requirement_support(
    ctx: &WineContext,
    requirements: prefix::RuntimeRequirements,
) -> Result<(), String> {
    if let Some(root) = ctx.resolved.proton_root() {
        if !proton_runner_vkd3d_companions_available(root) {
            return Err(
                "La distribución Proton no incluye las DLL compañeras VKD3D para ambas arquitecturas"
                    .to_string(),
            );
        }
    }

    let mut verbs = vec!["vcrun2019", "d3dx9", "corefonts"];
    if requirements.dxvk == DxvkProvision::Winetricks {
        verbs.push("dxvk");
    }
    if requirements.webview2 {
        verbs.push("webview2");
    }
    let missing: Vec<_> = verbs
        .into_iter()
        .filter(|verb| !ctx.resolved.supports_winetricks_verb(verb))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "El winetricks efectivo de este runner no incluye: {}",
            missing.join(", ")
        ));
    }
    Ok(())
}

/// Setup/reset decisions (rebuild, adoption refusal, reset permission) read the prefix on disk.
/// Reconcile an interrupted F-05 transaction first, then resolve again so those decisions never
/// see transaction residue or a pre-recovery binding.
async fn resolve_recovered_context(
    server: Option<&ServerConfig>,
    legacy_runner: Option<String>,
) -> Result<WineContext, String> {
    let ctx = resolve_context(server, legacy_runner.clone()).await?;
    let desired = desired_identity(&ctx);
    if recover_interrupted_prefix(&ctx.location, Some(&desired))?.root_replaced() {
        return resolve_context(server, legacy_runner).await;
    }
    Ok(ctx)
}

async fn resolve_context(
    server: Option<&ServerConfig>,
    legacy_runner: Option<String>,
) -> Result<WineContext, String> {
    if let Some(server) = server {
        server.validate()?;
        resolve_server_wine_context_with_runner(Some(server), legacy_runner).await
    } else {
        resolve_wine_context(None, legacy_runner).await
    }
}
