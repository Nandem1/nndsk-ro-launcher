//! Settings that apply to every server, and the local record of past runs.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::*;
use ro_launcher_app::api;
use ro_launcher_app::models::settings::AppSettings;

use super::{Activity, Launcher};

const RUN_IS_RECORDED: Duration = Duration::from_secs(2);

impl Launcher {
    /// The default runner stays put while something is using it.
    pub fn can_change_runner(&self) -> bool {
        !self.busy() && self.clients.is_empty()
    }

    pub fn set_runner(&mut self, path: String, cx: &mut Context<Self>) {
        if self.can_change_runner() {
            self.save_settings(|settings| settings.default_runner = path, cx);
        }
    }

    pub fn set_presence(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_settings(|settings| settings.rich_presence_enabled = on, cx);
    }

    fn save_settings(&mut self, edit: impl FnOnce(&mut AppSettings), cx: &mut Context<Self>) {
        let Some(mut settings) = self.settings.clone().filter(|_| !self.busy()) else {
            return;
        };
        edit(&mut settings);
        self.activity = Activity::Saving;
        self.error = None;
        let saved = settings.clone();
        let request = self
            .backend
            .run(|app, _| async move { api::save_settings(&app, saved).await });
        self.finish_save(request, move |this, ()| this.settings = Some(settings), cx);
    }

    /// Installs a runner from a package on this computer and makes it the default.
    pub fn import_runner(&mut self, archive: PathBuf, cx: &mut Context<Self>) {
        let Some(mut settings) = self.settings.clone().filter(|_| self.can_change_runner()) else {
            return;
        };
        self.activity = Activity::Importing;
        self.error = None;
        let request = self.backend.run(|app, _| async move {
            let archive = archive.to_string_lossy().into_owned();
            let imported = api::import_managed_runtime_archive(archive).await?;
            let runners = api::list_runners().await?;
            // Older packages can be imported for the environments that still use them, but only the
            // runners on offer may be chosen.
            if runners.iter().any(|runner| runner.path == imported) {
                settings.default_runner = imported;
                api::save_settings(&app, settings.clone()).await?;
            }
            Ok((settings, runners))
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                match result {
                    Ok((settings, runners)) => {
                        this.settings = Some(settings);
                        this.runners = runners;
                        this.log("Runner importado".into());
                        this.forget_standings();
                        this.check_environment(cx);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// The run is written down a moment after the game closes.
    pub(super) fn recount_observations(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RUN_IS_RECORDED).await;
            this.update(cx, |this, cx| this.count_observations(cx))
        })
        .detach();
    }

    pub(super) fn count_observations(&mut self, cx: &mut Context<Self>) {
        self.observations_after(|| Ok(()), cx);
    }

    pub fn export_observations(&mut self, to: PathBuf, cx: &mut Context<Self>) {
        self.observations_after(
            move || api::export_runtime_observations(to.to_string_lossy().into_owned()).map(|_| ()),
            cx,
        );
    }

    pub fn delete_observations(&mut self, cx: &mut Context<Self>) {
        self.observations_after(api::delete_runtime_observations, cx);
    }

    fn observations_after(
        &mut self,
        action: impl FnOnce() -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let request = self.backend.run_blocking(|_| {
            action()?;
            api::list_runtime_observations().map(|list| list.len())
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(count) => this.observations = count,
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
        })
        .detach();
    }
}
