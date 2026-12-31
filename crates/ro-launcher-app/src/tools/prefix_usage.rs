//! Whose each stored environment is, and whether its server still uses it.
//!
//! No runner is started to find out: they may be old, foreign or gone. What cannot be told without
//! running one is reported as such, never as unused.

use std::path::Path;

use crate::models::disk::{EnvironmentUse, StoredEnvironment};
use crate::models::installation::InstallationDraft;
use crate::models::server::ServerConfig;
use crate::tools::prefix_store::{
    ensure_rebuild_keeps_others, isolated_prefix_path, isolated_prefix_path_for_runner,
    pending_v3_transactions, transaction_gate, KeptGame, PrefixLocation, PrefixScope,
    StoredContent, StoredPrefix, StoredPrefixManifest, PREFIX_SCHEMA_VERSION,
};
use crate::tools::runners::{
    discover_runners, managed_proton_path_for_id, managed_runner_for_path, SelectedRunner,
};
use crate::tools::runtime::{
    resolve_prefix_binding_for_managed_descriptor_id, PrefixIdentityStatus,
};

/// What the player has configured, against which the disk is compared.
pub(crate) struct Configured<'a> {
    pub(crate) servers: &'a [ServerConfig],
    pub(crate) drafts: &'a [InstallationDraft],
    pub(crate) games: &'a [KeptGame],
    pub(crate) default_runner: &'a str,
}

pub(crate) fn describe(stored: &[StoredPrefix], now: &Configured) -> Vec<StoredEnvironment> {
    let mut found: Vec<_> = stored
        .iter()
        .map(|prefix| {
            let path = prefix.path.to_string_lossy().into_owned();
            let draft = now.drafts.iter().find(|draft| {
                prefix.server_id.as_deref() == Some(draft.server_id.as_str())
                    || draft
                        .binding
                        .as_ref()
                        .is_some_and(|binding| Path::new(&binding.prefix_path) == prefix.path)
            });
            let server = now
                .servers
                .iter()
                .find(|server| prefix.server_id.as_ref() == Some(&server.id));
            let usage = match &prefix.content {
                StoredContent::Unverified(reason) => EnvironmentUse::Unverified(reason.clone()),
                StoredContent::Backup => EnvironmentUse::Backup,
                StoredContent::Unfinished => EnvironmentUse::Unfinished,
                _ if prefix.scope == PrefixScope::Shared => EnvironmentUse::Shared,
                StoredContent::Legacy => EnvironmentUse::Legacy,
                StoredContent::Committed => match (server, draft, &prefix.manifest) {
                    (Some(server), _, Some(manifest)) => {
                        usage_by(server, prefix, manifest, stored, now.default_runner)
                    }
                    (None, Some(_), _) => EnvironmentUse::Installation,
                    _ => EnvironmentUse::Orphan,
                },
            };
            StoredEnvironment {
                owner: server
                    .map(|server| server.name.clone())
                    .or_else(|| draft.map(|draft| draft.name.clone())),
                runner: prefix.manifest.as_ref().and_then(runner_name),
                usage,
                holds_game: prefix.protected || has_game_inside(prefix, now.games),
                modified: prefix
                    .modified
                    .map(|time| chrono::DateTime::<chrono::Local>::from(time).date_naive()),
                path,
            }
        })
        .collect();
    // The order of a server's environments must not depend on how the disk lists them.
    found.sort_by_cached_key(|one| {
        let owner = one.owner.as_ref().map(|name| name.to_lowercase());
        (owner.is_none(), owner, rank(&one.usage), one.path.clone())
    });
    found
}

fn rank(usage: &EnvironmentUse) -> u8 {
    match usage {
        EnvironmentUse::Current => 0,
        EnvironmentUse::MaybeCurrent => 1,
        EnvironmentUse::Installation => 2,
        EnvironmentUse::Previous => 3,
        EnvironmentUse::Orphan => 4,
        EnvironmentUse::Shared => 5,
        EnvironmentUse::Legacy => 6,
        EnvironmentUse::Backup => 7,
        EnvironmentUse::Unfinished => 8,
        EnvironmentUse::Unverified(_) => 9,
    }
}

