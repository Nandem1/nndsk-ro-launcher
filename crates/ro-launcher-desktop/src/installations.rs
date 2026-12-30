//! Games being installed from their own installer. The installer keeps running if the page is
//! closed, so this outlives the page and asks the backend how it is going.

use std::time::Duration;

use gpui_kit::*;
use ro_launcher_app::Application;
use ro_launcher_app::api;
use ro_launcher_app::host::AppHost;
use ro_launcher_app::models::installation::{InstallationDraft, InstallationStatus};

use crate::backend::Backend;

const EVERY: Duration = Duration::from_millis(1_500);

pub struct Installations {
    backend: Backend,
    drafts: Vec<InstallationDraft>,
    pub error: Option<String>,
    /// Latest request; an older answer must not undo a newer state.
    request: u64,
    watching: bool,
}

impl Installations {
    pub fn new(backend: Backend) -> Self {
        Self {
            backend,
            drafts: Vec::new(),
            error: None,
            request: 0,
            watching: false,
        }
    }

    pub fn unfinished(&self) -> impl Iterator<Item = &InstallationDraft> {
        self.drafts
            .iter()
            .filter(|draft| draft.status != InstallationStatus::Completed)
    }

    /// An installer is open, or its environment is being prepared.
    pub fn running(&self) -> bool {
        self.drafts.iter().any(|draft| draft.status.is_active())
    }

    pub fn get(&self, id: &str) -> Option<&InstallationDraft> {
        self.drafts.iter().find(|draft| draft.id == id)
    }

    /// Reads the list again. Only the latest answer counts.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.request += 1;
        let request = self.request;
        let answer = self.backend.run_blocking(api::list_installations);
        cx.spawn(async move |this, cx| {
            let drafts = answer.await;
            this.update(cx, |this, cx| {
                if request != this.request {
                    return;
                }
                match drafts {
                    Ok(drafts) => {
                        this.drafts = drafts;
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error),
                }
                this.watch(cx);
                cx.notify();
            })
        })
        .detach();
    }

    /// Runs a change and then reads the list: only a reading that starts after the change is sure to
    /// include it.
    pub fn ask<T: Send + 'static>(
        &mut self,
        change: impl FnOnce(&Application, AppHost) -> Result<T, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<T, String>> {
        let host = self.backend.host.clone();
        let answer = self.backend.run_blocking(move |app| change(app, host));
        cx.spawn(async move |this, cx| {
            let changed = answer.await;
            this.update(cx, |this, cx| this.refresh(cx)).ok();
            changed
        })
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        if self.watching || !self.running() {
            return;
        }
        self.watching = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EVERY).await;
            this.update(cx, |this, cx| {
                this.watching = false;
                this.refresh(cx);
            })
        })
        .detach();
    }
}
