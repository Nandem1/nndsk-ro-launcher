//! Guided search for the addresses AutoPot reads. The player types what the game shows, changes it
//! in the game, and types it again until one address is left.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::api;
use ro_launcher_app::models::game_client::GameClientSnapshot;
use ro_launcher_app::models::server::ServerConfig;

use super::{Edit, note};
use crate::backend::Backend;
use crate::theme::*;
use crate::ui::caption;

/// `candidates` is set once the first search left more than one address.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Hp {
        candidates: Option<usize>,
    },
    Name,
    /// Level and map are only for Discord, so the player may stop here.
    Discord,
    Level {
        candidates: Option<usize>,
    },
    Map {
        candidates: Option<usize>,
    },
    Review,
}

/// The very process being searched.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Process {
    client: String,
    pid: u32,
}

impl Process {
    pub(super) fn of(client: &GameClientSnapshot) -> Option<Self> {
        Some(Self {
            client: client.client_id.clone(),
            pid: client.pid?,
        })
    }
}

type Commit = Rc<dyn Fn(&mut App, Edit)>;

#[derive(Default, Clone)]
struct Found {
    hp_base: Option<String>,
    values: Option<String>,
    name: Option<String>,
    level: Option<String>,
    job_level: Option<String>,
    map: Option<String>,
}

pub(super) struct Scanner {
    backend: Backend,
    commit: Commit,
    server: String,
    pub(super) process: Process,
    step: Step,
    input: Entity<InputState>,
    /// What was typed last for this value. Searching the same one again would filter nothing.
    previous: Option<String>,
    found: Found,
    busy: bool,
    cancelled: Arc<AtomicBool>,
    error: Option<String>,
}

impl EventEmitter<DismissEvent> for Scanner {}

enum Outcome {
    Narrowed(usize),
    Found(Found),
}

impl Scanner {
    pub(super) fn new(
        backend: Backend,
        server: &ServerConfig,
        process: Process,
        commit: impl Fn(&mut App, Edit) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(window, cx);
            }
        })
        .detach();
        let known = server.autopot.hp_base_override.clone();
        let mut scanner = Self {
            backend,
            commit: Rc::new(commit),
            server: server.name.clone(),
            process,
            step: Step::Review,
            input,
            previous: None,
            found: Found {
                hp_base: known.clone(),
                ..Default::default()
            },
            busy: false,
            cancelled: Arc::default(),
            error: None,
        };
        let first = if known.is_some() {
            Step::Name
        } else {
            Step::Hp { candidates: None }
        };
        scanner.go(first, window, cx);
        scanner
    }

    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.backend.cancel_memory_scan();
    }

    fn go(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let same_value = std::mem::discriminant(&step) == std::mem::discriminant(&self.step);
        if !same_value {
            self.previous = None;
        }
        self.step = step;
        self.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let typed = self.input.read(cx).value().trim().to_string();
        let checked = match self.step {
            Step::Hp { .. } => parse_number(&typed, u32::MAX).map(|hp| hp.to_string()),
            Step::Level { .. } => parse_number(&typed, 300).map(|level| level.to_string()),
            Step::Map { .. } => parse_map(&typed),
            Step::Name => Some(typed).filter(|name| !name.is_empty()),
            Step::Discord | Step::Review => return,
        };
        let Some(value) = checked else {
            self.error = Some("Ese valor no es válido".into());
            cx.notify();
            return;
        };
        if self.previous.as_ref() == Some(&value) {
            self.error = Some("Sigue igual. Cámbialo en el juego y escribe el nuevo valor".into());
            cx.notify();
            return;
        }
        self.previous = Some(value.clone());
        self.busy = true;
        self.error = None;
        let (step, found) = (self.step, self.found.clone());
        let request = self
            .backend
            .scan(self.cancelled.clone(), move |app, host| async move {
                search(&app, host, step, value, found).await
            });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(Outcome::Narrowed(count)) => {
                        this.go(refining(this.step, count), window, cx);
                    }
                    Ok(Outcome::Found(found)) => {
                        this.found = found;
                        this.go(after(this.step), window, cx);
                    }
                    Err(error) => {
                        // The backend forgets a refinement that failed, so start that value over.
                        this.previous = None;
                        this.go(restart(this.step), window, cx);
                        this.error = Some(error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let found = std::mem::take(&mut self.found);
        (self.commit)(cx, Box::new(move |server| apply(server, found)));
        cx.emit(DismissEvent);
    }

    fn jump(
        &self,
        id: &'static str,
        label: &'static str,
        step: Step,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .label(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.error = None;
                this.go(step, window, cx);
            }))
    }
}