/// Whether `server` would open with this environment. `Previous` needs proof that it would not.
fn usage_by(
    server: &ServerConfig,
    prefix: &StoredPrefix,
    manifest: &StoredPrefixManifest,
    stored: &[StoredPrefix],
    default_runner: &str,
) -> EnvironmentUse {
    if unsettled(server, stored) {
        return EnvironmentUse::Unverified(
            "este servidor tiene una preparación sin terminar".into(),
        );
    }
    let path = prefix.path.to_string_lossy();
    // A v2 folder is named after its runner, or only after its server in the first versions. Its
    // manifest has to agree.
    if manifest.schema_version() == PREFIX_SCHEMA_VERSION
        && path != isolated_prefix_path_for_runner(&server.id, manifest.runner_path())
        && path != isolated_prefix_path(&server.id)
    {
        return EnvironmentUse::Unverified(
            "su carpeta no corresponde al runner que dice su manifiesto".into(),
        );
    }
    let selected = SelectedRunner::new(server.runner.as_deref(), Some(default_runner));
    let made_by_proton = match manifest.runner_kind() {
        "proton" => true,
        "wine" => false,
        _ => {
            return EnvironmentUse::Unverified("no registra qué runner lo creó".into());
        }
    };
    // The kind of runner is part of the identity of an environment: one kind never opens the
    // other's.
    if made_by_proton != selected.uses_proton() {
        return EnvironmentUse::Previous;
    }
    match selected {
        // Its identity is pinned in the catalog, so it is known without running it.
        SelectedRunner::Managed(descriptor)
            if managed_proton_path_for_id(descriptor.id).is_some() =>
        {
            match resolve_prefix_binding_for_managed_descriptor_id(Some(server), descriptor.id) {
                Ok(binding) if binding.status == PrefixIdentityStatus::Incompatible => {
                    EnvironmentUse::Unverified(
                        "el entorno que usa este servidor contradice su identidad".into(),
                    )
                }
                Ok(binding) if binding.location.path == path => EnvironmentUse::Current,
                Ok(_) => EnvironmentUse::Previous,
                Err(reason) => EnvironmentUse::Unverified(reason),
            }
        }
        _ => EnvironmentUse::MaybeCurrent,
    }
}

/// An interrupted preparation or rebuild may still bring back another environment of this server.
fn unsettled(server: &ServerConfig, stored: &[StoredPrefix]) -> bool {
    pending_v3_transactions(&server.id).map_or(true, |pending| !pending.is_empty())
        || stored
            .iter()
            .filter(|prefix| prefix.server_id.as_ref() == Some(&server.id))
            .any(|prefix| transaction_gate(&server.id, &prefix.root).blocks_resolution())
}

fn has_game_inside(prefix: &StoredPrefix, games: &[KeptGame]) -> bool {
    let location = PrefixLocation {
        path: prefix.path.to_string_lossy().into_owned(),
        scope: prefix.scope,
        managed: true,
        server_id: prefix.server_id.clone(),
    };
    ensure_rebuild_keeps_others(&location, games).is_err()
}

fn runner_name(manifest: &StoredPrefixManifest) -> Option<String> {
    let path = manifest.runner_path();
    if manifest.runner_kind() == "unknown" || path.is_empty() {
        return None;
    }
    let offered = discover_runners().ok().and_then(|runners| {
        let runner = runners.into_iter().find(|runner| runner.path == path)?;
        Some(runner.name)
    });
    let managed = || managed_runner_for_path(Path::new(path)).map(|own| own.id.to_string());
    Some(offered.or_else(managed).unwrap_or_else(|| path.into()))
}

#[cfg(test)]
#[path = "prefix_usage_tests.rs"]
mod tests;
