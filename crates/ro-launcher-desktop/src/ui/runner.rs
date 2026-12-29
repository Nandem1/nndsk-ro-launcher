use gpui_kit::component::searchable_list::SearchableListItem;
use gpui_kit::component::select::Select;
use gpui_kit::*;

use super::{Shell, caption, panel};

#[derive(Clone, PartialEq)]
pub(super) struct RunnerOption {
    name: SharedString,
    path: String,
}

impl SearchableListItem for RunnerOption {
    type Value = String;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &String {
        &self.path
    }
}

impl Shell {
    pub(super) fn sync_runners(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let launcher = self.launcher.read(cx);
        let Some(settings) = &launcher.settings else {
            return;
        };
        let current = settings.default_runner.clone();
        let mut options: Vec<_> = launcher
            .runners
            .iter()
            .map(|runner| RunnerOption {
                name: runner.name.clone().into(),
                path: runner.path.clone(),
            })
            .collect();
        if !options.iter().any(|option| option.path == current) {
            options.push(RunnerOption {
                name: format!("Selección anterior conservada · {current}").into(),
                path: current.clone(),
            });
        }
        self.runners.update(cx, |select, cx| {
            if self.shown_runners != options {
                self.shown_runners = options.clone();
                select.set_items(options, window, cx);
            }
            if select.selected_value() != Some(&current) {
                select.set_selected_value(&current, window, cx);
            }
        });
    }

    pub(super) fn render_runner(&self, cx: &App) -> impl IntoElement {
        panel("Runner predeterminado")
            .child(
                Select::new(&self.runners)
                    .placeholder("Cargando...")
                    .disabled(self.launcher.read(cx).busy()),
            )
            .child(caption(
                "Los runners administrados se descargan y verifican al preparar el entorno.",
            ))
    }
}
