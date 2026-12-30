use std::path::Path;

use crate::host::AppHost;

use crate::models::dependency::{DependencyStatus, RuntimeCheck, RuntimeCheckSeverity};
use crate::models::server::ServerConfig;
use crate::tools::environment::{self, host};
use crate::tools::prefix::audio;
use crate::tools::prefix_store::{
    ensure_custom_setup_allowed, ensure_managed_path_safe, ensure_rebuild_keeps_game,
    inspect_prefix, is_dxvk_installed, manifest_matches_stored_location,
    proton_runner_vkd3d_companions_available, proton_vkd3d_companions_available,
    resolve_server_prefix_with_runner, stored_manifest_matches_runner, PrefixScope,
    PREFIX_SCHEMA_V3, PREFIX_SCHEMA_VERSION,
};
use crate::tools::runners::{
    effective_runner, managed_dxvk_ready, managed_proton_path, managed_proton_ready,
    SelectedRunner, MANAGED_RUNNER_LABEL,
};
use crate::tools::runtime::{
    assess_compatibility, build_runtime_plan_summary, compatibility_ipc, gepard_runtime_check,
    inspect_subject, operational_session_anchor, resolve_operational_plan_with_profile,
    resolve_prefix_binding_for_managed_descriptor_id, AssessedRuntime, DgVoodooState,
    OperationalRuntimeInput,
};
use crate::tools::runtime::{
    resolve_server_wine_context_with_runner, resolve_wine_context, runtime_prefix_blockers,
    WineContext,
};
use crate::tools::runtime::{DxvkProvision, MANAGED_DXVK_COMPONENT};
use crate::tools::server_tools;
use ro_tools_linux::detect_input_access;

pub async fn check_dependencies(
    app: &AppHost,
    server: Option<ServerConfig>,
    runner: Option<String>,
) -> Result<DependencyStatus, String> {
    let selected = SelectedRunner::new(
        server.as_ref().and_then(|server| server.runner.as_deref()),
        runner.as_deref(),
    );
    // Observe preparation tools even for a healthy prefix, but scope their
    // absence to prepare/rebuild. They must never become launch dependencies.
    let checks = host::selection_checks(selected, true).await;
    let missing = server.as_ref().and_then(missing_game);
    let mut status = check_runtime_dependencies(app, server, runner)
        .await
        .map_err(|error| {
            host::host_blocker(&checks)
                .map(|host| format!("{host}\nDiagnóstico secundario: {error}"))
                .unwrap_or(error)
        })?;
    host::apply_host_checks(&mut status, checks);
    if let Some(missing) = missing {
        host::apply_host_checks(&mut status, vec![missing]);
    }
    status.environment = Some(environment::assess(&status));
    Ok(status)
}

/// The game was moved, deleted, or is on a disk that is not connected. No preparation solves that.
fn missing_game(server: &ServerConfig) -> Option<RuntimeCheck> {
    server
        .validate_executable_available()
        .err()
        .map(|message| RuntimeCheck {
            id: "game".into(),
            severity: RuntimeCheckSeverity::Error,
            message,
            remediation: Some(
                "Conecta el disco donde está, o pulsa «Editar» y elige dónde quedó".into(),
            ),
        })
}

