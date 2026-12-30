//! The log is copied to be shown to someone else, and its paths say who is asking.

use std::env;

/// The text without the home folder or the name of the user.
pub fn without_owner(text: &str) -> String {
    let home = env::var("HOME").unwrap_or_default();
    let user = env::var("USER").unwrap_or_default();
    hide(text, &home, &user)
}

fn hide(text: &str, home: &str, user: &str) -> String {
    let home = home.trim_end_matches('/');
    let mut text = text.to_string();
    if !home.is_empty() {
        text = replace_whole(&text, home, "~");
    }
    // Also in other places: `/run/media/<user>`, or `C:\users\<user>` in what Wine says.
    let folder = home.rsplit('/').next().unwrap_or_default();
    for name in [user, folder] {
        if !name.is_empty() {
            for slash in ['/', '\\'] {
                let named = format!("{slash}{name}");
                text = replace_whole(&text, &named, &format!("{slash}<usuario>"));
            }
        }
    }
    text
}

/// Replaces a path that ends there, not one that only starts alike: `/home/ana` in `/home/anabel`.
fn replace_whole(text: &str, path: &str, with: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(path) {
        let (before, found) = rest.split_at(at);
        let after = &found[path.len()..];
        let continues = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
        result.push_str(before);
        result.push_str(if after.starts_with(continues) {
            path
        } else {
            with
        });
        rest = after;
    }
    result + rest
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_copied_log_does_not_say_whose_it_is() {
        let hidden = |text| hide(text, "/home/ana", "ana");
        assert_eq!(
            hidden("en /home/ana/Juegos/ana.exe"),
            "en ~/Juegos/<usuario>.exe"
        );
        assert_eq!(hidden("HOME=/home/ana"), "HOME=~");
        assert_eq!(hidden("/run/media/ana/Disco"), "/run/media/<usuario>/Disco");
        assert_eq!(hidden(r"C:\users\ana\Temp"), r"C:\users\<usuario>\Temp");
        for other in ["/home/anabel/x", "Mañana", "/opt/banana"] {
            assert_eq!(hidden(other), other);
        }
        assert_eq!(hide("/usr/bin", "", ""), "/usr/bin");
        assert_eq!(hide("/usr/bin", "/", "root"), "/usr/bin");
    }
}
