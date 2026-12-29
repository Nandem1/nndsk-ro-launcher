use std::path::{Path, PathBuf};

use crate::host::AppHost;

use crate::tools::artifacts::{
    self, artifact_ready, catalog, catalog_descriptor, decode_hex_digest, ensure_catalog_artifact,
    runtime_dir, ArtifactArchitecture, ArtifactDescriptor, DXVK_SHA256,
};
use crate::utils::emit_log;

pub const MANAGED_RUNNER_ID: &str = artifacts::MANAGED_RUNNER_ID;
pub const MANAGED_RUNNER_LABEL: &str = artifacts::MANAGED_RUNNER_LABEL;
pub(crate) const LEGACY_MANAGED_RUNNER_ID: &str = artifacts::LEGACY_MANAGED_RUNNER_ID;
pub(crate) const LOCAL_MANAGED_RUNNER_ID: &str = artifacts::LOCAL_MANAGED_RUNNER_ID;
pub(crate) const PREVIOUS_MANAGED_RUNNER_ID: &str = artifacts::PREVIOUS_MANAGED_RUNNER_ID;
pub(crate) const MANAGED_DXVK_ID: &str = artifacts::MANAGED_DXVK_ID;
pub(crate) const UMU_ID: &str = artifacts::UMU_ID;
pub(crate) const MANAGED_WINE716_ID: &str = artifacts::MANAGED_WINE716_ID;
pub(crate) const MANAGED_WINE716_LABEL: &str = artifacts::MANAGED_WINE716_LABEL;

pub fn managed_runtime_dir() -> PathBuf {
    runtime_dir()
}

pub fn managed_runner_root() -> PathBuf {
    managed_runtime_dir().join(MANAGED_RUNNER_ID)
}

pub fn managed_proton_path() -> PathBuf {
    managed_runner_root().join("proton")
}

#[cfg(test)]
pub(crate) fn managed_wine716_path() -> PathBuf {
    managed_runner_path(catalog_descriptor(MANAGED_WINE716_ID).unwrap()).unwrap()
}

/// Where the launcher keeps a catalog runner, installed or not.
pub(crate) fn managed_runner_path(descriptor: &ArtifactDescriptor) -> Option<PathBuf> {
    let entrypoint = descriptor.kind.runner_entrypoint()?;
    Some(managed_runtime_dir().join(descriptor.id).join(entrypoint))
}

fn is_proton_path(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == "proton")
}

/// The catalog runner a path belongs to. Existing installations keep their identity: an older
/// build is still itself, never relabelled as the current one.
pub(crate) fn managed_runner_for_path(path: &Path) -> Option<&'static ArtifactDescriptor> {
    let canonical =
        |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let selected = canonical(path);
    catalog().find(|descriptor| {
        managed_runner_path(descriptor).is_some_and(|own| {
            if is_proton_path(&own) {
                selected == canonical(&own)
            } else {
                // Never adopt a similarly named user-owned portable install under runners/.
                path == own
            }
        })
    })
}

pub(crate) fn managed_proton_path_for_id(id: &str) -> Option<PathBuf> {
    managed_runner_path(catalog_descriptor(id)?).filter(|path| is_proton_path(path))
}

pub(crate) fn managed_proton_id_for_path(path: &Path) -> Option<&'static str> {
    managed_runner_for_path(path)
        .map(|descriptor| descriptor.id)
        .filter(|id| managed_proton_path_for_id(id).is_some())
}

/// A Wine the launcher installed, by its own path; the player's copies never qualify.
pub(crate) fn is_managed_wine(path: &Path) -> bool {
    managed_runner_for_path(path).is_some() && managed_proton_id_for_path(path).is_none()
}

pub(crate) fn managed_proton_ready(id: &str) -> bool {
    managed_proton_path_for_id(id).is_some() && catalog_descriptor(id).is_some_and(artifact_ready)
}

pub fn managed_dxvk_root() -> PathBuf {
    managed_runtime_dir().join(MANAGED_DXVK_ID)
}

