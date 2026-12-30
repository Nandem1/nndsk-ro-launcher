use std::path::Path;

#[cfg(all(test, feature = "real-runtime"))]
#[path = "qualification.rs"]
pub(super) mod qualification;

use crate::host::AppHost;
use crate::tools::prefix_store::{
    recover_interrupted_prefix, recover_with_guard_held, RECOVERED_RETRY_MSG,
};
use crate::tools::runtime::{desired_identity, DxvkProvision};
use ro_tools_linux::find_prefix_processes;

use crate::tools::prefix::audio;
use crate::tools::prefix::gecko::install_gecko_for_runner;
use crate::tools::prefix_store::{
    ensure_custom_setup_allowed, ensure_managed_reset_allowed, inspect_prefix,
    is_v3_managed_prefix_path, write_prefix_manifest, write_prefix_manifest_v3,
    ManifestCommitError, PrefixFingerprintEnvelope, PrefixManifest, PrefixManifestV3, PrefixScope,
    PREFIX_SCHEMA_V3, PREFIX_SCHEMA_VERSION, WINDOWS_PENDING_MARKER,
};
use crate::tools::prefix_store::{
    run_managed_transaction, CommittedTransaction, ManagedPrefix, ProvisioningWork, TransactionKind,
};
use crate::tools::runner_sessions::GameProcessHandle;
use crate::tools::runner_sessions::RunnerSessionRegistry;
use crate::tools::runner_sessions::{RunnerCleanup, RunnerOperation};
use crate::tools::runners::{
    dxvk_cache_path, dxvk_config_path, dxvk_log_path, resolve_runner, WineSyncMode,
};
use crate::tools::runners::{ensure_managed_dxvk, managed_dxvk_ready, managed_dxvk_root};
use crate::tools::runtime::WineContext;
use crate::tools::runtime::{
    operational_session_anchor, resolve_operational_plan, DgVoodooState, OperationalRuntimeInput,
};
use crate::utils::{emit_log, emit_log_opt, emit_progress, OperationGuard};

const MANAGED_DXVK_DLLS: [&str; 5] = [
    "d3d8.dll",
    "d3d9.dll",
    "d3d10core.dll",
    "d3d11.dll",
    "dxgi.dll",
];

#[derive(Debug, Clone, Copy)]
pub struct RuntimeRequirements {
    pub webview2: bool,
    pub dxvk: DxvkProvision,
}

pub async fn setup_runtime_prefix(
    app: &AppHost,
    game: &GameProcessHandle,
    sessions: &RunnerSessionRegistry,
    ctx: &WineContext,
    requirements: RuntimeRequirements,
) -> Result<(), String> {
    let root = Path::new(&ctx.prefix);
    // F-05: reconcile crash residue before a runner session exists. A restored pre-reset prefix
    // invalidates the caller's setup/rebuild decision, so the caller must re-evaluate it.
    // Any replacement, including a discarded partial root, may also have been a transaction the
    // binding steered to (another fingerprint's path): the caller must resolve again.
    let desired = desired_identity(ctx);
    if recover_interrupted_prefix(&ctx.location, Some(&desired))?.root_replaced() {
        return Err(RECOVERED_RETRY_MSG.to_string());
    }
    let operational_plan = resolve_operational_plan(OperationalRuntimeInput {
        server_runner: None,
        default_runner: None,
        context: ctx,
        dgvoodoo: DgVoodooState::verified(false),
        webview2_required: requirements.webview2,
    })
    .ok();
    let anchor = operational_session_anchor(ctx, operational_plan.as_ref());
    let op = RunnerOperation::begin(Some(app), sessions, game, ctx, &anchor).await?;
    let _operation = OperationGuard::acquire("prefix", root)?;
    // Runner startup may await another operation. Re-evaluate ownership and cleanup authority
    // after taking the filesystem guard, never from a pre-lock snapshot of an empty directory.
    ensure_custom_setup_allowed(&ctx.location)?;
    if ctx.location.managed {
        ensure_managed_reset_allowed(&ctx.location)?;
        ensure_recovered_under_guard(ctx)?;
    }

    if ctx.location.managed && !prefix_has_state(&ctx.prefix) {
        // Clean managed start: deletion authority on failure comes from the durable provisioning
        // marker on disk, never from this in-memory branch.
        let mut work = RunnerWork::new(app, op, ctx, requirements);
        let committed = run_managed_transaction(
            &ManagedPrefix::new(&ctx.location, Some(&desired))?,
            TransactionKind::InitialSetup,
            &desired,
            &mut work,
        )
        .await?;
        report_post_commit_cleanup(app, committed);
        emit_progress(app, "¡Listo!", 100);
        return Ok(());
    }

    // Repair in place of a committed or custom prefix: never deleted on failure.
    let preparation = setup_resolved_prefix(app, &op, requirements).await;
    let op = op.into_cleanup();
    let result = async {
        preparation?;
        op.quiesce().await?;
        clear_windows_pending(&ctx.prefix)
            .map_err(|error| format!("No se pudo cerrar la preparación del entorno: {error}"))?;
        // In-place repair never rolls back, so the commit stage carries no authority here.
        write_runtime_manifest(ctx, requirements).map_err(String::from)
    }
    .await;

    if let Err(primary) = result {
        let cleanup = op.quiesce().await;
        let primary = op.annotate_failure(primary);
        return Err(match cleanup {
            Ok(()) => primary,
            Err(error) => format!("{primary}\nLimpieza pendiente: {error}; el entorno se conservó"),
        });
    }
    emit_progress(app, "¡Listo!", 100);
    Ok(())
}

