//! Read-only view of every environment on disk. It opens no runner, recovers nothing and never
//! follows a symlink: looking at what is stored must not change it.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::recovery::{
    backed_up_root_name, is_protected, read_backup_manifest, read_manifest, read_marker,
    ManagedPrefix, RootState,
};
use super::{
    isolated_prefix_root, prefix_path, PrefixLocation, PrefixScope, StoredPrefixManifest,
    COMMIT_PENDING_MARKER, LEGACY_PREFIX_MARKER, PREFIX_MARKER, PROVISIONING_MARKER,
    PROVISIONING_MARKER_TMP,
};
use crate::models::disk::DiskSize;

#[derive(Debug, Clone)]
pub(crate) enum StoredContent {
    Committed,
    Legacy,
    Backup,
    Unfinished,
    Unverified(String),
}

#[derive(Debug, Clone)]
pub(crate) struct StoredPrefix {
    pub(crate) path: PathBuf,
    /// The environment it is about: itself or, for a backup, the one it was taken from.
    pub(crate) root: PathBuf,
    pub(crate) scope: PrefixScope,
    pub(crate) server_id: Option<String>,
    pub(crate) manifest: Option<StoredPrefixManifest>,
    pub(crate) content: StoredContent,
    /// It carries the receipt of an installed game, or that could not be ruled out.
    pub(crate) protected: bool,
    pub(crate) modified: Option<SystemTime>,
}

/// Every environment under the managed directories. An empty folder is not one.
pub(crate) fn stored_prefixes() -> Result<Vec<StoredPrefix>, String> {
    let mut found = Vec::new();
    let shared = PathBuf::from(prefix_path());
    if holds_something(&shared) {
        found.push(inspect(shared, PrefixScope::Shared));
    }
    let directory = isolated_prefix_root();
    if directory.is_symlink() {
        // Nothing is ever prepared through a symlink, so what is behind is not the launcher's.
        found.push(unverified(
            directory,
            "la carpeta de entornos es un symlink",
        ));
        return Ok(found);
    }
    let failed = |error| {
        format!(
            "No se pudieron leer los entornos de {}: {error}",
            directory.display()
        )
    };
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(failed(error)),
    };
    for entry in entries {
        let path = entry.map_err(failed)?.path();
        if holds_something(&path) {
            found.push(inspect(path, PrefixScope::Isolated));
        }
    }
    Ok(found)
}

/// A folder with content, one that cannot be read, or a symlink. Loose files are not environments.
fn holds_something(path: &Path) -> bool {
    path.is_symlink()
        || path.symlink_metadata().is_ok_and(|meta| meta.is_dir())
            && fs::read_dir(path).map_or(true, |mut entries| entries.next().is_some())
}

fn unverified(path: PathBuf, reason: &str) -> StoredPrefix {
    StoredPrefix {
        root: path.clone(),
        scope: PrefixScope::Isolated,
        server_id: None,
        manifest: None,
        content: StoredContent::Unverified(reason.into()),
        protected: is_protected(&path).unwrap_or(true),
        modified: path
            .symlink_metadata()
            .and_then(|meta| meta.modified())
            .ok(),
        path,
    }
}

fn inspect(path: PathBuf, scope: PrefixScope) -> StoredPrefix {
    if path.is_symlink() {
        return unverified(path, "es un symlink");
    }
    let backup_of = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(backed_up_root_name)
        .map(|name| path.with_file_name(name));
    if let Some(root) = backup_of {
        let manifest = read_backup_manifest(&path);
        return StoredPrefix {
            root,
            scope,
            server_id: owner(manifest.as_ref()),
            manifest,
            content: StoredContent::Backup,
            ..unverified(path, "")
        };
    }
    let manifest = read_manifest(&path.join(PREFIX_MARKER));
    let marker = [PROVISIONING_MARKER, COMMIT_PENDING_MARKER]
        .iter()
        .find_map(|name| read_marker(&path.join(name)).ok());
    let server_id =
        owner(manifest.as_ref().ok()).or_else(|| marker.and_then(|marker| marker.server_id));
    let content = classify(&path, scope, server_id.clone(), manifest.as_ref().err());
    StoredPrefix {
        scope,
        server_id,
        manifest: manifest.ok(),
        content,
        ..unverified(path, "")
    }
}

