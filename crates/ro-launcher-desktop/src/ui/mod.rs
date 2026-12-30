mod combat;
mod controls;
mod install;
mod loading;
mod play;
mod question;
mod server_form;
mod servers;
mod settings;
mod tools;
mod updates;

use std::path::Path;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{IconName, Sizable, StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::installations::Installations;
use crate::launcher::Launcher;
use crate::theme::*;
use combat::CombatView;
use install::InstallView;
use server_form::{Closed, ServerForm};
use tools::ToolsView;

pub use question::install as install_questions;

/// The whole window: the servers on the left; the current page and the log on the right.
pub struct Shell {
    launcher: Entity<Launcher>,
    installations: Entity<Installations>,
    page: Page,
    /// Launch values the player is typing, for one launch only.
    fields: Vec<(String, Entity<InputState>)>,
    /// Server those values are for. They must never be sent to another one.
    fields_for: Option<String>,
    /// The player tried to play without filling them all in.
    fields_missing: bool,
    tools: Entity<ToolsView>,
    combat: Entity<CombatView>,
    /// The environment check, explained.
    details: bool,
    logs: ScrollHandle,
    log_lines: usize,
    logs_open: bool,
}

enum Page {
    Main,
    Settings,
    Server(Entity<ServerForm>),
    Install(Entity<InstallView>),
}

impl Shell {
    pub fn new(launcher: Entity<Launcher>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&launcher, |this, launcher, cx| {
            // Follow new lines, but let the player scroll back while nothing new arrives.
            let lines = launcher.read(cx).logged;
            if this.log_lines != lines {
                this.log_lines = lines;
                this.logs.scroll_to_bottom();
            }
            if this.fields_for != launcher.read(cx).selected {
                this.fields.clear();
            }
            cx.notify();
        })
        .detach();
        let backend = launcher.read(cx).backend.clone();
        let installations = cx.new(|cx| Installations::new(backend, cx));
        cx.observe(&installations, |_, _, cx| cx.notify()).detach();
        Self {
            page: Page::Main,
            details: false,
            fields: Vec::new(),
            fields_for: None,
            fields_missing: false,
            tools: cx.new(|cx| ToolsView::new(launcher.clone(), cx)),
            combat: cx.new(|cx| CombatView::new(launcher.clone(), window, cx)),
            logs: ScrollHandle::new(),
            log_lines: 0,
            logs_open: false,
            installations,
            launcher,
        }
    }

    fn show_main(&mut self, cx: &mut Context<Self>) {
        self.page = Page::Main;
        self.fields.clear();
        cx.notify();
    }

    fn open_server_form(&mut self, id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let launcher = self.launcher.clone();
        let server = id.and_then(|id| {
            let servers = &launcher.read(cx).servers;
            servers.iter().find(|server| server.id == id).cloned()
        });
        let form = cx.new(|cx| ServerForm::new(launcher, server, window, cx));
        cx.subscribe_in(&form, window, |this, _, closed, window, cx| match closed {
            Closed::Done => this.show_main(cx),
            Closed::Install => this.open_install(None, window, cx),
        })
        .detach();
        self.show_main(cx);
        self.page = Page::Server(form);
    }

    fn open_install(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (launcher, installations) = (self.launcher.clone(), self.installations.clone());
        let view = cx.new(|cx| InstallView::new(launcher, installations, id, window, cx));
        cx.subscribe(&view, |this, _, _: &DismissEvent, cx| this.show_main(cx))
            .detach();
        self.show_main(cx);
        self.page = Page::Install(view);
    }

    fn render_page(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.page {
            Page::Server(form) => form.clone().into_any_element(),
            Page::Install(view) => view.clone().into_any_element(),
            Page::Settings => self.render_settings(cx).into_any_element(),
            Page::Main => v_flex()
                .gap_3()
                .child(self.render_server(cx))
                .when(self.launcher.read(cx).selected.is_some(), |page| {
                    page.child(self.combat.clone())
                })
                .into_any_element(),
        }
    }

    /// The last thing that went wrong, over whatever page is open so that nothing moves.
    fn render_error(&self, cx: &mut Context<Self>) -> Option<Div> {
        let error = self.launcher.read(cx).error.clone()?;
        let text = notice(BAD)
            .child(div().flex_1().min_w_0().child(error))
            .child(
                Button::new("dismiss-error")
                    .small()
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip("Cerrar aviso")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.launcher.update(cx, |launcher, cx| {
                            launcher.error = None;
                            cx.notify();
                        });
                    })),
            );
        Some(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .rounded(px(11.))
                .border_1()
                .border_color(rgb(BAD).opacity(0.4))
                .bg(rgb(PANEL))
                .shadow_lg()
                .child(text),
        )
    }

    /// One line with the latest news, or the whole log.
    fn render_logs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let logs = &self.launcher.read(cx).logs;
        let open = self.logs_open;
        let last = logs.back().cloned().unwrap_or_default();
        let has_logs = !logs.is_empty();
        let bar = h_flex()
            .gap_3()
            .child(div().font_semibold().child("Registro"))
            .child(
                caption(if open { String::new() } else { last })
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(MONO),
            )
            .when(open && has_logs, |bar| {
                bar.child(
                    Button::new("copy-logs")
                        .small()
                        .ghost()
                        .label("Copiar")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let logs = &this.launcher.read(cx).logs;
                            let text = logs.iter().cloned().collect::<Vec<_>>().join("\n");
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        })),
                )
                .child(
                    Button::new("clear-logs")
                        .small()
                        .ghost()
                        .label("Limpiar")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.launcher.update(cx, |launcher, cx| {
                                launcher.logs.clear();
                                cx.notify();
                            });
                        })),
                )
            })
            .child(
                disclosure("toggle-logs", open, if open { "Cerrar" } else { "Abrir" }).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.logs_open = !this.logs_open;
                        this.logs.scroll_to_bottom();
                        cx.notify();
                    }),
                ),
            );
        card()
            .flex_none()
            .py_2()
            .gap_2()
            .child(bar)
            .when(open, |card| {
                card.child(
                    div()
                        .id("logs")
                        .track_scroll(&self.logs)
                        .overflow_y_scroll()
                        .h(px(200.))
                        .mb_2()
                        .p_3()
                        .rounded(px(9.))
                        .bg(rgb(FIELD))
                        .font_family(MONO)
                        .text_size(px(11.))
                        .text_color(rgb(MUTED))
                        .when(!has_logs, |list| {
                            list.child("Todavía no hay nada que contar.")
                        })
                        .children(logs.iter().cloned()),
                )
            })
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
                        .text_size(px(15.))
                        .font_semibold()
                        .child(div().text_color(rgb(ACCENT)).child("RO"))
                        .child("-Launcher"),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap_3()
                    .p_3()
                    .child(self.render_sidebar(cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .child(
                                        div()
                                            .id("main")
                                            .size_full()
                                            .overflow_y_scroll()
                                            .child(self.render_page(cx)),
                                    )
                                    .children(self.render_error(cx)),
                            )
                            .child(self.render_logs(cx)),
                    ),
            )
    }
}

