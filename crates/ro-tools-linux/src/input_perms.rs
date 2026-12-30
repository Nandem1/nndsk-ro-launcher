//! Whether this session may use the devices behind the combat tools, and what would grant it.
//!
//! Two unrelated permissions are involved. Keyboards usually belong to a group (`input`), while
//! `/dev/uinput` usually belongs to root and is granted by a udev rule. The devices themselves are
//! asked, because being in a group proves neither.

use std::ffi::{CStr, CString};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use ro_tools_core::spammer::keys::SPAMMER_KEY_LABELS;

use crate::keyboard::{is_excluded_name, key_label_to_keycode};

const UINPUT: &str = "/dev/uinput";
const RULE_PATH: &str = "/etc/udev/rules.d/60-ro-launcher-uinput.rules";
/// The rule Steam ships for its controllers: only whoever is sitting at the computer gets access.
const RULE: &str =
    r#"KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput""#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputAccess {
    /// Every combat tool presses keys.
    pub can_press: bool,
    /// The Spammer also has to see the key the player holds. A computer without a keyboard right
    /// now lacks no permission.
    pub can_see_keyboard: bool,
    /// What gives the missing access. `None` when nothing is missing.
    pub step: Option<InputStep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputStep {
    Run {
        commands: Vec<String>,
        /// Otherwise signing in again is enough.
        restart: bool,
        /// Any program of this user will be able to read the keyboard.
        exposes_keyboard: bool,
    },
    SignInAgain,
    Restart,
    /// Nothing known would grant it here. Carries what the system answered.
    Unsupported(String),
}

impl InputAccess {
    pub const GRANTED: Self = Self {
        can_press: true,
        can_see_keyboard: true,
        step: None,
    };
}

pub fn detect_input_access() -> InputAccess {
    let sees = |path: &Path| OpenOptions::new().read(true).open(path).map(drop);
    decide(
        obstacle(Path::new(UINPUT), 0o060, open_uinput()),
        keyboard_obstacle(Path::new("/sys/class/input"), Path::new("/dev/input"), sees),
        Path::new(RULE_PATH).exists(),
    )
}

/// What stands between this session and a device.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Obstacle {
    error: String,
    kind: ObstacleKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ObstacleKind {
    /// Its group may use it and this user is not in it.
    Join(String),
    /// The user is in the group, but this session started before that.
    Stale,
    /// No group would help.
    Closed,
    /// The device is not there or fails for another reason.
    Broken,
}

fn decide(uinput: Option<Obstacle>, keyboard: Option<Obstacle>, rule_present: bool) -> InputAccess {
    let (can_press, can_see_keyboard) = (uinput.is_none(), keyboard.is_none());
    let kind = |obstacle: &Option<Obstacle>| obstacle.as_ref().map(|found| found.kind.clone());
    let (press, see) = (kind(&uinput), kind(&keyboard));
    let mut groups: Vec<String> = Vec::new();
    for found in [&press, &see].into_iter().flatten() {
        if let ObstacleKind::Join(group) = found {
            if !groups.contains(group) {
                groups.push(group.clone());
            }
        }
    }
    let exposes_keyboard =
        matches!(see, Some(ObstacleKind::Join(_))) || groups.iter().any(|group| group == "input");
    let closed = press == Some(ObstacleKind::Closed);
    let mut commands = Vec::new();
    if !groups.is_empty() {
        commands.push(format!("sudo usermod -aG {} \"$USER\"", groups.join(",")));
    }
    if closed && !rule_present {
        commands.push(format!("echo '{RULE}' | sudo tee {RULE_PATH}"));
    }
    let step = if can_press && can_see_keyboard {
        None
    } else if press == Some(ObstacleKind::Broken) {
        // Without it no tool works, whatever happens to the keyboard.
        uinput.map(|found| InputStep::Unsupported(found.error))
    } else if !commands.is_empty() {
        Some(InputStep::Run {
            commands,
            restart: closed,
            exposes_keyboard,
        })
    } else if closed {
        Some(InputStep::Restart)
    } else if [&press, &see].contains(&&Some(ObstacleKind::Stale)) {
        Some(InputStep::SignInAgain)
    } else {
        keyboard.map(|found| InputStep::Unsupported(found.error))
    };
    InputAccess {
        can_press,
        can_see_keyboard,
        step,
    }
}

/// Reading and writing, like the virtual keyboard the tools create.
fn open_uinput() -> io::Result<()> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(UINPUT)
        .map(drop)
}

