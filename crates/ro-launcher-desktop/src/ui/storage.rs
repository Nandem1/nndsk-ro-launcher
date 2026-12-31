//! What the environments take on disk, inside the settings.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Disableable, IconName, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::models::disk::{DiskSize, EnvironmentUse, StoredEnvironment};

use super::settings::item;
use super::{Shell, action, dot};
use crate::launcher::Storage;
use crate::theme::*;

/// Its state in a word or two, and what that means for the player.
fn describe(usage: &EnvironmentUse) -> (u32, &'static str, &'static str) {
    match usage {
        EnvironmentUse::Current => (OK, "Actual", "Es el que usarás al jugar."),
        EnvironmentUse::MaybeCurrent => (
            INFO,
            "Puede estar en uso",
            "Coincide el tipo de runner, pero no se pudo confirmar si es este.",
        ),
        EnvironmentUse::Previous => (
            OUTLINE,
            "Anterior",
            "Ahora usas otro entorno para este servidor.",
        ),
        EnvironmentUse::Orphan => (
            OUTLINE,
            "Sin servidor",
            "El servidor ya no está en tu lista.",
        ),
        EnvironmentUse::Installation => (
            INFO,
            "Instalación",
            "Es de un juego que instalaste desde aquí.",
        ),
        EnvironmentUse::Shared => (
            OUTLINE,
            "Compartido",
            "Las versiones anteriores lo usaban para todos los servidores.",
        ),
        EnvironmentUse::Legacy => (
            OUTLINE,
            "Antiguo",
            "Se creó antes de que el launcher anotara de quién es cada uno.",
        ),
        EnvironmentUse::Backup => (
            INFO,
            "Respaldo",
            "Es la copia que se guarda al rearmar un entorno.",
        ),
        EnvironmentUse::Unfinished => (
            WARN,
            "Preparación incompleta",
            "La preparación de este entorno no terminó.",
        ),
        EnvironmentUse::Unverified(_) => (
            WARN,
            "Sin verificar",
            "No se pudo confirmar de quién es o si está en uso.",
        ),
    }
}

/// Enough of a runner's name to tell it from another. The whole name is in the details.
fn short_runner(name: &str) -> &str {
    if name.starts_with('/') {
        // One that is not offered any more is only known by its program.
        let common = [
            "", "usr", "local", "bin", "files", "wine", "wine64", "proton",
        ];
        let own = name.rsplit('/').find(|part| !common.contains(part));
        return own.or_else(|| name.rsplit('/').next()).unwrap_or(name);
    }
    let name = name.split(" · ").next().unwrap_or(name);
    name.split(" Staging/").next().unwrap_or(name)
}

/// Whose it is and, apart, what made it: a long server name is cut before what tells its rows apart.
type Title = (String, String);

fn title(one: &StoredEnvironment) -> Title {
    let owner = one.owner.as_deref().unwrap_or(match one.usage {
        EnvironmentUse::Orphan => "Servidor quitado",
        _ => "Entorno sin identificar",
    });
    let runner = one.runner.as_deref().map(short_runner);
    (
        owner.into(),
        runner.map_or_else(String::new, |runner| format!(" · {runner}")),
    )
}

/// The titles of the whole list. Two rows that would read the same also say which folder they are.
fn titles(all: &[StoredEnvironment]) -> Vec<Title> {
    let plain: Vec<_> = all
        .iter()
        .map(|one| (title(one), describe(&one.usage).1))
        .collect();
    all.iter()
        .zip(&plain)
        .map(|(one, own)| {
            if plain.iter().filter(|other| *other == own).count() == 1 {
                return own.0.clone();
            }
            // The start of a folder's name is its server and the end is its runner.
            let folder = one.path.rsplit('/').next().unwrap_or(&one.path);
            let letters: Vec<char> = folder.chars().collect();
            let folder = match letters.len() {
                0..=12 => folder.to_string(),
                many => {
                    let (start, end) = (&letters[..4], &letters[many - 4..]);
                    format!("{}…{}", String::from_iter(start), String::from_iter(end))
                }
            };
            let (owner, runner) = &own.0;
            (owner.clone(), format!("{runner} ({folder})"))
        })
        .collect()
}

