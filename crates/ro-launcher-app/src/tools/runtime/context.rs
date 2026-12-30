//! A server's runner and prefix, resolved together. Validates; never provisions.

use std::path::PathBuf;

use crate::models::server::ServerConfig;
use crate::tools::prefix_store::{
    ensure_custom_setup_allowed, ensure_managed_path_safe, inspect_prefix, manifest_matches_runner,
    manifest_matches_stored_location, proton_vkd3d_companions_available, PrefixHealth,
    PrefixLocation, PrefixScope, PREFIX_SCHEMA_V3, PREFIX_SCHEMA_VERSION, WINDOWS_PENDING_MARKER,
};
use crate::tools::runners::{resolve_effective_runner, select_effective_runner, ResolvedRunner};

use super::identity::{resolve_installation_prefix_binding, resolve_prefix_binding, PrefixBinding};
use super::probe::{probe_runner, RunnerProbe};

/// WINEPREFIX + runner resueltos para un servidor (o defaults globales).
#[derive(Debug, Clone)]
pub struct WineContext {
    pub prefix: String,
    pub location: PrefixLocation,
    pub resolved: ResolvedRunner,
    pub identity: PrefixBinding,
    pub probe: RunnerProbe,
}

pub fn runtime_prefix_blockers(ctx: &WineContext, health: &PrefixHealth) -> Vec<String> {
    let mut blockers = Vec::new();
    if let Some(reasons) = ctx.identity.ineligible_reasons() {
        blockers.extend(
            reasons
                .iter()
                .map(|reason| format!("Identidad de entorno incompatible: {reason}")),
        );
    }
    if let Err(error) = ensure_managed_path_safe(&ctx.location) {
        blockers.push(error);
    }
    if let Err(error) = ensure_custom_setup_allowed(&ctx.location) {
        blockers.push(error);
    }
    let structurally_ready = if ctx.location.scope == PrefixScope::Custom {
        health.structure_ok
    } else {
        health.configured
    };
    if !structurally_ready {
        blockers.extend(health.issues.clone());
    }
    if std::path::Path::new(&ctx.prefix)
        .join(WINDOWS_PENDING_MARKER)
        .exists()
    {
        blockers.push(
            "La última preparación quedó a medias; vuelve a preparar el entorno para terminarla"
                .to_string(),
        );
    }
    if health.legacy_marker {
        blockers.push(
            "El entorno legacy no registra qué runner lo creó; debe rearmarse antes de lanzar"
                .to_string(),
        );
    }

    if let Some(manifest) = &health.manifest {
        let schema = manifest.schema_version();
        if schema != PREFIX_SCHEMA_VERSION && schema != PREFIX_SCHEMA_V3 {
            blockers.push(format!(
                "Schema de entorno incompatible: {} (esperado {PREFIX_SCHEMA_VERSION} o {PREFIX_SCHEMA_V3})",
                schema
            ));
        }
        if !manifest_matches_stored_location(manifest, &ctx.location) {
            blockers.push("El manifiesto pertenece a otro entorno o servidor".to_string());
        }
        if manifest.runner_kind() == "unknown" {
            blockers.push(
                "El manifiesto no registra qué runner creó el entorno; debe rearmarse".to_string(),
            );
        } else if let Some(v2) = manifest.as_v2() {
            if !manifest_matches_runner(
                v2,
                ctx.resolved.kind_label(),
                ctx.resolved.runner_path().to_string_lossy().as_ref(),
            ) {
                blockers.push(format!(
                    "El entorno fue creado con otro runner ({})",
                    manifest.runner_path()
                ));
            }
        }
    }

    if let Some(root) = ctx.resolved.proton_root() {
        if !proton_vkd3d_companions_available(&ctx.prefix, root) {
            blockers
                .push("Proton no expone las DLL compañeras libvkd3d para x86 y x86_64".to_string());
        }
    }

    blockers.sort();
    blockers.dedup();
    blockers
}

pub fn validate_runtime_prefix(ctx: &WineContext) -> Result<PrefixHealth, String> {
    let health = inspect_prefix(&ctx.prefix);
    let blockers = runtime_prefix_blockers(ctx, &health);
    if blockers.is_empty() {
        Ok(health)
    } else {
        Err(format!(
            "El entorno {} no es compatible: {}",
            ctx.prefix,
            blockers.join(" · ")
        ))
    }
}

