//! The bottom panel, under the workspace.

use gpui_kit::{IntoElement, ParentElement as _, Styled as _, div, px};

use crate::theme::Palette;

/// The panel under the workspace; a stand-in for the terminal it's to hold.
pub fn panel(p: Palette) -> impl IntoElement {
    div()
        .h(px(200.))
        .flex_shrink_0()
        .border_t_1()
        .border_color(p.hairline)
        .p_3()
        .font_family(p.mono)
        .text_sm()
        .text_color(p.muted)
        .bg(p.sunken)
        .child("Terminal")
}
