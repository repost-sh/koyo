//! Add Device (`docs/remote.md` 10.1): a code this Mac's gateway made, drawn for a phone to scan
//! and written for a computer to type, and what it lets the device that uses it do.

use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};
use koyo_gateway_control::Code;
use koyo_host::remote::{self, CODE_NOTE};

use super::qr;
use crate::modal::{self, Button, FOOTER, HEADING_LINE, PADDING, SMALL_LINE, Tone};
use crate::theme;

const WIDTH: f32 = 420.;
const GAP: f32 = 12.;
/// How big the drawn code is, its quiet zone in it.
const DRAWN: f32 = 216.;
/// The written code's line.
const WRITTEN: f32 = 26.;
/// The lines the note under it takes.
const NOTE_LINES: f32 = 3.;
const HEIGHT: f32 = 2. * PADDING
    + HEADING_LINE
    + GAP
    + DRAWN
    + GAP
    + WRITTEN
    + GAP
    + NOTE_LINES * SMALL_LINE
    + GAP
    + FOOTER;

/// Shows `code` over `window`.
pub(super) fn open(code: &Code, window: &mut Window, cx: &mut gpui_kit::App) {
    let shown = AddDevice {
        modules: remote::modules(&code.join_code()),
        written: code.to_string(),
    };
    modal::open(WIDTH, HEIGHT, window, cx, |_, _| shown);
}

pub(super) struct AddDevice {
    /// The code's QR code, or why it couldn't be drawn.
    modules: Result<Vec<Vec<bool>>, String>,
    /// "100.101.102.103 · 4821 9937".
    written: String,
}

impl AddDevice {
    /// What it says, as a visual check reads it: its title, the code written, and the note.
    #[cfg(feature = "visual-check")]
    pub(super) fn words(&self) -> Vec<String> {
        let mut words = vec!["Add Device".to_owned(), self.written.clone(), CODE_NOTE.to_owned()];
        if let Err(why) = &self.modules {
            words.push(format!("Koyo couldn't draw the code: {why}."));
        }
        words
    }

    /// The code, written as a computer types it.
    #[cfg(feature = "visual-check")]
    pub(super) fn written(&self) -> &str {
        &self.written
    }
}

impl Render for AddDevice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let drawn = match &self.modules {
            Ok(modules) => qr::drawn(modules.clone(), DRAWN).into_any_element(),
            Err(why) => div()
                .size(px(DRAWN))
                .flex()
                .items_center()
                .text_xs()
                .text_color(p.danger)
                .child(format!("Koyo couldn't draw the code: {why}."))
                .into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(modal::heading("Add Device"))
            .child(div().flex().justify_center().child(drawn))
            .child(
                div()
                    .h(px(WRITTEN))
                    .flex()
                    .justify_center()
                    .items_center()
                    .font_family(p.mono)
                    .text_size(px(17.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.written.clone()),
            )
            .child(
                div()
                    .h(px(NOTE_LINES * SMALL_LINE))
                    .text_xs()
                    .text_color(p.muted)
                    .child(CODE_NOTE),
            )
            .child(
                modal::footer(None, p).child(
                    Button::new("remote-access-code-done", "Done", Tone::Primary)
                        .on_click(|_, window, cx| modal::dismiss(window, cx)),
                ),
            )
    }
}