async fn check_runtime_dependencies(
    app: &AppHost,
    server: Option<ServerConfig>,
    runner: Option<String>,
) -> Result<DependencyStatus, String> {
    let selected = SelectedRunner::new(
        server.as_ref().and_then(|server| server.runner.as_deref()),
        runner.as_deref(),
    );
    if selected.pending() {
        return managed_runtime_pending(server.as_ref(), runner.as_deref());
    }
    let ctx = resolve_context(server.as_ref(), runner.clone()).await?;
    let health = inspect_prefix(&ctx.prefix);
    let externally_managed = ctx.location.scope == PrefixScope::Custom;
    let prefix_configured = if externally_managed {
        health.structure_ok
    } else {
        health.configured
    };

    let runner_kind = ctx.resolved.kind_label().to_string();
    let runner_path = ctx.resolved.runner_path().to_string_lossy().to_string();
    let mut prefix_issues = health.issues.clone();

    let manifest_compatible = match &health.manifest {
        Some(manifest) if manifest.runner_kind() == "unknown" => {
            prefix_issues.push(
                "El manifiesto es legacy y no identifica el runner; rearma el entorno antes de instalar componentes"
                    .to_string(),
            );
            false
        }
        Some(manifest) => {
            let schema = manifest.schema_version();
            let matches = (schema == PREFIX_SCHEMA_VERSION || schema == PREFIX_SCHEMA_V3)
                && manifest_matches_stored_location(manifest, &ctx.location)
                && (schema == PREFIX_SCHEMA_V3
                    || stored_manifest_matches_runner(manifest, &runner_kind, &runner_path));
            if !matches {
                prefix_issues.push(format!(
                    "El entorno fue creado con otro runner ({})",
                    manifest.runner_path()
                ));
            }
            matches
        }
        None => externally_managed,
    };

    let vkd3d_ok = ctx
        .resolved
        .proton_root()
        .map(|root| proton_vkd3d_companions_available(&ctx.prefix, root))
        .unwrap_or(true);
    let runner_vkd3d_ok = ctx
        .resolved
        .proton_root()
        .map(proton_runner_vkd3d_companions_available)
        .unwrap_or(true);
    if !vkd3d_ok {
        prefix_issues
            .push("Proton no expone las DLL compañeras libvkd3d para x86 y x86_64".to_string());
    }

    let mut blockers = runtime_prefix_blockers(&ctx, &health);
    let webview2_required = server.as_ref().is_some_and(server_tools::requires_webview2);
    let dgvoodoo_configured = server.as_ref().is_some_and(|server| {
        server_tools::scan_dgvoodoo_status(app, server)
            .map(|status| status.configured)
            .unwrap_or(false)
    });
    let operational_input = OperationalRuntimeInput {
        server_runner: server.as_ref().and_then(|server| server.runner.as_deref()),
        default_runner: runner.as_deref(),
        context: &ctx,
        dgvoodoo: DgVoodooState::verified(dgvoodoo_configured),
        webview2_required,
    };
    let (profile, plan) = resolve_operational_plan_with_profile(operational_input)
        .map_err(|error| error.code().to_string())?;
    let anchor = operational_session_anchor(&ctx, Some(&plan));
    let mut runtime_plan =
        build_runtime_plan_summary(anchor.plan_id, &profile, &plan, dgvoodoo_configured);
    let dxvk_provision = plan.graphics().dxvk_provider().provision_kind();
    let game_dir = server
        .as_ref()
        .and_then(|server| Path::new(&server.executable_path).parent());
    let compatibility_subject = inspect_subject(game_dir);
    let compatibility_snapshot = assess_compatibility(
        &compatibility_subject,
        Some(&AssessedRuntime {
            plan: &plan,
            probe: &ctx.probe,
        }),
    );
    let compatibility_status = Some(compatibility_ipc(&compatibility_snapshot));
    runtime_plan.compatibility = compatibility_status.clone();
    let manifest_has_component = |component: &str| {
        health.manifest.as_ref().is_some_and(|manifest| {
            manifest
                .components()
                .iter()
                .any(|installed| installed == component)
        })
    };
    let dxvk = match dxvk_provision {
        DxvkProvision::Runner => ctx
            .resolved
            .proton_root()
            .is_some_and(proton_dxvk_available),
        DxvkProvision::Winetricks => {
            manifest_has_component("dxvk") || (externally_managed && is_dxvk_installed(&ctx.prefix))
        }
        DxvkProvision::Managed => manifest_has_component(MANAGED_DXVK_COMPONENT),
    };
    let managed_dxvk_available = dxvk_provision != DxvkProvision::Managed || managed_dxvk_ready();
    if !managed_dxvk_available {
        prefix_issues
            .push("DXVK 2.6.2 se descargará y verificará al preparar el entorno".to_string());
    }
    let missing_components = server
        .as_ref()
        .map(|server| server_tools::missing_runtime_components(server, Path::new(&ctx.prefix)))
        .unwrap_or_default();
    let webview2_missing = missing_components
        .iter()
        .any(|issue| issue.contains("WebView2"));
    blockers.extend(missing_components.iter().cloned());
    blockers.sort();
    blockers.dedup();
    prefix_issues.extend(blockers.iter().cloned());
    prefix_issues.sort();
    prefix_issues.dedup();

    let path_safe = ensure_managed_path_safe(&ctx.location).is_ok()
        && ensure_custom_setup_allowed(&ctx.location).is_ok();
    let incompatible_manifest = health.manifest.as_ref().is_some_and(|manifest| {
        let schema = manifest.schema_version();
        if schema > PREFIX_SCHEMA_V3 {
            return true;
        }
        if schema == PREFIX_SCHEMA_V3 {
            return !manifest_matches_stored_location(manifest, &ctx.location);
        }
        schema != PREFIX_SCHEMA_VERSION
            || !manifest_matches_stored_location(manifest, &ctx.location)
            || (manifest.runner_kind() != "unknown"
                && !stored_manifest_matches_runner(manifest, &runner_kind, &runner_path))
    });
    let mut required_verbs = vec!["vcrun2019", "d3dx9", "corefonts"];
    if dxvk_provision == DxvkProvision::Winetricks {
        required_verbs.push("dxvk");
    }
    if webview2_required {
        required_verbs.push("webview2");
    }
    let missing_verbs: Vec<_> = required_verbs
        .iter()
        .copied()
        .filter(|verb| !ctx.resolved.supports_winetricks_verb(verb))
        .collect();
    let required_verbs_available = missing_verbs.is_empty();
    let runner_setup_available = ctx.resolved.has_winetricks();
    if !missing_verbs.is_empty() {
        prefix_issues.push(format!(
            "El winetricks efectivo no incluye: {}",
            missing_verbs.join(", ")
        ));
    }
    let runner_unknown = health
        .manifest
        .as_ref()
        .is_some_and(|manifest| manifest.runner_kind() == "unknown");
    let prefix_root = Path::new(&ctx.prefix);
    let managed_unclaimed = ctx.location.managed
        && prefix_root.is_dir()
        && prefix_root
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_some())
        && health.manifest.is_none()
        && !health.legacy_marker
        && !health.provisioning;
    if managed_unclaimed {
        prefix_issues.push(
            "El directorio administrado contiene datos sin un manifiesto válido; no se adoptará"
                .to_string(),
        );
    }
    let requires_rebuild =
        incompatible_manifest || (ctx.location.managed && (health.legacy_marker || runner_unknown));
    let rebuild_allowed = requires_rebuild
        && ctx.location.managed
        && ensure_rebuild_keeps_game(&ctx.location, server.as_ref()).is_ok();
    let can_setup = runner_setup_available
        && required_verbs_available
        && path_safe
        && runner_vkd3d_ok
        && (!requires_rebuild || rebuild_allowed)
        && !managed_unclaimed;
    let prefix_ok = blockers.is_empty() && prefix_configured && manifest_compatible && vkd3d_ok;
    let ready_to_launch = prefix_ok && dxvk;

    let prefix_warning = (!prefix_issues.is_empty()).then(|| prefix_issues.join(" · "));
    let dxvk_warning = if dxvk {
        None
    } else if prefix_configured {
        Some(
            "DXVK D3D9 no está disponible para las arquitecturas del entorno; WineD3D aún puede funcionar"
                .to_string(),
        )
    } else {
        Some("DXVK se comprobará después de construir el entorno".to_string())
    };

    let (audio_ok, audio_driver, audio_warning, audio_stack) =
        audio::dependency_audio_fields(&ctx.prefix, prefix_configured);

    let mut checks = vec![RuntimeCheck {
        id: "runner".to_string(),
        severity: if runner_vkd3d_ok {
            RuntimeCheckSeverity::Ok
        } else {
            RuntimeCheckSeverity::Error
        },
        message: format!("Runner {} mediante {}", runner_path, runner_kind),
        remediation: (!runner_vkd3d_ok)
            .then(|| "Cambia o reinstala la distribución Proton".to_string()),
    }];
    if let Some(check) = gepard_runtime_check(&compatibility_snapshot, &ctx.resolved) {
        checks.push(check);
    }
    if !missing_verbs.is_empty() {
        checks.push(RuntimeCheck {
            id: "winetricks-verbs".to_string(),
            severity: RuntimeCheckSeverity::Error,
            message: format!(
                "Faltan componentes instalables en el winetricks efectivo: {}",
                missing_verbs.join(", ")
            ),
            remediation: Some(
                "Actualiza winetricks o selecciona una distribución Proton que incluya esos verbos"
                    .to_string(),
            ),
        });
    }
    checks.push(RuntimeCheck {
        id: "prefix".to_string(),
        severity: if prefix_ok {
            if prefix_warning.is_some() {
                RuntimeCheckSeverity::Warning
            } else {
                RuntimeCheckSeverity::Ok
            }
        } else if prefix_configured {
            RuntimeCheckSeverity::Error
        } else {
            RuntimeCheckSeverity::Pending
        },
        message: if prefix_ok {
            format!("Entorno listo en {}", ctx.prefix)
        } else {
            format!("Entorno pendiente o incompatible en {}", ctx.prefix)
        },
        remediation: prefix_warning.clone(),
    });
    checks.push(RuntimeCheck {
        id: "dxvk".to_string(),
        severity: if dxvk {
            RuntimeCheckSeverity::Ok
        } else {
            RuntimeCheckSeverity::Warning
        },
        message: if dxvk && dxvk_provision == DxvkProvision::Managed {
            "Direct3D 8/9/10/11 disponible mediante DXVK 2.6.2".to_string()
        } else if dxvk {
            "Direct3D 9 disponible mediante DXVK".to_string()
        } else {
            "DXVK D3D9 no detectado".to_string()
        },
        remediation: dxvk_warning.clone(),
    });
    if ctx.resolved.is_proton() {
        checks.push(RuntimeCheck {
            id: "vkd3d-runtime".to_string(),
            severity: if runner_vkd3d_ok {
                RuntimeCheckSeverity::Ok
            } else {
                RuntimeCheckSeverity::Error
            },
            message: if runner_vkd3d_ok {
                "DLL compañeras VKD3D disponibles".to_string()
            } else {
                "Faltan DLL compañeras VKD3D".to_string()
            },
            remediation: (!runner_vkd3d_ok).then(|| {
                "Reinstala o cambia la distribución Proton y rearma este entorno".to_string()
            }),
        });
    }
    if webview2_missing {
        checks.push(RuntimeCheck {
            id: "webview2".to_string(),
            severity: RuntimeCheckSeverity::Error,
            message: "Microsoft Edge WebView2 Runtime no está instalado".to_string(),
            remediation: if required_verbs_available {
                Some("Repara o rearma este entorno para instalar WebView2".to_string())
            } else {
                Some("Selecciona un Proton cuyo winetricks incluya el verbo webview2".to_string())
            },
        });
    }

    checks.extend(sound_check(
        audio_ok || ctx.resolved.is_proton(),
        audio_warning.as_deref(),
    ));

    Ok(DependencyStatus {
        // Campos legacy: `wine` ahora significa que la estrategia seleccionada se resolvió.
        wine: true,
        winetricks: runner_setup_available,
        dxvk,
        prefix_configured,
        audio_ok,
        audio_driver,
        audio_stack,
        audio_warning,
        input: detect_input_access(),
        prefix_ok,
        prefix_warning,
        dxvk_ok: dxvk || !prefix_configured,
        dxvk_warning,
        runner_kind,
        runner_ok: runner_vkd3d_ok,
        runner_warning: (!runner_vkd3d_ok)
            .then(|| "La distribución Proton no contiene el runtime VKD3D completo".to_string()),
        prefix_path: ctx.prefix,
        prefix_scope: ctx.location.scope.as_str().to_string(),
        prefix_managed: ctx.location.managed,
        ready_to_launch,
        can_setup,
        can_reset: runner_setup_available
            && required_verbs_available
            && runner_vkd3d_ok
            && ensure_rebuild_keeps_game(&ctx.location, server.as_ref()).is_ok(),
        checks,
        environment: None,
        runtime_plan: Some(runtime_plan),
        compatibility: compatibility_status,
    })
}

