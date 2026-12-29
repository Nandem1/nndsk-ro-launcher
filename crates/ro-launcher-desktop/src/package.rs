//! What this process knows about the AppImage it came from.

use std::ffi::OsString;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use ro_launcher_app::models::update::UpdateUnavailableReason;

/// The installed AppImage this program was opened from.
pub struct Package {
    path: PathBuf,
    /// The file as it was then. A different one was put there by somebody else.
    opened: Identity,
}

type Identity = (u64, u64, u64, i64, i64);

impl Package {
    /// Read once, when the program starts.
    pub fn current() -> Option<Self> {
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        let path = installed(
            variable("APPIMAGE")?,
            &variable("APPDIR")?,
            &std::env::current_exe().ok()?,
            is_mount_point,
        )?;
        let opened = identity(&path)?;
        Some(Self { path, opened })
    }

    /// Where an update goes, while the file there is still the one that was opened.
    pub fn replaceable(&self) -> Result<PathBuf, UpdateUnavailableReason> {
        (identity(&self.path) == Some(self.opened))
            .then(|| self.path.clone())
            .ok_or(UpdateUnavailableReason::NotPackaged)
    }

    /// Where the installed version is. Checked while there is still a window to say it is not.
    pub fn next(&self) -> Result<PathBuf, String> {
        let ready = std::fs::metadata(&self.path)
            .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0);
        ready
            .then(|| self.path.clone())
            .ok_or_else(|| format!("La versión instalada ya no está en {}", self.path.display()))
    }
}

fn identity(path: &Path) -> Option<Identity> {
    let file = std::fs::metadata(path).ok().filter(|file| file.is_file())?;
    let (seconds, nanoseconds) = (file.mtime(), file.mtime_nsec());
    Some((file.dev(), file.ino(), file.len(), seconds, nanoseconds))
}

/// Both variables come from the AppImage runtime, but a program opened from another AppImage
/// inherits them too. They are ours only if this program sits in that mount, exactly where our
/// package puts it. An extracted AppImage is not a mount and does not update itself.
fn installed(
    appimage: PathBuf,
    mounted: &Path,
    program: &Path,
    is_mount: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let mounted = std::fs::canonicalize(mounted).ok()?;
    let program = std::fs::canonicalize(program).ok()?;
    let ours = program == mounted.join("usr/bin/ro-launcher")
        && is_mount(&mounted)
        && appimage.is_absolute()
        && appimage.is_file();
    ours.then_some(appimage)
}

fn is_mount_point(directory: &Path) -> bool {
    let device = |path: &Path| std::fs::metadata(path).ok().map(|found| found.dev());
    directory
        .parent()
        .is_some_and(|parent| device(directory) != device(parent))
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

    struct Fixture {
        root: PathBuf,
        mounted: PathBuf,
        program: PathBuf,
        image: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("ro-package-{}", uuid::Uuid::new_v4()));
            let mounted = root.join("mounted");
            let program = mounted.join("usr/bin/ro-launcher");
            let image = root.join("RO.AppImage");
            std::fs::create_dir_all(program.parent().unwrap()).unwrap();
            std::fs::write(&program, "").unwrap();
            std::fs::write(&image, "").unwrap();
            Self {
                root,
                mounted,
                program,
                image,
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn only_the_appimage_this_program_runs_from_can_be_replaced() {
        let f = Fixture::new();
        let ask = |image: &Path, mounted: &Path, mount: bool| {
            installed(image.into(), mounted, &f.program, |_| mount)
        };
        assert_eq!(ask(&f.image, &f.mounted, true), Some(f.image.clone()));
        // Another AppImage, one that holds us somewhere else, an extracted one, a missing file.
        assert_eq!(ask(&f.image, &f.root.join("other"), true), None);
        assert_eq!(ask(&f.image, &f.root, true), None);
        assert_eq!(ask(&f.image, Path::new("/"), true), None);
        assert_eq!(ask(&f.image, &f.mounted, false), None);
        assert_eq!(ask(&f.root.join("gone"), &f.mounted, true), None);
        assert_eq!(ask(Path::new("RO.AppImage"), &f.mounted, true), None);
        assert!(!is_mount_point(&f.mounted));
        assert!(is_mount_point(Path::new("/proc")));
    }

    #[test]
    fn a_file_somebody_else_put_there_is_not_replaced() {
        let f = Fixture::new();
        let package = Package {
            path: f.image.clone(),
            opened: identity(&f.image).unwrap(),
        };
        assert_eq!(package.replaceable(), Ok(f.image.clone()));
        assert!(package.next().is_err(), "not executable");
        std::fs::remove_file(&f.image).unwrap();
        assert!(package.replaceable().is_err());
        std::fs::write(&f.image, "newer").unwrap();
        std::fs::set_permissions(&f.image, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(package.replaceable().is_err());
        assert_eq!(package.next(), Ok(f.image.clone()));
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
