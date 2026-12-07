//! The card's controls, in the chat pane's header after its title (`docs/chat.md` 5.3): the menu
//! of what the card shows while it's up, how far the plan has come while it's down, and the
//! button that puts the card up or down, lit while it's up. They're a view of their own, which the
//! chat tells what to show once it's drawn, and which is drawn again only when that changes: the
//! chat is drawn at each blink of its caret.

use gpui_kit::assets::IconName;
use gpui_kit::{
    App, ClickEvent, Context, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px,
};

use super::super::ChatView;
use super::{ToggleDetails, items, progress, toggle};
use crate::menu;
use crate::settings;
use crate::theme::{self, Palette, header};

pub struct Controls {
    view: WeakEntity<ChatView>,
    shows: Option<Shows>,
}

/// What the controls show, as the chat last said.
#[derive(Clone, PartialEq)]
struct Shows {
    /// Whether the card's up.
    up: bool,
    /// How far the plan has come while the card's down and the plan has work open.
    share: Option<SharedString>,
    /// What has the keyboard in the chat, which the menu gives it back to.
    focus: FocusHandle,
}

impl Controls {
    /// The controls of the card of `view`, which show nothing until it's drawn.
    pub(in crate::chat) fn new(view: WeakEntity<ChatView>) -> Self {
        Controls { view, shows: None }
    }
}

/// Tells the controls of `view` what to show now, which draws them again if it's changed.
pub(super) fn tell(view: &ChatView, cx: &mut Context<ChatView>) {
    let up = view.details.is_up(cx);
    let replica = view
        .showing()
        .and_then(|shown| shown.thread.read(cx).replica());
    let shows = Some(Shows {
        up,
        share: (!up).then(|| progress::share(replica, cx)).flatten(),
        focus: view.focus_handle(cx),
    });
    view.header.update(cx, |controls, cx| {
        if controls.shows != shows {
            controls.shows = shows;
            cx.notify();
        }
    });
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let row = div().size_full().flex().items_center().justify_end().gap_1();
        let Some(Shows { up, share, focus }) = self.shows.clone() else {
            return row;
        };
        let weak = self.view.clone();
        let toggles = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            weak.update(cx, toggle).ok();
        };
        let share = share.map(|share| {
            header::frame("chat-details-share", false, p)
                .debug_selector(|| "chat-details-share".into())
                .w_auto()
                .px(px(6.))
                .child(share)
                .on_click(toggles.clone())
        });
        let details = header::button("chat-details-toggle", IconName::Info, up, p)
            .debug_selector(|| "chat-details-toggle".into())
            .on_click(toggles);
        row.children(up.then(|| choosing(focus, p)))
            .children(share)
            .child(header::tip(details, "Details", Some(Box::new(ToggleDetails))))
    }
}

/// What a person can have the card show, the chat's `focus` having the keyboard back once it's
/// chosen.
fn choosing(focus: FocusHandle, p: Palette) -> impl IntoElement {
    let trigger = header::button("chat-details-choose", IconName::Ellipsis, false, p)
        .debug_selector(|| "chat-details-choose".into());
    menu::dropdown(
        "chat-details-items",
        header::tip(trigger, "What the Card Shows", None),
        focus,
        |cx: &App| items(&settings::get(cx).chat_details),
    )
}
