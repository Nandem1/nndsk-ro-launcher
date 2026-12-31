//! Settings shared by every server: default runner, Discord, the record of past runs and
//! what the environments take on disk.

use std::path::Path;

use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, StyledExt, h_flex, v_flex};
use gpui_kit::*;

use super::controls::{browse, confirm, picker};
use super::{Shell, action, caption, panel, runner_name};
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
        let importing = launcher.activity == Activity::Importing;
        let runs = launcher.observations;
        let presence = settings
            .as_ref()
            .is_some_and(|settings| settings.rich_presence_enabled);
        let (choose, share) = (self.launcher.clone(), self.launcher.clone());
        let runner = h_flex()
            .gap_2()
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
            .child(
                action(
                    "import-runner",
                    if importing {
                        "Importando..."
                    } else {
                        "Importar archivo..."
                    },
                )
                .disabled(locked)
                .on_click(cx.listener(Self::import_runner)),
            );
        let presence = Switch::new("presence")
            .accessibility_label("Mostrar en Discord a qué juegas")
            .checked(presence)
            .color(rgb(OK))
            .disabled(launcher.busy() || !launcher.loaded())
            .on_change(move |on, _, cx| {
                let on = *on;
                share.update(cx, |launcher, cx| launcher.set_presence(on, cx));
            });
        let history = h_flex()
            .gap_2()
            .child(
                action("export-runs", "Exportar...")
                    .disabled(runs == 0)
                    .on_click(cx.listener(Self::export_runs)),
            )
            .child(
                action("delete-runs", "Borrar")
                    .disabled(runs == 0)
                    .on_click(cx.listener(Self::delete_runs)),
            );
        let recorded = match runs {
            0 => "Todavía no hay partidas guardadas en este equipo.".to_string(),
            1 => "1 partida guardada en este equipo, con datos técnicos de cómo se abrió y cerró."
                .into(),
            _ => format!(
                "{runs} partidas guardadas en este equipo, con datos técnicos de cómo se abrieron y cerraron."
            ),
        };
        panel("Ajustes")
            .gap_0()
            .child(item(
                "Runner predeterminado",
                caption(if self.launcher.read(cx).clients.is_empty() {
                    "El programa que hace funcionar el juego en Linux. Se usa en los servidores que no tengan uno propio."
                } else {
                    "Cierra el juego para cambiarlo."
                }),
                runner,
            ).mt_4())
            .child(item(
                "Mostrar en Discord a qué juegas",
                caption("Tus amigos ven el servidor mientras el juego está abierto."),
                presence,
            ))
            .child(item("Registro de partidas", caption(recorded), history))
            .child(self.render_updates(cx))
            // Last, so that nothing moves when its list arrives.
            .child(self.render_storage(cx))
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

/// A setting: what it is, what it does and its control.
pub(super) fn item(
    title: &'static str,
    detail: impl IntoElement,
    control: impl IntoElement,
) -> Div {
    v_flex()
        .gap_2()
        .py_4()
        .border_t_1()
        .border_color(rgb(LINE_SOFT))
        .child(
            h_flex()
                .gap_4()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_semibold().child(title))
                        .child(detail),
                )
                .child(div().flex_none().child(control)),
        )
}
