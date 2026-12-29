//! The last line of the settings: the version, and the next step when there is a new one.

use gpui_kit::component::Disableable;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::models::update::{UpdateFailureClass, UpdatePhase};

use super::settings::item;
use super::{Shell, action, caption};
use crate::launcher::Launcher;
use crate::theme::*;

/// The button, what it does, and whether games have to be closed first.
type Step = (
    &'static str,
    fn(&mut Launcher, &mut Context<Launcher>),
    bool,
);

const CHECK: Step = ("Buscar actualización", Launcher::check_update, false);
const INSTALL: Step = ("Descargar e instalar", Launcher::install_update, true);
const RESTART: Step = ("Reiniciar", Launcher::relaunch, true);

/// What happened and what can be done about it.
fn describe(phase: &UpdatePhase) -> (String, Option<Step>) {
    match phase {
        UpdatePhase::Idle => ("Busca si hay una versión nueva.".into(), Some(CHECK)),
        UpdatePhase::Checking => ("Buscando...".into(), None),
        UpdatePhase::Current => ("Estás al día.".into(), Some(CHECK)),
        UpdatePhase::Available { release } => (
            format!("Ya puedes instalar la {}.", release.version),
            Some(INSTALL),
        ),
        UpdatePhase::Downloading {
            downloaded_bytes,
            content_length,
            ..
        } => {
            let done = match content_length {
                Some(total) if *total > 0 => {
                    format!("{}%", (downloaded_bytes * 100 / total).min(100))
                }
                _ => format!("{} MB", downloaded_bytes / 1_000_000),
            };
            (format!("Descargando {done}"), None)
        }
        UpdatePhase::ReadyToRestart { installed_version } => (
            format!("La {installed_version} está instalada. Reinicia para usarla."),
            Some(RESTART),
        ),
        UpdatePhase::Failed { class, message } => match class {
            UpdateFailureClass::ClientsActive => {
                ("Cierra el juego para actualizar".into(), Some(INSTALL))
            }
            UpdateFailureClass::Unreachable => (
                "No se pudo conectar para buscar actualizaciones".into(),
                Some(CHECK),
            ),
            UpdateFailureClass::Unauthentic => (
                "La descarga no pasó la verificación y se descartó".into(),
                Some(CHECK),
            ),
            _ => (message.clone(), Some(CHECK)),
        },
        UpdatePhase::Unavailable { .. } => (
            "Esta copia no se actualiza sola: no es el AppImage instalado.".into(),
            None,
        ),
    }
}

impl Shell {
    pub(super) fn render_updates(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let version = concat!("Versión ", env!("CARGO_PKG_VERSION"));
        let phase = launcher.update.as_ref();
        let (state, step) = phase.map_or_else(|| ("Buscando...".into(), None), describe);
        // The sentence is for the player; the exact error stays one hover away.
        let failure = match phase {
            Some(UpdatePhase::Failed { class, message }) => Some((*class, message.clone())),
            _ => None,
        };
        let new = matches!(
            phase,
            Some(UpdatePhase::Available { .. } | UpdatePhase::ReadyToRestart { .. })
        );
        let notes = match phase {
            Some(UpdatePhase::Available { release }) => release.notes.clone(),
            _ => None,
        };
        let idle = launcher.can_update();
        let launcher = self.launcher.clone();
        let control = div().when_some(step, |row, (label, run, needs_idle)| {
            row.child(
                action("update", label)
                    .when(new, |button| button.primary())
                    .disabled(needs_idle && !idle)
                    .on_click(move |_, _, cx| launcher.update(cx, run)),
            )
        });
        item(
            version,
            caption(state).id("update-state").map(|line| {
                let Some((class, detail)) = failure else {
                    return line;
                };
                // Being offline is not a problem with the launcher.
                let offline = class == UpdateFailureClass::Unreachable;
                line.when(!offline, |line| line.text_color(rgb(BAD)))
                    .tooltip(move |window, cx| Tooltip::new(detail.clone()).build(window, cx))
            }),
            control,
        )
        .when_some(notes, |item, notes| item.child(caption(notes)))
    }
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` brings its own `test`.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_verified_download_is_never_offered_again_after_it_failed() {
        let failed = |class| UpdatePhase::Failed {
            class,
            message: "x".into(),
        };
        let label = |phase| describe(&phase).1.map(|step| step.0);
        // The candidate is kept only when the game was the obstacle.
        assert_eq!(
            label(failed(UpdateFailureClass::ClientsActive)),
            Some(INSTALL.0)
        );
        assert_eq!(
            label(failed(UpdateFailureClass::Unauthentic)),
            Some(CHECK.0)
        );
        let ready = UpdatePhase::ReadyToRestart {
            installed_version: "1.0.0".into(),
        };
        assert_eq!(label(ready), Some(RESTART.0));
    }
}