const MB: u64 = 1_000_000;
const GB: u64 = 1_000 * MB;

fn bytes(count: u64) -> String {
    // Rounded first, so 999,9 MB never reads as 1000 MB.
    if count + MB / 2 >= GB {
        let tenths = (count + GB / 20) / (GB / 10);
        format!("{},{} GB", tenths / 10, tenths % 10)
    } else if count >= MB {
        format!("{} MB", (count + MB / 2) / MB)
    } else {
        "Menos de 1 MB".into()
    }
}

/// What could be read of something that takes more. Never rounded up, and nothing if it says
/// too little.
fn at_least(count: u64) -> Option<String> {
    let step = if count >= GB { GB / 10 } else { MB };
    (count >= MB).then(|| format!("Al menos {}", bytes(count / step * step)))
}

fn measured(size: Option<&DiskSize>, done: bool) -> String {
    match size {
        Some(size) if size.complete => bytes(size.bytes),
        Some(size) => at_least(size.bytes).unwrap_or_else(|| "Medición parcial".into()),
        None if done => "Sin medir".into(),
        None => "Midiendo...".into(),
    }
}

/// The first line: how much everything takes.
fn summary(storage: Option<&Storage>) -> String {
    let Some(storage) = storage else {
        return "Todavía no se revisa este disco.".into();
    };
    if let Some(error) = &storage.error {
        return error.clone();
    }
    let Some(environments) = &storage.environments else {
        return "Buscando entornos...".into();
    };
    let count = match environments.len() {
        0 => return "Todavía no hay entornos en este equipo.".into(),
        1 => "1 entorno".to_string(),
        many => format!("{many} entornos"),
    };
    let total = match storage.total() {
        (total, true) => Some(bytes(total)),
        (total, false) if storage.done => at_least(total),
        _ => return format!("{count}. Midiendo cuánto ocupan..."),
    };
    match total {
        Some(total) => format!("{total} en {count}, sin contar los runners ni la caché."),
        None => format!("{count}. No se pudo medir cuánto ocupan."),
    }
}

impl Shell {
    pub(super) fn render_storage(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let storage = launcher.storage.as_ref();
        let done = storage.is_none_or(|storage| storage.done || storage.error.is_some());
        let failed = storage.is_some_and(|storage| storage.error.is_some());
        let loaded = launcher.loaded();
        let refresh = self.launcher.clone();
        let detail = v_flex()
            .child(Label::new(summary(storage)).when(failed, |line| line.text_color(rgb(BAD))))
            .child(small(
                "Un entorno es la carpeta que Wine o Proton prepara para ejecutar un juego. \
                 Un servidor puede tener varios.",
            ));
        let rows: Vec<_> = storage
            .and_then(|storage| storage.environments.as_ref().map(|all| (storage, all)))
            .into_iter()
            .flat_map(|(storage, all)| {
                let titles = titles(all).into_iter().zip(all).enumerate();
                titles.map(|(index, (title, one))| {
                    let size = measured(storage.sizes.get(&one.path), done);
                    self.stored_row(index, title, one, size, cx)
                })
            })
            .collect();
        item(
            "Almacenamiento",
            detail,
            action("refresh-storage", "Actualizar")
                .disabled(!done || !loaded)
                .on_click(move |_, _, cx| {
                    refresh.update(cx, |launcher, cx| launcher.look_at_storage(cx));
                }),
        )
        .children(rows)
    }