pub fn managed_dxvk_ready() -> bool {
    catalog_descriptor(MANAGED_DXVK_ID).is_some_and(artifact_ready)
}

pub fn managed_umu_root() -> PathBuf {
    managed_runtime_dir().join(UMU_ID)
}

pub fn managed_umu_path() -> PathBuf {
    managed_umu_root().join("umu-run")
}

#[cfg(test)]
pub fn managed_runtime_ready() -> bool {
    managed_runtime_ready_for_id(MANAGED_RUNNER_ID)
}

pub(crate) fn managed_runtime_ready_for_id(id: &str) -> bool {
    catalog_descriptor(UMU_ID).is_some_and(artifact_ready) && managed_proton_ready(id)
}

pub fn managed_dxvk_source_digest_bytes() -> Vec<u8> {
    decode_hex_digest(DXVK_SHA256)
}

/// The runner that wins: the server's own over the launcher default. Blank means unset, and
/// surrounding spaces never decide which checks apply.
pub(crate) fn effective_runner<'a>(
    server_runner: Option<&'a str>,
    default_runner: Option<&'a str>,
) -> Option<&'a str> {
    [server_runner, default_runner]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|runner| !runner.is_empty())
}

/// What a selection is, known before any of its files exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectedRunner {
    /// Pinned in the catalog: the launcher downloads and verifies it.
    Managed(&'static ArtifactDescriptor),
    /// The player's own Proton. It still needs the managed UMU, not the default Proton.
    ExternalProton,
    /// The player's own Wine. Nothing is downloaded for it.
    ExternalWine,
}

impl SelectedRunner {
    pub(crate) fn new(server_runner: Option<&str>, default_runner: Option<&str>) -> Self {
        let Some(path) = effective_runner(server_runner, default_runner).map(Path::new) else {
            let product = catalog_descriptor(MANAGED_RUNNER_ID).expect("product runner");
            return Self::Managed(product);
        };
        match managed_runner_for_path(path) {
            Some(descriptor) => Self::Managed(descriptor),
            None if is_proton_path(path) => Self::ExternalProton,
            None => Self::ExternalWine,
        }
    }

    pub(crate) fn uses_proton(self) -> bool {
        match self {
            Self::Managed(descriptor) => managed_proton_path_for_id(descriptor.id).is_some(),
            Self::ExternalProton => true,
            Self::ExternalWine => false,
        }
    }

    /// The managed Wine whose 32-bit half runs directly on the host. Proton brings its own
    /// libraries, and a player's Wine is not judged by its name.
    pub(crate) fn wine_needing_host_i386(self) -> Option<&'static ArtifactDescriptor> {
        match self {
            Self::Managed(descriptor)
                if !self.uses_proton()
                    && descriptor
                        .architectures
                        .contains(&ArtifactArchitecture::X86) =>
            {
                Some(descriptor)
            }
            _ => None,
        }
    }

    /// Managed files still missing or damaged. An external runner is judged when it is resolved.
    pub(crate) fn pending(self) -> bool {
        match self {
            Self::Managed(descriptor) if self.uses_proton() => {
                !managed_runtime_ready_for_id(descriptor.id)
            }
            Self::Managed(descriptor) => !artifact_ready(descriptor),
            Self::ExternalProton | Self::ExternalWine => false,
        }
    }

    /// Downloads whatever the selection needs. Callers check the host first (`environment`).
    pub(crate) async fn ensure(self, app: &AppHost) -> Result<(), String> {
        match self {
            Self::Managed(descriptor) if self.uses_proton() => {
                ensure_runtime_for_id(app, Some(descriptor.id)).await
            }
            // A direct Wine: never download UMU or Proton for it.
            Self::Managed(descriptor) => {
                let root = managed_runtime_dir();
                std::fs::create_dir_all(&root)
                    .map_err(|error| format!("No se pudo preparar el runtime Wine: {error}"))?;
                ensure_catalog_artifact(app, descriptor, 1, 38).await
            }
            Self::ExternalProton => ensure_runtime_for_id(app, None).await,
            Self::ExternalWine => Ok(()),
        }
    }
}