fn card() -> Div {
    v_flex()
        .gap_3()
        .px(px(18.))
        .py_4()
        .rounded(px(14.))
        .border_1()
        .border_color(rgb(LINE_SOFT))
        .bg(rgb(PANEL))
}

/// A page of its own, such as a form.
fn panel(title: &'static str) -> Div {
    card().gap_4().child(heading(title))
}

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(20.))
        .font_semibold()
        .truncate()
        .child(text.into())
}

/// Something the player should read, tinted with how serious it is.
fn notice(color: u32) -> Div {
    h_flex()
        .gap_3()
        .px(px(14.))
        .py(px(10.))
        .rounded(px(11.))
        .bg(rgb(color).opacity(0.1))
        .child(dot(color))
}

/// Every ordinary button of the window has this size.
fn action(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).small().h(px(32.)).px_3().label(label)
}

/// Opens and closes a part that is only needed now and then.
fn disclosure(id: &'static str, open: bool, label: impl Into<SharedString>) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .icon(if open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        })
        .label(label)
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

/// A label with its control below.
fn field(label: &'static str) -> Div {
    v_flex().gap_1().child(caption(label))
}

/// The name of a runner, or its path when it is no longer in the catalogue.
fn runner_name(launcher: &Launcher, path: &str) -> String {
    launcher
        .runners
        .iter()
        .find(|runner| runner.path == path)
        .map_or_else(|| path.to_string(), |runner| runner.name.clone())
}

/// A first guess at a server name: the program's name without its extension.
fn name_from(path: &Path) -> String {
    path.file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
