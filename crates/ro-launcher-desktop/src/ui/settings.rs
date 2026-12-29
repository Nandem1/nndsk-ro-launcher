//! Settings shared by every server: default runner, Discord and the record of past runs.

use std::path::Path;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{browse, confirm, picker};
use super::{Shell, caption, panel, runner_name};
use crate::launcher::Activity;
use crate::theme::*;

impl Shell {
    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let settings = launcher.settings.clone();
        let locked = !launcher.can_change_runner() || settings.is_none();
        let default = settings
            .as_ref()
            .map(|settings| settings.default_runner.as_str())
            .unwrap_or_default();
        let options = launcher
            .runners
            .iter()
            .map(|runner| (runner.name.clone().into(), runner.path.clone()))
            .collect();
        let own_runner = launcher
            .selected_server()
            .and_then(|server| server.runner.as_deref())
            .map(|runner| runner_name(launcher, runner));
        let importing = launcher.activity == Activity::Importing;
        let runs = launcher.observations;
        let presence = settings
            .as_ref()
            .is_some_and(|settings| settings.rich_presence_enabled);
        let (choose, share) = (self.launcher.clone(), self.launcher.clone());
        panel("Ajustes")
            .child(caption("Runner predeterminado"))
            .child(picker(
                "default-runner",
                runner_name(launcher, default),
                options,
                locked,
                move |path, cx| {
                    let path = path.to_string();
                    choose.update(cx, |launcher, cx| launcher.set_runner(path, cx));
                },
            ))
            .when_some(own_runner, |panel, runner| {
                panel.child(caption(format!("Este servidor usa el suyo: {runner}")))
            })
            .child(
                Button::new("import-runner")
                    .small()
                    .ghost()
                    .label(if importing {
                        "Importando..."
                    } else {
                        "Importar runner desde un archivo"
                    })
                    .disabled(locked)
                    .on_click(cx.listener(Self::import_runner)),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(caption("Mostrar en Discord a qué juegas").flex_1())
                    .child(
                        Switch::new("presence")
                            .accessibility_label("Mostrar en Discord a qué juegas")
                            .checked(presence)
                            .color(rgb(OK))
                            .disabled(launcher.busy() || !launcher.loaded())
                            .on_change(move |on, _, cx| {
                                let on = *on;
                                share.update(cx, |launcher, cx| launcher.set_presence(on, cx));
                            }),
                    ),
            )
            .when(runs > 0, |panel| {
                panel.child(
                    h_flex()
                        .gap_1()
                        .child(caption(format!("Registro de partidas: {runs}")).flex_1())
                        .child(
                            Button::new("export-runs")
                                .xsmall()
                                .ghost()
                                .label("Exportar")
                                .on_click(cx.listener(Self::export_runs)),
                        )
                        .child(
                            Button::new("delete-runs")
                                .xsmall()
                                .ghost()
                                .label("Borrar")
                                .on_click(cx.listener(Self::delete_runs)),
                        ),
                )
            })
            .child(self.render_updates(cx))
    }

    fn import_runner(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        browse(false, window, cx, |this: &mut Self, chosen, _, cx| {
            this.launcher.update(cx, |launcher, cx| match chosen {
                Ok(path) => launcher.import_runner(path, cx),
                Err(error) => {
                    launcher.error = Some(error);
                    cx.notify();
                }
            });
        });
    }

    fn export_runs(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        let chosen = cx.prompt_for_new_path(Path::new(&home), Some("ro-launcher-partidas.json"));
        cx.spawn(async move |this, cx| {
            let Ok(result) = chosen.await else { return };
            this.update(cx, |this, cx| {
                this.launcher.update(cx, |launcher, cx| match result {
                    Ok(Some(path)) => launcher.export_observations(path, cx),
                    Ok(None) => {}
                    Err(error) => {
                        launcher.error = Some(format!("No se pudo abrir el selector: {error}"));
                        cx.notify();
                    }
                });
            })
            .ok();
        })
        .detach();
    }

    fn delete_runs(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        confirm(
            "¿Borrar el registro de partidas?",
            "Son datos técnicos de este equipo sobre cómo abrió y cerró cada juego. No afecta a tus servidores.",
            "Borrar",
            window,
            cx,
            |this: &mut Self, cx| {
                this.launcher
                    .update(cx, |launcher, cx| launcher.delete_observations(cx));
            },
        );
    }
}
