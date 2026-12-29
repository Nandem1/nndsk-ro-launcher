use std::path::Path;

use crate::models::server::ServerConfig;
use crate::tools::prefix_store::{
    inspect_prefix, isolated_prefix_path_for_runner, isolated_prefix_path_v3, PrefixLocation,
    PrefixScope, PREFIX_SCHEMA_V3,
};
#[cfg(test)]
use crate::tools::runners::MANAGED_RUNNER_ID;
use crate::tools::runners::{managed_proton_id_for_path, managed_proton_path_for_id};
use crate::tools::runners::{ResolvedRunner, RunnerKind};

use super::fingerprint::{
    compute_prefix_fingerprint, prefix_fingerprint_from_plan, prefix_owned_graphics_for_dxvk,
    ExternalRoleMaterial, PrefixFingerprint, RunnerLocatorIdentity, RunnerPrefixIdentity,
    Wow64LayoutFingerprint,
};
use super::managed_identity::managed_proton_artifact_identity_for_id;
use super::probe::RunnerProbe;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PrefixIdentityStatus {
    V3Verified,
    LegacyV2RunnerMatched,
    Unknown,
    Incompatible,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RuntimeEligibility {
    Eligible,
    Ineligible { reasons: Vec<String> },
    Indeterminate { reasons: Vec<String> },
}

#[derive(Debug, Clone)]
pub(crate) struct PrefixBinding {
    pub(crate) status: PrefixIdentityStatus,
    pub(crate) desired_fingerprint: PrefixFingerprint,
    pub(crate) location: PrefixLocation,
    pub(crate) eligibility: RuntimeEligibility,
}

impl PrefixBinding {
    pub(crate) fn ineligible_reasons(&self) -> Option<&[String]> {
        match &self.eligibility {
            RuntimeEligibility::Ineligible { reasons } => Some(reasons),
            RuntimeEligibility::Eligible | RuntimeEligibility::Indeterminate { .. } => None,
        }
    }
}

pub(crate) fn resolve_prefix_binding(
    server: Option<&ServerConfig>,
    resolved: &ResolvedRunner,
    probe: &RunnerProbe,
    wine_7_16: bool,
) -> Result<PrefixBinding, String> {
    let desired = desired_prefix_fingerprint(resolved, probe, wine_7_16)?;
    let base_location = crate::tools::prefix_store::resolve_server_prefix_with_runner(
        server,
        Some(
            std::fs::canonicalize(resolved.runner_path())
                .unwrap_or_else(|_| resolved.runner_path().to_path_buf())
                .to_string_lossy()
                .as_ref(),
        ),
    )?;
    resolve_prefix_binding_for_location(server, resolved, &desired, base_location)
}

/// The same namespace and material fingerprint as a finished isolated server, without
/// inventing a game executable before installation.
pub(crate) fn resolve_installation_prefix_binding(
    server_id: &str,
    resolved: &ResolvedRunner,
    probe: &RunnerProbe,
) -> Result<PrefixBinding, String> {
    let desired = desired_prefix_fingerprint(resolved, probe, resolved.is_wine_7_16())?;
    let runner = std::fs::canonicalize(resolved.runner_path())
        .unwrap_or_else(|_| resolved.runner_path().to_path_buf());
    let location = PrefixLocation {
        path: isolated_prefix_path_for_runner(server_id, runner.to_string_lossy().as_ref()),
        scope: PrefixScope::Isolated,
        managed: true,
        server_id: Some(server_id.to_string()),
    };
    resolve_prefix_binding_for_location(None, resolved, &desired, location)
}

#[cfg(test)]
pub(crate) fn resolve_prefix_binding_for_managed_descriptor(
    server: Option<&ServerConfig>,
) -> Result<PrefixBinding, String> {
    resolve_prefix_binding_for_managed_descriptor_id(server, MANAGED_RUNNER_ID)
}

pub(crate) fn resolve_prefix_binding_for_managed_descriptor_id(
    server: Option<&ServerConfig>,
    id: &str,
) -> Result<PrefixBinding, String> {
    let runner_path =
        managed_proton_path_for_id(id).ok_or_else(|| "Runtime desconocido".to_string())?;
    let desired = compute_prefix_fingerprint(
        &super::fingerprint::managed_proton_prefix_fingerprint_input_for_id(id),
    );
    let base = crate::tools::prefix_store::resolve_server_prefix_with_runner(
        server,
        Some(runner_path.to_string_lossy().as_ref()),
    )?;
    resolve_prefix_binding_for_location(
        server,
        &crate::tools::runners::resolved_managed_proton_descriptor_for_path(runner_path),
        &desired,
        base,
    )
}

fn resolve_prefix_binding_for_location(
    _server: Option<&ServerConfig>,
    resolved: &ResolvedRunner,
    desired: &PrefixFingerprint,
    mut location: PrefixLocation,
) -> Result<PrefixBinding, String> {
    if location.scope == PrefixScope::Custom {
        return Ok(PrefixBinding {
            status: PrefixIdentityStatus::Unknown,
            desired_fingerprint: desired.clone(),
            location,
            eligibility: RuntimeEligibility::Indeterminate {
                reasons: vec!["custom-prefix".to_string()],
            },
        });
    }
    if location.scope != PrefixScope::Isolated || !location.managed {
        return Ok(PrefixBinding {
            status: PrefixIdentityStatus::Unknown,
            desired_fingerprint: desired.clone(),
            location,
            eligibility: RuntimeEligibility::Eligible,
        });
    }
    let server_id = location
        .server_id
        .as_deref()
        .ok_or_else(|| "El entorno aislado no tiene serverId".to_string())?;

    let runner_path = std::fs::canonicalize(resolved.runner_path())
        .unwrap_or_else(|_| resolved.runner_path().to_path_buf());
    let v2_path =
        isolated_prefix_path_for_runner(server_id, runner_path.to_string_lossy().as_ref());

    // F-05: an interrupted, uncommitted transaction of this server keeps its own location, even
    // when it belongs to a previous v3 fingerprint (runner material changed after the crash).
    // Otherwise resolution would fall through to another candidate (another v3 path or a v2
    // sibling) and silently run there while the old prefix waits in its reset backup. Recovery at
    // that path, on its own durable evidence, decides what survives; the caller then resolves
    // again from scratch. Only a valid commit record clears transaction evidence: a corrupt,
    // nonregular or foreign manifest keeps the transaction blocking. Discovery is read-only and
    // never chooses between two transactions.
    let mut pending = crate::tools::prefix_store::pending_v3_transactions(server_id)?;
    if crate::tools::prefix_store::transaction_gate(server_id, Path::new(&v2_path))
        .blocks_resolution()
        && !pending.contains(&v2_path)
    {
        pending.push(v2_path.clone());
    }
    match pending.as_slice() {
        [] => {}
        [only] => {
            location.path = only.clone();
            return Ok(PrefixBinding {
                status: PrefixIdentityStatus::Unknown,
                desired_fingerprint: desired.clone(),
                location,
                eligibility: RuntimeEligibility::Eligible,
            });
        }
        many => {
            return Err(format!(
                "Hay {} preparaciones o reconstrucciones interrumpidas para este servidor ({}); no se elegirá ninguna automáticamente. Revísalas antes de continuar",
                many.len(),
                many.join(", ")
            ))
        }
    }

    if let Some(v3_path) = try_v3_verified(server_id, desired) {
        location.path = v3_path;
        return Ok(PrefixBinding {
            status: PrefixIdentityStatus::V3Verified,
            desired_fingerprint: desired.clone(),
            location,
            eligibility: RuntimeEligibility::Eligible,
        });
    }

    if let Some(reason) = v3_path_identity_conflict(server_id, desired) {
        location.path = isolated_prefix_path_v3(server_id, &desired.digest.hex_digest());
        return Ok(PrefixBinding {
            status: PrefixIdentityStatus::Incompatible,
            desired_fingerprint: desired.clone(),
            location,
            eligibility: RuntimeEligibility::Ineligible {
                reasons: vec![reason],
            },
        });
    }

    if try_legacy_v2_match(server_id, resolved, &v2_path) {
        location.path = v2_path;
        return Ok(PrefixBinding {
            status: PrefixIdentityStatus::LegacyV2RunnerMatched,
            desired_fingerprint: desired.clone(),
            location,
            eligibility: RuntimeEligibility::Eligible,
        });
    }

    // New environments are always fingerprint-addressed. A v2 directory that did not match above
    // (another server, another runner, unreadable) is left exactly as it is.
    location.path = isolated_prefix_path_v3(server_id, &desired.digest.hex_digest());
    Ok(PrefixBinding {
        status: PrefixIdentityStatus::Unknown,
        desired_fingerprint: desired.clone(),
        location,
        eligibility: RuntimeEligibility::Eligible,
    })
}

/// Any occupied v3 target that is not the exact server+fingerprint binding is foreign state.
/// It must never fall through to provisioning, because that would adopt or overwrite a prefix.
fn v3_path_identity_conflict(server_id: &str, desired: &PrefixFingerprint) -> Option<String> {
    let path = isolated_prefix_path_v3(server_id, &desired.digest.hex_digest());
    v3_path_identity_conflict_at(&path, server_id, desired)
}

fn v3_path_identity_conflict_at(
    path: &str,
    server_id: &str,
    desired: &PrefixFingerprint,
) -> Option<String> {
    let root = Path::new(path);
    if !root.is_dir() {
        return None;
    }
    if root
        .read_dir()
        .is_ok_and(|mut entries| entries.next().is_none())
    {
        return None;
    }
    let health = inspect_prefix(path);
    let Some(manifest) = health.manifest.as_ref() else {
        return Some("nonempty-without-manifest".to_string());
    };
    if manifest.schema_version() != PREFIX_SCHEMA_V3 {
        return Some("v3-prefix-manifest-schema-mismatch".to_string());
    }
    if manifest.server_id() != Some(server_id) {
        return Some("v3-prefix-server-mismatch".to_string());
    }
    let on_disk = manifest.prefix_fingerprint_digest();
    let wanted = desired.digest.hex_digest();
    if on_disk != Some(wanted.as_str()) {
        Some("v3-prefix-fingerprint-mismatch".to_string())
    } else {
        None
    }
}

fn try_v3_verified(server_id: &str, desired: &PrefixFingerprint) -> Option<String> {
    let path = crate::tools::prefix_store::isolated_prefix_path_v3(
        server_id,
        &desired.digest.hex_digest(),
    );
    let health = inspect_prefix(&path);
    if health.manifest.as_ref().is_some_and(|manifest| {
        manifest.schema_version() == crate::tools::prefix_store::PREFIX_SCHEMA_V3
            && manifest.prefix_fingerprint_digest() == Some(desired.digest.hex_digest().as_str())
            && manifest.server_id() == Some(server_id)
    }) {
        Some(path)
    } else {
        None
    }
}

fn try_legacy_v2_match(server_id: &str, resolved: &ResolvedRunner, v2_path: &str) -> bool {
    let health = inspect_prefix(v2_path);
    if !health.structure_ok {
        return false;
    }
    let Some(manifest) = health.manifest.as_ref() else {
        return false;
    };
    if manifest.schema_version() != crate::tools::prefix_store::PREFIX_SCHEMA_VERSION {
        return false;
    }
    if manifest.server_id() != Some(server_id) {
        return false;
    }
    if !legacy_topology(resolved, resolved.is_wine_7_16()) {
        return false;
    }
    manifest.runner_kind() == resolved.kind_label()
        && crate::tools::prefix_store::manifest_matches_runner(
            manifest.as_v2().expect("schema 2"),
            resolved.kind_label(),
            resolved.runner_path().to_string_lossy().as_ref(),
        )
}

fn legacy_topology(resolved: &ResolvedRunner, wine_7_16: bool) -> bool {
    resolved.is_proton() || wine_7_16 || resolved.kind() == RunnerKind::Wine
}

fn desired_prefix_fingerprint(
    resolved: &ResolvedRunner,
    probe: &RunnerProbe,
    wine_7_16: bool,
) -> Result<PrefixFingerprint, String> {
    let (locator, prefix_identity, wow64) = runner_material(resolved, probe)?;
    let graphics = prefix_owned_graphics_for_dxvk(resolved.kind(), wine_7_16);
    Ok(prefix_fingerprint_from_plan(
        resolved.kind(),
        locator,
        prefix_identity,
        wow64,
        graphics,
    ))
}

fn runner_material(
    resolved: &ResolvedRunner,
    probe: &RunnerProbe,
) -> Result<
    (
        RunnerLocatorIdentity,
        RunnerPrefixIdentity,
        Wow64LayoutFingerprint,
    ),
    String,
> {
    let wow64 = match &probe.capabilities.wow64_layout {
        super::model::CapabilityEvidence::Known { value, .. } => match value {
            super::model::Wow64Layout::OldWow64 => Wow64LayoutFingerprint::OldWow64,
            super::model::Wow64Layout::NewWow64 => Wow64LayoutFingerprint::NewWow64,
            super::model::Wow64Layout::Wine32Only => Wow64LayoutFingerprint::Wine32Only,
        },
        super::model::CapabilityEvidence::Unknown { .. } => Wow64LayoutFingerprint::Unknown,
    };
    if let Some(id) = managed_proton_id_for_path(resolved.runner_path())
        .filter(|_| resolved.kind() == RunnerKind::Proton)
    {
        return Ok((
            RunnerLocatorIdentity::Managed {
                artifact_id: id.to_string(),
            },
            RunnerPrefixIdentity::Managed(managed_proton_artifact_identity_for_id(id)),
            wow64,
        ));
    }
    let runner_path = std::fs::canonicalize(resolved.runner_path())
        .unwrap_or_else(|_| resolved.runner_path().to_path_buf());
    if !runner_path.is_file() {
        return Err("Runner no encontrado".to_string());
    }
    let token =
        super::encode::external_runner_location_token(runner_path.as_os_str().as_encoded_bytes());
    let roles = probe
        .identity
        .observed_material
        .roles
        .iter()
        .map(|material| ExternalRoleMaterial {
            role: role_label(material.role),
            digest: material.digest.clone(),
        })
        .collect();
    Ok((
        RunnerLocatorIdentity::External {
            location_token: token,
        },
        RunnerPrefixIdentity::External(roles),
        wow64,
    ))
}

fn role_label(role: super::model::ObservedMaterialRole) -> String {
    match role {
        super::model::ObservedMaterialRole::Entrypoint => "entrypoint",
        super::model::ObservedMaterialRole::WineServer => "wineserver",
        super::model::ObservedMaterialRole::ProtonInnerWine => "proton-inner-wine",
        super::model::ObservedMaterialRole::ProtonVersion => "proton-version",
        super::model::ObservedMaterialRole::UmuEntrypoint => "umu-entrypoint",
        super::model::ObservedMaterialRole::WineTkgConfig => "wine-tkg-config",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These digests name directories on disk: moving one strands every game installed there.
    #[test]
    fn every_managed_proton_keeps_the_prefix_identity_it_shipped_with() {
        let identity = |id: &str| {
            let binding = resolve_prefix_binding_for_managed_descriptor_id(None, id).unwrap();
            binding.desired_fingerprint.digest.hex_digest()
        };
        assert_eq!(
            [
                "nndsk-ro-proton-0.1.0-dev.1",
                "nndsk-ro-proton-0.1.0-dev.2",
                "nndsk-ro-proton-0.1.0-dev.3",
            ]
            .map(identity),
            [
                "8125bd07b57bf45d594e9e6f648e4cd471b369a02c3965caac7eba3f82d28ca7",
                "e6842d2fdf5bd870f8d810b0f4081d9d63da39907937ae78329f596831a5a40f",
                "28503fb035c34503aa80854e0fc345a4665e48730c258853e55e5bf201ab8ee6"
            ]
        );
    }

    #[test]
    fn managed_descriptor_binding_uses_golden_proton_fingerprint() {
        let binding = resolve_prefix_binding_for_managed_descriptor_id(
            None,
            crate::tools::runners::LEGACY_MANAGED_RUNNER_ID,
        )
        .expect("managed descriptor binding");
        assert_eq!(
            binding.desired_fingerprint.digest.hex_digest(),
            "a23f2a940a9cb8e5110b0e454ad68a35a22af760c005bcd0ebdf47ab44330270"
        );
        let new = resolve_prefix_binding_for_managed_descriptor(None)
            .expect("new managed descriptor binding");
        assert_ne!(new.desired_fingerprint, binding.desired_fingerprint);
    }

    #[test]
    fn v3_truncation_collision_rejects_mismatched_manifest_digest() {
        use std::sync::atomic::{AtomicU64, Ordering};

        use crate::tools::prefix_store::{
            write_prefix_manifest_v3, PrefixFingerprintEnvelope, PrefixManifestV3, PREFIX_SCHEMA_V3,
        };

        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        const DIGEST_ON_DISK: &str =
            "a23f2a940a9cb8e5110b0e454ad68a35a22af760c005bcd0ebdf47ab44330270";
        const DIGEST_DESIRED: &str =
            "a23f2a940a9cb8e5110b0e45ffffffffffffffffffffffffffffffffffffffff";

        let server_id = format!(
            "trunc-collision-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(format!(
            "ro-launcher-v3-collision-{}",
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        if root.exists() {
            std::fs::remove_dir_all(&root).unwrap();
        }
        std::fs::create_dir_all(root.join("drive_c/windows/system32")).unwrap();
        std::fs::create_dir_all(root.join("dosdevices")).unwrap();
        std::fs::write(root.join("system.reg"), "reg").unwrap();
        std::fs::write(root.join("user.reg"), "reg").unwrap();
        let path = root.to_string_lossy().to_string();
        write_prefix_manifest_v3(
            &path,
            &PrefixManifestV3 {
                schema_version: PREFIX_SCHEMA_V3,
                scope: PrefixScope::Isolated,
                server_id: Some(server_id.clone()),
                runner_kind: "proton".to_string(),
                runner_path: "/opt/managed/proton".to_string(),
                components: Vec::new(),
                prefix_fingerprint: PrefixFingerprintEnvelope {
                    schema_version: 1,
                    algorithm: "sha256".to_string(),
                    digest: DIGEST_ON_DISK.to_string(),
                },
            },
        )
        .expect("manifest v3");

        let desired =
            crate::tools::runtime::fingerprint::prefix_fingerprint_from_hex(DIGEST_DESIRED);
        assert!(crate::tools::prefix_store::digests_share_v3_path_suffix(
            DIGEST_ON_DISK,
            DIGEST_DESIRED
        ));
        assert_eq!(
            v3_path_identity_conflict_at(&path, &server_id, &desired),
            Some("v3-prefix-fingerprint-mismatch".to_string())
        );
        assert!(try_v3_verified(&server_id, &desired).is_none());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn v3_target_rejects_manifest_owned_by_another_server() {
        use crate::tools::prefix_store::{
            write_prefix_manifest_v3, PrefixFingerprintEnvelope, PrefixManifestV3,
        };

        const DIGEST: &str = "a23f2a940a9cb8e5110b0e454ad68a35a22af760c005bcd0ebdf47ab44330270";
        let root = std::env::temp_dir().join(format!(
            "ro-launcher-v3-server-mismatch-{}",
            std::process::id()
        ));
        if root.exists() {
            std::fs::remove_dir_all(&root).unwrap();
        }
        std::fs::create_dir_all(&root).unwrap();
        let path = root.to_string_lossy().to_string();
        write_prefix_manifest_v3(
            &path,
            &PrefixManifestV3 {
                schema_version: PREFIX_SCHEMA_V3,
                scope: PrefixScope::Isolated,
                server_id: Some("other-server".to_string()),
                runner_kind: "proton".to_string(),
                runner_path: "/opt/managed/proton".to_string(),
                components: Vec::new(),
                prefix_fingerprint: PrefixFingerprintEnvelope {
                    schema_version: 1,
                    algorithm: "sha256".to_string(),
                    digest: DIGEST.to_string(),
                },
            },
        )
        .expect("manifest v3");

        let desired = crate::tools::runtime::fingerprint::prefix_fingerprint_from_hex(DIGEST);
        assert_eq!(
            v3_path_identity_conflict_at(&path, "expected-server", &desired),
            Some("v3-prefix-server-mismatch".to_string())
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
