//! The official Tauri plugin is the only download and signature verifier.

use async_trait::async_trait;
use ro_launcher_app::models::update::{truncate_release_notes, ReleaseSummary};
use ro_launcher_app::updater::{
    activate_appimage, BackendError, CheckOutcome, UpdateBackend, UpdateCandidate,
};
use std::sync::Arc;
use tauri::{AppHandle, Runtime, Wry};
use tauri_plugin_updater::UpdaterExt;

use super::policy::{classify_plugin_error, packaged_appimage};

/// Generic only so the qualification suite can host this exact code on the mock runtime.
pub struct OfficialUpdaterBackend<R: Runtime = Wry> {
    app: AppHandle<R>,
    slot: Arc<std::sync::Mutex<Option<tauri_plugin_updater::Update>>>,
}

// Not derived: `derive(Clone)` would require the runtime itself to be `Clone`.
impl<R: Runtime> Clone for OfficialUpdaterBackend<R> {
    fn clone(&self) -> Self {
        Self {
            app: self.app.clone(),
            slot: self.slot.clone(),
        }
    }
}

impl<R: Runtime> OfficialUpdaterBackend<R> {
    /// Production constructor. Reads endpoint + pubkey from tauri.conf via the plugin.
    pub fn new(app: AppHandle<R>) -> Self {
        Self {
            app,
            slot: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    fn builder(&self) -> tauri_plugin_updater::UpdaterBuilder {
        self.app.updater_builder()
    }
}

#[async_trait]
impl<R: Runtime> UpdateBackend for OfficialUpdaterBackend<R> {
    async fn check(&self) -> Result<CheckOutcome, BackendError> {
        let updater = self.builder().build().map_err(classify_plugin_error)?;
        let found = updater.check().await.map_err(classify_plugin_error)?;
        let mut slot = self
            .slot
            .lock()
            .map_err(|_| BackendError::Other("Updater slot poisoned".to_string()))?;
        match found {
            None => {
                *slot = None;
                Ok(CheckOutcome::Current)
            }
            Some(update) => {
                let release = release_summary(&update);
                *slot = Some(update);
                Ok(CheckOutcome::Available { release })
            }
        }
    }

    fn take_pending(&self) -> Result<Box<dyn UpdateCandidate>, BackendError> {
        let update = self
            .slot
            .lock()
            .map_err(|_| BackendError::Other("Updater slot poisoned".to_string()))?
            .take()
            .ok_or_else(|| BackendError::Other("No hay un artefacto pendiente".to_string()))?;
        Ok(Box::new(OfficialCandidate {
            update,
            slot: self.slot.clone(),
            app: self.app.clone(),
        }))
    }

    fn clear_pending(&self) {
        if let Ok(mut slot) = self.slot.lock() {
            *slot = None;
        }
    }
}

fn release_summary(update: &tauri_plugin_updater::Update) -> ReleaseSummary {
    ReleaseSummary {
        version: update.version.clone(),
        published_at: update.date.map(|d| d.to_string()),
        notes: truncate_release_notes(update.body.as_deref()),
    }
}

struct OfficialCandidate<R: Runtime> {
    update: tauri_plugin_updater::Update,
    slot: Arc<std::sync::Mutex<Option<tauri_plugin_updater::Update>>>,
    app: AppHandle<R>,
}

#[async_trait]
impl<R: Runtime> UpdateCandidate for OfficialCandidate<R> {
    fn release(&self) -> ReleaseSummary {
        release_summary(&self.update)
    }

    fn return_to_slot(self: Box<Self>) -> Result<(), BackendError> {
        let mut slot = self
            .slot
            .lock()
            .map_err(|_| BackendError::Other("Updater slot poisoned".to_string()))?;
        if slot.is_some() {
            return Err(BackendError::Other(
                "Updater slot already occupied".to_string(),
            ));
        }
        *slot = Some(self.update);
        Ok(())
    }

    async fn download(
        &self,
        on_chunk: &mut (dyn FnMut(u64, Option<u64>) + Send),
    ) -> Result<Vec<u8>, BackendError> {
        // Plugin on_chunk is chunk length, not cumulative downloaded bytes.
        let mut downloaded = 0u64;
        self.update
            .download(
                |chunk, total| {
                    downloaded = downloaded.saturating_add(chunk as u64);
                    on_chunk(downloaded, total);
                },
                || {},
            )
            .await
            .map_err(classify_plugin_error)
    }

    fn install(self: Box<Self>, bytes: &[u8]) -> Result<(), BackendError> {
        // Same host-captured APPIMAGE that the plugin uses for extract_path.
        // Neither the WebView nor the remote manifest supplies a destination.
        let target = packaged_appimage(&self.app)
            .map_err(|e| BackendError::Install(format!("AppImage no disponible: {e:?}")))?;
        activate_appimage(&target, bytes)
    }
}
