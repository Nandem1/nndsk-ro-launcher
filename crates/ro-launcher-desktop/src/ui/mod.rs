mod combat;
mod controls;
mod play;
mod runner;
mod servers;

use gpui_kit::component::input::InputState;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::component::{StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::launcher::Launcher;
use crate::theme::*;
use combat::CombatView;
use runner::RunnerOption;

/// The whole window: server and runner on the left, state and logs on the right.
pub struct Shell {
    launcher: Entity<Launcher>,
    name: Entity<InputState>,
    executable: Entity<InputState>,
    adding: bool,
    /// Server whose removal waits for a second click.
    removing: Option<String>,
    runners: Entity<SelectState<Vec<RunnerOption>>>,
    shown_runners: Vec<RunnerOption>,
    fields: Vec<(String, Entity<InputState>)>,
    combat: Entity<CombatView>,
    logs: ScrollHandle,
}

impl Shell {
    pub fn new(launcher: Entity<Launcher>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let runners = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        cx.subscribe(
            &runners,
            |this, _, event: &SelectEvent<Vec<RunnerOption>>, cx| {
                let SelectEvent::Confirm(Some(path)) = event else {
                    return;
                };
                let path = path.clone();
                this.launcher
                    .update(cx, |launcher, cx| launcher.set_runner(path, cx));
            },
        )
        .detach();
        cx.observe_in(&launcher, window, |this, _, window, cx| {
            this.sync_runners(window, cx);
            this.logs.scroll_to_bottom();
            cx.notify();
        })
        .detach();
        Self {
            combat: cx.new(|cx| CombatView::new(launcher.clone(), window, cx)),
            launcher,
            name: cx.new(|cx| InputState::new(window, cx).placeholder("Nombre del servidor")),
            executable: cx
                .new(|cx| InputState::new(window, cx).placeholder("/ruta/al/cliente/Ragexe.exe")),
            adding: false,
            removing: None,
            runners,
            shown_runners: Vec::new(),
            fields: Vec::new(),
            logs: ScrollHandle::new(),
        }
    }

    fn render_logs(&self, cx: &App) -> impl IntoElement {
        let logs = &self.launcher.read(cx).logs;
        panel("Logs").flex_none().h(px(150.)).child(
            div()
                .id("logs")
                .track_scroll(&self.logs)
                .overflow_y_scroll()
                .flex_1()
                .min_h_0()
                .p_3()
                .rounded(px(9.))
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(FIELD))
                .font_family(MONO)
                .text_size(px(11.))
                .text_color(rgb(MUTED))
                .when(logs.is_empty(), |list| {
                    list.child("Wine / preparación / lanzamiento...")
                })
                .children(logs.iter().cloned()),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(rgb(SURFACE))
            .text_color(rgb(INK))
            .font_family(SANS)
            .text_size(px(13.))
            .child(
                TitleBar::new().child(
                    h_flex()
                        .gap_2()
                        .items_baseline()
                        .child(
                            h_flex()
                                .text_size(px(17.))
                                .font_semibold()
                                .child(div().text_color(rgb(ACCENT)).child("RO"))
                                .child("-Launcher"),
                        )
                        .child(caption("Ragnarok Online · Linux")),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap_3()
                    .p_3()
                    .child(
                        v_flex()
                            .w(px(300.))
                            .flex_none()
                            .gap_3()
                            .child(self.render_servers(cx))
                            .child(self.render_runner(cx))
                            .child(self.render_play(cx)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .child(
                                div()
                                    .id("main")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .child(
                                        v_flex()
                                            .gap_3()
                                            .child(self.render_status(cx))
                                            .child(self.combat.clone()),
                                    ),
                            )
                            .child(self.render_logs(cx)),
                    ),
            )
    }
}

fn panel(title: &'static str) -> Div {
    v_flex()
        .gap_3()
        .p(px(18.))
        .rounded(px(14.))
        .border_1()
        .border_color(rgb(LINE_SOFT))
        .bg(rgb(PANEL))
        .child(div().text_size(px(15.)).font_semibold().child(title))
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn dot(color: u32) -> Div {
    div().flex_none().size(px(8.)).rounded_full().bg(rgb(color))
}