async fn ensure_runtime_for_id(app: &AppHost, id: Option<&str>) -> Result<(), String> {
    let runtime_dir = managed_runtime_dir();
    std::fs::create_dir_all(&runtime_dir).map_err(|error| {
        format!(
            "No se pudo crear el directorio del runtime {}: {error}",
            runtime_dir.display()
        )
    })?;
    ensure_catalog_artifact(app, catalog_descriptor(UMU_ID).unwrap(), 1, 5).await?;
    if let Some(id) = id {
        let descriptor = catalog_descriptor(id).expect("known Proton descriptor");
        ensure_catalog_artifact(app, descriptor, 6, 38).await?;
        emit_log(
            app,
            format!(
                "Runtime Ragnarok listo: {}",
                managed_runtime_dir().join(id).display()
            ),
        );
    }
    Ok(())
}

/// Instala DXVK sólo cuando un Wine legacy lo necesita. Los usuarios de Proton no descargan este
/// componente adicional porque Proton ya administra su propia versión.
pub async fn ensure_managed_dxvk(app: &AppHost) -> Result<(), String> {
    let runtime_dir = managed_runtime_dir();
    std::fs::create_dir_all(&runtime_dir).map_err(|error| {
        format!(
            "No se pudo crear el directorio del runtime {}: {error}",
            runtime_dir.display()
        )
    })?;
    ensure_catalog_artifact(app, catalog_descriptor(MANAGED_DXVK_ID).unwrap(), 40, 54).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn managed(id: &str) -> SelectedRunner {
        SelectedRunner::Managed(catalog_descriptor(id).unwrap())
    }

    #[test]
    fn legacy_wine_override_needs_no_default_proton() {
        let default = managed_proton_path();
        assert_eq!(
            SelectedRunner::new(
                Some("/portable/wine-7.16/bin/wine"),
                Some(default.to_str().unwrap())
            ),
            SelectedRunner::ExternalWine
        );
        assert_eq!(
            SelectedRunner::new(None, Some("/custom/bin/wine")),
            SelectedRunner::ExternalWine
        );
        assert_eq!(
            SelectedRunner::new(Some("  "), Some("/custom/bin/wine")),
            SelectedRunner::ExternalWine
        );
    }

    #[test]
    fn default_and_legacy_keep_separate_provisioning_identities() {
        let new = managed_proton_path();
        let old = managed_proton_path_for_id(LEGACY_MANAGED_RUNNER_ID).unwrap();
        assert_eq!(SelectedRunner::new(None, None), managed(MANAGED_RUNNER_ID));
        assert_eq!(
            SelectedRunner::new(None, Some(new.to_str().unwrap())),
            managed(MANAGED_RUNNER_ID)
        );
        assert_eq!(
            SelectedRunner::new(Some(old.to_str().unwrap()), Some(new.to_str().unwrap())),
            managed(LEGACY_MANAGED_RUNNER_ID)
        );
        assert_eq!(
            SelectedRunner::new(Some("/external/Proton/proton"), None),
            SelectedRunner::ExternalProton
        );
        assert!(managed_proton_path_for_id("unknown").is_none());
    }

    #[test]
    fn publication_never_migrates_a_preservation_runner_selection() {
        let local = managed_proton_path_for_id(LOCAL_MANAGED_RUNNER_ID).unwrap();
        assert_ne!(local, managed_proton_path());
        assert_eq!(
            managed_proton_id_for_path(&local),
            Some(LOCAL_MANAGED_RUNNER_ID)
        );
        assert_eq!(
            SelectedRunner::new(None, Some(local.to_str().unwrap())),
            managed(LOCAL_MANAGED_RUNNER_ID)
        );
        assert_eq!(
            SelectedRunner::new(
                Some(local.to_str().unwrap()),
                Some(managed_proton_path().to_str().unwrap())
            ),
            managed(LOCAL_MANAGED_RUNNER_ID)
        );
    }

    #[test]
    fn installer_release_keeps_the_previous_public_runner_selection() {
        let previous = managed_proton_path_for_id(PREVIOUS_MANAGED_RUNNER_ID).unwrap();
        let current = managed_proton_path();
        assert_ne!(previous, current);
        assert_eq!(
            managed_proton_id_for_path(&previous),
            Some(PREVIOUS_MANAGED_RUNNER_ID)
        );
        assert_eq!(
            SelectedRunner::new(None, Some(previous.to_str().unwrap())),
            managed(PREVIOUS_MANAGED_RUNNER_ID),
        );
        assert_eq!(
            SelectedRunner::new(
                Some(previous.to_str().unwrap()),
                Some(current.to_str().unwrap())
            ),
            managed(PREVIOUS_MANAGED_RUNNER_ID),
        );
        assert_eq!(
            SelectedRunner::new(
                Some(current.to_str().unwrap()),
                Some(previous.to_str().unwrap())
            ),
            managed(MANAGED_RUNNER_ID),
        );
    }

    #[test]
    fn managed_wine716_provisions_only_itself_and_respects_server_precedence() {
        let wine = managed_wine716_path();
        let proton = managed_proton_path();
        assert_eq!(
            SelectedRunner::new(Some(wine.to_str().unwrap()), Some(proton.to_str().unwrap())),
            managed(MANAGED_WINE716_ID)
        );
        assert_eq!(
            SelectedRunner::new(Some(proton.to_str().unwrap()), Some(wine.to_str().unwrap())),
            managed(MANAGED_RUNNER_ID)
        );
        assert_eq!(
            SelectedRunner::new(None, Some(wine.to_str().unwrap())),
            managed(MANAGED_WINE716_ID)
        );
        assert!(managed_proton_id_for_path(&wine).is_none());
        let portable = crate::utils::app_data_dir()
            .join("runners")
            .join(MANAGED_WINE716_ID)
            .join("bin/wine");
        assert!(managed_runner_for_path(&portable).is_none());
        assert_eq!(
            SelectedRunner::new(
                Some(portable.to_str().unwrap()),
                Some(proton.to_str().unwrap())
            ),
            SelectedRunner::ExternalWine
        );
    }

    #[test]
    fn every_catalog_runner_is_recognised_and_provisioned_as_itself() {
        let mut runners = 0;
        for descriptor in catalog() {
            let Some(path) = managed_runner_path(descriptor) else {
                continue;
            };
            runners += 1;
            let selected = SelectedRunner::new(path.to_str(), None);
            assert_eq!(selected, managed(descriptor.id));
            assert_eq!(selected.uses_proton(), path.ends_with("proton"));
            assert_eq!(
                managed_proton_id_for_path(&path),
                selected.uses_proton().then_some(descriptor.id)
            );
        }
        assert!(runners >= 5);
    }

    #[test]
    fn only_a_managed_wine_with_32_bit_binaries_asks_the_host_for_its_loader() {
        let wine = managed(MANAGED_WINE716_ID)
            .wine_needing_host_i386()
            .unwrap();
        assert_eq!(wine.version, "7.16");
        for selected in [
            managed(MANAGED_RUNNER_ID),
            SelectedRunner::ExternalProton,
            SelectedRunner::ExternalWine,
        ] {
            assert!(selected.wine_needing_host_i386().is_none());
        }
    }

    #[test]
    fn spaces_around_a_saved_path_do_not_change_what_it_is() {
        assert_eq!(
            SelectedRunner::new(Some(" /external/Proton/proton "), None),
            SelectedRunner::ExternalProton
        );
        let wine = format!("{} ", managed_wine716_path().display());
        assert_eq!(
            SelectedRunner::new(Some(&wine), None),
            managed(MANAGED_WINE716_ID)
        );
        assert_eq!(
            effective_runner(Some("  "), Some(" /global/wine ")),
            Some("/global/wine")
        );
        assert_eq!(
            effective_runner(Some("/server/wine"), Some("/global/wine")),
            Some("/server/wine")
        );
        assert_eq!(effective_runner(Some("  "), Some("")), None);
    }
}
