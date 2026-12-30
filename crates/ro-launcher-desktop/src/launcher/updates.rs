//! New versions of the launcher itself.

use std::sync::Arc;

use gpui_kit::*;
use ro_launcher_app::Application;
use ro_launcher_app::api;
use ro_launcher_app::host::AppHost;
use ro_launcher_app::models::update::UpdateSnapshot;

use super::Launcher;

impl Launcher {
    /// Asks the release channel. An unpackaged launcher only answers that it is one.
    pub fn check_update(&mut self, cx: &mut Context<Self>) {
        let channel = self.channel.clone();
        self.update_with(
            |app, host| async move { Ok(api::check_for_update(host, &app, channel?).await) },
            cx,
        );
    }

    /// Downloads, verifies and puts in place the version that was found.
    pub fn install_update(&mut self, cx: &mut Context<Self>) {
        let channel = self.channel.clone();
        self.update_with(
            |app, host| async move { Ok(api::install_checked_update(host, &app, channel?).await) },
            cx,
        );
    }

    fn update_with<F>(
        &mut self,
        operation: impl FnOnce(Arc<Application>, AppHost) -> F + 'static,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<UpdateSnapshot, String>> + Send + 'static,
    {
        let request = self.backend.run(operation);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                // Every phase arrives through the inbox, in order. This one could already be old.
                if let Err(error) = result {
                    this.error = Some(error);
                    cx.notify();
                }
            })
        })
        .detach();
    }

    /// Closes the window and opens the version that was installed.
    pub fn relaunch(&mut self, cx: &mut Context<Self>) {
        if self.unsaved.is_some() {
            self.error = Some("Hay cambios sin guardar. Guárdalos antes de reiniciar".into());
            cx.notify();
            return;
        }
        let backend = self.backend.clone();
        let request = self.backend.run(|app, _| async move {
            let admission = api::reserve_relaunch(&app).await?;
            backend.relaunch_after_shutdown(admission)
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => cx.quit(),
                Err(error) => {
                    this.error = Some(error);
                    cx.notify();
                }
            })
        })
        .detach();
    }

    /// Nothing may be open or starting while the program is replaced.
    pub fn can_update(&self) -> bool {
        !self.busy() && self.clients.is_empty()
    }
}