    fn stored_row(
        &self,
        index: usize,
        (owner, runner): Title,
        one: &StoredEnvironment,
        size: String,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (color, state, meaning) = describe(&one.usage);
        let open = self.unfolded.contains(&one.path);
        let path = one.path.clone();
        let more = Button::new(("environment-more", index))
            .small()
            .ghost()
            .icon(if open {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })
            .accessibility_label(format!("Detalles de {owner}{runner}"))
            .aria_expanded(open)
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.unfolded.remove(&path) {
                    this.unfolded.insert(path.clone());
                }
                cx.notify();
            }));
        v_flex()
            .id(("environment", index))
            .gap_2()
            .px_3()
            .py_2()
            .rounded(px(9.))
            .bg(rgb(RAISED))
            .child(
                h_flex()
                    .gap_3()
                    .child(dot(color))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .child(Label::new(owner).font_semibold().min_w_0().truncate())
                                    .when(!runner.is_empty(), |line| {
                                        let runner = Label::new(runner).font_semibold();
                                        line.child(
                                            runner.flex_none().max_w(relative(0.75)).truncate(),
                                        )
                                    }),
                            )
                            .child(small(format!("{state} · {meaning}")))
                            .when(one.holds_game, |about| {
                                about.child(
                                    small("Protegido para conservar datos del juego.")
                                        .text_color(rgb(INK)),
                                )
                            }),
                    )
                    .child(
                        Label::new(size)
                            .flex_none()
                            .w(px(130.))
                            .text_right()
                            .font_family(MONO),
                    )
                    .child(more),
            )
            .when(open, |row| row.child(details(one)))
            .test_support()
    }
}

/// What is only needed to look for it by hand or to ask for help.
fn details(one: &StoredEnvironment) -> impl IntoElement + use<> {
    let reason = match &one.usage {
        EnvironmentUse::Unverified(reason) => Some(reason.clone()),
        _ => None,
    };
    let modified = one.modified.map(|day| day.format("%d-%m-%Y").to_string());
    let lines = [
        ("Motivo", reason),
        ("Runner", one.runner.clone()),
        ("Carpeta", Some(one.path.clone())),
        ("Carpeta modificada el", modified),
    ];
    v_flex().pl(px(20.)).gap_1().children(
        lines
            .into_iter()
            .filter_map(|(name, value)| Some(small(format!("{name}: {}", value?)))),
    )
}

/// A caption the window tests can read.
fn small(text: impl Into<SharedString>) -> Label {
    Label::new(text).text_size(px(11.)).text_color(rgb(MUTED))
}

#[cfg(test)]
mod tests {
    use super::{at_least, bytes, short_runner};

    #[test]
    fn sizes_read_like_a_file_manager() {
        for (count, text) in [
            (0, "Menos de 1 MB"),
            (1_000_000, "1 MB"),
            (999_400_000, "999 MB"),
            (999_900_000, "1,0 GB"),
            (1_449_000_000, "1,4 GB"),
            (12_960_000_000, "13,0 GB"),
        ] {
            assert_eq!(bytes(count), text);
        }
    }

    #[test]
    fn a_partial_size_never_says_more_than_was_read() {
        assert_eq!(at_least(999_999), None);
        for (count, text) in [
            (1_999_999, "Al menos 1 MB"),
            (999_999_999, "Al menos 999 MB"),
            (1_990_000_000, "Al menos 1,9 GB"),
        ] {
            assert_eq!(at_least(count).as_deref(), Some(text));
        }
    }

    #[test]
    fn a_runner_keeps_what_tells_it_apart() {
        for (name, short) in [
            ("Wine 7.16 Staging/TkG amd64 · old-WoW64", "Wine 7.16"),
            ("nndsk-ro-proton 0.1.0-dev.3", "nndsk-ro-proton 0.1.0-dev.3"),
            ("/opt/wine-9.0/bin/wine", "wine-9.0"),
            ("/home/me/GE-Proton9-1/proton", "GE-Proton9-1"),
            ("/usr/bin/wine", "wine"),
        ] {
            assert_eq!(short_runner(name), short);
        }
    }
}
