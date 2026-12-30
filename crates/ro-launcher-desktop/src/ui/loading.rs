//! Shapes shown while an answer is on its way. They are as big as what replaces them, and still:
//! an answer can take long, and the window must cost nothing next to a game.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::card;
use crate::theme::*;

/// Height of the changing part of the server card.
pub const SLOT: f32 = 40.;

/// Height of a server in the list.
pub const ROW: f32 = 52.;

fn shape(width: f32, height: f32) -> Div {
    div()
        .w(px(width))
        .h(px(height))
        .rounded(px(7.))
        .bg(rgb(RAISED))
}

pub fn loading_buttons() -> Div {
    h_flex()
        .gap_2()
        .children([132., 104., 104.].map(|width| shape(width, 32.)))
}

pub fn loading_rows() -> Vec<Div> {
    [96., 132., 80.]
        .map(|width| {
            v_flex()
                .h(px(ROW))
                .pl(px(28.))
                .justify_center()
                .gap_2()
                .child(shape(width, 12.))
                .child(shape(72., 9.))
        })
        .into()
}

/// The main page before the servers were read.
pub fn loading_page() -> Div {
    let tool = || {
        card()
            .flex_1()
            .h(px(325.))
            .gap_4()
            .child(shape(96., 16.))
            .child(shape(180., 10.))
            .children([32.; 4].map(|height| shape(0., height).w_full()))
    };
    v_flex()
        .gap_3()
        .child(
            card()
                .child(
                    h_flex()
                        .justify_between()
                        .child(
                            v_flex()
                                .h(px(59.))
                                .justify_center()
                                .gap_3()
                                .child(shape(160., 20.))
                                .child(shape(240., 11.)),
                        )
                        .child(shape(160., 40.)),
                )
                .child(
                    v_flex()
                        .pt_3()
                        .h(px(SLOT + 13.))
                        .justify_center()
                        .child(loading_buttons()),
                ),
        )
        .child(shape(240., 34.))
        .child(h_flex().gap_3().child(tool()).child(tool()))
}
