use std::fs::File;
use std::io::BufReader;
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use tar::{Archive, EntryType};
use xz2::read::XzDecoder;

use super::descriptor::{ArchiveLayout, ArtifactDescriptor};
use super::payload::payload_ready;

#[cfg(test)]
pub(crate) fn extract_archive(
    descriptor: &ArtifactDescriptor,
    archive_path: &Path,
    staging_dir: &Path,
) -> Result<(), String> {
    std::fs::create_dir(staging_dir)
        .map_err(|error| format!("No se pudo crear staging: {error}"))?;
    extract_created_archive(descriptor, archive_path, staging_dir)
}

/// The importer creates and owns this staging directory before arming its cleanup.
pub(crate) fn extract_created_archive(
    descriptor: &ArtifactDescriptor,
    archive_path: &Path,
    staging_dir: &Path,
) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|error| format!("No se pudo abrir {}: {error}", archive_path.display()))?;

    match descriptor.archive {
        ArchiveLayout::Tar { .. } => {
            extract_entries(Archive::new(BufReader::new(file)), staging_dir, descriptor)?;
        }
        ArchiveLayout::TarGz { .. } => {
            let decoder = GzDecoder::new(BufReader::new(file));
            extract_entries(Archive::new(decoder), staging_dir, descriptor)?;
        }
        ArchiveLayout::TarXz { .. } => {
            let decoder = XzDecoder::new(BufReader::new(file));
            extract_entries(Archive::new(decoder), staging_dir, descriptor)?;
        }
        ArchiveLayout::TarZst { .. } => {
            let decoder = zstd::stream::read::Decoder::new(BufReader::new(file))
                .map_err(|error| format!("No se pudo leer zstd de {}: {error}", descriptor.id))?;
            extract_entries(Archive::new(decoder), staging_dir, descriptor)?;
        }
    }

    reject_links_resolving_outside(staging_dir)
        .map_err(|error| format!("Archive de {} rechazado: {error}", descriptor.id))?;

    let extracted = staging_dir.join(descriptor.archive.archive_root());
    if !extracted.is_dir()
        || extracted
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return Err(format!(
            "El contenido extraído de {} está incompleto o no es válido",
            descriptor.id
        ));
    }
    if !payload_ready(descriptor, &extracted) {
        return Err(format!(
            "El contenido extraído de {} está incompleto o no es válido",
            descriptor.id
        ));
    }
    Ok(())
}

fn extract_entries(
    mut archive: Archive<impl Read>,
    staging_dir: &Path,
    descriptor: &ArtifactDescriptor,
) -> Result<(), String> {
    for entry in archive
        .entries()
        .map_err(|error| format!("No se pudo leer {}: {error}", descriptor.id))?
    {
        let mut entry =
            entry.map_err(|error| format!("Entrada inválida en {}: {error}", descriptor.id))?;
        let entry_path = entry
            .path()
            .map_err(|error| format!("Ruta inválida en {}: {error}", descriptor.id))?
            .into_owned();
        if !path_is_valid_utf8(&entry_path) {
            return Err(format!("Ruta no UTF-8 en el archive de {}", descriptor.id));
        }
        let normalized = normalize_relative_path(&entry_path)?;
        validate_entry_type(&entry, staging_dir, &normalized)?;
        entry
            .unpack_in(staging_dir)
            .map_err(|error| format!("No se pudo extraer {}: {error}", descriptor.id))?;
    }
    Ok(())
}

use std::io::Read;

fn path_is_valid_utf8(path: &Path) -> bool {
    path.to_str().is_some()
}

pub(crate) fn normalize_relative_path(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Err("ruta absoluta en archive".to_string());
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return Err("traversal fuera de staging".to_string());
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err("componente de ruta inválido".to_string());
            }
        }
    }
    Ok(out)
}

/// `validate_link_target` is lexical: it cannot see that an earlier entry made a path component a
/// symlink, so `l1 -> .` followed by `l2 -> l1/..` passes while `l2` physically names the parent
/// of staging. `unpack_in` already refuses to write through such a link; this sweep also refuses
/// to keep one, so no installed runtime contains a link that resolves outside its own tree.
fn reject_links_resolving_outside(staging_dir: &Path) -> Result<(), String> {
    let root = std::fs::canonicalize(staging_dir).map_err(|error| error.to_string())?;
    let mut pending = vec![staging_dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let file_type = entry.file_type().map_err(|error| error.to_string())?;
            let path = entry.path();
            if file_type.is_symlink() {
                // Dangling links resolve to nothing and cannot be followed out of staging.
                if let Ok(resolved) = std::fs::canonicalize(&path) {
                    if !resolved.starts_with(&root) {
                        return Err(format!(
                            "symlink {} resuelve fuera de staging",
                            path.strip_prefix(staging_dir).unwrap_or(&path).display()
                        ));
                    }
                }
            } else if file_type.is_dir() {
                pending.push(path);
            }
        }
    }
    Ok(())
}

