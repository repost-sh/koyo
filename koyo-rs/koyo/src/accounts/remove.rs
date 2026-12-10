//! Asking before an account is removed: Koyo forgets its token and its reading on every device
//! of the pool, which run as none while it was the one in use. The question stays until the
//! gateway took the removal, and says so when it didn't.

use gpui_kit::{
    App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
    px,
};
use koyo_accounts::pool::Email;

use crate::modal::{self, Button, Tone};
use crate::theme;

struct Removing {
    email: Email,
    /// Whether the removal is on its way to the gateway.
    under_way: bool,
    error: Option<SharedString>,
}

impl Removing {
    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.under_way {
            return;
        }
        (self.under_way, self.error) = (true, None);
        cx.notify();
        let removed = super::accounts(cx).read(cx).remove(&self.email);
        cx.spawn_in(window, async move |this, cx| {
            let removed = removed.await;
            this.update_in(cx, |this, window, cx| match removed {
                Ok(()) => modal::dismiss(window, cx),
                Err(why) => {
                    this.under_way = false;
                    modal::fail(&mut this.error, "remove the account", why);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Removing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(modal::heading(heading(&self.email)))
            .child(
                div()
                    .flex_1()
                    .text_color(p.muted)
                    .child("Koyo forgets its token on every device."),
            )
            .child(
                modal::footer(self.error.clone(), p)
                    .child(modal::cancel("accounts-remove-cancel"))
                    .child(
                        Button::new("accounts-remove-confirm", "Remove", Tone::Danger)
                            .busy(self.under_way)
                            .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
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
    modal::open(WIDTH, height, window, cx, |_, _| Removing {
        email,
        under_way: false,
        error: None,
    });
}

fn heading(email: &Email) -> SharedString {
    format!("Remove {email}?").into()
}