fn managed_runtime_pending(
    server: Option<&ServerConfig>,
    selected_runner: Option<&str>,
) -> Result<DependencyStatus, String> {
    let server_runner = server.and_then(|server| server.runner.as_deref());
    let effective_runner = effective_runner(server_runner, selected_runner);
    let selected = SelectedRunner::new(server_runner, selected_runner);
    let (pending_wine, managed_id) = match selected {
        SelectedRunner::Managed(descriptor) if selected.uses_proton() => {
            (None, Some(descriptor.id))
        }
        SelectedRunner::Managed(descriptor) => (Some(descriptor.version), None),
        SelectedRunner::ExternalProton | SelectedRunner::ExternalWine => (None, None),
    };
    let location = if let Some(id) = managed_id {
        resolve_prefix_binding_for_managed_descriptor_id(server, id)?.location
    } else {
        resolve_server_prefix_with_runner(server, effective_runner)?
    };
    let health = inspect_prefix(&location.path);
    let prefix_root = Path::new(&location.path);
    let managed_unclaimed = location.managed
        && prefix_root.is_dir()
        && prefix_root
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_some())
        && health.manifest.is_none()
        && !health.legacy_marker
        && !health.provisioning;
    let path_safe = ensure_managed_path_safe(&location).is_ok();
    let expected_runner_path = effective_runner
        .map(Path::new)
        .map(|path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
        .unwrap_or_else(managed_proton_path);
    let expected_runner_kind = if selected.uses_proton() {
        "proton"
    } else {
        "wine"
    };
    let manifest_compatible = health.manifest.as_ref().is_some_and(|manifest| {
        let schema = manifest.schema_version();
        (schema == PREFIX_SCHEMA_VERSION || schema == PREFIX_SCHEMA_V3)
            && manifest_matches_stored_location(manifest, &location)
            && (schema == PREFIX_SCHEMA_V3
                || stored_manifest_matches_runner(
                    manifest,
                    expected_runner_kind,
                    expected_runner_path.to_string_lossy().as_ref(),
                ))
    });
    let requires_rebuild = health.legacy_marker
        || health
            .manifest
            .as_ref()
            .is_some_and(|_| !manifest_compatible);
    let reset_allowed = ensure_rebuild_keeps_game(&location, server).is_ok();
    let needs_local_import = managed_id.is_some_and(|id| {
        crate::tools::artifacts::catalog_descriptor(id).is_some_and(|descriptor| {
            matches!(
                descriptor.source,
                crate::tools::artifacts::ArtifactSource::LocalOnly { .. }
            ) && !managed_proton_ready(id)
        })
    });
    let can_reset = health.configured && reset_allowed && !needs_local_import;
    let can_setup = path_safe
        && !managed_unclaimed
        && (!requires_rebuild || reset_allowed)
        && !needs_local_import;
    let runtime_warning = if needs_local_import {
        format!("El runtime local anterior no está instalado. Importa su paquete verificado o selecciona explícitamente {MANAGED_RUNNER_LABEL}, disponible por descarga; el entorno existente se conservará")
    } else if let Some(version) = pending_wine {
        format!("Wine {version} Staging/TkG amd64 se descargará y verificará por SHA-256 al preparar el entorno; no requiere UMU ni descargar Proton. Necesita las librerías del host de 32 y 64 bits")
    } else {
        "Runtime administrado pendiente. Al preparar el entorno se comprobarán UMU y Proton; solo se descargará lo que falte o no pase la validación".to_string()
    };
    let prefix_warning = if health.provisioning {
        Some(
            "La preparación anterior se interrumpió antes de confirmarse; al preparar se recuperará el entorno"
                .to_string(),
        )
    } else if managed_unclaimed {
        Some(
            "El directorio administrado contiene datos sin un manifiesto válido; no se modificará"
                .to_string(),
        )
    } else if requires_rebuild && !reset_allowed {
        Some(
            "El manifiesto del entorno no permite reconstruirlo de forma automática y segura"
                .to_string(),
        )
    } else if health.configured {
        Some("El entorno se validará con el runtime administrado antes de jugar".to_string())
    } else {
        Some("El entorno aislado se construirá automáticamente antes de jugar".to_string())
    };
    let (audio_ok, audio_driver, audio_warning, audio_stack) =
        audio::dependency_audio_fields(&location.path, health.configured);

    let game_dir = server.and_then(|server| Path::new(&server.executable_path).parent());
    let compatibility_snapshot = assess_compatibility(&inspect_subject(game_dir), None);

    let mut checks = vec![
        RuntimeCheck {
            id: "runner".to_string(),
            severity: RuntimeCheckSeverity::Pending,
            message: format!(
                "Runner {} · runtime gráfico administrado pendiente",
                expected_runner_path.display()
            ),
            remediation: Some(runtime_warning.clone()),
        },
        RuntimeCheck {
            id: "prefix".to_string(),
            severity: RuntimeCheckSeverity::Pending,
            message: format!("Entorno pendiente en {}", location.path),
            remediation: None,
        },
        RuntimeCheck {
            id: "dxvk".to_string(),
            severity: RuntimeCheckSeverity::Pending,
            message: "DXVK se instalará con el runtime".to_string(),
            remediation: None,
        },
    ];
    checks.extend(sound_check(
        audio_ok || selected.uses_proton(),
        audio_warning.as_deref(),
    ));

    Ok(DependencyStatus {
        wine: false,
        winetricks: false,
        dxvk: false,
        prefix_configured: health.configured,
        audio_ok,
        audio_driver,
        audio_stack,
        audio_warning,
        input: detect_input_access(),
        prefix_ok: false,
        prefix_warning,
        dxvk_ok: false,
        dxvk_warning: Some(if let Some(version) = pending_wine {
            format!("DXVK 2.6.2 se descargará y verificará para Wine {version}")
        } else {
            "DXVK está incluido en el runtime administrado".to_string()
        }),
        runner_kind: expected_runner_kind.to_string(),
        runner_ok: false,
        runner_warning: Some(runtime_warning),
        prefix_path: location.path.clone(),
        prefix_scope: location.scope.as_str().to_string(),
        prefix_managed: location.managed,
        ready_to_launch: false,
        can_setup,
        can_reset,
        checks,
        environment: None,
        runtime_plan: None,
        compatibility: Some(compatibility_ipc(&compatibility_snapshot)),
    })
}

