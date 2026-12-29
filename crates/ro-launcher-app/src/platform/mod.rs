//! What the host system provides, seen without AppImage contamination. Depends on nothing else.

mod appimage_env;
mod system;

pub(crate) use appimage_env::{sanitize_appimage_env, sanitized_external_path};
pub(crate) use system::*;