pub async fn resolve_wine_context(
    _wine_prefix: Option<String>,
    runner: Option<String>,
) -> Result<WineContext, String> {
    let resolved = resolve_effective_runner(runner).await?;
    let probe = probe_runner(&resolved);
    let identity = resolve_prefix_binding(None, &resolved, &probe)?;
    let location = identity.location.clone();
    let prefix = location.path.clone();
    Ok(WineContext {
        location,
        prefix,
        resolved,
        identity,
        probe,
    })
}

pub async fn resolve_server_wine_context_with_runner(
    server: Option<&ServerConfig>,
    default_runner: Option<String>,
) -> Result<WineContext, String> {
    let selected_runner = select_effective_runner(server, default_runner);
    let resolved = resolve_effective_runner(selected_runner).await?;
    let probe = probe_runner(&resolved);
    let identity = resolve_prefix_binding(server, &resolved, &probe)?;
    if let Some(binding) = server.and_then(|server| server.installation.as_ref()) {
        validate_installation_context(binding, &identity)?;
    }
    let location = identity.location.clone();
    Ok(WineContext {
        prefix: location.path.clone(),
        location,
        resolved,
        identity,
        probe,
    })
}

pub async fn resolve_installation_wine_context(
    server_id: &str,
    runner: &str,
) -> Result<WineContext, String> {
    let resolved = resolve_effective_runner(Some(runner.to_string())).await?;
    let probe = probe_runner(&resolved);
    let identity = resolve_installation_prefix_binding(server_id, &resolved, &probe)?;
    let location = identity.location.clone();
    Ok(WineContext {
        prefix: location.path.clone(),
        location,
        resolved,
        identity,
        probe,
    })
}

pub(crate) fn validate_installation_context(
    binding: &crate::models::installation::InstallationBinding,
    identity: &PrefixBinding,
) -> Result<(), String> {
    let canonical =
        |path: &str| std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    if canonical(&binding.prefix_path) != canonical(&identity.location.path)
        || binding.prefix_fingerprint != identity.desired_fingerprint.digest.hex_digest()
    {
        return Err("Este cliente requiere el entorno donde fue instalado. Conserva su runner; otro entorno necesita una instalación nueva".into());
    }
    Ok(())
}

/// The full desired fingerprint a context's recovery is checked against.
pub fn desired_identity(ctx: &WineContext) -> String {
    ctx.identity.desired_fingerprint.digest.hex_digest()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::runners::resolved_managed_proton_descriptor;

    #[test]
    fn legacy_prefix_without_runner_identity_is_blocked_until_rearm() {
        let resolved = resolved_managed_proton_descriptor();
        let probe = probe_runner(&resolved);
        let identity = resolve_prefix_binding(None, &resolved, &probe).expect("test binding");
        let location = PrefixLocation {
            path: "/tmp/legacy-prefix".to_string(),
            scope: PrefixScope::Shared,
            managed: true,
            server_id: None,
        };
        let context = WineContext {
            prefix: location.path.clone(),
            location,
            resolved,
            identity,
            probe,
        };
        let health = PrefixHealth {
            structure_ok: true,
            configured: true,
            legacy_marker: true,
            provisioning: false,
            manifest: None,
            issues: vec!["Entorno legacy".to_string()],
        };
        assert!(runtime_prefix_blockers(&context, &health)
            .iter()
            .any(|issue| issue.contains("debe rearmarse")));
    }

    #[test]
    fn a_setup_cut_short_with_another_windows_blocks_playing() {
        let folder = std::env::temp_dir().join(format!("ro-pending-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let resolved = resolved_managed_proton_descriptor();
        let probe = probe_runner(&resolved);
        let identity = resolve_prefix_binding(None, &resolved, &probe).expect("test binding");
        let location = PrefixLocation {
            path: folder.to_string_lossy().into_owned(),
            scope: PrefixScope::Shared,
            managed: true,
            server_id: None,
        };
        let context = WineContext {
            prefix: location.path.clone(),
            location,
            resolved,
            identity,
            probe,
        };
        let health = inspect_prefix(&context.prefix);
        let blocked = || {
            let blockers = runtime_prefix_blockers(&context, &health);
            blockers.iter().any(|issue| issue.contains("a medias"))
        };
        assert!(!blocked());
        std::fs::write(folder.join(WINDOWS_PENDING_MARKER), b"").unwrap();
        assert!(blocked());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