pub async fn reset_runtime_prefix(
    app: &AppHost,
    game: &GameProcessHandle,
    sessions: &RunnerSessionRegistry,
    ctx: &WineContext,
    requirements: RuntimeRequirements,
) -> Result<(), String> {
    crate::tools::prefix_store::ensure_installation_rebuild_allowed(Path::new(&ctx.prefix))?;
    emit_progress(app, "Preparando reconstrucción del entorno...", 40);
    // F-05: an interrupted reset is reconciled first. Restoring the old prefix is compatible with
    // the requested reset, whose preconditions are re-checked under the guard below.
    let desired = desired_identity(ctx);
    recover_interrupted_prefix(&ctx.location, Some(&desired))?;

    let operational_plan = resolve_operational_plan(OperationalRuntimeInput {
        server_runner: None,
        default_runner: None,
        context: ctx,
        dgvoodoo: DgVoodooState::verified(false),
        webview2_required: requirements.webview2,
    })
    .ok();
    let anchor = operational_session_anchor(ctx, operational_plan.as_ref());
    let op = RunnerOperation::begin(Some(app), sessions, game, ctx, &anchor).await?;
    let _operation = OperationGuard::acquire("prefix", Path::new(&ctx.prefix))?;
    ensure_managed_reset_allowed(&ctx.location)?;
    crate::tools::prefix_store::ensure_installation_rebuild_allowed(Path::new(&ctx.prefix))?;
    ensure_recovered_under_guard(ctx)?;

    shutdown_existing_prefix_for_reset(app, &op, ctx).await?;

    let prefix = ManagedPrefix::new(&ctx.location, Some(&desired))?;
    if Path::new(&ctx.prefix).exists() {
        emit_log(
            app,
            format!(
                "Preservando entorno anterior en {}...",
                prefix.backup().display()
            ),
        );
    }
    let mut work = RunnerWork::new(app, op, ctx, requirements);
    let committed =
        run_managed_transaction(&prefix, TransactionKind::Reset, &desired, &mut work).await?;
    report_post_commit_cleanup(app, committed);
    emit_progress(app, "¡Listo!", 100);
    Ok(())
}

/// Under the exclusive guard no other launcher writer can create residue, so anything recovery
/// would still replace here means the state changed after the caller validated it.
fn ensure_recovered_under_guard(ctx: &WineContext) -> Result<(), String> {
    let desired = desired_identity(ctx);
    if recover_with_guard_held(&ctx.location, Some(&desired))?.root_replaced() {
        return Err(RECOVERED_RETRY_MSG.to_string());
    }
    Ok(())
}

/// The manifest is committed. Leftover marker/backup cleanup is retried by the next recovery and
/// must never roll back the new prefix.
fn report_post_commit_cleanup(app: &AppHost, committed: CommittedTransaction) {
    if let Err(error) = committed.cleanup {
        let message =
            format!("El entorno nuevo está listo; la limpieza pendiente se reintentará: {error}");
        crate::utils::report("prefix-recovery", &message);
        emit_log(app, message);
    }
}

/// Production provisioning engine: every command runs through the supervised operation.
struct RunnerWork<'a> {
    app: &'a AppHost,
    ctx: &'a WineContext,
    requirements: RuntimeRequirements,
    op: Option<RunnerOperation>,
    cleanup: Option<RunnerCleanup>,
}

impl<'a> RunnerWork<'a> {
    fn new(
        app: &'a AppHost,
        op: RunnerOperation,
        ctx: &'a WineContext,
        requirements: RuntimeRequirements,
    ) -> Self {
        Self {
            app,
            ctx,
            requirements,
            op: Some(op),
            cleanup: None,
        }
    }
}

impl ProvisioningWork for RunnerWork<'_> {
    async fn provision(&mut self) -> Result<(), String> {
        let op = self
            .op
            .as_ref()
            .ok_or_else(|| "La operación del entorno ya terminó".to_string())?;
        setup_resolved_prefix(self.app, op, self.requirements).await
    }

    async fn quiesce(&mut self) -> Result<(), String> {
        if let Some(op) = self.op.take() {
            self.cleanup = Some(op.into_cleanup());
        }
        match &self.cleanup {
            Some(cleanup) => cleanup.quiesce().await,
            None => Ok(()),
        }
    }

    fn commit(&mut self) -> Result<(), ManifestCommitError> {
        // Left behind, it only asks for another repair before playing.
        if let Err(error) = clear_windows_pending(&self.ctx.prefix) {
            crate::utils::report("prefix/windows-version", error);
        }
        write_runtime_manifest(self.ctx, self.requirements)
    }

    fn annotate_failure(&self, primary: String) -> String {
        match &self.cleanup {
            Some(cleanup) => cleanup.annotate_failure(primary),
            None => primary,
        }
    }
}

