mod combat;
mod controls;
mod install;
mod loading;
mod motion;
mod play;
mod privacy;
mod question;
mod server_form;
mod servers;
mod settings;
mod storage;
#[cfg(test)]
mod tests;
mod tools;
mod updates;

use std::collections::HashSet;
use std::path::Path;

use futures::future::OptionFuture;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::InputState;
use gpui_kit::component::label::Label;
use gpui_kit::component::{IconName, Sizable, StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::installations::Installations;
use crate::launcher::{Activity, Launcher};
use crate::theme::*;
use combat::CombatView;
use install::InstallView;
use server_form::{Closed, ServerForm};
use tools::ToolsView;

pub use question::install as install_questions;

/// Height of the closed log.
const LOG_BAR: f32 = 42.;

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
    /// Folders of the stored environments the player opened to read more.
    unfolded: HashSet<String>,
    /// Server on screen the last time something changed.
    viewed: Option<String>,
    scroll: ScrollHandle,
    logs: ScrollHandle,
    log_lines: usize,
    logs_open: bool,
    /// Already asking whether to close.
    closing: bool,
}

enum Page {
    Main,
    Settings,
    Server(Entity<ServerForm>),
    Install(Entity<InstallView>),
}

impl Shell {
    pub fn new(
        launcher: Entity<Launcher>,
        installations: Entity<Installations>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&launcher, |this, launcher, cx| {
            // Follow new lines, unless the player went back to read earlier ones.
            let lines = launcher.read(cx).logged;
            if this.log_lines != lines {
                this.log_lines = lines;
                if at_the_end(&this.logs) {
                    this.logs.scroll_to_bottom();
                }
            }
            if this.viewed != launcher.read(cx).selected {
                this.viewed = launcher.read(cx).selected.clone();
                this.details = false;
                this.back_to_top();
            }
            if this.fields_for != launcher.read(cx).selected {
                this.fields.clear();
            }
            cx.notify();
        })
        .detach();
        cx.observe(&installations, |_, _, cx| cx.notify()).detach();
        let shell = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            shell
                .update(cx, |shell, cx| shell.may_close(window, cx))
                .unwrap_or(true)
        });
        Self {
            page: Page::Main,
            details: false,
            unfolded: HashSet::new(),
            fields: Vec::new(),
            fields_for: None,
            fields_missing: false,
            tools: cx.new(|cx| ToolsView::new(launcher.clone(), cx)),
            combat: cx.new(|cx| CombatView::new(launcher.clone(), window, cx)),
            viewed: None,
            scroll: ScrollHandle::new(),
            logs: ScrollHandle::new(),
            log_lines: 0,
            logs_open: false,
            closing: false,
            installations,
            launcher,
        }
    }

    /// Whether the window can go right now. If something would be lost, it asks first and closes on
    /// its own once the player agrees.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.closing {
            return false;
        }
        let saved = self.launcher.read(cx).saved();
        if saved && self.goodbye(cx).is_none() {
            return true;
        }
        self.closing = true;
        let last_try = (!saved).then(|| self.launcher.read(cx).backend.save_again());
        cx.spawn_in(window, async move |this, cx| {
            let mut agreed = true;
            match OptionFuture::from(last_try).await {
                Some(Err(error)) => {
                    let title = "¿Cerrar sin guardar tus últimos cambios?";
                    agreed = ask(&this, title, &error, "Cerrar sin guardar", cx).await;
                }
                Some(Ok(_)) => {
                    let written = |launcher: &mut Launcher, cx: &mut Context<Launcher>| {
                        launcher.unsaved = None;
                        cx.notify();
                    };
                    this.update(cx, |this, cx| this.launcher.update(cx, written))
                        .ok();
                }
                None => {}
            }
            // Looked at now: a game may have closed, or opened, while saving.
            let goodbye = this
                .read_with(cx, |this, cx| this.goodbye(cx))
                .ok()
                .flatten();
            if let Some((title, detail)) = goodbye.filter(|_| agreed) {
                agreed = ask(&this, &title, detail, "Cerrar todo", cx).await;
            }
            this.update_in(cx, |this, window, _| {
                this.closing = false;
                if agreed {
                    window.remove_window();
                }
            })
        })
        .detach();
        false
    }

    /// What closing the launcher would take with it.
    fn goodbye(&self, cx: &App) -> Option<(String, &'static str)> {
        let launcher = self.launcher.read(cx);
        let starting = usize::from(launcher.activity == Activity::Launching);
        match launcher.clients.len().max(starting) {
            0 => self.installations.read(cx).running().then(|| {
                (
                    "¿Detener la instalación en curso?".into(),
                    "Sus archivos se conservan y podrás volver a ejecutarla.",
                )
            }),
            1 => Some((
                "¿Cerrar también el juego?".into(),
                "El juego se cierra junto con el launcher.",
            )),
            games => Some((
                format!("¿Cerrar también los {games} juegos abiertos?"),
                "Los juegos se cierran junto con el launcher.",
            )),
        }
    }

    fn show_main(&mut self, cx: &mut Context<Self>) {
        self.page = Page::Main;
        self.launcher
            .update(cx, |launcher, _| launcher.storage = None);
        self.unfolded.clear();
        self.fields.clear();
        self.back_to_top();
        cx.notify();
    }

    fn back_to_top(&self) {
        self.scroll.set_offset(Point::default());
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

    fn render_page(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, page) = match &self.page {
            Page::Server(form) => ("page-server", div().child(form.clone())),
            Page::Install(view) => ("page-install", div().child(view.clone())),
            Page::Settings => ("page-settings", div().child(self.render_settings(cx))),
            Page::Main => (
                "page-main",
                v_flex()
                    .gap_3()
                    .child(self.render_server(window, cx))
                    .when(self.launcher.read(cx).selected.is_some(), |page| {
                        page.child(self.combat.clone())
                    }),
            ),
        };
        motion::appear(id, page)
    }

    /// Changes that are on screen and not on disk. It stays until they are written.
    fn render_unsaved(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let why = self.launcher.read(cx).unsaved.clone()?;
        let text = notice(WARN)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new("Cambios sin guardar").font_semibold())
                    .child(Label::new(why).text_size(px(11.)).text_color(rgb(MUTED))),
            )
            .child(
                action("save-again", "Reintentar").on_click(cx.listener(|this, _, _, cx| {
                    this.launcher
                        .update(cx, |launcher, cx| launcher.save_again(cx));
                })),
            );
        Some(motion::appear("unsaved", text))
    }

    /// The last thing that went wrong, over whatever page is open so that nothing moves.
    fn render_error(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let error = self.launcher.read(cx).error.clone()?;
        let id = SharedString::from(format!("error-{error}"));
        let text = notice(BAD)
            .child(
                div()
                    .id("error-text")
                    .flex_1()
                    .min_w_0()
                    .max_h(px(200.))
                    .overflow_y_scroll()
                    .child(error),
            )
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
        Some(motion::appear(
            id,
            div()
                .absolute()
                .bottom(px(LOG_BAR + 10.))
                .left_0()
                .right_0()
                .rounded(px(11.))
                .border_1()
                .border_color(rgb(BAD).opacity(0.4))
                .bg(rgb(PANEL))
                .shadow_lg()
                .occlude()
                .child(text),
        ))
    }

    /// One line with the latest news. The whole log opens upwards, over the page.
    fn render_logs(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let logs = &self.launcher.read(cx).logs;
        let open = self.logs_open;
        let last = logs.back().cloned().unwrap_or_default();
        let has_logs = !logs.is_empty();
        let bar = h_flex()
            .h(px(LOG_BAR - 2.))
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
                            let text = privacy::without_owner(&text);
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
                disclosure("toggle-logs", open, if open { "Cerrar" } else { "Abrir" })
                    .min_w(px(84.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.logs_open = !this.logs_open;
                        this.logs.scroll_to_bottom();
                        cx.notify();
                    })),
            );
        let list = motion::unfold("log-list", open, window, cx, |cx| {
            let logs = &self.launcher.read(cx).logs;
            div().pt_3().child(
                div()
                    .id("logs")
                    .track_scroll(&self.logs)
                    .overflow_y_scroll()
                    .h(px(240.))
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
        });
        div().relative().flex_none().h(px(LOG_BAR)).child(
            card()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .py_0()
                .gap_0()
                .occlude()
                .when(list.is_some(), |card| card.shadow_lg())
                .children(list)
                .child(bar),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        crate::script::DRAWN.with(|drawn| drawn.set(drawn.get() + 1));
        v_flex()
            .size_full()
            .bg(rgb(SURFACE))
            .text_color(rgb(INK))
            .font_family(SANS)
            .text_size(px(13.))
            .child(
                TitleBar::new()
                    .on_close_window(cx.listener(|this, _, window, cx| {
                        if this.may_close(window, cx) {
                            window.remove_window();
                        }
                    }))
                    .child(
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
                    .child(self.render_sidebar(window, cx))
                    .child(
                        v_flex()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .child(
                                div()
                                    .id("main")
                                    .flex_1()
                                    .min_h_0()
                                    .track_scroll(&self.scroll)
                                    .overflow_y_scroll()
                                    .child(self.render_page(window, cx)),
                            )
                            .children(self.render_unsaved(cx))
                            .child(self.render_logs(window, cx))
                            .children(self.render_error(cx)),
                    ),
            )
    }
}

/// Asks before closing. The answer is no if the window goes away meanwhile.
async fn ask(
    shell: &WeakEntity<Shell>,
    title: &str,
    detail: &str,
    action: &'static str,
    cx: &mut AsyncWindowContext,
) -> bool {
    let answer = shell.update_in(cx, |_, window, cx| {
        window.prompt(
            PromptLevel::Warning,
            title,
            Some(detail),
            &[PromptButton::ok(action), PromptButton::cancel("Cancelar")],
            cx,
        )
    });
    match answer {
        Ok(answer) => answer.await == Ok(0),
        Err(_) => false,
    }
}

/// Whether the last line is in view, give or take one.
fn at_the_end(list: &ScrollHandle) -> bool {
    list.max_offset().y + list.offset().y < px(24.)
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
