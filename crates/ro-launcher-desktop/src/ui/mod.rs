mod combat;
mod controls;
mod install;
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

/// The whole window: servers, settings and play on the left; the current page and logs on the
/// right.
pub struct Shell {
    launcher: Entity<Launcher>,
    installations: Entity<Installations>,
    page: Page,
    /// Server whose removal waits for a second click.
    removing: Option<String>,
    /// Launch values the player is typing, for one launch only.
    fields: Vec<(String, Entity<InputState>)>,
    /// Server those values are for. They must never be sent to another one.
    fields_for: Option<String>,
    tools: Entity<ToolsView>,
    combat: Entity<CombatView>,
    /// The environment check, explained.
    details: bool,
    logs: ScrollHandle,
    log_lines: usize,
}

enum Page {
    Main,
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
            removing: None,
            details: false,
            fields: Vec::new(),
            fields_for: None,
            tools: cx.new(|cx| ToolsView::new(launcher.clone(), cx)),
            combat: cx.new(|cx| CombatView::new(launcher.clone(), window, cx)),
            logs: ScrollHandle::new(),
            log_lines: 0,
            installations,
            launcher,
        }
    }

    fn show_main(&mut self, cx: &mut Context<Self>) {
        self.page = Page::Main;
        self.removing = None;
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
            Page::Main => v_flex()
                .gap_3()
                .child(self.render_status(cx))
                .child(self.tools.clone())
                .child(self.combat.clone())
                .into_any_element(),
        }
    }

    fn render_logs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let logs = &self.launcher.read(cx).logs;
        let buttons = h_flex()
            .absolute()
            .top(px(14.))
            .right(px(18.))
            .gap_1()
            .child(
                Button::new("copy-logs")
                    .xsmall()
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
                    .xsmall()
                    .ghost()
                    .label("Limpiar")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.launcher.update(cx, |launcher, cx| {
                            launcher.logs.clear();
                            cx.notify();
                        });
                    })),
            );
        let has_logs = !logs.is_empty();
        panel("Logs")
            .relative()
            .flex_none()
            .h(px(150.))
            .when(has_logs, |panel| panel.child(buttons))
            .child(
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
                            .child(self.render_settings(cx))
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
                                    .child(self.render_page(cx)),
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

/// Opens and closes the part of a panel that is only needed now and then.
fn details_button(id: &'static str, open: bool) -> Button {
    Button::new(id)
        .xsmall()
        .ghost()
        .icon(if open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        })
        .label("Detalles")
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