async fn search(
    app: &ro_launcher_app::Application,
    host: ro_launcher_app::host::AppHost,
    step: Step,
    value: String,
    mut found: Found,
) -> Result<Outcome, String> {
    let number = || value.parse::<u32>().map_err(|error| error.to_string());
    match step {
        Step::Hp { candidates } => {
            let hp = number()?;
            let progress = match candidates {
                None => api::begin_autopot_memory_scan(host, app, hp).await?,
                Some(_) => api::refine_autopot_memory_scan(host, app, hp).await?,
            };
            let Some(layout) = progress.confirmed else {
                return Ok(Outcome::Narrowed(progress.candidate_count));
            };
            found.values = Some(format!(
                "HP {} / {} · SP {} / {}",
                layout.current_hp, layout.max_hp, layout.current_sp, layout.max_sp
            ));
            found.hp_base = Some(layout.hp_base);
        }
        Step::Name => {
            let base = found.hp_base.clone();
            let name = api::find_autopot_name_address(host, app, value, base).await?;
            found.name = Some(name.name_address);
        }
        Step::Level { candidates } => {
            let level = number()?;
            let progress = match candidates {
                None => {
                    let (name, base) = (found.name.clone(), found.hp_base.clone());
                    api::begin_autopot_level_scan(host, app, level, name, base).await?
                }
                Some(_) => api::refine_autopot_level_scan(host, app, level).await?,
            };
            let Some(address) = progress.confirmed else {
                return Ok(Outcome::Narrowed(progress.candidate_count));
            };
            found.level = Some(address.level_address);
            found.job_level = address.job_level_address;
        }
        Step::Map { candidates } => {
            let progress = match candidates {
                None => {
                    let (name, base) = (found.name.clone(), found.hp_base.clone());
                    let level = found.level.clone();
                    api::begin_autopot_map_scan(host, app, value, name, base, level).await?
                }
                Some(_) => api::refine_autopot_map_scan(host, app, value).await?,
            };
            let Some(address) = progress.confirmed else {
                return Ok(Outcome::Narrowed(progress.candidate_count));
            };
            found.map = Some(address.map_address);
        }
        Step::Discord | Step::Review => {}
    }
    Ok(Outcome::Found(found))
}

fn refining(step: Step, count: usize) -> Step {
    let candidates = Some(count);
    match step {
        Step::Hp { .. } => Step::Hp { candidates },
        Step::Level { .. } => Step::Level { candidates },
        Step::Map { .. } => Step::Map { candidates },
        other => other,
    }
}

fn restart(step: Step) -> Step {
    match step {
        Step::Hp { .. } => Step::Hp { candidates: None },
        Step::Level { .. } => Step::Level { candidates: None },
        Step::Map { .. } => Step::Map { candidates: None },
        other => other,
    }
}

fn after(step: Step) -> Step {
    match step {
        Step::Hp { .. } => Step::Name,
        Step::Name => Step::Discord,
        Step::Discord => Step::Level { candidates: None },
        Step::Level { .. } => Step::Map { candidates: None },
        Step::Map { .. } | Step::Review => Step::Review,
    }
}

/// Replaces the whole set: addresses of an older client must not mix with the new ones.
fn apply(server: &mut ServerConfig, found: Found) {
    let autopot = &mut server.autopot;
    autopot.profile_id = None;
    autopot.hp_base_override = found.hp_base;
    autopot.name_address_override = found.name;
    autopot.level_address_override = found.level;
    autopot.job_level_address_override = found.job_level;
    autopot.map_address_override = found.map;
}

fn parse_number(text: &str, max: u32) -> Option<u32> {
    text.parse().ok().filter(|value| (1..=max).contains(value))
}

fn parse_map(text: &str) -> Option<String> {
    let lower = text.trim().to_ascii_lowercase();
    let name = lower
        .strip_suffix(".rsw")
        .or_else(|| lower.strip_suffix(".gat"))
        .unwrap_or(&lower);
    let valid = |byte: u8| byte.is_ascii_alphanumeric() || b"_@-".contains(&byte);
    ((1..=39).contains(&name.len()) && name.bytes().all(valid)).then(|| name.to_string())
}

