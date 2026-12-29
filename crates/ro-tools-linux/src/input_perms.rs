use std::fs::{self, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const INPUT_GROUP: &str = "input";
const JOIN_GROUP: &str =
    "En una terminal ejecuta: sudo usermod -aG input $USER. Luego cierra sesión y vuelve a entrar.";
const ALREADY_IN_GROUP: &str = "Ya estás en el grupo input: cierra sesión y vuelve a entrar. Si sigue igual, tu sistema no le da ese acceso al grupo.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputPermStatus {
    pub ok: bool,
    pub warning: Option<String>,
}

/// Whether the combat tools can press keys and see the ones the player holds.
pub fn detect_uinput_permissions() -> InputPermStatus {
    let uinput = uinput_writable();
    let evdev = evdev_accessible();
    if uinput && evdev {
        return InputPermStatus {
            ok: true,
            warning: None,
        };
    }

    let mut missing = Vec::new();
    if !uinput {
        missing.push("/dev/uinput no es escribible");
    }
    if !evdev {
        missing.push("/dev/input/event* no es legible");
    }
    InputPermStatus {
        ok: false,
        warning: Some(format!(
            "{} ({}).",
            advice(is_member_of_group(INPUT_GROUP)),
            missing.join("; ")
        )),
    }
}

/// Joining the group again helps nobody who is already in it.
fn advice(in_group: bool) -> &'static str {
    if in_group {
        ALREADY_IN_GROUP
    } else {
        JOIN_GROUP
    }
}

fn current_username() -> Option<String> {
    std::env::var("USER")
        .ok()
        .or_else(|| std::env::var("LOGNAME").ok())
        .filter(|name| !name.is_empty())
}

fn is_member_of_group(group_name: &str) -> bool {
    let Ok(content) = fs::read_to_string("/etc/group") else {
        return false;
    };
    let Some(username) = current_username() else {
        return false;
    };
    let primary_gid = unsafe { libc::getgid() };

    for line in content.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() < 4 || parts[0] != group_name {
            continue;
        }

        if parts[2].parse::<u32>().ok() == Some(primary_gid) {
            return true;
        }

        return parts[3]
            .split(',')
            .any(|member| !member.is_empty() && member == username);
    }

    false
}

fn uinput_writable() -> bool {
    OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/uinput")
        .is_ok()
}

fn evdev_accessible() -> bool {
    let input_dir = Path::new("/dev/input");
    let Ok(entries) = fs::read_dir(input_dir) else {
        return false;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("event") {
            continue;
        }
        if OpenOptions::new().read(true).open(&path).is_ok() {
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn someone_already_in_the_group_is_not_told_to_join_it() {
        assert!(super::advice(false).contains("usermod -aG input"));
        assert!(!super::advice(true).contains("usermod"));
    }

    #[test]
    fn parses_group_membership_from_content() {
        assert!(group_membership_from_content(
            "input:x:995:alice,bob",
            "input",
            "alice",
            1000
        ));
        assert!(!group_membership_from_content(
            "input:x:995:alice,bob",
            "input",
            "carol",
            1000
        ));
        assert!(group_membership_from_content(
            "input:x:995:alice",
            "input",
            "carol",
            995
        ));
    }

    fn group_membership_from_content(
        content: &str,
        group_name: &str,
        username: &str,
        primary_gid: u32,
    ) -> bool {
        for line in content.lines() {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() < 4 || parts[0] != group_name {
                continue;
            }
            if parts[2].parse::<u32>().ok() == Some(primary_gid) {
                return true;
            }
            return parts[3].split(',').any(|member| member == username);
        }
        false
    }
}
