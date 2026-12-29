use ro_launcher_app::models::update::UpdateUnavailableReason;
use ro_launcher_app::updater::BackendError;
use tauri::{AppHandle, Manager, Runtime};

pub fn packaged_appimage<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<std::path::PathBuf, UpdateUnavailableReason> {
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    {
        app.env()
            .appimage
            .map(std::path::PathBuf::from)
            .ok_or(UpdateUnavailableReason::NotPackaged)
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    {
        let _ = app;
        Err(UpdateUnavailableReason::UnsupportedOs)
    }
}

/// Map plugin errors. Signature / pubkey / minisign failures → Unauthentic.
/// Never map those to Unreachable. Never mention SHA-256 as a fallback.
pub fn classify_plugin_error(error: tauri_plugin_updater::Error) -> BackendError {
    use tauri_plugin_updater::Error;
    match error {
        Error::AuthenticationFailed
        | Error::Minisign(_)
        | Error::SignatureUtf8(_)
        | Error::Base64(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => BackendError::Unauthentic(error.to_string()),
        Error::Network(_)
        | Error::Reqwest(_)
        | Error::ReleaseNotFound
        | Error::TargetNotFound(_)
        | Error::TargetsNotFound(_)
        | Error::EmptyEndpoints
        | Error::InsecureTransportProtocol
        | Error::Http(_)
        | Error::InvalidHeaderValue(_)
        | Error::InvalidHeaderName(_)
        | Error::UrlParse(_) => BackendError::Unreachable(error.to_string()),
        Error::UnsupportedOs => BackendError::Other(error.to_string()),
        other => BackendError::Install(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_failures_are_unauthentic_not_unreachable() {
        let classified = classify_plugin_error(tauri_plugin_updater::Error::AuthenticationFailed);
        assert!(matches!(classified, BackendError::Unauthentic(_)));

        let network =
            classify_plugin_error(tauri_plugin_updater::Error::Network("timeout".to_string()));
        assert!(matches!(network, BackendError::Unreachable(_)));

        let replay = classify_plugin_error(tauri_plugin_updater::Error::SignedVersionMismatch {
            signed: "0.1.0".into(),
            announced: "9.9.9".into(),
        });
        assert!(matches!(replay, BackendError::Unauthentic(_)));
    }
}