async fn setup_resolved_prefix(
    app: &AppHost,
    op: &RunnerOperation,
    requirements: RuntimeRequirements,
) -> Result<(), String> {
    let ctx = op.ctx();
    let prefix = &ctx.prefix;
    let resolved = &ctx.resolved;

    emit_progress(app, "Creando entorno aislado...", 40);

    if prefix_has_state(prefix) && !find_prefix_processes(prefix).is_empty() {
        let invocation = resolved.shutdown_invocation(prefix)?;
        op.run_shutdown_ok(invocation, "apagado del entorno")
            .await?;
    }
    std::fs::create_dir_all(prefix).map_err(|e| e.to_string())?;

    emit_progress(app, "Inicializando entorno...", 45);
    initialize_prefix(op).await?;

    if Path::new(prefix).join(WINDOWS_PENDING_MARKER).exists() {
        emit_log(
            app,
            "Una preparación anterior quedó a medias: se restaura Windows 10.",
        );
        set_windows_version(app, op, "win10").await?;
    }

    emit_progress(app, "Preparando Wine Gecko...", 50);
    install_gecko_for_runner(app, op).await?;

    emit_progress(app, "Preparando gráficos...", 55);
    match requirements.dxvk {
        DxvkProvision::Runner => emit_log(app, "DXVK administrado por Proton/UMU."),
        DxvkProvision::Winetricks => run_winetricks(app, op, &["dxvk"]).await?,
        DxvkProvision::Managed => {
            ensure_managed_dxvk(app).await?;
            install_managed_dxvk(app, prefix)?;
        }
    }

    emit_progress(app, "Instalando vcredist_2019...", 65);
    run_winetricks(app, op, &["vcrun2019"]).await?;

    emit_progress(app, "Instalando d3dx9...", 75);
    run_winetricks(app, op, &["d3dx9"]).await?;

    if requirements.webview2 {
        if !resolved.supports_winetricks_verb("webview2") {
            return Err(
                "Este cliente requiere WebView2, pero el winetricks del runner no ofrece ese componente"
                    .to_string(),
            );
        }
        emit_progress(app, "Instalando Microsoft Edge WebView2...", 82);
        install_webview2(app, op).await?;
    }

    emit_progress(app, "Instalando corefonts...", 88);
    run_winetricks(app, op, &["corefonts"]).await?;

    configure_ui_font_fallback(app, op).await?;

    emit_progress(app, "Configurando audio...", 96);
    audio::ensure_audio_driver(Some(app), op).await?;

    emit_progress(app, "Cerrando los procesos de preparación...", 98);
    Ok(())
}

async fn initialize_prefix(op: &RunnerOperation) -> Result<(), String> {
    let ctx = op.ctx();
    let code = op
        .run(
            ctx.resolved.create_prefix_invocation(&ctx.prefix)?,
            "inicialización del prefix",
        )
        .await?;
    if code == 0 && !ctx.resolved.is_proton() {
        // Wine 7.16 saves registry files on server shutdown, after wineboot's controller exits.
        // Setup already holds exclusive prefix ownership. Flush before testing on-disk readiness;
        // keep the session lease for subsequent provisioning commands.
        op.run_shutdown_ok(
            ctx.resolved.shutdown_invocation(&ctx.prefix)?,
            "sincronización inicial del registro Wine",
        )
        .await?;
    }
    validate_prefix_initialization(&ctx.prefix, ctx.resolved.is_proton(), code)
}

fn validate_prefix_initialization(prefix: &str, proton: bool, code: i32) -> Result<(), String> {
    let stage = if proton {
        "Inicialización UMU/Steam Runtime/Proton"
    } else {
        "Inicialización Wine del prefix"
    };
    if code != 0 {
        return Err(format!(
            "{stage} falló con código: {code}. No se continuará con los componentes del prefix"
        ));
    }
    if !inspect_prefix(prefix).structure_ok {
        // UMU can log a Python exception and still exit zero. Exit status alone is not readiness.
        return Err(format!("{stage} salió con código 0 pero no creó un prefix válido. Revisa la causa del runner a continuación; los archivos faltantes son un síntoma, no la causa"));
    }
    Ok(())
}

async fn configure_ui_font_fallback(app: &AppHost, op: &RunnerOperation) -> Result<(), String> {
    let ctx = op.ctx();
    emit_progress(app, "Configurando fuentes de interfaz...", 93);
    for family in ["Segoe UI", "Segoe UI Semibold"] {
        op.run_ok(
            ctx.resolved.builtin_invocation(
                &ctx.prefix,
                "reg",
                [
                    "add",
                    r"HKCU\Software\Wine\Fonts\Replacements",
                    "/v",
                    family,
                    "/t",
                    "REG_SZ",
                    "/d",
                    "Arial",
                    "/f",
                ],
            )?,
            "configuración de fuente Segoe UI",
        )
        .await?;
    }
    Ok(())
}