fn owner(manifest: Option<&StoredPrefixManifest>) -> Option<String> {
    manifest?.server_id().map(str::to_string)
}

/// The same classification that recovery trusts.
fn classify(
    path: &Path,
    scope: PrefixScope,
    server_id: Option<String>,
    unreadable: Option<&String>,
) -> StoredContent {
    let present = |name: &str| path.join(name).symlink_metadata().is_ok();
    if scope == PrefixScope::Isolated && server_id.is_none() {
        // Without an owner there is no location to check it against.
        return if present(PREFIX_MARKER) {
            let reason = unreadable.map_or("el manifiesto no dice de qué servidor es", |why| why);
            StoredContent::Unverified(reason.into())
        } else if [
            PROVISIONING_MARKER,
            PROVISIONING_MARKER_TMP,
            COMMIT_PENDING_MARKER,
        ]
        .into_iter()
        .any(present)
        {
            StoredContent::Unfinished
        } else if present(LEGACY_PREFIX_MARKER) {
            StoredContent::Legacy
        } else {
            StoredContent::Unverified("no tiene manifiesto del launcher".into())
        };
    }
    let location = PrefixLocation {
        path: path.to_string_lossy().into_owned(),
        scope,
        managed: true,
        server_id,
    };
    match ManagedPrefix::new(&location, None).and_then(|prefix| prefix.classify_root()) {
        Ok(RootState::Committed { .. }) => StoredContent::Committed,
        Ok(RootState::LegacyValid) => StoredContent::Legacy,
        Ok(RootState::PendingMarker | RootState::Provisioning | RootState::CommitPending) => {
            StoredContent::Unfinished
        }
        Ok(RootState::Absent | RootState::Empty) => {
            StoredContent::Unverified("cambió mientras se revisaba".into())
        }
        Ok(RootState::Foreign(reason)) | Err(reason) => StoredContent::Unverified(reason),
    }
}

/// Adds up what several folders take without counting a file twice.
#[derive(Debug, Default)]
pub struct DiskMeter {
    /// Files with more than one name, the only ones that can show up again.
    counted: HashSet<(u64, u64)>,
}

impl DiskMeter {
    /// What a folder takes on disk. It stays on its filesystem and does not follow symlinks: every
    /// environment has one to `/`. `None` when it was cancelled.
    pub fn measure(&mut self, root: &Path, cancelled: impl Fn() -> bool) -> Option<DiskSize> {
        let mut size = DiskSize {
            bytes: 0,
            added: 0,
            complete: true,
        };
        let Ok(top) = root.symlink_metadata() else {
            size.complete = false;
            return Some(size);
        };
        let mut own = HashSet::new();
        let mut count = |meta: &fs::Metadata| {
            // Always in units of 512 bytes, whatever the filesystem uses.
            let bytes = meta.blocks() * 512;
            let shared = !meta.is_dir() && meta.nlink() > 1;
            let file = (meta.dev(), meta.ino());
            if !shared || own.insert(file) {
                size.bytes += bytes;
            }
            if !shared || self.counted.insert(file) {
                size.added += bytes;
            }
        };
        count(&top);
        let mut pending = Vec::from_iter(top.is_dir().then(|| root.to_path_buf()));
        let mut complete = true;
        // A game that is open creates and deletes files meanwhile: one that is gone takes nothing.
        let mut missed = |error: std::io::Error| complete &= error.kind() == ErrorKind::NotFound;
        while let Some(directory) = pending.pop() {
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) => {
                    missed(error);
                    continue;
                }
            };
            for entry in entries {
                if cancelled() {
                    return None;
                }
                // `DirEntry::metadata` does not follow symlinks.
                let entry = entry.and_then(|entry| Ok((entry.metadata()?, entry.path())));
                match entry {
                    Ok((meta, _)) if meta.dev() != top.dev() => {
                        missed(ErrorKind::CrossesDevices.into())
                    }
                    Ok((meta, path)) => {
                        count(&meta);
                        if meta.is_dir() {
                            pending.push(path);
                        }
                    }
                    Err(error) => missed(error),
                }
            }
        }
        size.complete = complete;
        Some(size)
    }
}

#[cfg(test)]
#[path = "inventory_tests.rs"]
mod tests;