/// `needs` are the permission bits a group must have on the device to be worth joining.
fn obstacle(path: &Path, needs: u32, opened: io::Result<()>) -> Option<Obstacle> {
    let error = opened.err()?;
    let kind = match fs::metadata(path) {
        Ok(device) if error.kind() == io::ErrorKind::PermissionDenied => {
            let gid = device.gid();
            // Nobody should be told to join root's group.
            let helps = gid != 0 && device.mode() & needs == needs;
            match group_name(gid).filter(|_| helps) {
                None => ObstacleKind::Closed,
                Some(_) if session_groups().contains(&gid) => ObstacleKind::Closed,
                Some(_) if account_groups().contains(&gid) => ObstacleKind::Stale,
                Some(group) => ObstacleKind::Join(group),
            }
        }
        _ => ObstacleKind::Broken,
    };
    Some(Obstacle {
        error: format!("{}: {error}", path.display()),
        kind,
    })
}

/// The kernel says which devices are keyboards to anyone, so a readable gamepad does not pass for
/// one. One readable keyboard is enough, as it is for the Spammer.
fn keyboard_obstacle(
    sys: &Path,
    dev: &Path,
    open: impl Fn(&Path) -> io::Result<()>,
) -> Option<Obstacle> {
    let mut first = None;
    for entry in fs::read_dir(sys).ok()?.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("event") || !is_keyboard(&entry.path()) {
            continue;
        }
        let node = dev.join(&name);
        match obstacle(&node, 0o040, open(&node)) {
            None => return None,
            found => first = first.or(found),
        }
    }
    first
}

/// The same devices `ro-inputd` accepts.
fn is_keyboard(event: &Path) -> bool {
    let read = |file: &str| fs::read_to_string(event.join("device").join(file));
    let empty =
        |file: &str| read(file).is_ok_and(|bits| bits.trim().chars().all(|c| c == '0' || c == ' '));
    let (Ok(name), Ok(keys)) = (read("name"), read("capabilities/key")) else {
        return false;
    };
    !is_excluded_name(name.trim())
        && empty("capabilities/rel")
        && empty("capabilities/abs")
        && SPAMMER_KEY_LABELS
            .iter()
            .filter_map(|label| key_label_to_keycode(label))
            .any(|key| has_bit(&keys, usize::from(key.code())))
}

/// Kernel bitmaps are hexadecimal words, the highest first.
fn has_bit(bitmap: &str, bit: usize) -> bool {
    const WORD: usize = usize::BITS as usize;
    bitmap
        .split_whitespace()
        .rev()
        .nth(bit / WORD)
        .and_then(|word| usize::from_str_radix(word, 16).ok())
        .is_some_and(|word| word >> (bit % WORD) & 1 == 1)
}

fn group_name(gid: libc::gid_t) -> Option<String> {
    let mut buffer = vec![0; 64 * 1024];
    let mut entry: libc::group = unsafe { std::mem::zeroed() };
    let mut found = std::ptr::null_mut();
    // SAFETY: every pointer outlives the call and the length is the buffer's own.
    unsafe {
        libc::getgrgid_r(
            gid,
            &mut entry,
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut found,
        );
    }
    // SAFETY: a found entry has a name inside `buffer`, still alive here.
    (!found.is_null()).then(|| {
        unsafe { CStr::from_ptr(entry.gr_name) }
            .to_string_lossy()
            .into()
    })
}

/// The groups this process really has.
fn session_groups() -> Vec<libc::gid_t> {
    // SAFETY: with length 0 it only counts; then the length is the vector's own.
    unsafe {
        let count = libc::getgroups(0, std::ptr::null_mut()).max(0);
        let mut groups = vec![0; count as usize];
        let read = libc::getgroups(count, groups.as_mut_ptr()).max(0);
        groups.truncate(read as usize);
        groups.push(libc::getegid());
        groups
    }
}