pub(crate) fn write_runtime_manifest(
    ctx: &WineContext,
    requirements: RuntimeRequirements,
) -> Result<(), ManifestCommitError> {
    let mut components = vec![
        "vcrun2019".to_string(),
        "d3dx9".to_string(),
        "corefonts".to_string(),
        "font-fallbacks".to_string(),
    ];
    components.push(requirements.dxvk.manifest_component().to_string());
    if requirements.webview2 {
        components.push("webview2".to_string());
    }
    let runner_path = std::fs::canonicalize(ctx.resolved.runner_path())
        .unwrap_or_else(|_| ctx.resolved.runner_path().to_path_buf());
    let write_v3 = should_write_prefix_manifest_v3(ctx);
    if write_v3 {
        write_prefix_manifest_v3(
            &ctx.prefix,
            &PrefixManifestV3 {
                schema_version: PREFIX_SCHEMA_V3,
                scope: ctx.location.scope,
                server_id: ctx.location.server_id.clone(),
                runner_kind: ctx.resolved.kind_label().to_string(),
                runner_path: runner_path.to_string_lossy().to_string(),
                components,
                prefix_fingerprint: PrefixFingerprintEnvelope {
                    schema_version: 1,
                    algorithm: "sha256".to_string(),
                    digest: ctx.identity.desired_fingerprint.digest.hex_digest(),
                },
            },
        )
    } else {
        write_prefix_manifest(
            &ctx.prefix,
            &PrefixManifest {
                schema_version: crate::tools::prefix_store::PREFIX_SCHEMA_VERSION,
                scope: ctx.location.scope,
                server_id: ctx.location.server_id.clone(),
                runner_kind: ctx.resolved.kind_label().to_string(),
                runner_path: runner_path.to_string_lossy().to_string(),
                components,
            },
        )
    }
}

fn should_write_prefix_manifest_v3(ctx: &WineContext) -> bool {
    use crate::tools::runtime::PrefixIdentityStatus;
    if ctx.location.scope != PrefixScope::Isolated || !ctx.location.managed {
        return false;
    }
    if matches!(ctx.identity.status, PrefixIdentityStatus::V3Verified) {
        return true;
    }
    let Some(server_id) = ctx.location.server_id.as_deref() else {
        return false;
    };
    is_v3_managed_prefix_path(Path::new(&ctx.prefix), server_id)
}

fn install_managed_dxvk(app: &AppHost, prefix: &str) -> Result<(), String> {
    if !managed_dxvk_ready() {
        return Err(
            "El runtime administrado no contiene DXVK 2.6.2 completo para x86 y x86_64".to_string(),
        );
    }

    let prefix_root = Path::new(prefix);
    let windows = prefix_root.join("drive_c/windows");
    let system_reg = std::fs::read_to_string(prefix_root.join("system.reg"))
        .map_err(|error| format!("No se pudo leer la arquitectura del prefix: {error}"))?;
    let prefix_arch = system_reg
        .lines()
        .find_map(|line| line.strip_prefix("#arch="))
        .ok_or_else(|| "El prefix no declara #arch en system.reg".to_string())?;

    let source = managed_dxvk_root();
    let targets = match prefix_arch {
        "win64" => vec![
            (source.join("x64"), windows.join("system32")),
            (source.join("x32"), windows.join("syswow64")),
        ],
        "win32" => vec![(source.join("x32"), windows.join("system32"))],
        other => {
            return Err(format!(
                "Arquitectura de prefix no soportada por DXVK: {other}"
            ))
        }
    };

    for (source_dir, target_dir) in targets {
        std::fs::create_dir_all(&target_dir).map_err(|error| {
            format!(
                "No se pudo preparar el destino DXVK {}: {error}",
                target_dir.display()
            )
        })?;
        for dll in MANAGED_DXVK_DLLS {
            install_runtime_file(&source_dir.join(dll), &target_dir.join(dll))?;
        }
    }

    let config = dxvk_config_path(prefix);
    let logs = dxvk_log_path(prefix);
    let cache = dxvk_cache_path(prefix);
    let state_root = config
        .parent()
        .ok_or_else(|| "La ruta de configuración DXVK no tiene padre".to_string())?;
    std::fs::create_dir_all(state_root)
        .map_err(|error| format!("No se pudo crear el estado de DXVK: {error}"))?;
    std::fs::create_dir_all(&logs)
        .map_err(|error| format!("No se pudo crear el directorio de logs DXVK: {error}"))?;
    std::fs::create_dir_all(&cache)
        .map_err(|error| format!("No se pudo crear el cache DXVK: {error}"))?;
    std::fs::write(
        &config,
        "# RO-Launcher · DXVK 2.6.2 + Wine 7.16 old-WoW64\nd3d9.forceSamplerTypeSpecConstants = True\n",
    )
    .map_err(|error| format!("No se pudo escribir dxvk.conf: {error}"))?;

    emit_log(
        app,
        format!("DXVK 2.6.2 instalado para {prefix_arch}; Vulkan moderno y old WoW64 preservado."),
    );
    Ok(())
}

fn install_runtime_file(source: &Path, destination: &Path) -> Result<(), String> {
    if !source.is_file() || source.is_symlink() {
        return Err(format!(
            "El componente DXVK no es un archivo regular: {}",
            source.display()
        ));
    }
    let file_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("Destino DXVK inválido: {}", destination.display()))?;
    let temporary =
        destination.with_file_name(format!(".{file_name}.ro-launcher-{}", std::process::id()));
    if temporary.exists() {
        std::fs::remove_file(&temporary).map_err(|error| {
            format!(
                "No se pudo limpiar el staging DXVK {}: {error}",
                temporary.display()
            )
        })?;
    }
    std::fs::copy(source, &temporary).map_err(|error| {
        format!(
            "No se pudo copiar {} a {}: {error}",
            source.display(),
            temporary.display()
        )
    })?;
    std::fs::rename(&temporary, destination).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!(
            "No se pudo activar {} en el prefix: {error}",
            destination.display()
        )
    })
}