fn validate_entry_type(
    entry: &tar::Entry<'_, impl Read>,
    staging_dir: &Path,
    normalized_path: &Path,
) -> Result<(), String> {
    let entry_type = entry.header().entry_type();
    match entry_type {
        EntryType::Symlink | EntryType::Link => {
            let link_name = entry
                .link_name()
                .map_err(|error| error.to_string())?
                .ok_or_else(|| "symlink sin destino".to_string())?;
            if !path_is_valid_utf8(&link_name) {
                return Err("symlink con destino no UTF-8".to_string());
            }
            validate_link_target(
                staging_dir,
                normalized_path,
                &link_name,
                entry_type == EntryType::Link,
            )?;
        }
        EntryType::Regular
        | EntryType::Directory
        | EntryType::GNULongName
        | EntryType::GNULongLink => {}
        EntryType::Fifo | EntryType::Char | EntryType::Block | EntryType::Continuous => {
            return Err(format!(
                "tipo de entrada no permitido en archive: {:?}",
                entry_type
            ));
        }
        _ => {}
    }
    Ok(())
}

fn validate_link_target(
    staging_dir: &Path,
    entry_path: &Path,
    link_name: &Path,
    archive_root_relative: bool,
) -> Result<(), String> {
    if link_name.is_absolute() {
        return Err("symlink absoluto en archive".to_string());
    }
    // A symlink target is relative to the directory containing the link, while
    // a tar hard-link target is relative to the archive root. Normalize only
    // after composing the symlink path so legitimate targets such as
    // `gamefixes-gog/foo.py -> ../gamefixes-steam/foo.py` are accepted without
    // permitting them to escape staging.
    let combined = if archive_root_relative {
        link_name.to_path_buf()
    } else {
        entry_path.parent().unwrap_or(Path::new("")).join(link_name)
    };
    let normalized = normalize_relative_path(&combined)?;
    let resolved = staging_dir.join(normalized);
    if !resolved.starts_with(staging_dir) {
        return Err("symlink fuera de staging".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::artifacts::descriptor::{
        catalog_descriptor, ArchiveLayout, ArtifactDescriptor, ArtifactKind, ArtifactSource,
        ExpectedDigest, PayloadValidatorId,
    };
    use crate::tools::artifacts::ArtifactArchitecture;
    use tar::Builder;

    fn test_descriptor(root: &'static str) -> ArtifactDescriptor {
        ArtifactDescriptor {
            id: "test-artifact",
            kind: ArtifactKind::Dxvk,
            version: "0",
            source: ArtifactSource::Https {
                url: "https://example.com/x.tar",
            },
            expected_size: 0,
            digest: ExpectedDigest::Sha256(
                "0000000000000000000000000000000000000000000000000000000000000000",
            ),
            archive: ArchiveLayout::Tar {
                archive_name: "x.tar",
                root,
            },
            platform: "linux-x86_64",
            architectures: &[ArtifactArchitecture::X86_64],
            recipe_revision: 1,
            payload: PayloadValidatorId::DxvkPrefixDlls,
        }
    }

    fn write_tar(path: &Path, add: impl Fn(&mut Builder<&mut Vec<u8>>)) {
        let mut buffer = Vec::new();
        let mut builder = Builder::new(&mut buffer);
        add(&mut builder);
        builder.finish().unwrap();
        drop(builder);
        std::fs::write(path, buffer).unwrap();
    }

    #[test]
    fn extract_rejects_parent_dir_and_absolute_paths() {
        assert!(normalize_relative_path(Path::new("foo/../../etc/passwd")).is_err());
        assert!(normalize_relative_path(Path::new("/etc/passwd")).is_err());
    }

    #[test]
    fn extract_rejects_symlink_escaping_staging() {
        let archive =
            std::env::temp_dir().join(format!("ro-launcher-tar-symlink-{}", std::process::id()));
        write_tar(&archive, |builder| {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(EntryType::Symlink);
            header.set_link_name("../../outside").unwrap();
            header.set_path("link").unwrap();
            header.set_size(0);
            header.set_cksum();
            builder.append(&header, &[] as &[u8]).unwrap();
        });
        let staging = archive.with_extension("staging");
        let descriptor = test_descriptor("ignored");
        assert!(extract_archive(&descriptor, &archive, &staging).is_err());
        let _ = std::fs::remove_file(archive);
        let _ = std::fs::remove_dir_all(staging);
    }

    #[test]
    fn extract_allows_relative_symlink_inside_staging() {
        let archive =
            std::env::temp_dir().join(format!("ro-launcher-tar-ok-symlink-{}", std::process::id()));
        let root = "umu";
        write_tar(&archive, |builder| {
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_entry_type(EntryType::Regular);
            header.set_path(format!("{root}/umu-run")).unwrap();
            header.set_mode(0o755);
            header.set_cksum();
            builder.append(&header, &b"x"[..]).unwrap();
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(EntryType::Symlink);
            header.set_link_name("umu-run").unwrap();
            header.set_path(format!("{root}/umu_run.py")).unwrap();
            header.set_size(0);
            header.set_cksum();
            builder.append(&header, &[] as &[u8]).unwrap();
        });
        let staging = archive.with_extension("staging");
        let descriptor = catalog_descriptor(crate::tools::artifacts::UMU_ID).unwrap();
        extract_archive(descriptor, &archive, &staging).unwrap();
        let _ = std::fs::remove_file(archive);
        let _ = std::fs::remove_dir_all(staging);
    }

    #[test]
    fn extract_allows_parent_symlink_that_stays_inside_staging() {
        let staging = std::env::temp_dir().join(format!(
            "ro-launcher-link-validation-{}",
            std::process::id()
        ));
        validate_link_target(
            &staging,
            Path::new("protonfixes/gamefixes-gog/fix.py"),
            Path::new("../gamefixes-steam/fix.py"),
            false,
        )
        .unwrap();
        assert!(validate_link_target(
            &staging,
            Path::new("protonfixes/fix.py"),
            Path::new("../../outside"),
            false,
        )
        .is_err());
    }

    #[test]
    fn extract_rejects_wrong_archive_root() {
        let archive =
            std::env::temp_dir().join(format!("ro-launcher-tar-wrong-root-{}", std::process::id()));
        write_tar(&archive, |builder| {
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_entry_type(EntryType::Regular);
            header.set_path("other-root/x").unwrap();
            header.set_cksum();
            builder.append(&header, &b"x"[..]).unwrap();
        });
        let staging = archive.with_extension("staging");
        let descriptor = catalog_descriptor(crate::tools::artifacts::UMU_ID).unwrap();
        assert!(extract_archive(descriptor, &archive, &staging).is_err());
        let _ = std::fs::remove_file(archive);
        let _ = std::fs::remove_dir_all(staging);
    }

    #[test]
    fn tar_zst_uses_the_same_traversal_and_link_guards() {
        let directory = std::env::temp_dir().join(format!(
            "ro-launcher-zstd-traversal-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let outside = directory.join("outside");
        std::fs::write(&outside, b"keep").unwrap();
        let mut descriptor = test_descriptor("fixture");
        descriptor.archive = ArchiveLayout::TarZst {
            archive_name: "test.tar.zst",
            root: "fixture",
        };
        for (index, (path, link)) in [
            ("../outside", None),
            ("/absolute", None),
            ("fixture/link", Some("../../outside")),
        ]
        .into_iter()
        .enumerate()
        {
            let archive = directory.join(format!("test-{index}.tar.zst"));
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o644);
            // Construct invalid paths directly, since tar::Builder rejects them before extraction.
            header.as_mut_bytes()[..path.len()].copy_from_slice(path.as_bytes());
            header.set_size(0);
            if let Some(link) = link {
                header.set_entry_type(EntryType::Symlink);
                header.set_link_name(link).unwrap();
            }
            header.set_cksum();
            let mut builder = Builder::new(Vec::new());
            builder.append(&header, &[] as &[u8]).unwrap();
            let bytes = zstd::stream::encode_all(&builder.into_inner().unwrap()[..], 1).unwrap();
            std::fs::write(&archive, bytes).unwrap();
            assert!(extract_archive(
                &descriptor,
                &archive,
                &directory.join(format!("staging-{index}"))
            )
            .is_err());
            assert_eq!(std::fs::read(&outside).unwrap(), b"keep");
        }
        std::fs::remove_dir_all(directory).unwrap();
    }
    /// Regression for the lexical link check: a chain of individually "inside" links must neither
    /// write outside staging (tar's unpack_in guard) nor survive as a link that resolves outside.
    #[test]
    fn extract_rejects_symlink_chain_resolving_outside_staging() {
        let parent =
            std::env::temp_dir().join(format!("ro-launcher-link-chain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(&parent).unwrap();
        let link = |builder: &mut Builder<&mut Vec<u8>>, path: &str, target: &str| {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(EntryType::Symlink);
            header.set_link_name(target).unwrap();
            header.set_path(path).unwrap();
            header.set_size(0);
            header.set_cksum();
            builder.append(&header, &[] as &[u8]).unwrap();
        };
        let write_through = parent.join("write-through.tar");
        write_tar(&write_through, |builder| {
            link(builder, "l1", ".");
            link(builder, "l2", "l1/..");
            let mut header = tar::Header::new_gnu();
            header.set_size(5);
            header.set_entry_type(EntryType::Regular);
            header.set_path("l2/escaped.txt").unwrap();
            header.set_cksum();
            builder.append(&header, &b"pwned"[..]).unwrap();
        });
        let link_only = parent.join("link-only.tar");
        write_tar(&link_only, |builder| {
            link(builder, "l1", ".");
            link(builder, "l2", "l1/..");
        });
        let descriptor = test_descriptor("ignored");
        for (archive, staging) in [
            (&write_through, parent.join("staging-a")),
            (&link_only, parent.join("staging-b")),
        ] {
            assert!(extract_archive(&descriptor, archive, &staging).is_err());
            assert!(!parent.join("escaped.txt").exists());
        }
        let error =
            extract_archive(&descriptor, &link_only, &parent.join("staging-c")).unwrap_err();
        assert!(error.contains("resuelve fuera de staging"), "{error}");
        std::fs::remove_dir_all(parent).unwrap();
    }
}
