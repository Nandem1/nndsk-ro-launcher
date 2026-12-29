//! The box that asks before something that cannot be undone. GPUI's own cuts long explanations.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::caption;
use crate::theme::*;

struct Question {
    text: String,
    detail: Option<String>,
    answers: Vec<PromptButton>,
    focus: FocusHandle,
}

/// Every `window.prompt` uses it from here on.
pub fn install(cx: &mut App) {
    cx.set_prompt_builder(|_, text, detail, answers, handle, window, cx| {
        let question = cx.new(|cx| Question {
            text: text.into(),
            detail: detail.map(Into::into),
            answers: answers.to_vec(),
            focus: cx.focus_handle(),
        });
        handle.with_view(question, window, cx)
    });
}

/// GPUI takes the box away without drawing the window again, so ask for it.
fn reply(index: usize, window: &mut Window, cx: &mut Context<Question>) {
    cx.emit(PromptResponse(index));
    window.refresh();
}

impl EventEmitter<PromptResponse> for Question {}

impl Focusable for Question {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The action comes first in the list and is drawn last, next to where it will be clicked.
        let answers = self
            .answers
            .iter()
            .enumerate()
            .rev()
            .map(|(index, answer)| {
                Button::new(index)
                    .label(answer.label().clone())
                    .map(|button| {
                        if answer.is_cancel() {
                            button.ghost()
                        } else {
                            button.primary()
                        }
                    })
                    .on_click(cx.listener(move |_, _, window, cx| reply(index, window, cx)))
            });
        v_flex()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let cancel = this.answers.iter().position(PromptButton::is_cancel);
                if let Some(index) = cancel.filter(|_| event.keystroke.key == "escape") {
                    reply(index, window, cx);
                }
            }))
            .occlude()
            .size_full()
            .items_center()
            .justify_center()
            .bg(rgba(0x000000A0))
            .font_family(SANS)
            .text_color(rgb(INK))
            .child(
                v_flex()
                    .w(px(440.))
                    .gap_3()
                    .p(px(18.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(PANEL))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_semibold()
                            .child(self.text.clone()),
                    )
                    .children(
                        self.detail
                            .clone()
                            .map(|detail| caption(detail).text_size(px(12.))),
                    )
                    .child(h_flex().gap_2().justify_end().children(answers)),
            )
    }
}