impl Render for Scanner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let left = |candidates: Option<usize>, first: &str, again: &str| match candidates {
            None => first.to_string(),
            Some(count) => format!("Quedan {count} posibles. {again}"),
        };
        let guide = match self.step {
            Step::Hp { candidates } => left(
                candidates,
                "Escribe el HP exacto que muestra el juego.",
                "Pierde o recupera HP y escribe el nuevo valor.",
            ),
            Step::Name => "Escribe el nombre exacto del personaje.".into(),
            Step::Discord => {
                "AutoPot ya tiene lo que necesita. Nivel y mapa son opcionales y sólo se muestran en Discord."
                    .into()
            }
            Step::Level { candidates } => left(
                candidates,
                "Escribe tu nivel base actual.",
                "Sube de nivel y escribe el nuevo.",
            ),
            Step::Map { candidates } => left(
                candidates,
                "Escribe el mapa donde estás, por ejemplo prontera.",
                "Cambia de mapa y escribe el nuevo.",
            ),
            Step::Review => "Revisa las direcciones antes de guardarlas.".into(),
        };
        let asks = !matches!(self.step, Step::Discord | Step::Review);
        let review = [
            ("HP", &self.found.hp_base),
            ("Valores", &self.found.values),
            ("Nombre", &self.found.name),
            ("Nivel", &self.found.level),
            ("Mapa", &self.found.map),
        ];
        v_flex()
            .gap_3()
            .child(
                div()
                    .font_semibold()
                    .child(format!("Encontrar memoria de {}", self.server)),
            )
            .child(caption(guide))
            .when(asks, |form| {
                form.child(Input::new(&self.input).disabled(self.busy))
            })
            .when(self.step == Step::Review, |form| {
                form.children(review.into_iter().map(|(label, value)| {
                    let value = value.clone().unwrap_or_else(|| "No configurado".into());
                    h_flex()
                        .justify_between()
                        .child(caption(label))
                        .child(caption(value).font_family(MONO).text_color(rgb(INK)))
                }))
            })
            .when(self.busy, |form| form.child(note(WARN, "Buscando...")))
            .when_some(self.error.clone(), |form, error| {
                form.child(note(BAD, error))
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("scan-cancel")
                            .small()
                            .ghost()
                            .label("Cancelar")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                    )
                    .child(div().flex_1())
                    .map(|row| match self.step {
                        Step::Name if self.found.values.is_none() => row.child(self.jump(
                            "scan-hp",
                            "Buscar HP de nuevo",
                            Step::Hp { candidates: None },
                            cx,
                        )),
                        Step::Name => {
                            row.child(self.jump("scan-skip", "Omitir nombre", Step::Review, cx))
                        }
                        Step::Discord => row
                            .child(self.jump("scan-skip", "Omitir", Step::Review, cx))
                            .child(
                                self.jump("scan-level", "Continuar", after(self.step), cx)
                                    .primary(),
                            ),
                        Step::Level { .. } | Step::Map { .. } => {
                            row.child(self.jump("scan-skip", "Omitir", Step::Review, cx))
                        }
                        Step::Hp { .. } | Step::Review => row,
                    })
                    .when(asks, |row| {
                        row.child(
                            Button::new("scan-go")
                                .small()
                                .primary()
                                .label("Buscar")
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.submit(window, cx)),
                                ),
                        )
                    })
                    .when(self.step == Step::Review, |row| {
                        row.child(
                            Button::new("scan-save")
                                .small()
                                .primary()
                                .label("Guardar direcciones")
                                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` brings its own `test`.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn what_the_player_types_is_checked_before_searching() {
        assert_eq!(parse_number("13619", u32::MAX), Some(13619));
        for bad in ["0", "-1", "12a", "", "4294967296"] {
            assert_eq!(parse_number(bad, u32::MAX), None, "{bad}");
        }
        assert_eq!(parse_number("301", 300), None);
        assert_eq!(parse_map(" Prontera.rsw "), Some("prontera".into()));
        assert_eq!(parse_map("pay_dun00"), Some("pay_dun00".into()));
        for bad in ["", ".gat", "dos palabras", "ñandú", &"a".repeat(40)] {
            assert_eq!(parse_map(bad), None, "{bad}");
        }
    }

    #[test]
    fn saving_replaces_every_older_address() {
        let mut server = ServerConfig::new("S", "/game/Ragexe.exe");
        server.autopot.profile_id = Some("old".into());
        server.autopot.map_address_override = Some("0x1".into());
        apply(
            &mut server,
            Found {
                hp_base: Some("0x2".into()),
                ..Default::default()
            },
        );
        assert_eq!(server.autopot.hp_base_override.as_deref(), Some("0x2"));
        assert!(server.autopot.map_address_override.is_none());
        assert!(server.autopot.profile_id.is_none());
        server.validate().unwrap();
    }
}
