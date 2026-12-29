use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use tokio::process::Command;

pub trait ProcessEnv {
    fn set_env(&mut self, key: impl AsRef<OsStr>, val: impl AsRef<OsStr>);
    fn unset_env(&mut self, key: impl AsRef<OsStr>);
}

impl ProcessEnv for Command {
    fn set_env(&mut self, key: impl AsRef<OsStr>, val: impl AsRef<OsStr>) {
        self.env(key, val);
    }

    fn unset_env(&mut self, key: impl AsRef<OsStr>) {
        self.env_remove(key);
    }
}

pub fn apply_prefix_env<E: ProcessEnv>(env: &mut E, prefix_path: &str) {
    env.set_env("WINEPREFIX", prefix_path);
    env.set_env("WAYLAND_DISPLAY", "");
}

pub fn dxvk_config_path(prefix_path: &str) -> PathBuf {
    dxvk_state_root(prefix_path).join("dxvk.conf")
}

pub fn dxvk_log_path(prefix_path: &str) -> PathBuf {
    dxvk_state_root(prefix_path).join("logs")
}

pub fn dxvk_cache_path(prefix_path: &str) -> PathBuf {
    dxvk_state_root(prefix_path).join("cache")
}

pub fn dxvk_state_root(prefix_path: &str) -> PathBuf {
    Path::new(prefix_path).join(".ro-launcher-dxvk")
}
