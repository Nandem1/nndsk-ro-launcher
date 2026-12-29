//! Controls that edit a saved value: they show what is saved and report only finished edits.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Disableable, Selectable, Sizable, h_flex};
use gpui_kit::*;

use super::caption;
use crate::theme::*;

type Commit<T> = Rc<dyn Fn(T, &mut App)>;

/// A text field that commits on Enter or when the player leaves it, not on every key: a half-typed
/// percentage must never reach a running tool.
pub struct Draft {
    input: Entity<InputState>,
    saved: SharedString,
    commit: Commit<String>,
}

impl Draft {
    pub fn new(
        saved: impl Into<SharedString>,
        commit: impl Fn(String, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let saved = saved.into();
        cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(saved.clone()));
            cx.subscribe_in(&input, window, |this: &mut Self, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.finish(window, cx);
                }
            })
            .detach();
            Self {
                input,
                saved,
                commit: Rc::new(commit),
            }
        })
    }

    /// Reports a pending edit. The field goes back to the saved value until `show` brings the new
    /// one, so a rejected edit does not stay on screen as if it were in use.
    pub fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value();
        if typed == self.saved {
            return;
        }
        let saved = self.saved.clone();
        self.input
            .update(cx, |input, cx| input.set_value(saved, window, cx));
        (self.commit.clone())(typed.to_string(), cx);
    }

    pub fn show(
        &mut self,
        saved: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saved = saved.into();
        if self.saved != saved {
            self.saved = saved.clone();
            self.input
                .update(cx, |input, cx| input.set_value(saved, window, cx));
        }
    }

    pub fn field(
        this: &Entity<Self>,
        name: impl Into<SharedString>,
        disabled: bool,
        cx: &App,
    ) -> AnyElement {
        let draft = this.clone();
        div()
            // Most of the window does not take focus, so clicking away would not blur the field:
            // the player would see a value that is not the one in use.
            .on_mouse_down_out(move |_, window, cx| {
                draft.update(cx, |draft, cx| draft.finish(window, cx));
            })
            .child(
                Input::new(&this.read(cx).input)
                    .small()
                    .disabled(disabled)
                    .aria_label(name),
            )
            .into_any_element()
    }
}

/// A slider in milliseconds that commits when released.
pub struct Dial {
    slider: Entity<SliderState>,
    range: (u64, u64),
    saved: u64,
}

impl Dial {
    pub fn new(
        saved: u64,
        range: (u64, u64),
        commit: impl Fn(u64, &mut App) + 'static,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(range.0 as f32)
                    .max(range.1 as f32)
                    .step(1.)
                    .default_value(saved as f32)
            });
            cx.subscribe(&slider, move |_, _, event, cx| match event {
                SliderEvent::Change(_) => cx.notify(),
                SliderEvent::Release(value) => commit(value.end().round() as u64, cx),
            })
            .detach();
            Self {
                slider,
                range,
                saved,
            }
        })
    }

    pub fn show(&mut self, saved: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.saved != saved {
            self.saved = saved;
            self.slider
                .update(cx, |slider, cx| slider.set_value(saved as f32, window, cx));
        }
    }

    pub fn row(this: &Entity<Self>, label: &'static str, disabled: bool, cx: &App) -> Div {
        let dial = this.read(cx);
        let shown = dial.slider.read(cx).value().end().round() as u64;
        // A saved value beyond the slider is shown as it is, not as the nearest end.
        let shown = if shown == dial.saved.clamp(dial.range.0, dial.range.1) {
            dial.saved
        } else {
            shown
        };
        h_flex()
            .gap_3()
            .child(caption(label).flex_none())
            .child(
                Slider::new(&dial.slider)
                    .flex_1()
                    .disabled(disabled)
                    .accessibility_label(label),
            )
            .child(
                caption(format!("{shown}ms"))
                    .flex_none()
                    .w(px(44.))
                    .text_right()
                    .font_family(MONO),
            )
    }
}

/// A button that opens a list and reports the chosen entry.
pub fn picker(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    options: Vec<(SharedString, String)>,
    disabled: bool,
    pick: impl Fn(&str, &mut App) + 'static,
) -> impl IntoElement {
    let label = label.into();
    let pick = Rc::new(pick);
    Button::new(id)
        .small()
        .outline()
        .label(label.clone())
        .dropdown_caret(true)
        .disabled(disabled || options.is_empty())
        .dropdown_menu(move |menu, _, _| {
            options.iter().fold(
                menu.scrollable(true).max_h(px(260.)),
                |menu, (name, value)| {
                    let (pick, value) = (pick.clone(), value.clone());
                    menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(*name == label)
                            .on_click(move |_, _, cx| pick(&value, cx)),
                    )
                },
            )
        })
}

pub fn key_options<'a>(keys: impl IntoIterator<Item = &'a str>) -> Vec<(SharedString, String)> {
    keys.into_iter()
        .map(|key| (key.to_string().into(), key.to_string()))
        .collect()
}

/// A key of the on-screen keyboard.
pub fn key_cap(
    id: impl Into<ElementId>,
    key: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    click: impl Fn(&mut App) + 'static,
) -> Button {
    let button = Button::new(id)
        .small()
        .label(key)
        .selected(active)
        .disabled(disabled)
        .h(px(28.))
        .min_w(px(32.))
        .font_family(MONO)
        .on_click(move |_, _, cx| click(cx));
    if active { button.primary() } else { button }
}

/// Asks the desktop for a file or folder. Without a file portal the player can still type the path,
/// so the failure is a message, not a dead end.
pub fn browse<V: 'static>(
    folder: bool,
    window: &mut Window,
    cx: &mut Context<V>,
    done: impl FnOnce(&mut V, Result<PathBuf, String>, &mut Window, &mut Context<V>) + 'static,
) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: !folder,
        directories: folder,
        multiple: false,
        prompt: Some("Elegir".into()),
    });
    cx.spawn_in(window, async move |this, cx| {
        let result = match chosen.await {
            Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                Some(path) => Ok(path),
                None => return,
            },
            Ok(Err(error)) => Err(format!("No se pudo abrir el selector: {error}")),
            Ok(Ok(None)) | Err(_) => return,
        };
        this.update_in(cx, |this, window, cx| done(this, result, window, cx))
            .ok();
    })
    .detach();
}

/// Asks before something that cannot be undone from here.
pub fn confirm<V: 'static>(
    question: &str,
    detail: &str,
    action: &'static str,
    window: &mut Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, &mut Context<V>) + 'static,
) {
    let answer = window.prompt(
        PromptLevel::Warning,
        question,
        Some(detail),
        &[PromptButton::ok(action), PromptButton::cancel("Cancelar")],
        cx,
    );
    cx.spawn(async move |this, cx| {
        if answer.await == Ok(0) {
            this.update(cx, then).ok();
        }
    })
    .detach();
}
