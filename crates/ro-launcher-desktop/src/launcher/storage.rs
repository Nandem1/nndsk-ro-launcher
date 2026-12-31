//! What the environments take on this disk. It is only looked at while the player has it open.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::*;
use ro_launcher_app::api::DiskMeter;
use ro_launcher_app::models::disk::{DiskSize, StoredEnvironment};

use super::Launcher;

#[derive(Default)]
pub struct Storage {
    /// `None` until the first answer.
    pub environments: Option<Vec<StoredEnvironment>>,
    /// By folder. The ones still being measured are not here.
    pub sizes: HashMap<String, DiskSize>,
    pub error: Option<String>,
    /// Nothing is left to read or measure.
    pub done: bool,
    /// Set when nobody waits for these answers any more: a late one is ignored.
    cancelled: Arc<AtomicBool>,
}

impl Drop for Storage {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Storage {
    /// What everything measured so far takes, and whether that is all there is.
    pub fn total(&self) -> (u64, bool) {
        let known = self.sizes.values();
        let exact = self.done && self.error.is_none() && known.clone().all(|size| size.complete);
        (known.map(|size| size.added).sum(), exact)
    }
}

impl Launcher {
    /// Reads what there is, and then measures one environment after another.
    pub fn look_at_storage(&mut self, cx: &mut Context<Self>) {
        let Some(settings) = &self.settings else {
            return;
        };
        let request = self.backend.environments(settings.default_runner.clone());
        let mut storage = Storage::default();
        if let Some(earlier) = &mut self.storage {
            // The list on screen stays there until the new one arrives.
            storage.environments = earlier.environments.take();
        }
        let cancelled = storage.cancelled.clone();
        self.storage = Some(storage);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = request.await;
            let meter = Arc::new(Mutex::new(DiskMeter::default()));
            let folders: Vec<String> = found
                .iter()
                .flatten()
                .map(|environment| environment.path.clone())
                .collect();
            let mut tell = |change: &mut dyn FnMut(&mut Storage)| {
                this.update(cx, |this, cx| {
                    let ours = !cancelled.load(Ordering::Acquire);
                    let storage = this.storage.as_mut().filter(|_| ours)?;
                    change(storage);
                    cx.notify();
                    Some(this.backend.clone())
                })
                .ok()
                .flatten()
            };
            let mut found = Some(found);
            let Some(backend) = tell(&mut |storage| match found.take() {
                Some(Ok(environments)) => storage.environments = Some(environments),
                Some(Err(error)) => {
                    storage.environments = None;
                    storage.error = Some(error);
                }
                None => {}
            }) else {
                return;
            };
            for folder in folders {
                let size = backend
                    .measure(folder.clone(), meter.clone(), cancelled.clone())
                    .await;
                let known = tell(&mut |storage| match &size {
                    Ok(Some(size)) => {
                        storage.sizes.insert(folder.clone(), *size);
                    }
                    Ok(None) => {}
                    Err(error) => storage.error = Some(error.clone()),
                });
                if known.is_none() {
                    return;
                }
            }
            tell(&mut |storage| storage.done = true);
        })
        .detach();
    }

    /// Whose each environment is depends on the settings that just changed.
    pub(super) fn refresh_storage(&mut self, cx: &mut Context<Self>) {
        if self.storage.is_some() {
            self.look_at_storage(cx);
        }
    }
}