/// The groups the user gets on signing in.
fn account_groups() -> Vec<libc::gid_t> {
    let mut buffer = vec![0; 64 * 1024];
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found = std::ptr::null_mut();
    // SAFETY: every pointer outlives the call and the length is the buffer's own.
    unsafe {
        let uid = libc::geteuid();
        libc::getpwuid_r(
            uid,
            &mut entry,
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut found,
        );
    }
    if found.is_null() {
        return Vec::new();
    }
    // SAFETY: a found entry has a name inside `buffer`, still alive here.
    let name = CString::from(unsafe { CStr::from_ptr(entry.pw_name) });
    let mut count: libc::c_int = 1024;
    let mut groups = vec![0; count as usize];
    // SAFETY: `count` is the vector's length and comes back as how many were written, or needed.
    let read =
        unsafe { libc::getgrouplist(name.as_ptr(), entry.pw_gid, groups.as_mut_ptr(), &mut count) };
    groups.truncate(if read < 0 {
        groups.len()
    } else {
        count as usize
    });
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(kind: ObstacleKind) -> Option<Obstacle> {
        Some(Obstacle {
            error: "negado".into(),
            kind,
        })
    }

    fn join(group: &str) -> Option<Obstacle> {
        found(ObstacleKind::Join(group.into()))
    }

    fn commands(access: &InputAccess) -> &[String] {
        match &access.step {
            Some(InputStep::Run { commands, .. }) => commands,
            _ => &[],
        }
    }

    #[test]
    fn nothing_missing_asks_for_nothing() {
        assert_eq!(decide(None, None, false), InputAccess::GRANTED);
    }

    #[test]
    fn joining_a_group_is_only_suggested_where_it_opens_the_device() {
        // Usual without Steam: the group opens the keyboard, but not the virtual one.
        let both = decide(found(ObstacleKind::Closed), join("input"), false);
        assert_eq!(commands(&both).len(), 2);
        assert!(commands(&both)[0].contains("usermod -aG input "));
        assert!(commands(&both)[1].contains(RULE_PATH));

        let virtual_only = decide(found(ObstacleKind::Closed), None, false);
        assert!(!commands(&virtual_only)[0].contains("usermod"));
        assert_eq!(
            virtual_only.step,
            Some(InputStep::Run {
                commands: commands(&virtual_only).to_vec(),
                restart: true,
                exposes_keyboard: false,
            })
        );

        let keyboard_only = decide(None, join("input"), false);
        assert!(keyboard_only.can_press && !keyboard_only.can_see_keyboard);
        assert_eq!(
            keyboard_only.step,
            Some(InputStep::Run {
                commands: vec!["sudo usermod -aG input \"$USER\"".into()],
                restart: false,
                exposes_keyboard: true,
            })
        );
        assert_eq!(
            commands(&decide(join("input"), join("input"), false)).len(),
            1
        );
    }

    #[test]
    fn what_was_already_done_is_not_asked_again() {
        let stale = found(ObstacleKind::Stale);
        assert_eq!(
            decide(None, stale.clone(), false).step,
            Some(InputStep::SignInAgain)
        );
        let closed = found(ObstacleKind::Closed);
        assert_eq!(decide(closed, stale, true).step, Some(InputStep::Restart));
    }

    #[test]
    fn an_absent_device_is_not_a_permission_to_grant() {
        let access = decide(found(ObstacleKind::Broken), join("input"), false);
        assert_eq!(access.step, Some(InputStep::Unsupported("negado".into())));
        let missing = Path::new("/dev/no-existe");
        let error = || Err(io::ErrorKind::NotFound.into());
        assert_eq!(
            obstacle(missing, 0o060, error()).unwrap().kind,
            ObstacleKind::Broken
        );
    }

    #[test]
    fn only_a_keyboard_counts_as_a_keyboard() {
        let root = std::env::temp_dir().join(format!("ro-input-{}", std::process::id()));
        let device = |event: &str, name: &str, keys: &str, abs: &str| {
            let dir = root.join(event).join("device/capabilities");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("../name"), name).unwrap();
            fs::write(dir.join("key"), keys).unwrap();
            fs::write(dir.join("rel"), "0\n").unwrap();
            fs::write(dir.join("abs"), abs).unwrap();
        };
        let letters = "1000000000007 ff800000000007ff febeffdff3cfffff fffffffffffffffe\n";
        device("event0", "Power Button\n", "8000 10000000000000 0\n", "0\n");
        device("event1", "Gamepad\n", letters, "3003f\n");
        let check = |readable: &str| {
            let readable = readable.to_string();
            keyboard_obstacle(&root, &root, move |node| {
                if node.ends_with(&readable) {
                    Ok(())
                } else {
                    Err(io::ErrorKind::PermissionDenied.into())
                }
            })
        };
        let without_keyboard = check("event1");
        device("event2", "USB Keyboard\n", letters, "0\n");
        let (gamepad_readable, keyboard_readable) = (check("event1"), check("event2"));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(without_keyboard, None);
        assert!(gamepad_readable.is_some());
        assert_eq!(keyboard_readable, None);
    }
}
