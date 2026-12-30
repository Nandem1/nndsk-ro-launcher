//! Preparing the environment, starting the game and stopping it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;
use ro_launcher_app::api::{self, PlayTarget, Preparation};
use ro_launcher_app::models::launch::{LaunchValues, extract_launch_fields};

use super::{Activity, Environment, InputCheck, Launcher};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rebuild {
    /// Deletes the managed environment and builds it again.
    Reset,
    /// Reinstalls components in an environment the launcher does not own, without deleting it.
    Repair,
}

pub struct RebuildPlan {
    pub kind: Rebuild,
    /// What a rebuild deletes.
    pub path: String,
    pub target: PlayTarget,
}

impl Launcher {
    /// Values the launch arguments ask for, such as a user name.
    pub fn required_fields(&self) -> Vec<String> {
        self.selected_server()
            .and_then(|server| extract_launch_fields(server.launch.active_args()).ok())
            .unwrap_or_default()
    }

    pub fn ready(&self) -> bool {
        matches!(&self.environment, Environment::Known(status) if status.ready_to_launch)
    }

    /// Prepares the environment. The game only starts if it was ready when the player asked and
    /// nothing had to be built: whoever pressed "Preparar entorno" did not ask to play.
    pub fn play(&mut self, values: LaunchValues, cx: &mut Context<Self>) {
        let asked_to_play = self.ready();
        let Some(target) = self.target().filter(|_| !self.busy()) else {
            return;
        };
        if self.refuse_unsaved(cx) {
            return;
        }
        self.activity = Activity::Preparing;
        self.preparing = Some(target.server.id.clone());
        self.progress = None;
        self.error = None;
        self.operation = uuid::Uuid::new_v4().to_string();
        self.wanted = Arc::new(AtomicBool::new(true));
        let request =
            self.backend
                .prepare(target.clone(), self.operation.clone(), self.wanted.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.progress = None;
                this.activity = Activity::Idle;
                match result {
                    // Moving to another server cancels the launch, not just the drawing of it.
                    Ok(Preparation::Ready)
                        if asked_to_play && this.wanted.load(Ordering::Acquire) =>
                    {
                        this.launch(target, values, cx);
                    }
                    Ok(_) => {
                        this.forget_environment(&target.server.id);
                        this.check_environment(cx);
                    }
                    Err(error) => {
                        // It belongs to the server that was left; do not blame the new one.
                        if this.wanted.load(Ordering::Acquire) {
                            this.error = Some(error);
                        } else {
                            this.log(format!("{}: {error}", target.server.name));
                        }
                        this.check_environment(cx);
                    }
                }
                cx.notify();
            })
        })
        .detach();
    }

    fn launch(&mut self, target: PlayTarget, values: LaunchValues, cx: &mut Context<Self>) {
        self.activity = Activity::Launching;
        self.log(format!("Lanzando {}...", target.server.name));
        let client_id = uuid::Uuid::new_v4().to_string();
        let request = self.backend.launch(target, client_id, values);
        let asked = self.census;
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                let result = result.and_then(|(launched, census)| {
                    // Together with the launch: until then its server could be removed.
                    let newer = this.census != asked;
                    this.census += 1;
                    this.take_census(census);
                    if newer {
                        // Something else changed meanwhile, and this may have been read before.
                        this.refresh_clients(cx);
                    }
                    launched
                });
                match result {
                    // Said and done: this game was opened with the permission.
                    Ok(_) if matches!(this.input_check, InputCheck::Granted { .. }) => {
                        this.input_check = InputCheck::Idle;
                    }
                    Ok(_) => {}
                    Err(error) => {
                        this.log(error.clone());
                        this.error = Some(error);
                    }
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// What can be done to an environment that already exists.
    pub fn rebuild(&self) -> Option<Rebuild> {
        let Environment::Known(status) = &self.environment else {
            return None;
        };
        if self.busy() || !self.clients.is_empty() {
            None
        } else if status.can_reset {
            Some(Rebuild::Reset)
        } else if status.can_setup && status.ready_to_launch {
            Some(Rebuild::Repair)
        } else {
            None
        }
    }

    /// What the player is about to be asked, tied to exactly what is on screen.
    pub fn plan_rebuild(&self) -> Option<RebuildPlan> {
        let Environment::Known(status) = &self.environment else {
            return None;
        };
        Some(RebuildPlan {
            kind: self.rebuild()?,
            path: status.prefix_path.clone(),
            target: self.target()?,
        })
    }

    /// Runs what the player confirmed. The backend refuses if the settings or the directory are no
    /// longer the ones in the question.
    pub fn start_rebuild(&mut self, plan: RebuildPlan, cx: &mut Context<Self>) {
        if self.selected.as_ref() != Some(&plan.target.server.id)
            || self.rebuild() != Some(plan.kind)
        {
            return;
        }
        if self.refuse_unsaved(cx) {
            return;
        }
        self.activity = Activity::Preparing;
        self.preparing = Some(plan.target.server.id.clone());
        self.progress = None;
        self.error = None;
        self.operation = uuid::Uuid::new_v4().to_string();
        let operation = self.operation.clone();
        let name = plan.target.server.name.clone();
        let id = plan.target.server.id.clone();
        self.log(format!("Rearmando el entorno de {name}..."));
        let request = self.backend.build(move |app, host| async move {
            let RebuildPlan { kind, path, target } = plan;
            match kind {
                Rebuild::Reset => {
                    api::rebuild_environment(host, &app, &target, path, operation).await
                }
                Rebuild::Repair => api::repair_environment(host, &app, &target, operation).await,
            }
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                this.progress = None;
                match result {
                    Ok(()) => {
                        this.log(format!("Entorno de {name} listo"));
                        this.forget_environment(&id);
                    }
                    Err(error) => {
                        this.log(format!("{name}: {error}"));
                        this.error = Some(error);
                    }
                }
                this.check_environment(cx);
                cx.notify();
            })
        })
        .detach();
    }

    pub fn stop(&mut self, client_id: String, cx: &mut Context<Self>) {
        let request = self
            .backend
            .run(|app, _| async move { api::stop_game(&app, client_id).await });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.error = Some(error);
                }
                this.refresh_clients(cx);
                cx.notify();
            })
        })
        .detach();
    }
}
