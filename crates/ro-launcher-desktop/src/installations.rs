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
    pub fn new(backend: Backend, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            backend,
            drafts: Vec::new(),
            error: None,
            request: 0,
            watching: false,
        };
        this.refresh(cx);
        this
    }

    pub fn unfinished(&self) -> impl Iterator<Item = &InstallationDraft> {
        self.drafts
            .iter()
            .filter(|draft| draft.status != InstallationStatus::Completed)
    }

    pub fn get(&self, id: &str) -> Option<&InstallationDraft> {
        self.drafts.iter().find(|draft| draft.id == id)
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.ask(|_, _| Ok(()), cx).detach();
    }

    /// Runs a change and then reads the whole list again.
    pub fn ask<T: Send + 'static>(
        &mut self,
        change: impl FnOnce(&Application, AppHost) -> Result<T, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<T, String>> {
        self.request += 1;
        let request = self.request;
        let host = self.backend.host.clone();
        let answer = self.backend.run_blocking(move |app| {
            let changed = change(app, host);
            Ok((changed, api::list_installations(app)))
        });
        cx.spawn(async move |this, cx| {
            let (changed, drafts) = answer.await?;
            this.update(cx, |this, cx| {
                if request == this.request {
                    match drafts {
                        Ok(drafts) => {
                            this.drafts = drafts;
                            this.error = None;
                        }
                        Err(error) => this.error = Some(error),
                    }
                    this.watch(cx);
                    cx.notify();
                }
            })
            .ok();
            changed
        })
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        let active = self.drafts.iter().any(|draft| draft.status.is_active());
        if self.watching || !active {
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
