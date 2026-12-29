//! What this process knows about the AppImage it came from.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ro_launcher_app::models::update::UpdateUnavailableReason;

/// The installed AppImage, only if this very program runs from its mounted contents. A variable
/// inherited from another AppImage must not get that one replaced.
pub fn appimage() -> Result<PathBuf, UpdateUnavailableReason> {
    let variable = |name| std::env::var_os(name).map(PathBuf::from);
    installed(
        variable("APPIMAGE"),
        variable("APPDIR"),
        std::env::current_exe().ok(),
    )
    .ok_or(UpdateUnavailableReason::NotPackaged)
}

fn installed(
    appimage: Option<PathBuf>,
    mounted: Option<PathBuf>,
    program: Option<PathBuf>,
) -> Option<PathBuf> {
    let mounted = std::fs::canonicalize(mounted?).ok()?;
    let program = std::fs::canonicalize(program?).ok()?;
    let appimage = appimage?;
    let ours = program.starts_with(mounted) && appimage.is_absolute() && appimage.is_file();
    ours.then_some(appimage)
}

/// `--import-runtime <package>`: brings in a runner without opening the window.
pub fn runtime_to_import(arguments: &[OsString]) -> Result<Option<&Path>, String> {
    match arguments {
        [option, path] if option == "--import-runtime" => {
            let path = Path::new(path);
            if path.is_absolute() {
                Ok(Some(path))
            } else {
                Err("La importación requiere una ruta absoluta".into())
            }
        }
        [option, ..] if option == "--import-runtime" => {
            Err("Uso: ro-launcher --import-runtime /ruta/absoluta/runtime.tar.zst".into())
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_appimage_this_program_runs_from_can_be_replaced() {
        let root = std::env::temp_dir().join(format!("ro-package-{}", uuid::Uuid::new_v4()));
        let (mounted, other) = (root.join("mounted"), root.join("other"));
        std::fs::create_dir_all(&mounted).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let (program, image) = (mounted.join("ro-launcher"), root.join("RO.AppImage"));
        std::fs::write(&program, "").unwrap();
        std::fs::write(&image, "").unwrap();
        let ask = |image: &Path, mounted: &Path| {
            installed(
                Some(image.into()),
                Some(mounted.into()),
                Some(program.clone()),
            )
        };
        assert_eq!(ask(&image, &mounted), Some(image.clone()));
        assert_eq!(ask(&image, &other), None);
        assert_eq!(ask(&root.join("gone.AppImage"), &mounted), None);
        assert_eq!(ask(Path::new("RO.AppImage"), &mounted), None);
        assert_eq!(installed(None, None, Some(program.clone())), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn importing_is_explicit_and_takes_one_absolute_path() {
        let ask = |arguments: &[&str]| {
            let arguments: Vec<_> = arguments.iter().map(OsString::from).collect();
            runtime_to_import(&arguments).map(|path| path.map(Path::to_path_buf))
        };
        assert_eq!(ask(&[]), Ok(None));
        assert_eq!(ask(&["--other"]), Ok(None));
        assert_eq!(
            ask(&["--import-runtime", "/tmp/My Runtime.tar.zst"]),
            Ok(Some("/tmp/My Runtime.tar.zst".into()))
        );
        assert!(ask(&["--import-runtime"]).is_err());
        assert!(ask(&["--import-runtime", "relative.zst"]).is_err());
        assert!(ask(&["--import-runtime", "/tmp/a.zst", "extra"]).is_err());
    }
}
