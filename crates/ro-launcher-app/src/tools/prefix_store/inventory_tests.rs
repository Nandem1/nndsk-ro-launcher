use super::*;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::sync::atomic::{AtomicU64, Ordering};

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "ro-launcher-disk-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, bytes: usize) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![1; bytes]).unwrap();
        fs::File::open(&path).unwrap().sync_all().unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const MB: usize = 1 << 20;

fn measure(meter: &mut DiskMeter, path: &Path) -> DiskSize {
    meter.measure(path, || false).unwrap()
}

/// Folders take some space of their own, so sizes are compared by how many megabytes they hold.
fn megabytes(bytes: u64) -> u64 {
    bytes / MB as u64
}

#[test]
fn a_file_with_two_names_counts_once() {
    let folder = Folder::new();
    let one = folder.file("a/one", MB);
    fs::hard_link(&one, folder.0.join("a/again")).unwrap();
    fs::create_dir_all(folder.0.join("b")).unwrap();
    fs::hard_link(&one, folder.0.join("b/one")).unwrap();
    let mut meter = DiskMeter::default();
    let first = measure(&mut meter, &folder.0.join("a"));
    assert_eq!((megabytes(first.bytes), megabytes(first.added)), (1, 1));
    // The second folder takes as much on its own, but adds nothing to the total.
    let second = measure(&mut meter, &folder.0.join("b"));
    assert_eq!((megabytes(second.bytes), megabytes(second.added)), (1, 0));
    assert!(first.complete && second.complete);
}

#[test]
fn what_is_behind_a_symlink_does_not_count() {
    let folder = Folder::new();
    folder.file("outside/big", 8 * MB);
    folder.file("prefix/small", MB);
    fs::create_dir_all(folder.0.join("prefix/dosdevices")).unwrap();
    symlink("/", folder.0.join("prefix/dosdevices/z:")).unwrap();
    symlink(folder.0.join("outside"), folder.0.join("prefix/home")).unwrap();
    symlink(folder.0.join("prefix"), folder.0.join("prefix/loop")).unwrap();
    let size = measure(&mut DiskMeter::default(), &folder.0.join("prefix"));
    assert_eq!(megabytes(size.bytes), 1);
    assert!(size.complete);
}

#[test]
fn a_file_with_holes_counts_what_it_takes() {
    let folder = Folder::new();
    let sparse = fs::File::create(folder.0.join("sparse")).unwrap();
    sparse.set_len(64 * MB as u64).unwrap();
    let size = measure(&mut DiskMeter::default(), &folder.0);
    assert_eq!(megabytes(size.bytes), 0);
}

#[test]
fn what_cannot_be_read_makes_the_size_incomplete() {
    let folder = Folder::new();
    folder.file("closed/big", MB);
    let closed = folder.0.join("closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads everything, so there is nothing to see there.
    let readable = fs::read_dir(&closed).is_ok();
    let size = measure(&mut DiskMeter::default(), &folder.0);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(size.complete, readable);
    assert!(!measure(&mut DiskMeter::default(), &folder.0.join("gone")).complete);
}

#[test]
fn a_cancelled_measure_says_nothing() {
    let folder = Folder::new();
    folder.file("one", MB);
    assert_eq!(DiskMeter::default().measure(&folder.0, || true), None);
}

#[test]
fn only_the_names_the_launcher_gives_are_backups() {
    for (name, root) in [
        (".abc-v3-01.reset-backup", Some("abc-v3-01")),
        (".abc.reset-backup-12-345", Some("abc")),
        (".abc.reset-backup-12", None),
        (".abc.reset-backup-x-1", None),
        (".abc.reset-backups", None),
        ("..reset-backup", None),
        ("abc.reset-backup", None),
        ("abc", None),
    ] {
        assert_eq!(backed_up_root_name(name), root, "{name}");
    }
}
