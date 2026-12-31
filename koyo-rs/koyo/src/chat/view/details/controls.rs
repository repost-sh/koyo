//! The card's controls, in the chat pane's header after its title (`docs/chat.md` 5.3): the menu of
//! what the card shows while the sidebar is open on it, how far the plan has come while it's
//! closed, and the button that opens the sidebar or closes it, lit while it's open; and last the
//! button that opens the chat's pictures all together (`library.rs`). They're a view of their own,
//! which the chat tells what to show once it's drawn, and which is drawn again only when that or
//! the settings change: the chat is drawn at each blink of its caret.

use gpui_kit::assets::IconName;
use gpui_kit::{
    App, ClickEvent, Context, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px,
};

use koyo_agent::swarm::SwarmMemberState;

use super::super::ChatView;
use super::{ToggleDetails, items, open, progress, toggle};
use crate::chat::view::swarm::count_state;
use crate::menu;
use crate::settings;
use crate::theme::{self, Palette, header};

pub struct Controls {
    chat: WeakEntity<ChatView>,
    shows: Option<Shows>,
}

/// What the controls show, as the chat last said.
#[derive(Clone, PartialEq)]
struct Shows {
    /// How far the plan has come while it has work open.
    share: Option<SharedString>,
    /// Swarm summary badge while the chat coordinates a swarm.
    swarm: Option<SharedString>,
    /// What has the keyboard in the chat, which the menu gives it back to.
    focus: FocusHandle,
}

impl Controls {
    /// The controls of `chat`'s card, which show nothing until the chat's drawn.
    pub(in crate::chat) fn new(chat: WeakEntity<ChatView>) -> Self {
        Controls { chat, shows: None }
    }
}

/// Tells the controls of `view` what to show now, which draws them again if it's changed.
pub(super) fn tell(view: &ChatView, cx: &mut Context<ChatView>) {
    let replica = view
        .showing()
        .and_then(|shown| shown.thread.read(cx).replica());
    let swarm = replica.and_then(|replica| replica.thread.swarm.as_ref()).map(|swarm| {
        let working = count_state(swarm, SwarmMemberState::Working);
        if working > 0 {
            SharedString::from(format!("Swarm · {working}"))
        } else {
            SharedString::from("Swarm")
        }
    });
    let shows = Some(Shows {
        share: progress::share(replica, cx),
        swarm,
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
        let Some(Shows { share, swarm, focus }) = self.shows.clone() else {
            return row;
        };
        let up = open(cx);
        let toggles = |_: &ClickEvent, _: &mut Window, cx: &mut App| toggle(cx);
        let swarm_chat = self.chat.clone();
        let swarm_button = swarm.map(|label| {
            header::frame("chat-swarm-toggle", false, p)
                .debug_selector(|| "chat-swarm-toggle".into())
                .w_auto()
                .px(px(6.))
                .child(label)
                .on_click(move |_, window, cx| {
                    swarm_chat
                        .update(cx, |chat, cx| chat.toggle_swarm(window, cx))
                        .ok();
                })
        });
        let share = share.filter(|_| !up).map(|share| {
            header::frame("chat-details-share", false, p)
                .debug_selector(|| "chat-details-share".into())
                .w_auto()
                .px(px(6.))
                .child(share)
                .on_click(toggles)
        });
        let details = header::button("chat-details-toggle", IconName::Info, up, p)
            .debug_selector(|| "chat-details-toggle".into())
            .on_click(toggles);
        let chat = self.chat.clone();
        let media = header::button("chat-media-toggle", IconName::Images, false, p)
            .debug_selector(|| "chat-media-toggle".into())
            .on_click(move |_, window, cx| {
                chat.update(cx, |chat, cx| chat.toggle_library(window, cx))
                    .ok();
            });
        row.children(up.then(|| choosing(focus, p)))
            .children(swarm_button)
            .children(share)
            .child(header::tip(
                details,
                "Details",
                Some(Box::new(ToggleDetails)),
            ))
            .child(header::tip(media, "Media", None))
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