async fn run_winetricks(
    app: &AppHost,
    op: &RunnerOperation,
    packages: &[&str],
) -> Result<(), String> {
    let ctx = op.ctx();
    let component = packages.join(", ");
    let invocation = ctx
        .resolved
        .winetricks_invocation(&ctx.prefix, packages.iter().copied())?;
    emit_log_opt(
        Some(app),
        format!(
            "Winetricks: instalando {component} en este entorno; puede usar su caché o descargar el instalador."
        ),
    );
    op.run_ok(invocation, &format!("winetricks ({component})"))
        .await?;
    emit_log_opt(
        Some(app),
        format!("Winetricks: {component} terminó correctamente."),
    );
    Ok(())
}

fn needs_legacy_webview2_install_mode(is_wine_7_16: bool, sync_mode: WineSyncMode) -> bool {
    is_wine_7_16 && sync_mode != WineSyncMode::WineServer
}

async fn set_windows_version(
    app: &AppHost,
    op: &RunnerOperation,
    version: &str,
) -> Result<(), String> {
    let ctx = op.ctx();
    let _ = app;
    op.run_ok(
        ctx.resolved
            .builtin_invocation(&ctx.prefix, "winecfg", ["-v", version])?,
        &format!("configuración temporal de Windows {version}"),
    )
    .await
}

/// On disk before Windows 7 is selected, so that nothing that cuts the setup short can hide it.
fn mark_windows_pending(marker: &Path) -> std::io::Result<()> {
    // An earlier attempt may have left it, but never as a link to something else.
    match std::fs::File::create_new(marker) {
        Ok(file) => file.sync_all()?,
        Err(error) if marker.symlink_metadata().is_ok_and(|found| found.is_file()) => {
            debug_assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        }
        Err(error) => return Err(error),
    }
    crate::utils::sync_dir(marker.parent().unwrap_or(marker))
}

/// The environment is closed and its Windows version is the right one again.
fn clear_windows_pending(prefix: &str) -> std::io::Result<()> {
    match std::fs::remove_file(Path::new(prefix).join(WINDOWS_PENDING_MARKER)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

async fn install_webview2(app: &AppHost, op: &RunnerOperation) -> Result<(), String> {
    let resolved = &op.ctx().resolved;
    if !needs_legacy_webview2_install_mode(resolved.is_wine_7_16(), resolved.wine_sync_mode()) {
        return run_winetricks(app, op, &["webview2"]).await;
    }

    emit_log(
        app,
        "WebView2: usando Windows 7 temporal para instalar la rama 109 compatible con Wine 7.16.",
    );
    let pending = Path::new(&op.ctx().prefix).join(WINDOWS_PENDING_MARKER);
    mark_windows_pending(&pending)
        .map_err(|error| format!("No se pudo preparar la instalación de WebView2: {error}"))?;
    set_windows_version(app, op, "win7").await?;

    let install_result = run_winetricks(app, op, &["webview2"]).await;
    let restore_result = set_windows_version(app, op, "win10").await;

    match (install_result, restore_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(install_error), Ok(())) => Err(install_error),
        (Ok(()), Err(restore_error)) => Err(format!(
            "WebView2 se instaló, pero no se pudo restaurar Windows 10: {restore_error}"
        )),
        (Err(install_error), Err(restore_error)) => Err(format!(
            "{install_error}; además no se pudo restaurar Windows 10: {restore_error}"
        )),
    }
}

fn prefix_has_state(prefix_path: &str) -> bool {
    let path = Path::new(prefix_path);
    if !path.is_dir() {
        return false;
    }
    path.read_dir()
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false)
}

