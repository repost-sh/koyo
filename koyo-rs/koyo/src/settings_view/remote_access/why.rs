//! Why a host can't be reached (`docs/remote.md` 9.3): a blocked connection is always a
//! timeout, so Koyo can only list what it may be. The last is the tailnet's policy, whose rule
//! for Koyo's port (9.2) Show Rule shows and Copy copies, for an admin of the tailnet to add.

use std::net::SocketAddr;

use gpui_kit::{
    App, ClipboardItem, Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    px,
};
use koyo_host::remote;

use crate::modal::{self, Button, FOOTER, HEADING_LINE, LINE, PADDING, Tone};
use crate::theme;

const WIDTH: f32 = 460.;
const GAP: f32 = 10.;
/// The reasons it may be, a line each.
const REASONS: [&str; 3] = [
    "The host is off or asleep.",
    "Tailscale is off or signed out on it.",
    "The tailnet's policy blocks Koyo's port.",
];
/// Room for the rule, once shown.
const RULE: f32 = 2. * LINE + 2. * GAP;
const HEIGHT: f32 = 2. * PADDING + HEADING_LINE + GAP + 3. * LINE + GAP + RULE + GAP + FOOTER;

/// Opens why `address` can't be reached over `window`, in place of what was open.
pub(super) fn open(address: SocketAddr, window: &mut Window, cx: &mut App) {
    let why = Why {
        address,
        rule_shown: false,
    };
    modal::open(WIDTH, HEIGHT, window, cx, |_, _| why);
}

pub(super) struct Why {
    address: SocketAddr,
    pub(super) rule_shown: bool,
}

/// The tailnet policy's rule that lets a person's devices reach each other on `port`.
fn rule(port: u16) -> String {
    format!(r#"{{ "src": ["autogroup:member"], "dst": ["autogroup:self"], "ip": ["tcp:{port}"] }}"#)
}

impl Why {
    /// What it says, as a visual check reads it: why the address can't be reached, the reasons it
    /// may be, and its buttons.
    #[cfg(feature = "visual-check")]
    pub(super) fn words(&self) -> Vec<String> {
        let mut words = vec![self.heading()];
        words.extend(REASONS.map(str::to_owned));
        words.extend(["Show Rule".to_owned(), "Copy".to_owned()]);
        if self.rule_shown {
            words.push(rule(self.address.port()));
        }
        words
    }

    /// Its title.
    fn heading(&self) -> String {
        format!("Can't reach {}.", remote::written(self.address))
    }
}

impl Render for Why {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let rule = rule(self.address.port());
        let copied = rule.clone();
        let shown = self.rule_shown.then(|| {
            div()
                .p(px(GAP))
                .rounded(px(8.))
                .border_1()
                .border_color(p.hairline)
                .bg(p.raised)
                .font_family(p.mono)
                .text_xs()
                .child(rule)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(modal::heading(self.heading()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .text_color(p.muted)
                    .children(REASONS.map(|reason| div().h(px(LINE)).child(reason))),
            )
            .child(div().h(px(RULE)).children(shown))
            .child(
                modal::footer(None, p)
                    .child(
                        Button::new("remote-access-show-rule", "Show Rule", Tone::Plain)
                            .disabled(self.rule_shown)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.rule_shown = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("remote-access-copy-rule", "Copy", Tone::Plain).on_click(
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                            },
                        ),
                    )
                    .child(
                        Button::new("remote-access-why-done", "OK", Tone::Primary)
                            .on_click(|_, window, cx| modal::dismiss(window, cx)),
                    ),
            )
    }
}
