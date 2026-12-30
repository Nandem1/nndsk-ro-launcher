//! The few movements of the window. They answer something the player did and never carry news: a
//! number, a state or an error shows its true value at once.
//!
//! Every one of them ends by itself, so a window where nothing happens draws nothing, and all of
//! them jump to the end when the system asks for less motion.

use std::time::Duration;

use gpui_kit::base::animation::{ease_in_out_cubic, ease_out_cubic};
use gpui_kit::base::{MotionReveal, Transition, transition};
use gpui_kit::*;

const QUICK: Duration = Duration::from_millis(140);
const UNFOLD: Duration = Duration::from_millis(180);

/// Goes to 1 while `on` and back to 0. A new `id` starts where it has to be, without moving.
pub fn toward(id: impl Into<SharedString>, on: bool, window: &mut Window, cx: &mut App) -> f32 {
    let policy = Transition::new(QUICK).ease(ease_out_cubic);
    transition(id.into(), if on { 1. } else { 0. }, policy, window, cx)
}

/// A part that opens below what was pressed. Leave no gap above it: `content` brings its own, so
/// that it opens with the rest.
pub fn unfold<E: IntoElement>(
    id: impl Into<SharedString>,
    open: bool,
    window: &mut Window,
    cx: &mut App,
    content: impl FnOnce(&mut App) -> E,
) -> Option<MotionReveal> {
    let id = id.into();
    let policy = Transition::new(UNFOLD).ease(ease_in_out_cubic);
    let shown = transition(id.clone(), if open { 1. } else { 0. }, policy, window, cx);
    (open || shown > 0.).then(|| {
        // It is measured on its own, so it has to ask for the whole width.
        let content = div().w_full().child(content(cx));
        MotionReveal::new(id, shown, content.into_any_element())
    })
}

/// Takes the edge off something that replaces what was there. It is readable from the first frame.
pub fn appear(id: impl Into<ElementId>, content: Div) -> impl IntoElement {
    let motion = Animation::new(QUICK).with_easing(ease_out_cubic);
    content.with_animation(id, motion, |content, shown| {
        content.opacity(0.6 + 0.4 * shown)
    })
}
