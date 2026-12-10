//! Asking before an account is removed: Koyo forgets its token and its reading on every device
//! of the pool, which run as none while it was the one in use.

use gpui_kit::{
    App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
    px,
};
use koyo_accounts::pool::Email;

use crate::modal::{self, Button, Tone};
use crate::theme;

struct Removing(Email);

impl Render for Removing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let email = self.0.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(modal::heading(heading(&email)))
            .child(
                div()
                    .flex_1()
                    .text_color(p.muted)
                    .child("Koyo forgets its token on every device."),
            )
            .child(
                modal::footer(None, p)
                    .child(modal::cancel("accounts-remove-cancel"))
                    .child(
                        Button::new("accounts-remove-confirm", "Remove", Tone::Danger).on_click(
                            move |_, window, cx| {
                                modal::dismiss(window, cx);
                                super::accounts(cx).read(cx).remove(&email);
                            },
                        ),
                    ),
            )
    }
}

const WIDTH: f32 = 380.;
/// The text under the heading: a line at the dialog's width.
const BODY: f32 = modal::LINE;
const GAP: f32 = 8.;

/// Asks the person whether to remove `email`'s account; the dialog is as tall as its heading,
/// which names the account, needs.
pub fn ask(email: Email, window: &mut Window, cx: &mut App) {
    let title = modal::heading_height(&heading(&email), WIDTH, window);
    let height = 2. * modal::PADDING + title + GAP + BODY + GAP + modal::FOOTER;
    modal::open(WIDTH, height, window, cx, |_, _| Removing(email));
}

fn heading(email: &Email) -> SharedString {
    format!("Remove {email}?").into()
}
