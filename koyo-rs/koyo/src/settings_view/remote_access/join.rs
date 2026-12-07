//! Join (`docs/remote.md` 10.1): another host's address and the code it shows, typed as a person
//! reads them off it, joined as `koyo remote join` joins. A code that didn't work says so; an
//! address that didn't answer says it can't be reached, with Why? (`why`).

use std::net::SocketAddr;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render,
    Styled as _, Subscription, Window, div, px,
};
use koyo_gateway_control::JoinCode;
use koyo_host::remote::{self, NotJoined};

use super::why;
use crate::modal::{self, Button, FIELD, FOOTER, HEADING_LINE, PADDING, SMALL_LINE, Tone};
use crate::remote_access::remote_access;
use crate::theme;

const WIDTH: f32 = 400.;
const GAP: f32 = 8.;
/// Between a field and the label of the next.
const BETWEEN: f32 = 14.;
const HEIGHT: f32 = 2. * PADDING
    + HEADING_LINE
    + GAP
    + 2. * (SMALL_LINE + GAP + FIELD)
    + BETWEEN
    + BETWEEN
    + FOOTER;

/// Opens Join over `window`.
pub(super) fn open(window: &mut Window, cx: &mut App) {
    modal::open(WIDTH, HEIGHT, window, cx, JoinDialog::new);
}

pub(super) struct JoinDialog {
    pub(super) address: Entity<InputState>,
    pub(super) code: Entity<InputState>,
    /// Why the last try didn't join.
    pub(super) refused: Option<NotJoined>,
    joining: bool,
    _entered: [Subscription; 2],
}

impl JoinDialog {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let address = field("100.101.102.103", window, cx);
        let code = field("4821 9937", window, cx);
        address.focus_handle(cx).focus(window, cx);
        let entered = |input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>| {
            cx.subscribe_in(input, window, |this, _, event, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.join(cx);
                }
            })
        };
        let _entered = [entered(&address, window, cx), entered(&code, window, cx)];
        JoinDialog {
            address,
            code,
            refused: None,
            joining: false,
            _entered,
        }
    }

    /// Joins with what's typed; what came of it is said, or the dialog closes once joined.
    fn join(&mut self, cx: &mut Context<Self>) {
        if self.joining {
            return;
        }
        let code = typed(&self.address.read(cx).value(), &self.code.read(cx).value());
        let Some(code) = code else {
            self.refused = Some(NotJoined::Code);
            return cx.notify();
        };
        (self.joining, self.refused) = (true, None);
        cx.notify();
        let joining = remote_access(cx).read(cx).join(code, cx);
        cx.spawn(async move |this, cx| {
            let joined = joining.await;
            (this.update(cx, |this, cx| {
                this.joining = false;
                match joined {
                    Ok(_) => modal::close(cx),
                    Err(why) => this.refused = Some(why),
                }
                cx.notify();
            }))
            .ok();
        })
        .detach();
    }
}

/// The code `address` and `code` give, as `koyo remote join` reads them.
pub(super) fn typed(address: &str, code: &str) -> Option<JoinCode> {
    let words: Vec<&str> = address
        .split_whitespace()
        .chain(code.split_whitespace())
        .collect();
    remote::join_code(&words)
}

/// The address the try couldn't reach, if that's why it didn't join.
fn unreachable(refused: Option<&NotJoined>) -> Option<SocketAddr> {
    match refused? {
        NotJoined::Unreachable(address) => Some(*address),
        NotJoined::Code | NotJoined::Failed(_) => None,
    }
}

impl Render for JoinDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let label = |text: &'static str| modal::small_line().text_color(p.muted).child(text);
        let refused = self.refused.as_ref().map(|why| why.to_string().into());
        let footer =
            modal::footer(refused, p).children(unreachable(self.refused.as_ref()).map(|address| {
                Button::new("remote-access-join-why", "Why?", Tone::Plain)
                    .on_click(move |_, window, cx| why::open(address, window, cx))
            }));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(modal::heading("Join"))
            .child(div().mt(px(GAP)).child(label("Address")))
            .child(
                div()
                    .mt(px(GAP))
                    .child(modal::field(Input::new(&self.address), p)),
            )
            .child(div().mt(px(BETWEEN)).child(label("Code")))
            .child(
                div()
                    .mt(px(GAP))
                    .child(modal::field(Input::new(&self.code), p)),
            )
            .child(div().flex_1())
            .child(
                footer
                    .child(modal::cancel("remote-access-join-cancel"))
                    .child(
                        Button::new("remote-access-join", "Join", Tone::Primary)
                            .busy(self.joining)
                            .on_click(cx.listener(|this, _, _, cx| this.join(cx))),
                    ),
            )
    }
}