async fn shutdown_existing_prefix_for_reset(
    app: &AppHost,
    op: &RunnerOperation,
    ctx: &WineContext,
) -> Result<(), String> {
    if find_prefix_processes(&ctx.prefix).is_empty() {
        emit_log(
            app,
            "El entorno ya estaba detenido; se puede rearmar sin invocar su runner anterior.",
        );
        return Ok(());
    }

    let shutdown_error = op
        .run_shutdown_ok(
            ctx.resolved.shutdown_invocation(&ctx.prefix)?,
            "apagado del entorno",
        )
        .await
        .err();
    if find_prefix_processes(&ctx.prefix).is_empty() {
        return Ok(());
    }

    let health = inspect_prefix(&ctx.prefix);
    let recorded = health.manifest.as_ref().filter(|manifest| {
        manifest.schema_version() == PREFIX_SCHEMA_VERSION && manifest.runner_kind() != "unknown"
    });

    match plan_reset_shutdown(
        find_prefix_processes(&ctx.prefix).len(),
        recorded.map(|manifest| ResetManifestView {
            runner_kind: manifest.runner_kind(),
            runner_path: manifest.runner_path(),
            resolved: recorded.and_then(|manifest| {
                resolve_runner(manifest.runner_path())
                    .ok()
                    .map(|runner| (runner.kind_label().to_string(), runner.runner_path().to_path_buf()))
            }),
            resolve_error: recorded.and_then(|manifest| resolve_runner(manifest.runner_path()).err()),
            current_runner_path: ctx.resolved.runner_path(),
        }),
    ) {
        ResetShutdownDecision::NothingToDo => Ok(()),
        ResetShutdownDecision::ShutdownForeign => {
            let manifest = recorded.expect("foreign requires manifest");
            emit_log(
                app,
                format!(
                    "Deteniendo el entorno con su runner original: {}",
                    manifest.runner_path()
                ),
            );
            let runner = resolve_runner(manifest.runner_path())?;
            op.run_shutdown_ok(runner.shutdown_invocation(&ctx.prefix)?, "apagado del entorno")
                .await?;
            if find_prefix_processes(&ctx.prefix).is_empty() {
                Ok(())
            } else {
                Err(
                    "No se pudo detener el entorno antes de rearmarlo; cierra los procesos activos"
                        .to_string(),
                )
            }
        }
        ResetShutdownDecision::KindMismatch => Err(format!(
            "El runner registrado {} ya no coincide con su tipo; cierra todos los procesos del entorno antes de rearmarlo",
            recorded.expect("mismatch requires manifest").runner_path()
        )),
        ResetShutdownDecision::Unresolvable { error } => Err(format!(
            "Hay procesos activos en el entorno y no se pudo resolver su runner original: {error}"
        )),
        ResetShutdownDecision::OriginalGone => {
            emit_log(
                app,
                "El runner original ya no existe y no hay procesos activos; se omitió su apagado.",
            );
            Ok(())
        }
        ResetShutdownDecision::LegacyActive { count } => Err(format!(
            "El entorno no registra qué runner lo creó y aún tiene {count} proceso(s) activo(s). Ciérralos antes de rearmar"
        )),
        ResetShutdownDecision::StillActive => Err(shutdown_error.unwrap_or_else(||
            "No se pudo detener el entorno antes de rearmarlo; cierra los procesos activos".to_string()
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ResetShutdownDecision {
    NothingToDo,
    ShutdownForeign,
    KindMismatch,
    Unresolvable { error: String },
    OriginalGone,
    LegacyActive { count: usize },
    StillActive,
}

struct ResetManifestView<'a> {
    runner_kind: &'a str,
    runner_path: &'a str,
    resolved: Option<(String, std::path::PathBuf)>,
    resolve_error: Option<String>,
    current_runner_path: &'a Path,
}

fn plan_reset_shutdown(
    remaining: usize,
    manifest: Option<ResetManifestView<'_>>,
) -> ResetShutdownDecision {
    if remaining == 0 {
        return ResetShutdownDecision::NothingToDo;
    }
    let Some(view) = manifest else {
        return ResetShutdownDecision::LegacyActive { count: remaining };
    };
    match (&view.resolved, &view.resolve_error) {
        (Some((kind, _)), _) if kind != view.runner_kind => ResetShutdownDecision::KindMismatch,
        (Some((_, path)), _) if path != view.current_runner_path => {
            ResetShutdownDecision::ShutdownForeign
        }
        (Some(_), _) => ResetShutdownDecision::StillActive,
        (None, Some(error)) if remaining > 0 => ResetShutdownDecision::Unresolvable {
            error: error.clone(),
        },
        (None, _) if remaining == 0 => ResetShutdownDecision::OriginalGone,
        (None, _) => ResetShutdownDecision::Unresolvable {
            error: format!("No se pudo resolver {}", view.runner_path),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::runners::ResolvedRunner;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_dir(label: &str) -> std::path::PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "ro-launcher-prefix-{label}-{}-{unique}",
            std::process::id()
        ))
    }

    fn wine_runner(root: &Path, version: &str) -> ResolvedRunner {
        let wine = root.join("bin/wine");
        let wineserver = root.join("bin/wineserver");
        fs::create_dir_all(wine.parent().unwrap()).unwrap();
        fs::write(&wine, format!("#!/bin/sh\nprintf '%s\\n' '{version}'\n")).unwrap();
        fs::set_permissions(&wine, fs::Permissions::from_mode(0o755)).unwrap();
        ResolvedRunner::test_wine(wine, wineserver)
    }

    #[test]
    fn initialization_requires_both_zero_exit_and_complete_structure() {
        let root = test_dir("initialization");
        let prefix = root.to_str().unwrap();
        // Empty data root, empty prefix, and partial prefix are never a successful bootstrap.
        assert!(validate_prefix_initialization(prefix, true, 0)
            .unwrap_err()
            .contains("UMU/Steam Runtime/Proton"));
        fs::create_dir_all(root.join("drive_c/windows")).unwrap();
        fs::write(root.join("system.reg"), "test").unwrap();
        assert!(validate_prefix_initialization(prefix, true, 0).is_err());
        fs::create_dir_all(root.join("dosdevices")).unwrap();
        std::os::unix::fs::symlink("../drive_c", root.join("dosdevices/c:")).unwrap();
        fs::write(root.join("user.reg"), "test").unwrap();
        assert!(validate_prefix_initialization(prefix, true, 0).is_ok());
        assert!(validate_prefix_initialization(prefix, true, 1)
            .unwrap_err()
            .contains("código: 1"));
        assert!(validate_prefix_initialization(prefix, false, 23)
            .unwrap_err()
            .contains("Inicialización Wine"));
        fs::remove_dir_all(root).unwrap();
    }

    // Explicit integration, never part of CI. Read-only artifact cache is passed by the operator;
    // all application state is isolated in a subprocess, including the prefix identity resolver.
    #[tokio::test]
    #[ignore = "requires real runtime artifacts and, for Proton, network/Steam Runtime"]
    async fn real_runner_clean_home_initialization_and_retry() {
        const CHILD: &str = "RO_FIRST_RUN_REAL_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let root = test_dir("real-home");
            fs::create_dir_all(&root).unwrap();
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            cmd.env_clear()
                .args([
                    "--exact",
                    "tools::prefix::setup::tests::real_runner_clean_home_initialization_and_retry",
                    "--ignored",
                    "--nocapture",
                ])
                .env("HOME", &root)
                .env("XDG_DATA_HOME", root.join(".local/share"))
                .env("XDG_CACHE_HOME", root.join(".cache"))
                .env("XDG_CONFIG_HOME", root.join(".config"))
                .env("PATH", "/usr/local/bin:/usr/bin:/bin")
                .env(CHILD, "1");
            for name in [
                "RO_FIRST_RUN_RUNNER",
                "RO_FIRST_RUN_UMU",
                "RO_FIRST_RUN_SESSIOND",
                "RO_FIRST_RUN_APPDIR",
                "DISPLAY",
                "XAUTHORITY",
                "XDG_RUNTIME_DIR",
                "DBUS_SESSION_BUS_ADDRESS",
            ] {
                if let Some(value) = std::env::var_os(name) {
                    cmd.env(name, value);
                }
            }
            if let Some(appdir) = std::env::var_os("RO_FIRST_RUN_APPDIR") {
                let dir = std::path::PathBuf::from(&appdir);
                cmd.env("APPDIR", &dir)
                    .env("PYTHONHOME", dir.join("usr"))
                    .env("PYTHONPATH", dir.join("usr/share/pyshared"))
                    .env("LD_LIBRARY_PATH", dir.join("usr/lib"))
                    .env(
                        "PATH",
                        format!(
                            "{}:/usr/local/bin:/usr/bin:/bin",
                            dir.join("usr/bin").display()
                        ),
                    );
            }
            let status = cmd.status().unwrap();
            println!("Isolated HOME preserved for inspection: {}", root.display());
            assert!(status.success());
            return;
        }
        let runner = std::path::PathBuf::from(
            std::env::var_os("RO_FIRST_RUN_RUNNER")
                .expect("set RO_FIRST_RUN_RUNNER to an absolute cached runner entrypoint"),
        );
        let resolved = if runner.file_name().unwrap() == "proton" {
            ResolvedRunner::test_proton(
                runner.clone(),
                runner.parent().unwrap().to_path_buf(),
                std::path::PathBuf::from(
                    std::env::var_os("RO_FIRST_RUN_UMU").expect("set RO_FIRST_RUN_UMU"),
                ),
            )
        } else {
            resolve_runner(runner.to_str().unwrap()).unwrap()
        };
        let probe = crate::tools::runtime::probe_runner(&resolved);
        let server = serde_json::from_value(serde_json::json!({"id": "first-run", "name": "first-run", "executablePath": "/unused/game.exe", "prefixMode": "isolated"})).unwrap();
        let identity =
            crate::tools::runtime::resolve_prefix_binding(Some(&server), &resolved, &probe)
                .unwrap();
        let ctx = WineContext {
            prefix: identity.location.path.clone(),
            location: identity.location.clone(),
            identity,
            resolved,
            probe,
        };
        let anchor = crate::tools::runtime::session_anchor_from_context(&ctx);
        assert!(!crate::utils::app_data_dir().exists());
        let workspace = &crate::utils::workspace_root();
        let sidecar = std::env::var_os("RO_FIRST_RUN_SESSIOND")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| workspace.join("target/debug/ro-sessiond"));
        let sessions = RunnerSessionRegistry::with_sidecar_for_test(sidecar);
        let game = GameProcessHandle::new();
        // F-05 leg: attempt 0 is interrupted after real initialization but before the manifest
        // commit; a fresh recovery must discard only the marker-proven root, and attempt 1 must
        // then provision and commit cleanly at the same location.
        for attempt in 0..2 {
            assert_eq!(
                crate::tools::prefix_store::recover_interrupted_prefix(
                    &ctx.location,
                    Some(&crate::tools::runtime::desired_identity(&ctx)),
                )
                .unwrap()
                .action,
                if attempt == 0 {
                    crate::tools::prefix_store::RecoveryAction::None
                } else {
                    crate::tools::prefix_store::RecoveryAction::DiscardPartial
                }
            );
            let op = RunnerOperation::begin(None, &sessions, &game, &ctx, &anchor)
                .await
                .unwrap();
            let root = Path::new(&ctx.prefix);
            let guard = OperationGuard::acquire("prefix", root).unwrap();
            ensure_managed_reset_allowed(&ctx.location).unwrap();
            let managed = ManagedPrefix::new(
                &ctx.location,
                Some(&crate::tools::runtime::desired_identity(&ctx)),
            )
            .unwrap();
            managed
                .begin_provisioning(&crate::tools::runtime::desired_identity(&ctx))
                .unwrap();
            let result = initialize_prefix(&op).await;
            let op = op.into_cleanup();
            op.quiesce().await.unwrap();
            println!(
                "attempt={attempt} result={:?}",
                result
                    .as_ref()
                    .map_err(|error| op.annotate_failure(error.clone()))
            );
            result.unwrap();
            assert!(
                find_prefix_processes(&ctx.prefix).is_empty(),
                "setup failure/success must leave no prefix processes"
            );
            assert!(
                !inspect_prefix(&ctx.prefix).configured,
                "uncommitted root is never ready"
            );
            if attempt == 0 {
                drop(guard);
                continue;
            }
            // Record ownership only: this initialization smoke doesn't provision components. The
            // pre-commit boundary is mandatory: a root holding rollback authority never commits.
            managed.revoke_rollback_authority().unwrap();
            write_prefix_manifest(
                &ctx.prefix,
                &PrefixManifest {
                    schema_version: PREFIX_SCHEMA_VERSION,
                    scope: ctx.location.scope,
                    server_id: ctx.location.server_id.clone(),
                    runner_kind: ctx.resolved.kind_label().into(),
                    runner_path: ctx.resolved.runner_path().to_string_lossy().into_owned(),
                    components: vec![],
                },
            )
            .unwrap();
            assert!(matches!(
                crate::tools::prefix_store::recover_with_guard_held(
                    &ctx.location,
                    Some(&crate::tools::runtime::desired_identity(&ctx)),
                )
                .unwrap()
                .action,
                crate::tools::prefix_store::RecoveryAction::CompleteCommit { .. }
            ));
            assert!(inspect_prefix(&ctx.prefix).configured);
        }
        assert!(sessions.shutdown_all().await.is_empty());
    }

    #[test]
    fn prefix_state_requires_at_least_one_entry() {
        let path = test_dir("state");
        fs::create_dir_all(&path).unwrap();
        assert!(!prefix_has_state(path.to_str().unwrap()));

        fs::write(path.join("system.reg"), "test").unwrap();
        assert!(prefix_has_state(path.to_str().unwrap()));

        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn legacy_dxvk_provision_is_characterized_for_each_runner_family() {
        use crate::tools::runtime::probe_runner;

        let root = test_dir("dxvk-policy");
        let wine_716 = wine_runner(&root.join("wine-716"), "wine-7.16");
        let current_wine = wine_runner(&root.join("wine-current"), "wine-10.0");
        let proton = ResolvedRunner::test_proton(
            root.join("proton/proton"),
            root.join("proton"),
            root.join("umu-run"),
        );

        let provision = |runner: &ResolvedRunner| {
            DxvkProvision::for_runner(runner, &probe_runner(runner).capabilities)
        };
        assert_eq!(provision(&proton), DxvkProvision::Runner);
        assert_eq!(provision(&wine_716), DxvkProvision::Managed);
        assert_eq!(provision(&current_wine), DxvkProvision::Winetricks);
        // Not installed, so it reports no version: the catalog alone must be enough.
        let pinned = crate::tools::runners::managed_wine716_path();
        let pinned = ResolvedRunner::test_wine(pinned.clone(), pinned.with_file_name("wineserver"));
        assert_eq!(provision(&pinned), DxvkProvision::Managed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reset_shutdown_empty_is_nothing_to_do() {
        assert_eq!(
            plan_reset_shutdown(0, None),
            ResetShutdownDecision::NothingToDo
        );
    }

    #[test]
    fn reset_shutdown_foreign_manifest_uses_recorded_runner() {
        let current = std::path::PathBuf::from("/runners/new/wine");
        let recorded = std::path::PathBuf::from("/runners/old/wine");
        let view = ResetManifestView {
            runner_kind: "wine",
            runner_path: "/runners/old/wine",
            resolved: Some(("wine".into(), recorded)),
            resolve_error: None,
            current_runner_path: &current,
        };
        assert_eq!(
            plan_reset_shutdown(2, Some(view)),
            ResetShutdownDecision::ShutdownForeign
        );
    }

    #[test]
    fn reset_shutdown_kind_mismatch_is_error() {
        let current = std::path::PathBuf::from("/runners/new/wine");
        let recorded = std::path::PathBuf::from("/runners/proton/proton");
        let view = ResetManifestView {
            runner_kind: "wine",
            runner_path: "/runners/proton/proton",
            resolved: Some(("proton".into(), recorded)),
            resolve_error: None,
            current_runner_path: &current,
        };
        assert_eq!(
            plan_reset_shutdown(1, Some(view)),
            ResetShutdownDecision::KindMismatch
        );
    }

    #[test]
    fn reset_shutdown_legacy_without_manifest_errors() {
        assert_eq!(
            plan_reset_shutdown(3, None),
            ResetShutdownDecision::LegacyActive { count: 3 }
        );
    }

    #[test]
    fn the_pending_windows_mark_lasts_until_it_is_cleared() {
        let prefix = test_dir("windows-pending");
        fs::create_dir(&prefix).unwrap();
        let marker = prefix.join(WINDOWS_PENDING_MARKER);
        let path = prefix.to_str().unwrap();
        clear_windows_pending(path).unwrap();
        mark_windows_pending(&marker).unwrap();
        // A second attempt finds the one the first left behind.
        mark_windows_pending(&marker).unwrap();
        assert!(marker.is_file());
        clear_windows_pending(path).unwrap();
        assert!(!marker.exists());

        let other = prefix.join("other");
        fs::write(&other, b"kept").unwrap();
        std::os::unix::fs::symlink(&other, &marker).unwrap();
        assert!(mark_windows_pending(&marker).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"kept");
        fs::remove_dir_all(prefix).unwrap();
    }

    #[test]
    fn webview2_legacy_mode_is_limited_to_accelerated_wine_7_16() {
        assert!(needs_legacy_webview2_install_mode(
            true,
            WineSyncMode::Fsync
        ));
        assert!(needs_legacy_webview2_install_mode(
            true,
            WineSyncMode::Esync
        ));
        assert!(!needs_legacy_webview2_install_mode(
            true,
            WineSyncMode::WineServer
        ));
        assert!(!needs_legacy_webview2_install_mode(
            false,
            WineSyncMode::Fsync
        ));
    }
}