/// A warning, never an error: the game starts without sound. Proton brings its own libraries, so the
/// host ones only matter to Wine.
fn sound_check(ok: bool, warning: Option<&str>) -> Option<RuntimeCheck> {
    (!ok).then(|| RuntimeCheck {
        id: "audio".to_string(),
        severity: RuntimeCheckSeverity::Warning,
        message: "Puedes jugar, pero el juego podría no tener sonido".to_string(),
        remediation: warning.map(str::to_string),
    })
}

async fn resolve_context(
    server: Option<&ServerConfig>,
    runner: Option<String>,
) -> Result<WineContext, String> {
    if server.is_some() {
        resolve_server_wine_context_with_runner(server, runner).await
    } else {
        resolve_wine_context(None, runner).await
    }
}

fn proton_dxvk_available(proton_root: &Path) -> bool {
    let dxvk = proton_root.join("files/lib/wine/dxvk");
    dxvk.join("x86_64-windows/d3d9.dll").is_file() && dxvk.join("i386-windows/d3d9.dll").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_sound_is_told_without_stopping_the_game() {
        assert!(sound_check(true, None).is_none());
        let check = sound_check(false, Some("Sin servidor de sonido")).unwrap();
        assert_eq!(check.id, "audio");
        assert_eq!(check.severity, RuntimeCheckSeverity::Warning);
        assert_eq!(check.remediation.as_deref(), Some("Sin servidor de sonido"));
    }

    #[test]
    fn a_game_that_is_not_there_is_not_ready_to_play() {
        let folder = std::env::temp_dir().join(format!("ro-missing-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let game = folder.join("game.exe");
        let server = ServerConfig::new("Mine", game.to_str().unwrap());
        let check = missing_game(&server).unwrap();
        assert_eq!(check.severity, RuntimeCheckSeverity::Error);
        assert!(check.message.contains(game.to_str().unwrap()));

        std::fs::write(&game, b"MZ").unwrap();
        assert!(missing_game(&server).is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn missing_managed_wine_reports_a_downloadable_wine_not_a_proton_failure() {
        let path = crate::tools::runners::managed_wine716_path();
        let server = serde_json::from_value(serde_json::json!({
            "id": "pending-wine-test", "name": "Pending Wine", "executablePath": "/test/game.exe"
        }))
        .unwrap();
        let pending =
            super::managed_runtime_pending(Some(&server), Some(path.to_str().unwrap())).unwrap();
        assert_eq!(pending.runner_kind, "wine");
        assert!(!pending.runner_ok);
        assert!(!pending.ready_to_launch);
        assert!(pending
            .runner_warning
            .as_deref()
            .unwrap()
            .contains("Wine 7.16 Staging/TkG amd64 se descargará"));
        assert!(pending
            .dxvk_warning
            .as_deref()
            .unwrap()
            .contains("DXVK 2.6.2 se descargará"));
    }

    #[test]
    fn empty_server_runner_does_not_mask_the_global_selection() {
        assert_eq!(
            effective_runner(Some("  "), Some("/opt/wine/bin/wine")),
            Some("/opt/wine/bin/wine")
        );
        assert_eq!(
            effective_runner(Some("/server/wine"), Some("/global/wine")),
            Some("/server/wine")
        );
    }
}
